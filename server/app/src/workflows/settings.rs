use super::{
    query::{items, Filters},
    Workspace,
};
use anyhow::{bail, ensure, Context, Result};
use codial_classifier::model::ProfileSelection;
use serde_json::{json, Value};

impl Workspace {
    pub fn profiles(&self) -> Result<ProfileSelection> {
        Ok(serde_json::from_value(
            self.config
                .extra
                .get("profiles")
                .cloned()
                .unwrap_or(json!({})),
        )?)
    }
    pub fn inspect(&self, op: &str, q: &Filters, facts: &Value) -> Result<Value> {
        Ok(match op{
            "project-profile"|"exit-points"|"contract-matches"=>codial_classifier::planning::boundaries::query(facts,op,q)?,
            "view/tree"=>codial_classifier::planning::navigation::tree(facts,q.get("projectId").map(String::as_str))?,
            "plan"=>codial_classifier::planning::navigation::plan(facts),
            "requirements"=>Value::Array(codial_classifier::storage::reviews::load(&self.root)?.notes.values().flat_map(|n|items(n,"docs")).filter(|d|d["kind"]=="req").cloned().collect()),
            "profiles"=>json!({"active":self.profiles()?,"available":[
                {"id":"generic","label":"通用分类","stacks":["java","vue","react","typescript","python","go","rust"],"generic":true,"priority":0},
                {"id":"spring","label":"Spring / MyBatis","stacks":["java"],"generic":false,"priority":10},
                {"id":"vue3","label":"Vue 3 / Pinia","stacks":["vue"],"generic":false,"priority":10},
                {"id":"react-router","label":"React Router","stacks":["react"],"generic":false,"priority":10},
                {"id":"web","label":"Web / Node.js / JS / TS","stacks":["typescript"],"generic":false,"priority":10},
                {"id":"go","label":"Go / HTTP / gRPC / GORM / sqlx","stacks":["go"],"generic":false,"priority":10},
                {"id":"rust","label":"Rust / Axum / Actix Web / SQLx","stacks":["rust"],"generic":false,"priority":10},
                {"id":"python-web","label":"Python Web","stacks":["python"],"generic":false,"priority":10}]}),
            "intent"=>{
                let content=self.config.extra.get("intent").and_then(Value::as_str);
                json!({"exists":content.is_some(),"content":content.unwrap_or_default()})
            }
            "status-docs" => json!(self.config.status_doc_auto_update()),
            "search"=>{
                let query=q.get("q").context("请输入关键词")?.trim().to_lowercase();
                ensure!(!query.is_empty(),"请输入关键词");
                let mut hits=Vec::new();
                for key in ["units","entries","functionalChains","modules","tables"]{
                    for row in items(facts,key){
                        if ["id","name","label","file","symbol","fqn","path"].iter().any(|k|row[*k].as_str().is_some_and(|s|s.to_lowercase().contains(&query)))||
                        items(row,"methods").iter().any(|m|m["name"].as_str().is_some_and(|s|s.to_lowercase().contains(&query))){
                            hits.push(json!({"kind":key,"id":row["id"],"value":row}));
                            if hits.len()>=200{return Ok(Value::Array(hits));}
                        }
                    }
                }
                Value::Array(hits)
            }
            "functional-chains"=>Value::Array(codial_classifier::query::filter(facts,"functionalChains",q)),
            "taxonomy"=>codial_classifier::views::taxonomy(facts,q.get("dimension").map(String::as_str).unwrap_or("cluster"))?,
            "domains"=>facts["domains"].clone(),
            "graph"=>json!({"nodes":facts["units"],"edges":facts["links"]}),
            "drift" => Value::Array(
                self.projects
                    .iter()
                    .filter(|p| !p.exists)
                    .map(|p| json!({"kind":"missing-project","projectId":p.id,"message":"工程目录不可用"}))
                    .collect(),
            ),
            _=>bail!("未知查询")
        })
    }
    pub fn configure(&self, op: &str, body: Value, facts: &Value) -> Result<(Self, Value)> {
        ensure!(!self.root.as_os_str().is_empty(), "请先打开工作区");
        if let Some(root) = body.get("root") {
            ensure!(
                *root == self.root.to_string_lossy().as_ref(),
                "工作区已切换，请刷新"
            );
        }
        let mut cfg = self.config.clone();
        let response = match op {
            "module_plan_propose" | "module_plan_apply" | "module_plan_cleanup" | "module_plan_discard" => {
                let project = body["projectId"].as_str().context("请指定 projectId")?;
                ensure!(cfg.projects.iter().any(|p| p.id.0 == project), "未知工程");
                cfg = super::projected_config(facts, &self.config).into_owned();
                codial_classifier::planning::modules::plan(
                    project,
                    facts,
                    &mut cfg.extra,
                    op,
                    &body,
                )?
            }
            "profiles" => {
                let selection: ProfileSelection = serde_json::from_value(body)?;
                ensure!(
                    selection.enabled.keys().all(|k| matches!(
                        k.as_str(),
                        "spring"
                            | "vue3"
                            | "react-router"
                            | "python-web"
                            | "generic"
                            | "web"
                            | "go"
                            | "rust"
                    ) || codial_classifier::supports_framework(k)),
                    "未知规则包"
                );
                cfg.extra.insert("profiles".into(), json!(selection));
                json!(selection)
            }
            "intent" => {
                let content = body["content"].as_str().context("请提供说明")?;
                cfg.extra.insert("intent".into(), json!(content));
                json!({"content":content,"exists":true})
            }
            "status_docs" => {
                let mut current = self.config.status_doc_auto_update();
                if let Some(v) = body.get("workspace").and_then(Value::as_bool) {
                    current.workspace = v;
                }
                if let Some(v) = body.get("project").and_then(Value::as_bool) {
                    current.project = v;
                }
                if let Some(v) = body.get("module").and_then(Value::as_bool) {
                    current.module = v;
                }
                cfg.extra.insert("statusDocs".into(), json!(current));
                json!(current)
            }
            _ => bail!("未知配置"),
        };
        let next = Self::from_config(self.root.clone(), cfg)?;
        codial_found::registration::save(&self.root, &self.config, &next.config)?;
        Ok((next, response))
    }
}
