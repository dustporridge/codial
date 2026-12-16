use crate::{
    query::{items, Filters},
    views, Workspace,
};
use anyhow::{bail, ensure, Context, Result};
use codial_domain::workspace::ProfileSelection;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn validate_domains(facts: &Value, domains: &Value) -> Result<()> {
    let ids: HashMap<_, _> = items(facts, "functionalChains")
        .iter()
        .filter_map(|f| Some((f["id"].as_str()?, f["projectId"].as_str()?)))
        .collect();
    let mut seen = HashSet::new();
    let mut assigned = HashSet::new();
    for m in domains.as_array().context("请提供模块列表")? {
        let id = m["id"].as_str().context("模块缺少 ID")?;
        ensure!(
            !id.is_empty() && !id.starts_with("auto:") && seen.insert(id),
            "模块标识重复或已保留"
        );
        let project = m["projectId"].as_str().context("模块缺少所属工程")?;
        ensure!(
            !items(m, "chainIds").is_empty(),
            "模块必须关联至少一个功能链路"
        );
        for c in items(m, "chainIds") {
            let chain = c["chainId"].as_str().context("缺少功能链路标识")?;
            ensure!(
                ids.get(chain).copied() == Some(project),
                "链路不存在或不属于当前工程"
            );
            ensure!(assigned.insert(chain), "同一功能链路只能指定一个主模块");
        }
    }
    Ok(())
}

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
        let mut cfg = self.config.clone();
        let response = match op {
            "plan/propose" | "plan/apply" => {
                let (next, _) = if op == "plan/propose" {
                    self.configure("domains", json!({"domains":body["modules"]}), facts)?
                } else {
                    self.configure("domains/apply", body, facts)?
                };
                let mut data = facts.clone();
                views::derive(&mut data, &next.config);
                return Ok((next, crate::navigation::plan(&data)));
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
            "domains" => {
                let mut domains = body["domains"].clone();
                validate_domains(facts, &domains)?;
                for module in domains.as_array_mut().unwrap() {
                    module["status"] = json!("proposed");
                }
                cfg.extra.insert("domainProposals".into(), domains.clone());
                json!({"applied":false,"proposals":domains})
            }
            "domains/apply" => {
                let by = body["confirmedBy"].as_str().context("缺少确认人")?;
                ensure!(matches!(by, "human" | "agent"), "未知确认人");
                let mut domains = cfg
                    .extra
                    .remove("domainProposals")
                    .context("没有待确认提案")?;
                validate_domains(facts, &domains)?;
                if by == "agent" {
                    ensure!(
                        !cfg.extra
                            .get("confirmedDomains")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .any(|m| m["confirmedBy"] == "human"),
                        "Agent 不可覆盖人工确认模块"
                    );
                }
                for module in domains.as_array_mut().unwrap() {
                    module["status"] = json!("confirmed");
                    module["confirmedBy"] = json!(by);
                    module["confirmedAt"] = json!(chrono::Utc::now().to_rfc3339());
                }
                cfg.extra.insert("confirmedDomains".into(), domains);
                json!({"applied":true})
            }
            _ => bail!("未知配置"),
        };
        let next = Self::from_config(self.root.clone(), cfg, self.repo.clone())?;
        self.repo.save(&self.root, &self.config, &next.config)?;
        Ok((next, response))
    }
}
