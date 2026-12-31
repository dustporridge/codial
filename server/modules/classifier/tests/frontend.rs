use anyhow::Result;
use codial_classifier::model::{Analysis, CodeUnit, Layer, Role};
use codial_classifier::scan;
use std::fs;
use tempfile::TempDir;

fn fixture(files: &[(&str, &str)]) -> Result<TempDir> {
    let d = tempfile::tempdir()?;
    for (file, source) in files {
        let path = d.path().join(file);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, source)?;
    }
    Ok(d)
}
fn unit<'a>(a: &'a Analysis, file: &str) -> &'a CodeUnit {
    a.units
        .iter()
        .find(|u| u.file == file)
        .unwrap_or_else(|| panic!("missing {file}"))
}

#[test]
fn paths_names_and_import_aliases_do_not_assign_roles() -> Result<()> {
    for (base, component, api, helper) in [
        ("shared/components", "App", "types", "useOrders"),
        ("views/pages", "useRouter", "constants", "m"),
        ("z", "n", "useCatalog", "doIt"),
    ] {
        let d = fixture(&[
            ("r.ts",&format!("import Home from './{base}/X.vue'; export const routes=[{{path:'/x',component:Home}}]")),
            (&format!("{base}/X.vue"),&format!("<script setup>import Panel from './{component}.vue';import Grid from './Page.vue'</script><template><Panel/><Grid/></template>")),
            (&format!("{base}/{component}.vue"),&format!("<script setup>import {{ {helper} as act }} from './{api}';</script><template><button @click=\"act\"/></template>")),
            (&format!("{base}/{api}.ts"),&format!("import transport from 'axios'; export function {helper}(){{return transport.post('/save')}}")),
            (&format!("{base}/Page.vue"),"<script setup lang='ts'>defineProps<{id:string}>();defineEmits(['edit']);defineModel()</script><template><div/></template>"),
            ("api/OrderService.ts","export const format = (n:number) => n+1"),
            ("utils/helper.ts","export interface Any { id:string }"),
        ])?;
        let a = scan::project("x", d.path(), &[])?;
        let at = |file: &str| unit(&a, &format!("{base}/{file}"));
        assert_eq!(at("X.vue").kind, "route-view");
        let child = at(&format!("{component}.vue"));
        assert_eq!(child.kind, "business-component");
        assert_eq!(child.role.layer(), Some(Layer::Function));
        assert_eq!(
            at(&format!("{api}.ts")).role.layer(),
            Some(Layer::Foundation)
        );
        let grid = at("Page.vue");
        assert_eq!(grid.kind, "presentation");
        assert_eq!(grid.role.layer(), Some(Layer::Function));
        assert_eq!(grid.signals.frontend.as_ref().unwrap().contracts.len(), 3);
        assert_eq!(
            grid.signals.component.as_ref().unwrap().owner_unit_ids,
            [at("X.vue").id.clone()]
        );
        assert_eq!(unit(&a, "api/OrderService.ts").role, Role::Support);
        assert_eq!(unit(&a, "utils/helper.ts").role, Role::Data);
        assert_eq!(a.chains[0].layers.len(), 5);
        assert!(a.chains[0].layers.iter().any(|l| l.file == grid.file));
        assert!(a.chains[0].support_unit_ids.is_empty());
    }
    Ok(())
}

