use codial_application::{query::items, relations, views};
use serde_json::{json, Value};

fn scan(root: &std::path::Path) -> Value {
    let a = codial_engine::scan::project("example", root, &["java".into()]).unwrap();
    let mut data = json!({"units":a.units,"chains":a.chains,"methodEdges":a.method_edges,"links":a.links,"entries":a.entries});
    views::derive(
        &mut data,
        &serde_json::from_value(json!({"name":"test","projects":[]})).unwrap(),
    );
    data
}
fn unit<'a>(data: &'a Value, name: &str) -> &'a str {
    items(data, "units")
        .iter()
        .find(|u| u["symbol"] == name)
        .unwrap()["id"]
        .as_str()
        .unwrap()
}
fn kline(data: &Value, method: &str) {
    let contract = unit(data, "KlineService");
    let implementation = unit(data, "KlineServiceImpl");
    let caller = unit(data, "KlineController");
    let mid = format!("{implementation}#{method}");
    assert!(items(data, "methodEdges")
        .iter()
        .any(|e| e["to"] == mid && e["declaredContractId"] == contract));
    assert!(!items(data, "functionalChains")
        .iter()
        .any(|f| f["anchorUnitId"] == contract));
    let view = relations::project(data, &format!("{contract}#{method}")).unwrap();
    assert_eq!(view["center"]["id"], contract);
    assert!(items(&view, "edges")
        .iter()
        .any(|e| e["from"] == implementation && e["to"] == contract && e["kind"] == "implements"));
    assert!(items(&view, "edges")
        .iter()
        .any(|e| e["from"] == caller && e["to"] == contract));
    let arcs = |v: &Value| {
        items(v, "edges")
            .iter()
            .map(|e| json!([e["from"], e["to"], e["kind"]]))
            .collect::<Vec<_>>()
    };
    assert_eq!(arcs(&view), arcs(&relations::project(data, &mid).unwrap()));
    let route = relations::project(data, &format!("{caller}#{method}")).unwrap();
    assert!(items(&route, "edges")
        .iter()
        .any(|e| e["from"] == implementation && e["to"] == contract));
    assert!(items(&route, "edges")
        .iter()
        .any(|e| e["from"] == caller && e["to"] == contract));
    let fc = format!("fc:{mid}");
    let module = &data["domains"]["decisions"][&fc]["moduleId"];
    let board = relations::project(data, &format!("module:{}", module.as_str().unwrap())).unwrap();
    let focus = &board["featureFocus"][&fc];
    assert!(items(focus, "methods").contains(&json!(format!("{contract}#{method}"))));
    assert!(items(focus, "edges").contains(&json!([implementation, contract])));
    assert!(items(focus, "edges").contains(&json!([caller, contract])));
    assert!(items(&view, "nodes")
        .iter()
        .any(|n| n["layer"] == "foundation"));
}
#[test]
fn service_contract_projection() {
    let data = scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contracts"));
    kline(&data, "list");
    let id = unit(&data, "PayService");
    let view = relations::project(&data, &format!("{id}#pay")).unwrap();
    assert_eq!(
        items(&view, "edges")
            .iter()
            .filter(|e| e["kind"] == "implements")
            .count(),
        2
    );
    assert!(!items(&view, "edges")
        .iter()
        .any(|e| e["from"] == unit(&data, "PayController") && e["to"] != id));
    assert!(items(&view, "nodes")
        .iter()
        .any(|n| n["id"] == unit(&data, "PayController")));
    assert!(!items(&data, "units")
        .iter()
        .any(|u| u["symbol"] == "StockMapper" && u["role"]["layer"] == "function"));
}

