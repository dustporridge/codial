use codial_classifier::planning::{lineage, projection, HierarchyLineage};
use codial_found::config::WorkspaceConfig;
use serde_json::Value;

pub fn project(data: &Value, config: &WorkspaceConfig) -> Value {
    let graph = projection::project_workbench(data, &super::workbench_input(config));
    let mut graph = serde_json::to_value(graph).expect("WorkbenchGraph serializes");
    codial_classifier::incremental::domains::annotate(&mut graph, data);
    super::business_domains::decorate(graph, &super::projected_config(data, config))
}

pub fn resolve_lineage(
    data: &Value,
    config: &WorkspaceConfig,
    kind: &str,
    id: &str,
) -> HierarchyLineage {
    lineage::resolve_lineage(data, &project(data, config), kind, id)
}

#[test]
fn resolve_lineage_traces_unit_to_feature_module_and_domain() {
    use codial_found::config::{ProjectConfig, ProjectId};
    use serde_json::json;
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
    let mut extra = std::collections::BTreeMap::new();
    extra.insert(
        "businessDomains".into(),
        json!([
            {"id": "domain:trade", "name": "交易域", "members": [{"projectId": "api", "moduleId": "mod:order", "scope": "module", "role": "core"}]}
        ]),
    );
    let cfg = WorkspaceConfig {
        name: "test".into(),
        projects: vec![ProjectConfig {
            id: ProjectId("api".into()),
            path: "api".into(),
            name: Some("api".into()),
            scan: None,
            extra: Default::default(),
        }],
        extra,
    };
    let unit_lin = resolve_lineage(&data, &cfg, "unit", "api:OrderRepo");
    assert_eq!(unit_lin.features.len(), 1);
    assert_eq!(unit_lin.features[0].role, "core");
    assert_eq!(unit_lin.modules.len(), 1);
    assert_eq!(unit_lin.modules[0].id, "mod:order");
    assert_eq!(unit_lin.domains.len(), 1);
    assert_eq!(unit_lin.domains[0].id, "domain:trade");

    let feat_lin = resolve_lineage(&data, &cfg, "feature", "fc:api:OrderSvc#create");
    assert_eq!(feat_lin.modules[0].name, "订单模块");
    assert_eq!(feat_lin.domains[0].name, "交易域");
}

#[test]
fn projects_only_owned_chains_and_matched_contracts() {
    use serde_json::json;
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