#[test]
fn reuse_counts_distinct_rendered_pages_and_nearest_owners_not_imports() -> Result<()> {
    let d=fixture(&[
        ("r.ts","import A from './a.vue';import B from './b.vue'; export const r=[{path:'/1',component:A},{path:'/alias',component:A},{path:'/2',component:B}]"),
        ("a.vue","<script setup>import Panel from './panel.vue';import Card from './c.vue'</script><template><Panel/><Card/></template>"),
        ("b.vue","<script setup>import Panel from './panel.vue';import Card from './c.vue'</script><template><!-- <Card/> --><Panel/></template>"),
        ("panel.vue","<script setup>import Wrap from './wrap.vue';fetch('/list')</script><template><Wrap/></template>"),
        ("wrap.vue","<script setup>import {Tile} from './barrel'</script><template><Tile/></template>"),
        ("barrel.ts","export { default as Tile } from './tile.vue'"),
        ("tile.vue","<script setup>defineProps(['value'])</script><template><div/></template>"),
        ("c.vue","<template><div/></template>"),
    ])?;
    let a = scan::project("x", d.path(), &[])?;
    let panel = unit(&a, "panel.vue");
    assert_eq!(panel.kind, "business-component");
    assert_eq!(
        panel
            .signals
            .component
            .as_ref()
            .unwrap()
            .page_unit_ids
            .len(),
        2
    );
    let tile = unit(&a, "tile.vue");
    assert_eq!(tile.kind, "shared-ui");
    let info = tile.signals.component.as_ref().unwrap();
    assert_eq!(info.page_unit_ids.len(), 2);
    assert_eq!(info.owner_unit_ids, std::slice::from_ref(&panel.id));
    let c = unit(&a, "c.vue");
    assert_eq!(c.kind, "presentation");
    assert_eq!(c.signals.component.as_ref().unwrap().page_unit_ids.len(), 1);
    assert!(!a
        .chains
        .iter()
        .find(|c| c.path == "/2")
        .unwrap()
        .support_unit_ids
        .contains(&c.id));
    fs::write(
        d.path().join("panel.vue"),
        "<script setup>import Wrap from './wrap.vue'</script><template><Wrap/></template>",
    )?;
    fs::write(d.path().join("b.vue"), "<template><p/></template>")?;
    let cache = a.units.into_iter().map(|u| (u.file.clone(), u)).collect();
    let b = scan::cached_project("x", d.path(), &[], cache)?;
    assert_eq!(b.reused, b.units.len() - 2);
    assert_eq!(unit(&b, "panel.vue").kind, "presentation");
    assert_eq!(unit(&b, "panel.vue").role.layer(), Some(Layer::Function));
    let tile = unit(&b, "tile.vue");
    assert_eq!(tile.kind, "presentation");
    assert_eq!(tile.role.layer(), Some(Layer::Function));
    assert_eq!(
        tile.signals.component.as_ref().unwrap().owner_unit_ids,
        [unit(&b, "a.vue").id.clone()]
    );
    Ok(())
}

#[test]
fn store_actions_writes_and_navigation_are_distinct_from_read_only_bindings() -> Result<()> {
    let d=fixture(&[
        ("s.ts","import {defineStore as build} from 'pinia';export const factory=build('k',{state:()=>({n:0}),actions:{inc(){this.n++}}})"),
        ("read.vue","<script setup>import {factory} from './s';import {useRoute} from 'vue-router';defineProps(['a']);const s=factory(); const route=useRoute()</script><template>{{route.path}}{{s.n}}</template>"),
        ("action.vue","<script setup>import {factory as run} from './s';const store=run()</script><template><button @click='store.inc()'/></template>"),
        ("write.vue","<script setup>import {factory} from './s';const z=factory();function update(){z.n+=1}</script>"),
        ("navigate.vue","<script setup>import {useRouter as access} from 'vue-router';const r=access();function go(){r.push('/home')}</script>"),
        ("shadow.vue","<script setup>function useRouter(){return []} const a=useRouter();a.push('x');const local=new Map();local.get('/x');defineProps(['id'])</script>"),
        ("only.vue","<template><router-view /></template>"),
        ("inline.vue","<script setup>import {useRouter} from 'vue-router';const r=useRouter()</script><template><button @click=\"r.push('/list')\"/></template>"),
        ("reset.vue","<script setup>import {factory} from './s'; const dep=factory(); dep.$reset()</script>"),
        ("dynamic.vue","<template><component :is='kind'/></template>"),
    ])?;
    let a = scan::project("x", d.path(), &[])?;
    for file in [
        "action.vue",
        "write.vue",
        "navigate.vue",
        "inline.vue",
        "reset.vue",
    ] {
        assert_eq!(unit(&a, file).kind, "business-component", "{file}");
    }
    assert_eq!(unit(&a, "read.vue").kind, "presentation");
    assert_eq!(unit(&a, "shadow.vue").kind, "presentation");
    assert_eq!(unit(&a, "only.vue").kind, "layout");
    assert!(
        unit(&a, "dynamic.vue")
            .signals
            .component
            .as_ref()
            .unwrap()
            .review
    );
    Ok(())
}