#[test]
fn inherited_repository_calls_synthesize_invoked_crud_methods_and_method_focus() {
    let data = scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contracts"));
    let implementation = unit(&data, "KlineServiceImpl");
    let mapper = unit(&data, "StockMapper");
    let view = relations::project(&data, &format!("{implementation}#extra")).unwrap();
    assert!(items(&view, "edges")
        .iter()
        .any(|e| e["from"] == implementation && e["to"] == mapper));
    assert!(items(&data, "methodEdges")
        .iter()
        .any(|e| e["to"] == format!("{mapper}#selectOne")));

    let class_view = relations::project(&data, &implementation).unwrap();
    let focus = &class_view["featureFocus"][format!("{implementation}#extra")];
    assert!(
        focus["nodes"]
            .as_array()
            .is_some_and(|ns| ns.iter().any(|n| n == &mapper)),
        "method focus should highlight downstream mapper node"
    );
    assert!(
        focus["methods"]
            .as_array()
            .is_some_and(|ms| ms.iter().any(|m| m == &format!("{mapper}#selectOne"))),
        "method focus should highlight synthesized CRUD method"
    );
}

#[test]
fn navigation_groups_implementation_methods_by_contract() {
    let mut data = scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contracts"));
    data["projects"] = json!([{"id":"example"}]);
    let tree = codial_application::navigation::tree(&data, Some("example")).unwrap();
    let core = items(&tree, "categories")
        .iter()
        .find(|c| c["category"] == "function")
        .unwrap();
    let groups = items(core, "groups");
    let pay = groups.iter().find(|g| g["label"] == "PayService").unwrap();
    assert_eq!(items(pay, "children").len(), 2);
    assert!(!groups.iter().any(|g| g["label"] == "KlineServiceImpl"));
    let kline = groups
        .iter()
        .find(|g| g["label"] == "KlineService")
        .unwrap();
    assert_eq!(kline["children"][0]["label"], "KlineServiceImpl");
}

#[test]
fn contract_follows_the_implementations_layer_and_proxies_stay_in_place() {
    let data = scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contracts"));
    let id = unit(&data, "QuoteService");
    let view = relations::project(&data, &format!("{id}#save")).unwrap();
    for (name, owner, layer) in [
        ("QuoteStore", "JdbcQuoteStore", "foundation"),
        ("QuoteApi", "QuoteController", "entry"),
    ] {
        let cid = unit(&data, name);
        let implementation = unit(&data, owner);
        let interface = items(&view, "nodes")
            .iter()
            .find(|n| n["id"] == cid)
            .unwrap();
        assert_eq!(interface["unitKind"], "contract");
        assert_eq!(interface["layer"], layer);
        for graph in [
            &view,
            &relations::project(&data, cid).unwrap(),
            &relations::project(&data, implementation).unwrap(),
        ] {
            assert!(items(graph, "edges")
                .iter()
                .any(|e| e["kind"] == "implements"
                    && e["from"] == implementation
                    && e["to"] == cid));
        }
    }
    let mapper = unit(&data, "StockMapper");
    let proxy = relations::project(&data, mapper).unwrap();
    assert_eq!(proxy["center"]["layer"], "foundation");
    assert_eq!(proxy["center"]["unitKind"], "contract");
    assert!(!items(&proxy, "edges")
        .iter()
        .any(|e| e["kind"] == "implements" && e["to"] == mapper));
}

#[test]
fn shared_contract_is_referenced_in_each_category() {
    let mut data = scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contracts"));
    data["projects"] = json!([{"id":"example"}]);
    for unit in data["units"].as_array_mut().unwrap() {
        if unit["symbol"] == "CashService" {
            unit["role"] = json!({"category":"support"});
        }
    }
    views::derive(
        &mut data,
        &serde_json::from_value(json!({"name":"test","projects":[]})).unwrap(),
    );
    let tree = codial_application::navigation::tree(&data, Some("example")).unwrap();
    for (category, implementation) in [("support", "CashService"), ("function", "CardService")] {
        let layer = items(&tree, "categories")
            .iter()
            .find(|c| c["category"] == category)
            .unwrap();
        let contract = items(layer, "groups")
            .iter()
            .find(|g| g["label"] == "PayService")
            .unwrap();
        assert_eq!(items(contract, "children").len(), 1);
        assert_eq!(contract["children"][0]["label"], implementation);
    }
}
