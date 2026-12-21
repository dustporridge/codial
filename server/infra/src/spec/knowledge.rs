use super::*;
use rusqlite::OptionalExtension;

impl LocalSpecs {
    pub(super) fn note_path(&self, scope: &Scope) -> Result<PathBuf> {
        Self::note_file(&self.root, scope)
    }
    fn note_file(root: &Path, scope: &Scope) -> Result<PathBuf> {
        match scope {
            Scope::Workbench { workbench_id } => legacy::workbench_path(root, workbench_id),
            Scope::Workspace => legacy::path(root, "", "", "project"),
            Scope::Project { project_id } => legacy::path(root, project_id, "", "engineering"),
            Scope::Domain { domain_id } => legacy::domain_path(root, domain_id, "domain"),
            Scope::Module {
                project_id,
                module_id,
            } => legacy::path(root, project_id, module_id, "module"),
        }
    }
    pub fn note_state(
        root: &Path,
        store: Option<&Self>,
        target: &Target,
        facts: Value,
    ) -> Result<Value> {
        let scope = &target.scope;
        let path = Self::note_file(root, scope)?;
        let current = read(&path)?;
        let base = current.as_deref().map(digest).unwrap_or_default();
        let stamp = digest(&facts.to_string());
        let mut proposal = Value::Null;
        let mut changed = false;
        if let Some(s) = store {
            let exists:bool=s.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='knowledge')",
                [], |r|r.get(0)
            )?;
            if exists {
                let row =
                    s.db.query_row(
                        "SELECT proposal,stamp FROM knowledge WHERE scope=?",
                        [json!(scope).to_string()],
                        |r| {
                            Ok((
                                r.get::<_, Option<String>>(0)?,
                                r.get::<_, Option<String>>(1)?,
                            ))
                        },
                    )
                    .optional()?;
                if let Some((raw, previous)) = row {
                    changed = previous.is_some_and(|v| v != stamp);
                    if let Some(raw) = raw {
                        proposal = serde_json::from_str(&raw)?;
                        let stale_source = proposal["specId"].as_str().is_some_and(|id| {
                            s.current(id)
                                .map_or(true, |r| proposal["revision"] != r.revision)
                        });
                        proposal["stale"] = json!(
                            proposal["base"] != base || proposal["stamp"] != stamp || stale_source
                        );
                    }
                }
            }
        }
        Ok(
            json!({"target":target,"content":current.unwrap_or_default(),"base":base,"facts":facts,"stamp":stamp,"changed":changed,"proposal":proposal}),
        )
    }
    pub fn update_note(
        &self,
        scope: &Scope,
        state: &Value,
        body: &Value,
        generated: Option<&str>,
    ) -> Result<()> {
        let key = json!(scope).to_string();
        let action = body["action"].as_str().unwrap_or("");
        let p = &state["proposal"];
        if action != "reject" {
            ensure!(
                body["base"] == state["base"] && body["stamp"] == state["stamp"],
                "文档或分析结果已变化，请刷新复核"
            );
        }
        if matches!(action, "adopt" | "reject") {
            ensure!(
                p["id"].is_string() && p["id"] == body["proposalId"],
                "提案已变化"
            );
        } else {
            ensure!(p.is_null(), "请先处理当前提案")
        }
        match action {
            "generate" => {
                let text = generated.context("缺少生成结果")?.trim();
                ensure!(
                    !text.is_empty() && text.len() <= 512 * 1024 && state["content"] != text,
                    "提案为空、过长或无变更"
                );
                let proposal = json!({"id":self.new_id()?,"content":text,"base":state["base"],"stamp":state["stamp"],"specId":body["specId"],"revision":body["revision"],"agentId":body["agentId"]});
                self.db.execute("INSERT INTO knowledge(scope,proposal) VALUES (?,?) ON CONFLICT(scope) DO UPDATE SET proposal=excluded.proposal",params![key,proposal.to_string()])?;
            }
            "reject" => {
                self.db
                    .execute("UPDATE knowledge SET proposal=NULL WHERE scope=?", [key])?;
            }
            "adopt" | "save" => {
                let content = if action == "adopt" {
                    ensure!(p["stale"] == false, "提案过期，请拒绝后重新生成");
                    &p["content"]
                } else {
                    &body["content"]
                };
                let text = content
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .context("正文不能为空")?;
                let path = self.note_path(scope)?;
                store(&path, text, state["base"].as_str().unwrap_or_default())?;
                self.db.execute("INSERT INTO knowledge(scope,stamp) VALUES (?,?) ON CONFLICT(scope) DO UPDATE SET stamp=excluded.stamp,proposal=NULL",params![key,state["stamp"].as_str()])?;
            }
            _ => anyhow::bail!("未知知识操作"),
        }
        Ok(())
    }
}