#[test]
fn only_called_methods_propagate_through_aliases_cycles_and_cached_neighbors() -> Result<()> {
    let d=fixture(&[
        ("a.vue","<script setup>import {run} from './x'; const {reload:refresh}=run();refresh()</script>"),
        ("b.vue","<script setup>import {run} from './x'; const {format}=run();format();defineProps(['x'])</script>"),
        ("x.ts","import {remote} from './barrel'; export function run(){function reload(){return remote()} function format(){return 1} return {reload,format}}"),
        ("barrel.ts","export {load as remote} from './y'"),
        ("y.ts","export function load(){return fetch('/list')}"),
        ("one.vue","<script setup>import Two from './two.vue'</script><template><Two/></template>"),
        ("two.vue","<script setup>import One from './one.vue'</script><template><One/></template>"),
    ])?;
    let a = scan::project("x", d.path(), &[])?;
    assert_eq!(unit(&a, "a.vue").kind, "business-component");
    assert_eq!(unit(&a, "b.vue").kind, "presentation");
    assert_eq!(unit(&a, "one.vue").role, Role::Support);
    fs::write(d.path().join("y.ts"), "export function load(){return []}")?;
    let cache = a.units.into_iter().map(|u| (u.file.clone(), u)).collect();
    let b = scan::cached_project("x", d.path(), &[], cache)?;
    assert_eq!(b.reused, b.units.len() - 1);
    assert_eq!(unit(&b, "a.vue").role, Role::Support);
    Ok(())
}

#[test]
fn coordination_needs_two_distinct_core_children_and_behavior() -> Result<()> {
    let imports = "<script setup>import Left from './x.vue';import Top from './y.vue'</script>";
    let d = fixture(&[
        ("x.vue", "<script setup>fetch('/x')</script>"),
        ("y.vue", "<script setup>fetch('/y')</script>"),
        (
            "plain.vue",
            &format!("{imports}<template><Left/><Top/></template>"),
        ),
        (
            "shell.vue",
            &format!("{imports}<template><Left/><Top/><RouterView/></template>"),
        ),
        (
            "sync.vue",
            &format!(
                "{imports}<template><Left @select='pick'/><Top :active='selected'/></template>"
            ),
        ),
        (
            "same.vue",
            &format!("{imports}<template><Left/><Left/><RouterView/></template>"),
        ),
    ])?;
    let a = scan::project("x", d.path(), &[])?;
    for file in ["shell.vue", "sync.vue"] {
        assert_eq!(unit(&a, file).kind, "coordinator");
    }
    for file in ["plain.vue", "same.vue"] {
        assert_eq!(unit(&a, file).role, Role::Support);
    }
    Ok(())
}

#[test]
fn react_uses_jsx_and_resolved_calls_not_all_imports() -> Result<()> {
    let d=fixture(&[
        ("router.tsx","import Page from './a';createBrowserRouter([{path:'/a',element:<Page/>}])"),
        ("a.tsx","import Grid from './grid';import Form from './form';import Unused from './other';export default function A(){return <main><Grid/><Form/></main>}"),
        ("grid.tsx","export default function Grid({title}){return <div>{title}</div>}"),
        ("form.tsx","import {send} from './logic'; export default function Form(){return <button onClick={()=>send()}/>}"),
        ("other.tsx","export default function Other(){fetch('/unrelated');return <div/>}"),
        ("logic.ts","export function send(){return fetch('/submit')}"),
    ])?;
    let a = scan::project("x", d.path(), &[])?;
    assert_eq!(unit(&a, "a.tsx").kind, "route-view");
    assert_eq!(unit(&a, "grid.tsx").kind, "presentation");
    assert_eq!(unit(&a, "grid.tsx").role.layer(), Some(Layer::Function));
    assert_eq!(unit(&a, "form.tsx").kind, "business-component");
    assert_eq!(a.chains[0].layers.len(), 5);
    assert!(a.chains[0].layers.iter().any(|l| l.file == "grid.tsx"));
    assert!(!a.chains[0].layers.iter().any(|l| l.file == "other.tsx"));
    Ok(())
}

