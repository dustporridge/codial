use crate::{query::items, Workspace};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Assignment {
    chain_id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Module {
    id: String,
    name: String,
    summary: String,
    rationale: String,
    chain_ids: Vec<Assignment>,
}

fn digest(value: &Value) -> String {
    blake3::hash(value.to_string().as_bytes()).to_hex()[..32].to_owned()
}

struct Snapshot<'a> {
    project: &'a str,
    chains: BTreeMap<&'a str, &'a Value>,
    confirmed: &'a [Value],
    revision: String,
}

impl Snapshot<'_> {
    // Only submitted chains move. Other projects, untouched chains and manual
    // decisions must survive even when a project is planned in several batches.
    fn merge(&self, modules: &[Module]) -> Result<Vec<Value>> {
        ensure!(!modules.is_empty(), "请提供至少一个模块");
        let mut ids = HashSet::new();
        let mut moved = HashSet::new();
        for m in modules {
            ensure!(
                [&m.id, &m.name, &m.summary, &m.rationale]
                    .iter()
                    .all(|s| !s.trim().is_empty()),
                "模块 ID、名称、说明、理由不能为空"
            );
            ensure!(
                m.id.trim() == m.id && !m.id.starts_with("auto:") && ids.insert(m.id.as_str()),
                "模块 ID 重复或已保留：{}",
                m.id
            );
            ensure!(!m.chain_ids.is_empty(), "模块必须包含功能链路");
            for a in &m.chain_ids {
                ensure!(!a.name.trim().is_empty(), "功能名称不能为空");
                ensure!(
                    self.chains.contains_key(a.chain_id.as_str()),
                    "链路不存在或不属于当前工程：{}",
                    a.chain_id
                );
                ensure!(
                    moved.insert(a.chain_id.as_str()),
                    "同一链路只能有一个主模块：{}",
                    a.chain_id
                );
            }
        }
        let mut result = Vec::new();
        let mut retained = HashMap::new();
        for old in self.confirmed {
            let id = old["id"].as_str().context("缺少原模块 ID")?;
            let updating = ids.contains(id);
            if old["projectId"] != self.project || old["confirmedBy"] != "agent" {
                ensure!(!updating, "模块 ID 已被其他工程或人工模块占用：{id}");
                ensure!(
                    !items(old, "chainIds")
                        .iter()
                        .any(|a| moved.contains(a["chainId"].as_str().unwrap_or_default())),
                    "不可移动人工确认的链路：{id}"
                );
                result.push(old.clone());
                continue;
            }
            let mut row = old.clone();
            let links = row["chainIds"].as_array_mut().context("原模块缺少链路")?;
            links.retain(|a| !moved.contains(a["chainId"].as_str().unwrap_or_default()));
            if updating {
                retained.insert(id, std::mem::take(links));
            } else if !links.is_empty() {
                result.push(row);
            }
        }
        let now = chrono::Utc::now().to_rfc3339();
        for m in modules {
            let mut row = json!(m);
            row["projectId"] = json!(self.project);
            row["status"] = json!("confirmed");
            row["confirmedBy"] = json!("agent");
            row["confirmedAt"] = json!(now);
            let links = row["chainIds"].as_array_mut().unwrap();
            for link in links.iter_mut() {
                link["belong"] = json!("primary");
            }
            links.extend(retained.remove(m.id.as_str()).unwrap_or_default());
            result.push(row);
        }
        Ok(result)
    }
}

