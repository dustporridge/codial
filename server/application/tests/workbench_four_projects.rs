//! P8 four-project workbench acceptance: frontend -> backend -> quantor / collector
//! plus four required anti-cases (same path different services, target removal, proxy change, unclassified middle class).
use codial_application::{views, workbench};
use codial_domain::workspace::WorkspaceConfig;
use serde_json::{json, Value};
use std::{fs, path::Path};

fn build_workspace(
    root: &Path,
    include_collector: bool,
    frontend_proxy_port: u16,
) -> (Value, WorkspaceConfig) {
    let fe_dir = root.join("frontend");
    let be_dir = root.join("backend");
    let q_dir = root.join("quantor");
    let c_dir = root.join("collector");
    for d in [&fe_dir, &be_dir, &q_dir, &c_dir] {
        let _ = fs::create_dir_all(d);
    }

    // 1. Frontend (Vue 3) -> Backend (port 8080)
    fs::write(
        fe_dir.join("vite.config.ts"),
        format!(
            "export default {{ server: {{ proxy: {{ '/api': {{ target: 'http://127.0.0.1:{frontend_proxy_port}' }} }} }} }}"
        ),
    )
    .unwrap();
    fs::write(
        fe_dir.join("router.ts"),
        "import QuantPage from './QuantPage.vue'\nexport const routes = [{ path: '/quant', component: QuantPage }]",
    )
    .unwrap();
    fs::write(
        fe_dir.join("api.ts"),
        "export function runQuant() { return fetch('/api/quant/compute', { method: 'POST' }) }\n\
         export function checkCollect() { return fetch('/api/collect/health', { method: 'GET' }) }\n",
    )
    .unwrap();
    fs::write(
        fe_dir.join("QuantPage.vue"),
        "<template><button @click='compute'/><button @click='health'/></template>\n\
         <script setup lang='ts'>\n\
         import { runQuant, checkCollect } from './api'\n\
         function compute() { return runQuant() }\n\
         function health() { return checkCollect() }\n\
         </script>",
    )
    .unwrap();

    // 2. Backend (Spring Boot on port 8080) -> Quantor (port 8001) & Collector (port 8002)
    // Includes an unclassified middle helper class (`QuantBridge`) and two Feign clients calling same-path `/internal/health`.
    fs::write(be_dir.join("application.properties"), "server.port=8080\n").unwrap();
    fs::write(
        be_dir.join("App.java"),
        "@SpringBootApplication\npublic class App {}\n",
    )
    .unwrap();
    fs::write(
        be_dir.join("QuantorClient.java"),
        "@FeignClient(name = \"quantor\", url = \"http://127.0.0.1:8001\")\n\
         public interface QuantorClient {\n\
             @PostMapping(\"/internal/bars\")\n\
             String computeBars();\n\
             @GetMapping(\"/internal/health\")\n\
             String health();\n\
         }",
    )
    .unwrap();
    fs::write(
        be_dir.join("CollectorClient.java"),
        "@FeignClient(name = \"collector\", url = \"http://127.0.0.1:8002\")\n\
         public interface CollectorClient {\n\
             @GetMapping(\"/internal/health\")\n\
             String health();\n\
         }",
    )
    .unwrap();
    // Unclassified middle class (no @Service annotation) between Controller and FeignClient
    fs::write(
        be_dir.join("QuantBridge.java"),
        "public class QuantBridge {\n\
             private QuantorClient quantorClient;\n\
             public String forwardCompute() { return quantorClient.computeBars(); }\n\
         }",
    )
    .unwrap();
    fs::write(
        be_dir.join("GatewayController.java"),
        "@RestController\n\
         @RequestMapping(\"/api\")\n\
         public class GatewayController {\n\
             private QuantBridge bridge;\n\
             private CollectorClient collectorClient;\n\
             @PostMapping(\"/quant/compute\")\n\
             public String compute() { return bridge.forwardCompute(); }\n\
             @GetMapping(\"/collect/health\")\n\
             public String collectHealth() { return collectorClient.health(); }\n\
         }",
    )
    .unwrap();

    // 3. Quantor (FastAPI on port 8001)
    fs::write(
        q_dir.join("main.py"),
        r#"from fastapi import FastAPI
import uvicorn

app = FastAPI()

@app.post('/internal/bars')
async def compute_bars():
    return {'ok': True}

@app.get('/internal/health')
async def quantor_health():
    return {'svc': 'quantor'}

if __name__ == '__main__':
    uvicorn.run(app, port=8001)
"#,
    )
    .unwrap();

    // 4. Collector (FastAPI on port 8002) — exposes same `/internal/health` path as Quantor!
    fs::write(
        c_dir.join("main.py"),
        r#"from fastapi import FastAPI
import uvicorn

app = FastAPI()

@app.get('/internal/health')
async def collector_health():
    return {'svc': 'collector'}

if __name__ == '__main__':
    uvicorn.run(app, port=8002)
"#,
    )
    .unwrap();

    let mut projects_cfg = vec![
        json!({"id": "frontend", "name": "frontend", "path": "frontend"}),
        json!({"id": "backend", "name": "backend", "path": "backend"}),
        json!({"id": "quantor", "name": "quantor", "path": "quantor"}),
    ];
    let mut analyses = vec![
        codial_engine::scan::project("frontend", &fe_dir, &["vue".into()]).unwrap(),
        codial_engine::scan::project("backend", &be_dir, &["java".into()]).unwrap(),
        codial_engine::scan::project("quantor", &q_dir, &["python".into()]).unwrap(),
    ];
    if include_collector {
        projects_cfg.push(json!({"id": "collector", "name": "collector", "path": "collector"}));
        analyses.push(codial_engine::scan::project("collector", &c_dir, &["python".into()]).unwrap());
    }

    let mut units = Vec::new();
    let mut chains = Vec::new();
    let mut method_edges = Vec::new();
    let mut links = Vec::new();
    let mut entries = Vec::new();
    for a in analyses {
        units.extend(a.units);
        chains.extend(a.chains);
        method_edges.extend(a.method_edges);
        links.extend(a.links);
        entries.extend(a.entries);
    }

    let mut data = json!({
        "units": units,
        "chains": chains,
        "methodEdges": method_edges,
        "links": links,
        "entries": entries,
    });
    let cfg: WorkspaceConfig = serde_json::from_value(json!({
        "name": "four-proj",
        "projects": projects_cfg
    }))
    .unwrap();
    views::derive(&mut data, &cfg);
    (data, cfg)
}

