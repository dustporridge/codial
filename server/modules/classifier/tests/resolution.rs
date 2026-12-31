use anyhow::Result;
use codial_classifier::model::{Analysis, Layer, Role};
use codial_classifier::scan;
use std::{fs, path::Path};

#[test]
fn python_imports_keep_their_method_edges_without_js_bindings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    write(
        dir.path(),
        &[
            (
                "web.py",
                "from service import load\n@router.get('/x')\ndef handle():\n    return load()\n",
            ),
            ("service.py", "def load():\n    return []\n"),
        ],
    )?;
    let a = scan::project("p", dir.path(), &[])?;
    assert_eq!(paths(&a, "/x"), ["web.py"]);
    // A resolved call is retained without inferring a core role from "service.py".
    assert!(a.chains[0]
        .support_unit_ids
        .iter()
        .any(|id| id.ends_with(":service")));
    assert!(a.chains[0]
        .method_edges
        .iter()
        .any(|edge| edge.to.ends_with("#load")));
    assert!(a
        .method_edges
        .iter()
        .any(|e| e.from.ends_with("#handle") && e.to.ends_with("#load")));
    Ok(())
}

#[test]
fn pinia_actions_keep_requests_separate_with_two_stores() -> Result<()> {
    let dir = tempfile::tempdir()?;
    write(
        dir.path(),
        &[
            (
                "src/router.ts",
                "createRouter({routes:[{path:'/orders',component:()=>import('./Orders.vue')}]})",
            ),
            (
                "src/Orders.vue",
                r#"<script setup>
          import {useOrders as useCart} from './orders'
          import {useUsers} from './users'
          const cart = useCart()
          const people = useUsers()
          function submit(){ cart.save(); people.load() }
        </script>"#,
            ),
            (
                "src/orders.ts",
                r#"export const useOrders = defineStore('orders', {
          actions:{ save(){request.post('/orders')},load(){request.get('/orders')} }
        })"#,
            ),
            (
                "src/users.ts",
                r#"export const useUsers = defineStore('users', {
          actions:{ save(){request.post('/users')},load(){request.get('/users')} }
        })"#,
            ),
        ],
    )?;
    let a = scan::project("web", dir.path(), &[])?;
    let reached: Vec<_> = a.chains[0]
        .layers
        .iter()
        .filter_map(|l| {
            l.method
                .as_ref()
                .map(|m| (l.file.as_str(), m.name.as_str()))
        })
        .collect();
    assert_eq!(
        reached,
        [
            ("src/router.ts", "/orders"),
            ("src/orders.ts", "save"),
            ("src/users.ts", "load")
        ]
    );
    Ok(())
}

#[test]
fn outbound_paths_and_parameterized_path_arrays_keep_their_prefixes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    write(
        dir.path(),
        &[
            (
                "Client.java",
                r#"@FeignClient(value="catalog",path="/remote")
            interface Client { @GetMapping("/items") void items(); }"#,
            ),
            (
                "Controller.java",
                r#"@RestController @RequestMapping("/v1") class Controller {
            Client catalog;
            @GetMapping(path={"/items/{id}","/products/{slug}"}) void list(){catalog.items();}
        }"#,
            ),
        ],
    )?;
    let a = scan::project("p", dir.path(), &[])?;
    assert_eq!(a.entries.len(), 2);
    for path in ["/v1/items/{id}", "/v1/products/{slug}"] {
        assert_eq!(paths(&a, path), ["Controller.java", "Client.java"]);
    }
    assert_eq!(
        a.units
            .iter()
            .find(|u| u.symbol == "Client")
            .unwrap()
            .requests[0]
            .path,
        "/remote/items"
    );
    Ok(())
}