#[test]
fn imported_client_uses_factory_provenance_and_withdraws_stale_requests() -> Result<()> {
    let d=fixture(&[
        ("panel.vue","<script setup>import {load} from './data'; onMounted(load)</script>"),
        ("data.ts","import transport from './factory'; export function load(){return transport.get('/items')}"),
        ("factory.ts","import lib from 'axios';const agent=lib.create({}); export default agent"),
    ])?;
    let a = scan::project("x", d.path(), &[])?;
    assert_eq!(unit(&a, "panel.vue").kind, "business-component");
    assert_eq!(unit(&a, "data.ts").role.layer(), Some(Layer::Foundation));
    assert_eq!(unit(&a, "data.ts").methods[0].requests[0].path, "/items");
    fs::write(d.path().join("factory.ts"), "export default new Map()")?;
    let cache = a.units.into_iter().map(|u| (u.file.clone(), u)).collect();
    let b = scan::cached_project("x", d.path(), &[], cache)?;
    assert_eq!(b.reused, 2);
    assert_eq!(unit(&b, "panel.vue").role, Role::Support);
    assert_eq!(unit(&b, "data.ts").role, Role::Support);
    assert!(unit(&b, "data.ts").requests.is_empty());
    assert!(unit(&b, "data.ts").methods[0].requests.is_empty());
    Ok(())
}

#[test]
fn jsx_route_and_callback_references_resolve_default_exports() -> Result<()> {
    let d=fixture(&[
        ("root.tsx","import {Route as R} from 'react-router-dom';import P from './p';export default function App(){return <R path='/edit' element={<P/>}/>}"),
        ("p.tsx","import Card from './child';export default function P(){return <Card/>}"),
        ("child.tsx","import act from './io';export default function Child(){return <button onClick={act}/>}"),
        ("io.ts","export default function save(){return fetch('/x')}"),
    ])?;
    let a = scan::project("x", d.path(), &[])?;
    assert_eq!(unit(&a, "p.tsx").kind, "route-view");
    assert_eq!(unit(&a, "child.tsx").kind, "business-component");
    assert_eq!(a.chains[0].layers.len(), 4);
    Ok(())
}

