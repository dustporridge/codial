use codial_application::{query::items, relations, views};
use serde_json::{json, Value};

fn scan() -> Value {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/spring");
    let a = codial_engine::scan::project("mall", &root, &["java".into()]).unwrap();
    let mut data = json!({"units":a.units,"chains":a.chains,"methodEdges":a.method_edges,"links":a.links,"entries":a.entries});
    let cfg = serde_json::from_value(json!({"name":"test","projects":[]})).unwrap();
    views::derive(&mut data, &cfg);
    data
}

#[test]
fn spring_method_and_module_projections() {
    let data = scan();
    let all = items(&data, "functionalChains");
    let find = |key: &str| all.iter().find(|f| f["anchorMethod"] == key).unwrap();
    assert_eq!(all.len(), 5);
    let cancel = find("cancel");
    assert_eq!(items(cancel, "entries").len(), 2);
    assert_eq!(items(cancel, "helperMethodIds").len(), 1);
    let release = find("release");
    let rid = release["id"].as_str().unwrap().strip_prefix("fc:").unwrap();
    assert_eq!(cancel["methodResponsibilities"][rid]["role"], "related");
    assert_eq!(release["methodResponsibilities"][rid]["role"], "core");
    assert_eq!(cancel["calledChainIds"], json!([find("release")["id"]]));
    assert_eq!(cancel["directTables"], json!(["orders"]));
    assert!(items(cancel, "tables").contains(&json!("stock")));
    assert_eq!(find("release")["entries"][0]["indirect"], true);
    assert!(items(find("list"), "entries").is_empty());
    let create = find("create");
    let fc = create["id"].as_str().unwrap();
    let view = relations::project(&data, fc).unwrap();
    assert_eq!(
        view,
        relations::project(&data, fc.strip_prefix("fc:").unwrap()).unwrap()
    );
    assert!(!items(&view, "nodes")
        .iter()
        .any(|n| n["label"] == "StockService"));
    let modules = items(&data["domains"], "domains");
    assert_eq!(modules.len(), 2);
    let order = modules.iter().find(|m| m["name"] == "Order").unwrap();
    assert_eq!(items(order, "chainIds").len(), 3);
    let board =
        relations::project(&data, &format!("module:{}", order["id"].as_str().unwrap())).unwrap();
    assert_eq!(
        items(&board, "nodes")
            .iter()
            .filter(|n| n["label"] == "OrderService")
            .count(),
        1
    );
    assert_eq!(board["featureFocus"][fc]["methods"], create["methodIds"]);
    assert_eq!(board["featureFocus"].as_object().unwrap().len(), 3);
}

#[test]
fn dependencies_are_references_and_confirmed_names_survive_recalculation() {
    let mut data = scan();
    let modules = items(&data["domains"], "domains");
    let order = modules.iter().find(|m| m["name"] == "Order").unwrap();
    let stock = modules.iter().find(|m| m["name"] == "Stock").unwrap();
    let release = items(&data, "functionalChains")
        .iter()
        .find(|f| f["anchorMethod"] == "release")
        .unwrap();
    let stock_id = &release["anchorUnitId"];
    assert!(items(order, "members")
        .iter()
        .any(|m| m["unitId"] == *stock_id && m["belong"] == "secondary"));
    assert!(items(stock, "members")
        .iter()
        .any(|m| m["unitId"] == *stock_id && m["belong"] == "primary"));
    assert_eq!(items(stock, "routes").len(), 1);
    let id = release["id"].clone();
    let cfg=serde_json::from_value(json!({"name":"test","projects":[],"modules":[{
        "id":"inventory","projectId":"mall","name":"库存","chainIds":[{"chainId":id,"name":"释放库存","belong":"primary"}]
    }]})).unwrap();
    views::derive(&mut data, &cfg);
    let module = items(&data["domains"], "domains")
        .iter()
        .find(|m| m["id"] == "inventory")
        .unwrap();
    assert_eq!(module["chainIds"][0]["name"], "释放库存");
    assert_eq!(
        data["domains"]["decisions"][id.as_str().unwrap()]["moduleId"],
        "inventory"
    );
}

#[test]
fn entry_without_service_keeps_its_own_path() {
    let mut data = scan();
    let source = items(&data, "chains")
        .iter()
        .find(|c| c["path"] == "/orders/create")
        .unwrap();
    let entry = source["entryMethod"]["id"].clone();
    let mut chain = source.clone();
    let edges = json!([{"from":entry,"to":"mall:java:mall.OrderMapper#insert"}]);
    chain["methodEdges"] = edges.clone();
    chain["layers"].as_array_mut().unwrap().truncate(1);
    data["chains"] = json!([chain]);
    data["methodEdges"] = edges;
    let cfg = serde_json::from_value(json!({"name":"test","projects":[]})).unwrap();
    views::derive(&mut data, &cfg);
    let handler = items(&data, "functionalChains")
        .iter()
        .find(|f| f["anchorKind"] == "entry")
        .unwrap();
    assert_eq!(handler["directTables"], json!(["orders"]));
    assert_eq!(items(handler, "methodIds").len(), 2);
}