#[test]
fn spring_classifies_by_method_flow_and_withdraws_inference_when_call_changes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    write(dir.path(),&[
        ("Orders.java",r#"@RestController class Orders {
            Processor p; @PostMapping("/confirm") void confirm(){p.run();}
        }"#),
        ("Processor.java",r#"@Component class Processor {
            OrderMapper m; void run(){m.save();} void preview(){}
        }"#),
        ("OrderMapper.java",r#"@Mapper interface OrderMapper { @Insert("insert into orders values (1)") void save(); }"#),
        ("OrderViewMapper.java","import org.mapstruct.Mapper; @Mapper interface OrderViewMapper {String convert(int x);}"),
        ("OrderFacade.java","class OrderFacade { public void confirm(){} }"),
        ("OrderModel.java","class OrderModel { long id; String name; }"),
        ("OrderRepo.java","interface OrderRepo {void save();}"),
    ])?;
    let first = scan::project("api", dir.path(), &[])?;
    let lookup = |s: &str| first.units.iter().find(|u| u.symbol == s).unwrap();
    assert_eq!(lookup("OrderFacade").role, Role::Unclassified);
    assert_eq!(lookup("OrderModel").role, Role::Data);
    assert_eq!(lookup("OrderRepo").role, Role::Unclassified);
    assert_eq!(lookup("OrderViewMapper").role, Role::Support);
    assert_eq!(lookup("Processor").role_source(), "graph");
    assert_eq!(
        paths(&first, "/confirm"),
        ["Orders.java", "Processor.java", "OrderMapper.java"]
    );
    let cache = first
        .units
        .into_iter()
        .map(|u| (u.file.clone(), u))
        .collect();
    fs::write(
        dir.path().join("Orders.java"),
        r#"@RestController class Orders {
        Processor p; @PostMapping("/confirm") void confirm(){p.preview();}
    }"#,
    )?;
    let second = scan::cached_project("api", dir.path(), &[], cache)?;
    assert_eq!(second.reused, 6);
    assert_eq!(
        second
            .units
            .iter()
            .find(|u| u.symbol == "Processor")
            .unwrap()
            .role,
        Role::Unclassified
    );
    assert_eq!(paths(&second, "/confirm"), ["Orders.java"]);
    Ok(())
}

#[test]
fn setup_calls_and_rendered_children_are_scoped_to_the_vue_page() -> Result<()> {
    let dir = tempfile::tempdir()?;
    write(
        dir.path(),
        &[
            (
                "src/main.ts",
                "import App from './App.vue'; createApp(App).mount('#app')",
            ),
            (
                "src/router.ts",
                r#"import Layout from './Layout.vue';
          createRouter({routes:[{path:'/orders',component:Layout, children:[
            {path:'',component:()=>import('./views/orders/index.vue')}
          ]}]})"#,
            ),
            ("src/Layout.vue", "<template><RouterView /></template>"),
            (
                "src/views/orders/index.vue",
                r#"<script setup lang="ts">
            import {list} from '@/api'
            import OrderPanel from './components/OrderPanel.vue'
            import UnusedCard from './components/UnusedCard.vue'
            import {archive} from '@/archive'
            onMounted(()=>list())
        </script>
        <template><!-- <UnusedCard/> --><order-panel/></template>"#,
            ),
            (
                "src/views/orders/components/OrderPanel.vue",
                r#"<script setup>
            import {cancel} from '@/api'
            function onCancel(){cancel()}
        </script><template><button @click="onCancel"/></template>"#,
            ),
            (
                "src/views/orders/components/UnusedCard.vue",
                r#"<script setup>
            import {archive} from '@/archive'
            function onArchive(){archive()}
        </script>"#,
            ),
            (
                "src/api.ts",
                r#"export function list(){return axios.get('/orders')}
            export function cancel(){return axios.delete('/orders')}
            export function users(){return axios.get('/users')}"#,
            ),
            (
                "src/archive.ts",
                "export function archive(){return axios.delete('/archive')}",
            ),
            (
                "src/stores/state.ts",
                "export const useState = defineStore('state', { state: () => ({loading: false}) })",
            ),
        ],
    )?;
    let a = scan::project("web", dir.path(), &[])?;
    let unit = |name: &str| a.units.iter().find(|u| u.file == name).unwrap();
    assert_eq!(unit("src/main.ts").role.layer(), Some(Layer::Entry));
    assert_eq!(unit("src/stores/state.ts").role, Role::Data);
    assert_eq!(unit("src/Layout.vue").role, Role::Support);
    assert_eq!(
        unit("src/views/orders/components/OrderPanel.vue").kind,
        "business-component"
    );
    assert_eq!(a.entries.len(), 1);
    assert_eq!(
        paths(&a, "/orders"),
        [
            "src/router.ts",
            "src/views/orders/index.vue",
            "src/views/orders/components/OrderPanel.vue",
            "src/api.ts"
        ]
    );
    let api = a.chains[0].layers.last().unwrap();
    let mut reached = api.additional_methods.clone();
    reached.push(api.method.as_ref().unwrap().name.clone());
    reached.sort();
    assert_eq!(reached, ["cancel", "list"]);
    assert!(a
        .links
        .iter()
        .any(|l| l.via == "render" && l.to.ends_with("OrderPanel")));
    assert!(!a
        .links
        .iter()
        .any(|l| l.via == "render" && l.to.ends_with("UnusedCard")));
    Ok(())
}

