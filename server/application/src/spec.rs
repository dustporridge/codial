use crate::{query::items, workbench, workspace::Workspace};
use anyhow::{ensure, Context, Result};
use codial_domain::spec::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub trait SpecStore {
    fn current(&self, id: &str) -> Result<Record>;
    fn list(&self) -> Result<Vec<Value>>;
    fn history(&self, id: &str) -> Result<Vec<Value>>;
    fn commit(&self, r: &Record, previous: Option<&Record>) -> Result<()>;
    fn legacy(&self, owner: &Scope) -> Result<Vec<Value>>;
}
pub fn scopes(ws: &Workspace, facts: &Value) -> Vec<Target> {
    let mut targets = vec![Target {
        scope: Scope::Workspace,
        label: ws.name.clone(),
    }];
    for p in &ws.projects {
        targets.push(Target {
            scope: Scope::Project {
                project_id: p.id.0.clone(),
            },
            label: p.name.clone().unwrap_or_else(|| p.id.0.clone()),
        });
    }
    for d in items(&workbench::project(facts, &ws.config), "businessDomains") {
        if let Some(id) = d["id"].as_str() {
            targets.push(Target {
                scope: Scope::Domain {
                    domain_id: id.into(),
                },
                label: d["name"].as_str().unwrap_or(id).into(),
            });
        }
    }
    for m in items(&facts["domains"], "domains") {
        if let (Some(pid), Some(id)) = (m["projectId"].as_str(), m["id"].as_str()) {
            targets.push(Target {
                scope: Scope::Module {
                    project_id: pid.into(),
                    module_id: id.into(),
                },
                label: format!("{} · {}", pid, m["name"].as_str().unwrap_or(id)),
            });
        }
    }
    targets
}
pub fn key(ws: &Workspace) -> String {
    blake3::hash(ws.root.to_string_lossy().as_bytes()).to_hex()[..24].into()
}
fn resolve(targets: &[Target], key: &Value) -> Result<Target> {
    let scope: Scope = serde_json::from_value(key.clone())?;
    targets
        .iter()
        .find(|t| t.scope == scope)
        .cloned()
        .context("关联对象已变化，请重新选择")
}
pub fn command(
    store: &dyn SpecStore,
    targets: &[Target],
    body: Value,
    new_id: String,
) -> Result<Value> {
    let action = body["action"].as_str().context("缺少操作")?;
    let previous = if action == "create" {
        None
    } else {
        let r = store.current(body["id"].as_str().context("缺少 ID")?)?;
        ensure!(
            body["revision"] == r.revision,
            "版本已变化，请保留草稿并刷新"
        );
        Some(r)
    };
    let now = chrono::Utc::now().timestamp_millis();
    let mut r = if matches!(action, "create" | "save") {
        let title = body["title"].as_str().unwrap_or("").trim();
        ensure!(
            !title.is_empty() && title.len() <= 512,
            "请填写标题（最多 512 字节）"
        );
        let owner = resolve(targets, &body["owner"])?;
        let mut seen = BTreeSet::from([owner.scope.clone()]);
        let mut impacts = vec![];
        for s in body["impacts"].as_array().context("缺少影响范围")? {
            let t = resolve(targets, s)?;
            if seen.insert(t.scope.clone()) {
                impacts.push(t)
            }
        }
        let definition = Definition {
            title: title.into(),
            owner,
            impacts,
            spec: body["spec"].as_str().context("缺少需求")?.into(),
            execution: body["execution"].as_str().context("缺少计划")?.into(),
        };
        let mut record = Record {
            id: new_id,
            revision: 0,
            updated: now,
            stage: Stage::Draft,
            definition,
            done: Default::default(),
            evidence: Default::default(),
            action: String::new(),
            source: None,
        };
        if let Some(old) = &previous {
            record.id = old.id.clone();
            record.revision = old.revision;
            record.stage = old.stage;
            record.source = old.source.clone();
        } else if let Some(source) = body["source"].as_str() {
            ensure!(
                store
                    .legacy(&record.definition.owner.scope)?
                    .iter()
                    .any(|v| v["source"] == source),
                "来源已变化"
            );
            record.source = Some(source.into())
        }
        record
    } else {
        previous.clone().context("无效操作")?
    };
    if action == "progress" {
        r.evidence = serde_json::from_value(body["evidence"].clone())?;
        let done = serde_json::from_value(body["done"].clone())?;
        if done != r.done {
            ensure!(r.stage == Stage::Running, "请退回执行后再修改任务");
            r.evidence.clear();
        }
        r.done = done;
    }
    if matches!(action, "confirm" | "start" | "accept") {
        for t in std::iter::once(&r.definition.owner).chain(&r.definition.impacts) {
            ensure!(
                targets.iter().any(|x| x.scope == t.scope),
                "范围已失效，请重新绑定"
            );
        }
    }
    if action != "create" {
        r.advance(action).map_err(anyhow::Error::msg)?
    }
    r.revision += 1;
    r.updated = now;
    r.action = action.to_owned();
    store.commit(&r, previous.as_ref())?;
    Ok(json!(r))
}
