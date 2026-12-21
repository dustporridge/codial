use crate::{
    query::{items, Filters},
    views, Workspace,
};
use anyhow::{bail, ensure, Context, Result};
use codial_domain::workspace::ProfileSelection;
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
            "project-profile"|"exit-points"|"contract-matches"=>crate::boundaries::query(facts,op,q)?,
            "view/tree"=>crate::navigation::tree(facts,q.get("projectId").map(String::as_str))?,
            "plan"=>crate::navigation::plan(facts),
            "requirements"=>Value::Array(self.repo.reviews(&self.root)?.notes.values().flat_map(|n|items(n,"docs")).filter(|d|d["kind"]=="req").cloned().collect()),
            "profiles"=>json!({"active":self.profiles()?,"available":[
                {"id":"generic","label":"通用分类","stacks":["java","vue","react","python"],"generic":true,"priority":0},
                {"id":"spring","label":"Spring / MyBatis","stacks":["java"],"generic":false,"priority":10},
                {"id":"vue3","label":"Vue 3 / Pinia","stacks":["vue"],"generic":false,"priority":10},
                {"id":"react-router","label":"React Router","stacks":["react"],"generic":false,"priority":10},
                {"id":"python-web","label":"Python Web","stacks":["python"],"generic":false,"priority":10}]}),
            "intent"=>{
                let content=self.config.extra.get("intent").and_then(Value::as_str);
                json!({"exists":content.is_some(),"content":content.unwrap_or_default()})
            }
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
            "functional-chains"=>Value::Array(crate::query::filter(facts,"functionalChains",q)),
            "taxonomy"=>views::taxonomy(facts,q.get("dimension").map(String::as_str).unwrap_or("cluster"))?,
            "domains"=>facts["domains"].clone(),
            "databases"=>self.databases()?,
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
            ensure!(*root == self.root.to_string_lossy().as_ref(), "工作区已切换，请刷新");
        }
        let mut cfg = self.config.clone();
        let response = match op {
            "workbenches" => {
                ensure!(body["root"].is_string(), "请先选择工作区");
                crate::portfolio::boards::save(&mut cfg, &body)?
            }
            op if op.starts_with("business-domains/") => {
                ensure!(body["workbenchId"].is_string(), "请先选择项目工作台并传入 workbenchId");
                crate::business_domains::update(
                    &mut cfg,
                    facts,
                    &op["business-domains/".len()..],
                    &body,
                )?
            }
            "profiles" => {
                let selection: ProfileSelection = serde_json::from_value(body)?;
                ensure!(
                    selection.enabled.keys().all(|k| matches!(
                        k.as_str(),
                        "spring" | "vue3" | "react-router" | "python-web" | "generic"
                    )),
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
            _ => bail!("未知配置"),
        };
        let next = Self::from_config(self.root.clone(), cfg, self.repo.clone())?;
        self.repo.save(&self.root, &self.config, &next.config)?;
        Ok((next, response))
    }
}