fn write(root: &Path, files: &[(&str, &str)]) -> Result<()> {
    for (name, source) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, source)?;
    }
    Ok(())
}

fn paths<'a>(a: &'a Analysis, route: &str) -> Vec<&'a str> {
    a.chains
        .iter()
        .find(|c| c.path == route)
        .unwrap_or_else(|| panic!("missing route {route}"))
        .layers
        .iter()
        .map(|n| n.file.as_str())
        .collect()
}

#[test]
fn feign_methods_are_outbound_and_do_not_create_spring_endpoints() -> Result<()> {
    let dir = tempfile::tempdir()?;
    write(
        dir.path(),
        &[
            (
                "OrderController.java",
                r#"@RestController class OrderController { BillingClient billing;
        @GetMapping("/orders") void get(){billing.load();} }"#,
            ),
            (
                "BillingClient.java",
                r#"@FeignClient(name="billing") interface BillingClient {
        @GetMapping("/billing") void load(); }"#,
            ),
        ],
    )?;
    let a = scan::project("api", dir.path(), &[])?;
    assert_eq!(a.entries.len(), 1);
    assert_eq!(
        paths(&a, "/orders"),
        ["OrderController.java", "BillingClient.java"]
    );
    let client = a
        .units
        .iter()
        .find(|u| u.symbol == "BillingClient")
        .unwrap();
    assert_eq!(client.role.layer(), Some(Layer::Foundation));
    assert_eq!(client.requests[0].path, "/billing");
    Ok(())
}

#[test]
fn java_resolves_explicit_import_package_and_typed_overloads() -> Result<()> {
    let dir = tempfile::tempdir()?;
    write(
        dir.path(),
        &[
            (
                "api/Controller.java",
                r#"package api; import orders.LookupService;
        @RestController class Controller { LookupService service;
        @GetMapping("/text") void get(String key){service.load(key);}
        @GetMapping("/id") void get(int id){service.load(id);}
        @GetMapping("/latest") void latest(){service.load();}
        @GetMapping("/unknown") void missing(){service.load(external());}
        }"#,
            ),
            (
                "orders/LookupService.java",
                r#"package orders; public interface LookupService {
        void load(int id); void load(String key); void load(); }"#,
            ),
            (
                "orders/LookupServiceImpl.java",
                r#"package orders; @Service class LookupServiceImpl implements LookupService {
        NumberMapper n; TextMapper t; LatestMapper l;
        public void load(int id){n.find();}
        public void load(String key){t.find();}
        public void load(){l.find();} }"#,
            ),
            (
                "other/LookupService.java",
                "package other; @Service class LookupService { void load(){} }",
            ),
            (
                "orders/TextMapper.java",
                "package orders; @Mapper interface TextMapper {void find();}",
            ),
            (
                "other/TextMapper.java",
                "package other; @Mapper interface TextMapper {void find();}",
            ),
            (
                "orders/NumberMapper.java",
                "package orders; @Mapper interface NumberMapper {void find();}",
            ),
            (
                "orders/LatestMapper.java",
                "package orders; @Mapper interface LatestMapper {void find();}",
            ),
        ],
    )?;
    let a = scan::project("api", dir.path(), &[])?;
    for (route, mapper) in [
        ("/text", "orders/TextMapper.java"),
        ("/id", "orders/NumberMapper.java"),
        ("/latest", "orders/LatestMapper.java"),
    ] {
        assert_eq!(
            paths(&a, route),
            [
                "api/Controller.java",
                "orders/LookupServiceImpl.java",
                mapper
            ]
        );
    }
    let text = a.chains.iter().find(|c| c.path == "/text").unwrap();
    assert_ne!(
        text.layers[1].method.as_ref().unwrap().id,
        a.chains.iter().find(|c| c.path == "/id").unwrap().layers[1]
            .method
            .as_ref()
            .unwrap()
            .id
    );
    assert_eq!(paths(&a, "/unknown"), ["api/Controller.java"]);
    Ok(())
}