fn workbench_edges(data: &Value, cfg: &WorkspaceConfig) -> Vec<(String, String, String, bool)> {
    let board = workbench::project(data, cfg);
    let mod_proj: std::collections::HashMap<&str, &str> = board["modules"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| Some((m["id"].as_str()?, m["projectId"].as_str()?)))
        .collect();
    board["edges"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|e| {
            let fp = e["sourceModuleId"]
                .as_str()
                .and_then(|id| mod_proj.get(id).copied())
                .unwrap_or("")
                .to_string();
            let tp = e["targetModuleId"]
                .as_str()
                .and_then(|id| mod_proj.get(id).copied())
                .unwrap_or("")
                .to_string();
            let label = e["label"].as_str().unwrap_or("").to_string();
            let cand = e["candidate"] == true;
            (fp, tp, label, cand)
        })
        .collect()
}

#[test]
fn four_project_workbench_hops_and_four_anti_cases() {
    let root = std::env::temp_dir().join(format!(
        "codial-p8-workbench-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();

    // Baseline: frontend -> backend -> quantor & collector
    let (data, cfg) = build_workspace(&root, true, 8080);
    let edges = workbench_edges(&data, &cfg);

    // 1. Frontend -> Backend via proxy (port 8080)
    assert!(
        edges
            .iter()
            .any(|(f, t, l, c)| f == "frontend" && t == "backend" && l.contains("/api/quant/compute") && !c),
        "missing confirmed frontend -> backend compute hop: {edges:?}"
    );
    // 2. Backend -> Quantor through unclassified middle class `QuantBridge`
    assert!(
        edges
            .iter()
            .any(|(f, t, l, c)| f == "backend" && t == "quantor" && l.contains("/internal/bars") && !c),
        "missing confirmed backend -> quantor hop through unclassified bridge: {edges:?}"
    );
    // 3. Anti-case A: Same path `/internal/health` on different services (8001 vs 8002)
    // CollectorClient targets 8002 (collector), MUST NOT cross-wire to quantor
    assert!(
        edges
            .iter()
            .any(|(f, t, l, c)| f == "backend" && t == "collector" && l.contains("/internal/health") && !c),
        "missing confirmed backend -> collector /internal/health hop: {edges:?}"
    );
    assert!(
        !edges
            .iter()
            .any(|(f, t, l, _)| f == "backend" && t == "quantor" && l.contains("/internal/health")),
        "CollectorClient /internal/health must not falsely wire to quantor: {edges:?}"
    );

    // 4. Anti-case B: Removing target project `collector` removes backend -> collector edge cleanly
    let (without_collector, cfg_no_c) = build_workspace(&root, false, 8080);
    let edges_no_c = workbench_edges(&without_collector, &cfg_no_c);
    assert!(
        !edges_no_c.iter().any(|(_, t, _, _)| t == "collector"),
        "removed collector must not retain stale edges: {edges_no_c:?}"
    );
    assert!(
        edges_no_c
            .iter()
            .any(|(f, t, l, _)| f == "backend" && t == "quantor" && l.contains("/internal/bars")),
        "quantor hop must remain intact after removing collector: {edges_no_c:?}"
    );

    // 5. Anti-case C: Changing frontend proxy to wrong port (9999) breaks frontend -> backend port binding
    let (wrong_proxy, cfg_wrong) = build_workspace(&root, true, 9999);
    let edges_wrong = workbench_edges(&wrong_proxy, &cfg_wrong);
    let fe_to_be_confirmed = edges_wrong
        .iter()
        .any(|(f, t, _, c)| f == "frontend" && t == "backend" && !c);
    assert!(
        !fe_to_be_confirmed,
        "frontend proxy pointing to unused port 9999 must not report a confirmed match to backend: {edges_wrong:?}"
    );
    let _ = fs::remove_dir_all(&root);
}