#[test]
fn vue_named_views_concatenated_urls_storage_and_isolated_shared_table() -> Result<()> {
    let d = fixture(&[
        (
            "src/router.ts",
            r#"import { createRouter } from 'vue-router'
            import OrderList from './pages/OrderList.vue'
            import OrderSidebar from './pages/OrderSidebar.vue'
            import ArchiveList from './pages/ArchiveList.vue'
            export default createRouter({
              routes: [
                { path: '/', redirect: '/orders' },
                { path: '/orders', components: { default: OrderList, sidebar: OrderSidebar } },
                { path: '/archive', component: ArchiveList }
              ]
            })"#,
        ),
        (
            "src/pages/OrderList.vue",
            r#"<template><OrderTable @cancel="onCancel" /></template>
            <script setup>
            import OrderTable from '../components/OrderTable.vue'
            import { cancelOrder } from '../api/orders'
            function onCancel(id) {
              localStorage.setItem('lastCancel', id)
              return cancelOrder(id)
            }
            </script>"#,
        ),
        (
            "src/pages/OrderSidebar.vue",
            r#"<template><aside>Summary</aside></template><script setup></script>"#,
        ),
        (
            "src/pages/ArchiveList.vue",
            r#"<template><OrderTable @cancel="onArchive" /></template>
            <script setup>
            import OrderTable from '../components/OrderTable.vue'
            import { archiveOrder } from '../api/orders'
            function onArchive(id) {
              indexedDB.open('archive-cache')
              return archiveOrder(id)
            }
            </script>"#,
        ),
        (
            "src/components/OrderTable.vue",
            r#"<template><button @click="$emit('cancel', row.id)">Cancel</button></template>
            <script setup>defineProps(['rows']); defineEmits(['cancel'])</script>"#,
        ),
        (
            "src/api/orders.ts",
            r#"import axios from 'axios'
            export function cancelOrder(id) { return axios.post('/api/orders/' + id + '/cancel') }
            export function archiveOrder(id) { return axios.post(`/api/archive/${id}`) }"#,
        ),
    ])?;
    let a = scan::project("web", d.path(), &[])?;

    // Redirect does not create a route entry; named views both resolve as route-views.
    assert!(!a.entries.iter().any(|e| e.route.path == "/"));
    assert_eq!(unit(&a, "src/pages/OrderList.vue").kind, "route-view");
    assert_eq!(unit(&a, "src/pages/OrderSidebar.vue").kind, "route-view");
    assert_eq!(unit(&a, "src/pages/ArchiveList.vue").kind, "route-view");

    // Shared presentational table stays in Support as shared-ui.
    assert_eq!(unit(&a, "src/components/OrderTable.vue").kind, "shared-ui");
    assert_eq!(
        unit(&a, "src/components/OrderTable.vue").role,
        Role::Support
    );

    // Concatenated URL and template literal URL both produce Http exits.
    let api = unit(&a, "src/api/orders.ts");
    assert!(api.exit_points.iter().any(|p| {
        p.kind == codial_classifier::model::ExitKind::Http
            && p.operation == "POST"
            && p.target.as_deref() == Some("/api/orders/{param}/cancel")
    }));
    assert!(api.exit_points.iter().any(|p| {
        p.kind == codial_classifier::model::ExitKind::Http
            && p.operation == "POST"
            && p.target.as_deref() == Some("/api/archive/${id}")
    }));

    // localStorage and indexedDB produce Storage exits without changing page role.
    assert!(unit(&a, "src/pages/OrderList.vue")
        .exit_points
        .iter()
        .any(|p| {
            p.kind == codial_classifier::model::ExitKind::Storage && p.via == "localStorage"
        }));
    assert!(unit(&a, "src/pages/ArchiveList.vue")
        .exit_points
        .iter()
        .any(|p| {
            p.kind == codial_classifier::model::ExitKind::Storage && p.via == "indexedDB"
        }));

    // OrderList and ArchiveList chains stay isolated even though they share OrderTable and orders.ts.
    let order_chain = a
        .chains
        .iter()
        .find(|c| c.path == "/orders" && c.layers.iter().any(|l| l.file.ends_with("OrderList.vue")))
        .unwrap();
    let archive_chain = a.chains.iter().find(|c| c.path == "/archive").unwrap();
    let cancel_exit = api
        .exit_points
        .iter()
        .find(|p| p.method.as_deref() == Some("cancelOrder"))
        .unwrap();
    let archive_exit = api
        .exit_points
        .iter()
        .find(|p| p.method.as_deref() == Some("archiveOrder"))
        .unwrap();
    assert!(order_chain.exit_point_ids.contains(&cancel_exit.id));
    assert!(!order_chain.exit_point_ids.contains(&archive_exit.id));
    assert!(archive_chain.exit_point_ids.contains(&archive_exit.id));
    assert!(!archive_chain.exit_point_ids.contains(&cancel_exit.id));
    Ok(())
}