impl Workspace {
    pub fn module_plan(&self, op: &str, args: &Value) -> Result<Value> {
        let project = args["projectId"].as_str().context("请指定 projectId")?;
        ensure!(
            self.config.projects.iter().any(|p| p.id.0 == project),
            "未知工程：{project}"
        );
        let facts = self.load()?;
        let chains: BTreeMap<_, _> = items(&facts, "functionalChains")
            .iter()
            .filter(|fc| fc["projectId"] == project)
            .filter_map(|fc| Some((fc["id"].as_str()?, fc)))
            .collect();
        let confirmed = self
            .config
            .extra
            .get("confirmedDomains")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let local: Vec<_> = confirmed
            .iter()
            .filter(|m| m["projectId"] == project)
            .collect();
        let revision = digest(&json!([project, chains, local]));
        let snap = Snapshot {
            project,
            chains,
            confirmed,
            revision,
        };
        let pending = self
            .config
            .extra
            .get("modulePlanDrafts")
            .and_then(|v| v.get(project));
        if op == "module_plan_context" {
            let number = |k: &str, default: u64| -> Result<usize> {
                Ok(match args.get(k) {
                    Some(v) => v.as_u64().context("分页参数必须为非负整数")?,
                    None => default,
                } as usize)
            };
            let offset = number("offset", 0)?;
            let limit = number("limit", 40)?;
            ensure!((1..=100).contains(&limit), "limit 范围为 1 到 100");
            let owners: HashMap<_, _> = items(&facts["domains"], "domains")
                .iter()
                .filter(|m| m["projectId"] == project)
                .flat_map(|m| {
                    items(m, "chainIds")
                        .iter()
                        .filter_map(move |a| Some((a["chainId"].as_str()?, (m, a))))
                })
                .collect();
            let proposed: HashMap<_, _> = pending
                .into_iter()
                .flat_map(|p| items(p, "modules"))
                .flat_map(|m| {
                    items(m, "chainIds")
                        .iter()
                        .filter_map(move |a| Some((a["chainId"].as_str()?, (m, a))))
                })
                .collect();
            let rows: Vec<_> = snap
                .chains
                .iter()
                .skip(offset)
                .take(limit)
                .map(|(id, fc)| {
                    let current = owners.get(id).map(|(m, a)| json!({
                    "id":m["id"], "name":m["name"], "status":m["status"],
                    "locked":m["confirmedBy"]=="human", "featureName":a["name"], "group":a["group"]
                }));
                    let change = proposed.get(id).map(|(m, a)| json!({
                    "id":m["id"], "name":m["name"], "featureName":a["name"], "group":a["group"]
                }));
                    let entries: Vec<_> = items(fc, "entries")
                        .iter()
                        .filter(|e| e["indirect"] != true)
                        .collect();
                    json!({
                        "chainId":id, "label":fc["label"], "anchorUnitId":fc["anchorUnitId"],
                        "anchorMethod":fc["anchorMethod"], "anchorFile":fc["anchorFile"],
                        "directEntries":entries, "directTables":fc["directTables"],
                        "calledChainIds":fc["calledChainIds"], "current":current, "proposed":change
                    })
                })
                .collect();
            let end = offset + rows.len();
            let draft = pending.map(|p| {
                let modules: Vec<_> = items(p,"modules").iter().map(|m| json!({
                    "id":m["id"], "name":m["name"], "rationale":m["rationale"],
                    "summary":m["summary"], "count":items(m,"chainIds").len()
                })).collect();
                json!({"proposalId":p["proposalId"], "stale":p["revision"]!=snap.revision, "modules":modules})
            });
            return Ok(json!({
                "projectId":project,"revision":snap.revision,"total":snap.chains.len(),
                "nextOffset":(end<snap.chains.len()).then_some(end),"chains":rows,"pending":draft
            }));
        }
        let mut cfg = self.config.clone();
        let drafts = cfg
            .extra
            .entry("modulePlanDrafts".into())
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .context("无效的模块草稿")?;
        let response = match op {
            "module_plan_propose" => {
                ensure!(
                    args["revision"] == snap.revision,
                    "工程已变化，请重新读取规划上下文"
                );
                let modules: Vec<Module> = serde_json::from_value(args["modules"].clone())?;
                snap.merge(&modules)?;
                let proposal = digest(&json!([snap.revision, modules]));
                drafts.insert(
                    project.to_owned(),
                    json!({"revision":snap.revision,"proposalId":proposal,"modules":modules}),
                );
                json!({"projectId":project,"proposalId":proposal,"applied":false,"moduleCount":modules.len(),"assigned":modules.iter().map(|m|m.chain_ids.len()).sum::<usize>()})
            }
            "module_plan_apply" => {
                let draft = pending.context("当前工程没有待应用的提案")?;
                ensure!(
                    args["proposalId"] == draft["proposalId"] && draft["revision"] == snap.revision,
                    "提案已替换或工程已变化，请重新规划"
                );
                let modules: Vec<Module> = serde_json::from_value(draft["modules"].clone())?;
                ensure!(
                    draft["proposalId"] == digest(&json!([snap.revision, modules])),
                    "提案内容已变化"
                );
                let merged = snap.merge(&modules)?;
                drafts.remove(project);
                cfg.extra.insert("confirmedDomains".into(), json!(merged));
                json!({"projectId":project,"applied":true,"proposalId":draft["proposalId"],"updatedModules":modules.len()})
            }
            _ => anyhow::bail!("未知模块规划操作"),
        };
        self.repo.save(&self.root, &self.config, &cfg)?;
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_plan_protects_other_projects_and_manual_assignments() {
        let saved = json!([
            {"id":"locked","projectId":"p","confirmedBy":"human","chainIds":[{"chainId":"a"}]},
            {"id":"other","projectId":"q","confirmedBy":"agent","chainIds":[{"chainId":"x"}]},
            {"id":"old","projectId":"p","confirmedBy":"agent","chainIds":[{"chainId":"b"},{"chainId":"c"}]}
        ]);
        let snap = Snapshot {
            project: "p",
            revision: String::new(),
            confirmed: saved.as_array().unwrap(),
            chains: BTreeMap::from([
                ("a", &Value::Null),
                ("b", &Value::Null),
                ("c", &Value::Null),
            ]),
        };
        let plan = |id: &str, chain: &str| -> Module {
            serde_json::from_value(
                json!({"id":id,"name":"业务","summary":"说明","rationale":"依据",
                "chainIds":[{"chainId":chain,"name":"功能"}]}),
            )
            .unwrap()
        };
        for (id, chain) in [
            ("other", "b"),
            ("locked", "b"),
            ("new", "a"),
            ("new", "x"),
            ("auto:p", "c"),
        ] {
            assert!(snap.merge(&[plan(id, chain)]).is_err());
        }
        assert!(snap.merge(&[plan("one", "b"), plan("two", "b")]).is_err());
        let rows = snap.merge(&[plan("new", "b")]).unwrap();
        assert_eq!(&rows[..2], &snap.confirmed[..2]);
        assert_eq!(rows[2]["chainIds"], json!([{"chainId":"c"}]));
        assert_eq!(rows[3]["chainIds"][0]["chainId"], "b");
        let updated = snap.merge(&[plan("old", "b")]).unwrap();
        assert_eq!(items(&updated[2], "chainIds").len(), 2);
    }
}