#[test]
fn vue_uses_nested_route_paths_and_exact_imports_for_repeated_page_names() -> Result<()> {
    let dir = tempfile::tempdir()?;
    write(
        dir.path(),
        &[
            (
                "src/router/index.ts",
                r#"import UserPage from '../features/users/index.vue'
        export default createRouter({routes:[{ path:'/admin', children:[
            {path:'users',component:UserPage},
            {path:'orders',component:()=>import('@/features/orders/index.vue')},
            {path:'/absolute',component:UserPage}
        ]}]})"#,
            ),
            (
                "src/features/users/index.vue",
                r#"<script setup>import {load as loadUsers} from '../../api/users'
            function open(){loadUsers()}</script>"#,
            ),
            (
                "src/features/orders/index.vue",
                r#"<script setup>import {useOrders} from '@/composables/useOrders'
            function open(){useOrders()}</script>"#,
            ),
            (
                "src/composables/useOrders.ts",
                r#"import {load} from '../api/orders'
            export function useOrders(){ return load() }"#,
            ),
            (
                "src/api/orders.ts",
                "export const load = () => request.get('/orders')",
            ),
            (
                "src/api/users.ts",
                "export const load = () => request.get('/users')",
            ),
            (
                "src/features/other/index.vue",
                "<template>unused</template>",
            ),
        ],
    )?;
    let a = scan::project("web", dir.path(), &[])?;
    assert_eq!(a.entries.len(), 3);
    assert_eq!(
        paths(&a, "/admin/users"),
        [
            "src/router/index.ts",
            "src/features/users/index.vue",
            "src/api/users.ts"
        ]
    );
    assert_eq!(
        paths(&a, "/admin/orders"),
        [
            "src/router/index.ts",
            "src/features/orders/index.vue",
            "src/api/orders.ts"
        ]
    );
    assert_eq!(paths(&a, "/absolute"), paths(&a, "/admin/users"));
    let users = a.chains.iter().find(|c| c.path == "/admin/users").unwrap();
    assert!(users
        .method_edges
        .iter()
        .any(|e| e.from.ends_with("/users/index#open") && e.to.ends_with("api/users#load")));
    let unused = a.units.iter().find(|u| u.file.contains("/other/")).unwrap();
    assert_eq!(unused.role, Role::Support);
    fs::write(
        dir.path().join("src/router/index.ts"),
        "createRouter({routes:[]})",
    )?;
    let cache = a.units.into_iter().map(|u| (u.file.clone(), u)).collect();
    let b = scan::cached_project("web", dir.path(), &[], cache)?;
    assert_eq!(b.reused, 6);
    // Removing the route withdraws page status, but the two components
    // still execute their own request (one via a composable).
    assert!(b.chains.is_empty());
    for u in b.units.iter().filter(|u| u.file.ends_with(".vue")) {
        assert!(u
            .signals
            .component
            .as_ref()
            .unwrap()
            .page_unit_ids
            .is_empty());
        if u.file.contains("/other/") {
            assert_eq!(u.role, Role::Support);
        } else {
            assert_eq!(u.kind, "business-component");
            assert_eq!(u.role.layer(), Some(Layer::Function));
        }
    }
    Ok(())
}

