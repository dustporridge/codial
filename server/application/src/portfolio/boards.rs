//! Named project workbenches reference imported projects. Store membership and L5 only.
use crate::{business_domains, query::items};
use anyhow::{ensure, Context, Result};
use codial_domain::workspace::WorkspaceConfig;
use serde_json::{json, Value};
use std::collections::HashSet;

const KEY: &str = "projectWorkbenches";

pub fn list(cfg: &WorkspaceConfig) -> &[Value] {
    cfg.extra
        .get(KEY)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn digest(v: &Value) -> String {
    blake3::hash(v.to_string().as_bytes()).to_hex()[..24].into()
}

pub fn save(cfg: &mut WorkspaceConfig, body: &Value) -> Result<Value> {
    let name = body["name"].as_str().unwrap_or("").trim();
    ensure!(
        !name.is_empty() && name.chars().count() <= 80 && !name.chars().any(char::is_control),
        "请输入 1 至 80 字的工作台名称"
    );
    let ids: Vec<String> = serde_json::from_value(body["projectIds"].clone())?;
    let selected: HashSet<_> = ids.iter().collect();
    ensure!(
        selected.len() == ids.len()
            && ids
                .iter()
                .all(|id| cfg.projects.iter().any(|p| &p.id.0 == id)),
        "工程重复或已移除，请刷新"
    );
    let boards = cfg
        .extra
        .entry(KEY.into())
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .context("工作台配置无效")?;
    let id = body["id"].as_str().unwrap_or_default();
    ensure!(
        !boards.iter().any(|b| b["id"] != id
            && b["name"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(name))),
        "已存在同名工作台"
    );
    if id.is_empty() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
            .to_string();
        let id = format!("wb-{}", digest(&json!([name, nonce])));
        ensure!(
            !boards.iter().any(|b| b["id"] == id),
            "工作台标识冲突，请换个名称"
        );
        boards.push(json!({"id":id,"name":name,"projectIds":ids,"businessDomains":[]}));
        return Ok(json!({"id":id}));
    }
    let board = boards
        .iter_mut()
        .find(|b| b["id"] == id)
        .context("工作台不存在")?;
    ensure!(
        body["version"] == digest(board),
        "工作台已变化，请刷新后重试"
    );
    for source in [&*board, &board["businessDomainDraft"]] {
        let key = if source.get("businessDomains").is_some() {
            "businessDomains"
        } else {
            "domains"
        };
        ensure!(
            items(source, key)
                .iter()
                .flat_map(|d| items(d, "members"))
                .all(|m| ids.iter().any(|p| m["projectId"] == *p)),
            "该工程仍被业务域或提案引用，请先调整业务域"
        );
    }
    board["name"] = json!(name);
    board["projectIds"] = json!(ids);
    Ok(json!({"id":id}))
}

// Only send one module graph. The client can switch between views without another scan.
pub(super) fn catalog(mut graph: Value, cfg: &WorkspaceConfig) -> Value {
    if list(cfg).is_empty() {
        return graph;
    }
    let mut domains = vec![];
    let mut boards = vec![];
    for b in list(cfg) {
        let revision = digest(&json!([
            graph["revision"],
            b["id"],
            b["projectIds"],
            b["businessDomains"]
        ]));
        let mut pending = b["businessDomainDraft"].clone();
        if pending.is_object() {
            pending["stale"] = json!(pending["revision"] != revision);
        }
        domains.extend(items(b, "businessDomains").iter().cloned());
        boards.push(json!({"id":b["id"],"name":b["name"],"version":digest(b),"revision":revision,"projectIds":b["projectIds"],
            "domainIds":items(b,"businessDomains").iter().map(|d|&d["id"]).collect::<Vec<_>>(),"pending":pending}));
    }
    graph["businessDomains"] = Value::Array(domains);
    graph["workbenches"] = Value::Array(boards);
    graph.as_object_mut().unwrap().remove("pending");
    graph["revision"] = json!(digest(&graph));
    graph
}

pub fn select(mut graph: Value, id: &str) -> Result<Value> {
    let board = items(&graph, "workbenches")
        .iter()
        .find(|b| b["id"] == id)
        .context("工作台不存在，请刷新")?
        .clone();
    let projects = items(&board, "projectIds");
    graph["projects"]
        .as_array_mut()
        .context("缺少工程")?
        .retain(|p| projects.contains(&p["id"]));
    graph["modules"]
        .as_array_mut()
        .context("缺少模块")?
        .retain(|m| projects.contains(&m["projectId"]));
    let features: HashSet<String> = items(&graph, "modules")
        .iter()
        .flat_map(|m| items(m, "features"))
        .filter_map(|f| f["id"].as_str().map(str::to_owned))
        .collect();
    graph["edges"]
        .as_array_mut()
        .context("缺少连线")?
        .retain(|e| {
            ["from", "to"]
                .iter()
                .all(|k| e[*k].as_str().is_some_and(|v| features.contains(v)))
        });
    graph["businessDomains"]
        .as_array_mut()
        .context("缺少业务域")?
        .retain(|d| items(&board, "domainIds").contains(&d["id"]));
    graph["revision"] = board["revision"].clone();
    graph["l3Completion"] = json!(business_domains::l3_completion(&graph));
    let obj = graph.as_object_mut().unwrap();
    obj.remove("workbenches");
    obj.remove("pending");
    if board["pending"].is_object() {
        obj.insert("pending".into(), board["pending"].clone());
    }
    Ok(graph)
}