#[test]
fn page_scoped_subcomponents_are_core_while_stores_are_exit_and_shared_ui_is_support() -> Result<()>
{
    let d = fixture(&[
        (
            "src/router.ts",
            r#"import { createRouter } from 'vue-router'
            import MainLayout from './layouts/MainLayout.vue'
            import KlineList from './views/KlineList.vue'
            import SettingsPage from './views/SettingsPage.vue'
            export default createRouter({
              routes: [
                {
                  path: '/',
                  component: MainLayout,
                  children: [
                    { path: 'kline', component: KlineList },
                    { path: 'settings', component: SettingsPage }
                  ]
                }
              ]
            })"#,
        ),
        (
            "src/layouts/MainLayout.vue",
            r#"<template><div class="shell"><router-view /></div></template><script setup></script>"#,
        ),
        (
            "src/views/KlineList.vue",
            r#"<template>
              <StockDetailDrawer :stock="selected" />
              <StockAddModal @submit="onCreate" />
              <BaseButton label="Refresh" />
            </template>
            <script setup>
            import StockDetailDrawer from '../components/StockDetailDrawer.vue'
            import StockAddModal from '../components/StockAddModal.vue'
            import BaseButton from '../components/BaseButton.vue'
            import { useKlineStore } from '../stores/kline'
            const store = useKlineStore()
            function onCreate(payload) { return store.createStock(payload) }
            </script>"#,
        ),
        (
            "src/components/StockDetailDrawer.vue",
            r#"<template><aside>{{ stock }}</aside></template>
            <script setup>defineProps(['stock'])</script>"#,
        ),
        (
            "src/components/StockAddModal.vue",
            r#"<template><form @submit="$emit('submit', {})" /></template>
            <script setup>defineEmits(['submit'])</script>"#,
        ),
        (
            "src/views/SettingsPage.vue",
            r#"<template><BaseButton label="Save" /></template>
            <script setup>import BaseButton from '../components/BaseButton.vue'</script>"#,
        ),
        (
            "src/components/BaseButton.vue",
            r#"<template><button>{{ label }}</button></template>
            <script setup>defineProps(['label'])</script>"#,
        ),
        (
            "src/stores/kline.ts",
            r#"import { defineStore } from 'pinia'
            import { postStock } from '../api/kline'
            export const useKlineStore = defineStore('kline', {
              state: () => ({ items: [] }),
              actions: {
                createStock(payload) { return postStock(payload) }
              }
            })"#,
        ),
        (
            "src/stores/prefs.ts",
            r#"import { defineStore } from 'pinia'
            export const usePrefsStore = defineStore('prefs', {
              state: () => ({ theme: 'dark' })
            })"#,
        ),
        (
            "src/api/kline.ts",
            r#"import axios from 'axios'
            export function postStock(payload) { return axios.post('/api/stocks', payload) }"#,
        ),
    ])?;

    let a = scan::project("web", d.path(), &[])?;

    // Entry: router
    assert_eq!(unit(&a, "src/router.ts").role.layer(), Some(Layer::Entry));

    // Core: route-view + single-page-scoped subcomponents
    assert_eq!(unit(&a, "src/views/KlineList.vue").kind, "route-view");
    assert_eq!(
        unit(&a, "src/views/KlineList.vue").role.layer(),
        Some(Layer::Function)
    );
    assert_eq!(
        unit(&a, "src/components/StockDetailDrawer.vue").role.layer(),
        Some(Layer::Function)
    );
    assert_eq!(
        unit(&a, "src/components/StockAddModal.vue").role.layer(),
        Some(Layer::Function)
    );

    // Exit: store (with actions) and api
    assert_eq!(unit(&a, "src/stores/kline.ts").kind, "store");
    assert_eq!(
        unit(&a, "src/stores/kline.ts").role.layer(),
        Some(Layer::Foundation)
    );
    assert_eq!(
        unit(&a, "src/api/kline.ts").role.layer(),
        Some(Layer::Foundation)
    );

    // Data: state-only store
    assert_eq!(unit(&a, "src/stores/prefs.ts").role, Role::Data);

    // Support: layout and multi-page shared-ui
    assert_eq!(unit(&a, "src/layouts/MainLayout.vue").kind, "layout");
    assert_eq!(unit(&a, "src/layouts/MainLayout.vue").role, Role::Support);
    assert_eq!(unit(&a, "src/components/BaseButton.vue").kind, "shared-ui");
    assert_eq!(unit(&a, "src/components/BaseButton.vue").role, Role::Support);

    // Chain: router -> KlineList -> (subcomponents) -> store -> api stays intact
    let kline_chain = a.chains.iter().find(|c| c.path == "/kline").unwrap();
    assert!(kline_chain
        .layers
        .iter()
        .any(|l| l.file == "src/components/StockDetailDrawer.vue"));
    assert!(kline_chain
        .layers
        .iter()
        .any(|l| l.file == "src/stores/kline.ts" && l.layer == Layer::Foundation));
    assert!(kline_chain
        .layers
        .iter()
        .any(|l| l.file == "src/api/kline.ts" && l.layer == Layer::Foundation));
    assert!(kline_chain
        .support_unit_ids
        .contains(&unit(&a, "src/components/BaseButton.vue").id));
    Ok(())
}

