use codial_classifier::planning::{lineage, projection, HierarchyLineage};
use codial_found::config::WorkspaceConfig;
use serde_json::{json, Value};

pub fn project(data: &Value, config: &WorkspaceConfig) -> Value {
    let graph = projection::project_workbench(data, &super::workbench_input(config));
    let mut graph = serde_json::to_value(graph).expect("WorkbenchGraph serializes");
    let revision = blake3::hash(graph.to_string().as_bytes()).to_hex()[..32].to_owned();
    graph["revision"] = json!(revision);
    graph
}

pub fn resolve_lineage(data: &Value, kind: &str, id: &str) -> HierarchyLineage {
    lineage::resolve_lineage(data, kind, id)
}

#[test]
fn resolve_lineage_traces_unit_to_feature_and_module() {
    let data = json!({
        "functionalChains": [
            {"id": "fc:api:OrderSvc#create", "projectId": "api", "anchorUnitId": "api:OrderSvc", "label": "OrderSvc.create", "unitIds": ["api:OrderSvc", "api:OrderRepo"]}
        ],
        "domains": {
            "domains": [
                {"id": "mod:order", "projectId": "api", "name": "订单模块", "chainIds": [{"chainId": "fc:api:OrderSvc#create"}]}
            ]
        }
    });
    let unit_lin = resolve_lineage(&data, "unit", "api:OrderRepo");
    assert_eq!(unit_lin.features.len(), 1);
    assert_eq!(unit_lin.features[0].role, "core");
    assert_eq!(unit_lin.modules.len(), 1);
    assert_eq!(unit_lin.modules[0].id, "mod:order");

    let feat_lin = resolve_lineage(&data, "feature", "fc:api:OrderSvc#create");
    assert_eq!(feat_lin.modules[0].name, "订单模块");
}

#[test]
fn legacy_business_domains_in_config_are_silently_ignored_by_workbench() {
    use codial_found::config::{ProjectConfig, ProjectId};
    let data = json!({
        "functionalChains": [{"projectId": "api", "id": "fc:api:OrderSvc#create", "label": "create"}],
        "domains": {
            "domains": [{"projectId": "api", "id": "mod:order", "name": "订单模块", "chainIds": [{"chainId": "fc:api:OrderSvc#create"}]}]
        }
    });
    let mut extra = std::collections::BTreeMap::new();
    extra.insert(
        "businessDomains".into(),
        json!([{"id": "legacy:trade", "name": "旧交易域", "members": [{"projectId": "api", "moduleId": "mod:order", "scope": "all"}]}]),
    );
    let cfg = WorkspaceConfig {
        name: "legacy-ws".into(),
        projects: vec![ProjectConfig {
            id: ProjectId("api".into()),
            path: "api".into(),
            name: Some("API".into()),
            scan: None,
            extra: Default::default(),
        }],
        extra,
    };
    let graph = project(&data, &cfg);
    assert!(graph["revision"].as_str().is_some_and(|r| !r.is_empty()));
    assert_eq!(items(&graph, "projects").len(), 1);
    assert_eq!(items(&graph, "modules").len(), 1);
    assert!(graph.get("businessDomains").is_none());
}

#[test]
fn projects_only_owned_chains_and_matched_contracts() {
    let data = json!({
    "functionalChains":[{"projectId":"web","id":"login","label":"login","calledChainIds":["local","local","gone"]},{"projectId":"web","id":"local"},{"projectId":"api","id":"verify"}],
    "domains":{"domains":[
    {"projectId":"web","id":"a","chainIds":[{"chainId":"login","name":"登录"},{"chainId":"local","belong":"secondary"}]},
    {"projectId":"web","id":"b","chainIds":[{"chainId":"local"}]},
    {"projectId":"api","id":"c","chainIds":[{"chainId":"verify"}]}],
    "contracts":[
      {"fromChainId":"login","toChainId":"verify","status":"candidate","method":"POST","path":"/login-guess"},
      {"fromChainId":"login","toChainId":"verify","status":"matched","method":"POST","path":"/login"}
    ]}});
    let graph = project(
        &data,
        &WorkspaceConfig {
            name: "test".into(),
            projects: vec![],
            extra: Default::default(),
        },
    );
    assert_eq!(
        graph["modules"][0]["features"],
        json!([{"id":"login","name":"登录"}])
    );
    assert_eq!(items(&graph, "edges").len(), 2);
    assert_eq!(graph["edges"][0]["targetModuleId"], "b");
    assert_eq!(graph["edges"][1]["label"], "POST /login");
}
#[cfg(test)]
use codial_classifier::query::items;