#[test]
fn vue_layers_follow_entry_function_foundation_in_a_monorepo() -> Result<()> {
    let dir = tempfile::tempdir()?;
    write(
        dir.path(),
        &[
            (
                "frontend/src/main.ts",
                "import router from '@/app/router'\ncreateApp(App).use(router).mount('#app')",
            ),
            (
                "frontend/src/app/router/routes.ts",
                r#"import Shell from '@/app/layouts/Shell.vue'
        export const routes = [{ path:'/home', component:Shell, redirect:'/home/pool', children:[
            {path:'pool',component:()=>import('@/features/pool/PoolList.vue')}
        ]}]"#,
            ),
            (
                "frontend/src/app/router/guards.ts",
                r#"import {useAuthStore} from '@/app/stores/auth'
            export function setupGuard(router){ router.beforeEach(()=>{ const auth = useAuthStore(); auth.bootstrap() }) }"#,
            ),
            (
                "frontend/src/app/stores/auth.ts",
                "export const useAuthStore = defineStore('auth', () => { function bootstrap(){ return http.get('/me') } return {bootstrap} })",
            ),
            (
                "frontend/src/app/stores/ui.ts",
                "export const useUiStore = defineStore('ui', () => { const collapsed = ref(false); return {collapsed} })",
            ),
            ("frontend/src/app/layouts/Shell.vue", "<template><router-view/></template>"),
            (
                "frontend/src/features/pool/PoolList.vue",
                r#"<script setup>import {usePools} from './usePools'
            const { load: loadPools } = usePools()
            function reload(){ loadPools() }</script>"#,
            ),
            (
                "frontend/src/features/pool/usePools.ts",
                r#"import {listPools} from './api'
            export function usePools(){ function load(){ return listPools() } return {load} }"#,
            ),
            ("frontend/src/features/pool/api.ts", "export * from '@/shared/api/pool'"),
            (
                "frontend/src/shared/api/pool.ts",
                "const PREFIX = '/pools'\nexport const listPools = () => http.get(`${PREFIX}/all`)",
            ),
            ("frontend/src/features/pool/types.ts", "export interface Pool { id: string }"),
            ("frontend/src/features/pool/constants.ts", "export const SIZE = 20"),
            (
                "frontend/src/shared/composables/useDensity.ts",
                "export function useDensity(){ return 1 }",
            ),
        ],
    )?;
    let a = scan::project("web", dir.path(), &[])?;
    let unit = |file: &str| {
        a.units
            .iter()
            .find(|u| u.file.ends_with(file))
            .unwrap_or_else(|| panic!("{file}"))
    };
    let layer = |file: &str| unit(file).role.layer();
    assert_eq!(layer("main.ts"), Some(Layer::Entry));
    assert_eq!(layer("routes.ts"), Some(Layer::Entry));
    assert_eq!(unit("guards.ts").kind, "guard");
    assert_eq!(layer("guards.ts"), Some(Layer::Entry));
    assert_eq!(layer("stores/auth.ts"), Some(Layer::Foundation));
    assert_eq!(unit("stores/ui.ts").role, Role::Data);
    assert!(a
        .method_edges
        .iter()
        .any(|e| e.from.ends_with("guards#setupGuard") && e.to.ends_with("stores/auth#bootstrap")));
    assert_eq!(unit("Shell.vue").kind, "layout");
    assert_eq!(unit("Shell.vue").role, Role::Support);
    assert_eq!(layer("PoolList.vue"), Some(Layer::Function));
    assert_eq!(unit("usePools.ts").kind, "composable");
    assert_eq!(unit("usePools.ts").role, Role::Support);
    assert_eq!(layer("shared/api/pool.ts"), Some(Layer::Foundation));
    assert_eq!(unit("shared/api/pool.ts").requests[0].path, "/pools/all");
    assert_eq!(unit("types.ts").role, Role::Data);
    assert_eq!(unit("types.ts").fields[0].name, "id");
    assert_eq!(unit("types.ts").fields[0].ty, "string");
    assert_eq!(unit("constants.ts").role, Role::Support);
    assert_eq!(unit("useDensity.ts").role, Role::Support);
    // Route records are the router's methods; the layout wrapper is not an entry.
    let routes = unit("routes.ts");
    let names: Vec<_> = routes.methods.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["/home/pool"]);
    assert_eq!(a.entries.len(), 1);
    let chain = &a.chains[0];
    assert_eq!(
        chain.entry_method.as_ref().map(|m| m.name.as_str()),
        Some("/home/pool")
    );
    assert!(chain
        .support_unit_ids
        .iter()
        .any(|id| id.ends_with("features/pool/usePools")));
    let files: Vec<_> = chain.layers.iter().map(|l| l.file.as_str()).collect();
    // Composable is traversed as support and the barrel is skipped: the call lands on shared/api/pool.ts.
    assert_eq!(
        files,
        [
            "frontend/src/app/router/routes.ts",
            "frontend/src/features/pool/PoolList.vue",
            "frontend/src/shared/api/pool.ts"
        ]
    );
    Ok(())
}