pub(crate) fn update_domain(
    cfg: &mut WorkspaceConfig,
    graph: Value,
    op: &str,
    args: &Value,
) -> Result<Value> {
    let id = args["workbenchId"]
        .as_str()
        .context("请指定项目工作台 workbenchId")?;
    let graph = select(graph, id)?;
    let boards = cfg
        .extra
        .get_mut(KEY)
        .and_then(Value::as_array_mut)
        .context("请先新建工作台")?;
    let index = boards
        .iter()
        .position(|b| b["id"] == id)
        .context("工作台不存在")?;
    let mut scoped = WorkspaceConfig {
        name: String::new(),
        projects: vec![],
        extra: Default::default(),
    };
    for key in ["businessDomains", "businessDomainDraft"] {
        if let Some(v) = boards[index].get(key) {
            scoped.extra.insert(key.into(), v.clone());
        }
    }
    let result = business_domains::update_graph(&mut scoped, graph, op, args)?;
    // Domain IDs are also document and Spec keys, so they must be unique across boards.
    let foreign: HashSet<_> = boards
        .iter()
        .filter(|b| b["id"] != id)
        .flat_map(|b| items(b, "businessDomains"))
        .filter_map(|d| d["id"].as_str())
        .collect();
    for (key, source) in &scoped.extra {
        let domains = if key == "businessDomains" {
            source.as_array().map(Vec::as_slice).unwrap_or_default()
        } else {
            items(source, "domains")
        };
        ensure!(
            !domains
                .iter()
                .any(|d| d["id"].as_str().is_some_and(|v| foreign.contains(v))),
            "业务域 ID 已被其他工作台使用"
        );
    }
    let board = boards[index].as_object_mut().context("工作台配置无效")?;
    board.remove("businessDomainDraft");
    board.extend(scoped.extra);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{business_domains, workbench};

    #[test]
    fn independent_domains_and_membership_for_shared_projects() -> Result<()> {
        let mut cfg: WorkspaceConfig = serde_json::from_value(json!({"name":"ws","projects":[
            {"id":"api","path":"api"},{"id":"web","path":"web"}
        ]}))?;
        let facts = json!({
            "functionalChains":[{"projectId":"api","id":"a"},{"projectId":"web","id":"b","calledChainIds":["a"]}],
            "domains":{"domains":[
                {"projectId":"api","id":"ma","chainIds":[{"chainId":"a"}]},
                {"projectId":"web","id":"mb","chainIds":[{"chainId":"b"}]}
            ]}
        });
        assert!(save(&mut cfg, &json!({"name":"Missing","projectIds":["other"]})).is_err());
        let first = save(&mut cfg, &json!({"name":"One","projectIds":["api"]}))?;
        let second = save(&mut cfg, &json!({"name":"Two","projectIds":["web","api"]}))?;
        assert!(save(&mut cfg, &json!({"name":" one ","projectIds":[]})).is_err());
        let one = first["id"].as_str().unwrap();
        let two = second["id"].as_str().unwrap();
        let graph = workbench::project(&facts, &cfg);
        let a = select(graph.clone(), one)?;
        let b = select(graph.clone(), two)?;
        assert_eq!(items(&a, "projects").len(), 1);
        assert_eq!(items(&a, "modules").len(), 1);
        assert!(items(&a, "edges").is_empty());
        assert_eq!(items(&b, "edges").len(), 1);
        let write = |board: &Value, id: &str, did: &str, pid: &str, mid: &str| {
            json!({
                "revision":board["revision"],"workbenchId":id,
                "domain":{"id":did,"name":"Domain","members":[{"projectId":pid,"moduleId":mid,"scope":"all","role":"core"}]}
            })
        };
        assert!(business_domains::update(
            &mut cfg,
            &facts,
            "save",
            &write(&a, one, "D1", "web", "mb")
        )
        .is_err());
        business_domains::update(&mut cfg, &facts, "save", &write(&a, one, "D1", "api", "ma"))?;
        assert!(business_domains::update(
            &mut cfg,
            &facts,
            "save",
            &write(&b, two, "D1", "api", "ma")
        )
        .is_err());
        business_domains::update(&mut cfg, &facts, "save", &write(&b, two, "D2", "api", "ma"))?;
        let next = workbench::project(&facts, &cfg);
        assert_eq!(select(next.clone(), one)?["businessDomains"][0]["id"], "D1");
        assert_eq!(select(next.clone(), two)?["businessDomains"][0]["id"], "D2");
        let mut edit = json!({"id":one,"version":next["workbenches"][0]["version"],"name":"Renamed","projectIds":[]});
        assert!(save(&mut cfg, &edit).is_err());
        edit["projectIds"] = json!(["api", "web"]);
        assert_eq!(save(&mut cfg, &edit)?["id"], one);
        assert!(save(&mut cfg, &edit).is_err());
        assert_eq!(
            items(&select(workbench::project(&facts, &cfg), one)?, "modules").len(),
            2
        );
        assert!(business_domains::prune_projects(
            &mut cfg,
            &HashSet::from(["web"])
        ));
        for b in list(&cfg) {
            assert_eq!(b["projectIds"], json!(["web"]));
            assert_eq!(b["businessDomains"], json!([]));
        }
        Ok(())
    }
}