#[test]
fn nextjs_app_router_pages_layouts_and_subcomponents() -> Result<()> {
    let d = fixture(&[
        ("package.json", r#"{"dependencies":{"next":"15.0.0","react":"19.0.0"}}"#),
        (
            "src/app/layout.tsx",
            r#"export default function RootLayout({ children }: { children: any }) { return <html><body>{children}</body></html> }"#,
        ),
        (
            "src/app/dashboard/page.tsx",
            r#"import StatsCard from './StatsCard'
            import { fetchStats } from '@/lib/api'
            export default function DashboardPage() { fetchStats(); return <StatsCard title="Overview" /> }"#,
        ),
        (
            "src/app/dashboard/StatsCard.tsx",
            r#"export default function StatsCard({ title }: { title: string }) { return <div>{title}</div> }"#,
        ),
        (
            "src/lib/api.ts",
            r#"export function fetchStats() { return fetch('/api/stats') }"#,
        ),
    ])?;
    let a = scan::project("next", d.path(), &[])?;
    assert_eq!(unit(&a, "src/app/layout.tsx").kind, "layout");
    assert_eq!(unit(&a, "src/app/layout.tsx").role, Role::Support);
    assert_eq!(unit(&a, "src/app/dashboard/page.tsx").kind, "route-view");
    assert_eq!(
        unit(&a, "src/app/dashboard/page.tsx").role.layer(),
        Some(Layer::Function)
    );
    assert_eq!(
        unit(&a, "src/app/dashboard/StatsCard.tsx").role.layer(),
        Some(Layer::Function)
    );
    assert_eq!(
        unit(&a, "src/lib/api.ts").role.layer(),
        Some(Layer::Foundation)
    );
    assert!(a.chains.iter().any(|c| c.path == "/dashboard"));
    Ok(())
}

#[test]
fn tanstack_file_route_and_zustand_store() -> Result<()> {
    let d = fixture(&[
        (
            "package.json",
            r#"{"dependencies":{"react":"19.0.0","@tanstack/react-router":"1.0.0","zustand":"5.0.0"}}"#,
        ),
        (
            "src/routes/_authenticated/tasks.tsx",
            r#"import { createFileRoute } from '@tanstack/react-router'
            import TasksPage from '@/features/tasks/TasksPage'
            export const Route = createFileRoute('/_authenticated/tasks')({ component: TasksPage })"#,
        ),
        (
            "src/features/tasks/TasksPage.tsx",
            r#"import TaskTable from './TaskTable'
            import { useTaskStore } from '@/stores/task-store'
            export default function TasksPage() { const s = useTaskStore(); return <TaskTable items={s.items} /> }"#,
        ),
        (
            "src/features/tasks/TaskTable.tsx",
            r#"export default function TaskTable({ items }: { items: any[] }) { return <div>{items.length}</div> }"#,
        ),
        (
            "src/stores/task-store.ts",
            r#"import { create } from 'zustand'
            export const useTaskStore = create((set) => ({ items: [], clear: () => set({ items: [] }) }))"#,
        ),
    ])?;
    let a = scan::project("tanstack", d.path(), &[])?;
    assert_eq!(
        unit(&a, "src/routes/_authenticated/tasks.tsx").role.layer(),
        Some(Layer::Entry)
    );
    assert_eq!(
        unit(&a, "src/features/tasks/TasksPage.tsx").kind,
        "route-view"
    );
    assert_eq!(
        unit(&a, "src/features/tasks/TaskTable.tsx").role.layer(),
        Some(Layer::Function)
    );
    assert_eq!(unit(&a, "src/stores/task-store.ts").kind, "store");
    assert_eq!(
        unit(&a, "src/stores/task-store.ts").role.layer(),
        Some(Layer::Foundation)
    );
    Ok(())
}

#[test]
fn angular_routes_components_and_httpclient_exit() -> Result<()> {
    let d = fixture(&[
        (
            "package.json",
            r#"{"dependencies":{"@angular/core":"18.0.0","@angular/router":"18.0.0","@angular/common":"18.0.0"}}"#,
        ),
        (
            "src/app/app.routes.ts",
            r#"import { Routes } from '@angular/router'
            export const routes: Routes = [
              { path: 'articles', loadComponent: () => import('./articles/articles.component') }
            ]"#,
        ),
        (
            "src/app/articles/articles.component.ts",
            r#"import { Component } from '@angular/core'
            import { ArticleCardComponent } from './article-card.component'
            @Component({ selector: 'app-articles', standalone: true, imports: [ArticleCardComponent], template: '<app-article-card/>' })
            export default class ArticlesComponent {}"#,
        ),
        (
            "src/app/articles/article-card.component.ts",
            r#"import { Component, Input } from '@angular/core'
            @Component({ selector: 'app-article-card', standalone: true, template: '<div/>' })
            export class ArticleCardComponent { @Input() title: string = '' }"#,
        ),
        (
            "src/app/articles/articles.service.ts",
            r#"import { Injectable } from '@angular/core'
            import { HttpClient } from '@angular/common/http'
            @Injectable({ providedIn: 'root' })
            export class ArticlesService {
              constructor(private http: HttpClient) {}
              list() { return this.http.get('/api/articles') }
            }"#,
        ),
    ])?;
    let a = scan::project("ng", d.path(), &[])?;
    assert_eq!(
        unit(&a, "src/app/app.routes.ts").role.layer(),
        Some(Layer::Entry)
    );
    assert_eq!(
        unit(&a, "src/app/articles/articles.component.ts").kind,
        "route-view"
    );
    assert_eq!(
        unit(&a, "src/app/articles/article-card.component.ts")
            .role
            .layer(),
        Some(Layer::Function)
    );
    assert_eq!(
        unit(&a, "src/app/articles/articles.service.ts").kind,
        "api"
    );
    assert_eq!(
        unit(&a, "src/app/articles/articles.service.ts")
            .role
            .layer(),
        Some(Layer::Foundation)
    );
    Ok(())
}

#[test]
fn sveltekit_file_routes_components_and_lib_alias() -> Result<()> {
    let d = fixture(&[
        (
            "package.json",
            r#"{"dependencies":{"svelte":"5.0.0","@sveltejs/kit":"2.0.0"}}"#,
        ),
        (
            "src/routes/+layout.svelte",
            r#"<script>let { children } = $props();</script><main>{@render children()}</main>"#,
        ),
        (
            "src/routes/+page.svelte",
            r#"<script>import FeedList from '$lib/FeedList.svelte';</script><FeedList />"#,
        ),
        (
            "src/routes/+page.server.js",
            r#"import { getFeed } from '$lib/api'; export function load() { return getFeed() }"#,
        ),
        (
            "src/lib/FeedList.svelte",
            r#"<script>let { items } = $props();</script><ul />"#,
        ),
        (
            "src/lib/api.js",
            r#"export function getFeed() { return fetch('/api/feed') }"#,
        ),
    ])?;
    let a = scan::project("sk", d.path(), &[])?;
    assert_eq!(unit(&a, "src/routes/+layout.svelte").kind, "layout");
    assert_eq!(unit(&a, "src/routes/+layout.svelte").role, Role::Support);
    assert_eq!(unit(&a, "src/routes/+page.svelte").kind, "route-view");
    assert_eq!(
        unit(&a, "src/routes/+page.svelte").role.layer(),
        Some(Layer::Function)
    );
    assert_eq!(
        unit(&a, "src/lib/FeedList.svelte").role.layer(),
        Some(Layer::Function)
    );
    assert_eq!(
        unit(&a, "src/routes/+page.server.js").role.layer(),
        Some(Layer::Entry)
    );
    assert_eq!(
        unit(&a, "src/lib/api.js").role.layer(),
        Some(Layer::Foundation)
    );
    Ok(())
}