#[test]
fn spring_http_exchange_primary_redis_mq_and_generic_crud() -> Result<()> {
    let dir = tempfile::tempdir()?;
    write(
        dir.path(),
        &[
            (
                "orders/OrderEntity.java",
                r#"package orders;
                @TableName("t_order")
                public class OrderEntity { private Long id; }"#,
            ),
            (
                "orders/OrderMapper.java",
                r#"package orders;
                import com.baomidou.mybatisplus.core.mapper.BaseMapper;
                @Mapper
                public interface OrderMapper extends BaseMapper<OrderEntity> {}"#,
            ),
            (
                "orders/StockExchangeClient.java",
                r#"package orders;
                @HttpExchange("/stock")
                public interface StockExchangeClient {
                    @PostExchange("/release")
                    void release();
                }"#,
            ),
            (
                "orders/OrderService.java",
                r#"package orders;
                public interface OrderService { void cancel(Long id); }"#,
            ),
            (
                "orders/PrimaryOrderService.java",
                r#"package orders;
                @Primary
                @Service
                public class PrimaryOrderService implements OrderService {
                    private OrderMapper orderMapper;
                    private RedisTemplate<String, String> redisTemplate;
                    private RabbitTemplate rabbitTemplate;
                    private WebClient webClient;
                    private StockExchangeClient stockClient;
                    public void cancel(Long id) {
                        orderMapper.selectById(id);
                        orderMapper.updateById(null);
                        redisTemplate.opsForValue().set("order:lock", "1");
                        rabbitTemplate.convertAndSend("order.cancelled", id);
                        webClient.post().uri("/audit/log").retrieve();
                        stockClient.release();
                    }
                }"#,
            ),
            (
                "orders/FallbackOrderService.java",
                r#"package orders;
                @Service
                public class FallbackOrderService implements OrderService {
                    public void cancel(Long id) {}
                }"#,
            ),
            (
                "orders/OrderController.java",
                r#"package orders;
                @RestController
                @RequestMapping("/orders")
                public class OrderController {
                    private OrderService orderService;
                    @PostMapping("/{id}/cancel")
                    public void cancel(Long id) { orderService.cancel(id); }
                    @RequestMapping("/ping")
                    public void ping() {}
                }"#,
            ),
        ],
    )?;
    let a = scan::project("order-svc", dir.path(), &[])?;
    let unit = |name: &str| a.units.iter().find(|u| u.file.ends_with(name)).unwrap();

    // @HttpExchange is outbound client, never an inbound entry.
    let exchange = unit("StockExchangeClient.java");
    assert_eq!(exchange.role.layer(), Some(Layer::Foundation));
    assert!(exchange.routes.is_empty());
    assert!(exchange.exit_points.iter().any(|p| {
        p.kind == codial_classifier::model::ExitKind::Http
            && p.via == "http-exchange"
            && p.operation == "POST"
            && p.target.as_deref() == Some("/stock/release")
    }));

    // Unconstrained @RequestMapping preserves ANY method semantics.
    let ping = a
        .entries
        .iter()
        .find(|e| e.route.path == "/orders/ping")
        .unwrap();
    assert_eq!(ping.route.method, "ANY");

    // @Primary disambiguates between two implementations of OrderService.
    let cancel_paths = paths(&a, "/orders/{id}/cancel");
    assert!(cancel_paths.contains(&"orders/PrimaryOrderService.java"));
    assert!(!cancel_paths.contains(&"orders/FallbackOrderService.java"));

    // Generic BaseMapper<OrderEntity> binds @TableName("t_order") and CRUD read/write ops.
    let mapper = unit("OrderMapper.java");
    assert!(mapper.tables.iter().any(|t| t.key == "t_order"));
    let svc = unit("PrimaryOrderService.java");
    assert!(svc.exit_points.iter().any(|p| {
        p.kind == codial_classifier::model::ExitKind::Table
            && p.operation == "SELECT"
            && p.target.as_deref() == Some("t_order")
    }));
    assert!(svc.exit_points.iter().any(|p| {
        p.kind == codial_classifier::model::ExitKind::Table
            && p.operation == "UPDATE"
            && p.target.as_deref() == Some("t_order")
    }));

    // RedisTemplate, RabbitTemplate, and WebClient produce Cache, Message, and Http exits.
    assert!(svc.exit_points.iter().any(|p| {
        p.kind == codial_classifier::model::ExitKind::Cache
            && p.operation == "WRITE"
            && p.target.as_deref() == Some("order:lock")
    }));
    assert!(svc.exit_points.iter().any(|p| {
        p.kind == codial_classifier::model::ExitKind::Message
            && p.operation == "PUBLISH"
            && p.target.as_deref() == Some("order.cancelled")
    }));
    assert!(svc.exit_points.iter().any(|p| {
        p.kind == codial_classifier::model::ExitKind::Http
            && p.via == "WebClient"
            && p.operation == "POST"
            && p.target.as_deref() == Some("/audit/log")
    }));

    // Removing @Primary restores ambiguity so neither implementation is arbitrarily picked.
    fs::write(
        dir.path().join("orders/PrimaryOrderService.java"),
        r#"package orders;
        @Service
        public class PrimaryOrderService implements OrderService {
            public void cancel(Long id) {}
        }"#,
    )?;
    let b = scan::project("order-svc", dir.path(), &[])?;
    let ambiguous_paths = paths(&b, "/orders/{id}/cancel");
    assert!(!ambiguous_paths.contains(&"orders/PrimaryOrderService.java"));
    assert!(!ambiguous_paths.contains(&"orders/FallbackOrderService.java"));
    Ok(())
}
