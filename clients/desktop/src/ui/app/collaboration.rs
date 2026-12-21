//! Spec mode and ordinary chat share the Agent panel, with separate inputs and sessions.
mod recommend;
mod view;
use super::{
    specs::{list, text},
    *,
};
use crate::api::acp::endpoint;
use serde_json::{Value, json};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Mode {
    #[default]
    Ordinary,
    Select,
    Discussion,
    Review,
}

#[derive(PartialEq, Eq, Copy, Clone)]
enum Turn {
    Message,
    Document,
    Recommend,
}

#[derive(Default)]
pub(super) struct Linked {
    pub(super) chat: agent::Agent,
    mode: Mode,
    drafts: HashMap<String, String>,
    data: Value,
    workspace: String,
    composer: Option<gpui::Entity<Composer>>,
    tab: &'static str,
    section: Option<String>,
    pending: bool,
    session_id: String,
    notice: String,
    choosing: bool,
    retry: Option<Value>,
    recommendations: Vec<Value>,
    suggested_docs: Vec<&'static str>,
}
pub(super) enum Update {
    Loaded(Result<Value, String>),
    Session(String),
    Chunk(Value),
    Complete(Result<Option<Value>, String>),
    Cancelled(Result<Value, String>),
}
impl Linked {
    pub(super) fn history(&self) -> Value {
        self.data["history"].clone()
    }
    fn waiting(&self) -> bool {
        self.pending || self.chat.busy
    }
    fn request(&self, action: &str) -> Value {
        let r = &self.data["record"];
        json!({"action":action,"workspace":self.workspace,"id":r["id"],"revision":r["revision"],"chatId":self.data["active"],"proposalId":self.data["proposal"]["id"]})
    }
}
impl CodialApp {
    pub(super) fn ordinary_agent(&mut self) {
        self.linked.mode = Mode::Ordinary;
    }
    pub(super) fn sync_agent_spec(&mut self) {
        let l = &mut self.linked;
        if l.data["record"]["id"] == self.specs.record["id"] && !l.data.is_null() {
            l.data["record"] = self.specs.record.clone();
            l.recommendations.clear();
            l.suggested_docs.clear();
            l.section = None;
            if l.data["proposal"].is_null()
                && !documents::enabled(&self.specs.record["definition"]).any(|k| k == l.tab)
            {
                l.tab = "spec"
            }
        }
    }
    pub(super) fn open_link(
        &mut self,
        workspace: String,
        record: Value,
        chat_action: Option<(&'static str, String)>,
        cx: &mut Context<Self>,
    ) {
        let same =
            self.linked.workspace == workspace && self.linked.data["record"]["id"] == record["id"];
        if self.linked.waiting() {
            self.linked.notice = "请先等待当前 Spec 的回复完成".into();
            self.linked.mode = Mode::Discussion;
            return;
        }
        if !same {
            let mut drafts = std::mem::take(&mut self.linked.drafts);
            if let (Some(e), Some(id)) =
                (&self.linked.composer, self.linked.data["active"].as_str())
            {
                drafts.insert(id.into(), e.read(cx).text.clone());
            }
            let composer = cx.new(Composer::new);
            cx.subscribe(&composer, |s, _, _: &super::super::composer::Submit, cx| {
                s.link_send(Turn::Message, cx);
                cx.notify();
            })
            .detach();
            self.linked = Linked {
                composer: Some(composer),
                tab: if record["stage"] == "confirmed" {
                    "execution"
                } else {
                    "spec"
                },
                workspace,
                drafts,
                data: json!({"record":record}),
                ..Default::default()
            };
        }
        self.linked.mode = Mode::Discussion;
        self.sidebar_collapsed = false;
        self.layout.show_agent();
        self.linked.section = None;
        self.linked.choosing = false;
        if !self.agent.initialized() {
            self.init_agent()
        }
        if let Some((action, cid)) = chat_action {
            let mut req = self.linked.request(action);
            req["chatId"] = json!(cid);
            self.link_request(req)
        } else {
            self.link_action("load")
        }
    }
    fn link_request(&mut self, body: Value) {
        if self.linked.waiting() {
            return;
        }
        self.linked.pending = true;
        self.linked.notice.clear();
        if body["action"] == "propose" {
            self.linked.retry = Some(body.clone())
        }
        let (client, tx, epoch) = (self.client.clone(), self.tx.clone(), self.agent_epoch);
        std::thread::spawn(move || {
            let result = client
                .post_json("/api/specs/link", &body)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::Link(epoch, Update::Loaded(result)));
        });
    }
    fn link_action(&mut self, action: &str) {
        self.link_request(self.linked.request(action))
    }
    pub(super) fn on_link(&mut self, event: Update, cx: &mut Context<Self>) {
        let l = &mut self.linked;
        match event {
            Update::Loaded(res) => {
                l.pending = false;
                match res {
                    Ok(data) => {
                        if l.data["record"]["revision"].as_u64()
                            > data["record"]["revision"].as_u64()
                        {
                            l.notice = "当前 Spec 已更新，请刷新会话".into();
                            return;
                        }
                        if l.data["active"] != data["active"]
                            || l.data["record"]["revision"] != data["record"]["revision"]
                        {
                            l.section = None;
                            l.recommendations.clear();
                            l.suggested_docs.clear();
                        }
                        if l.data["active"] != data["active"]
                            || l.data["chat"].is_null()
                            || data["chat"].is_null()
                        {
                            if let (Some(e), Some(id)) = (&l.composer, l.data["active"].as_str()) {
                                l.drafts.insert(id.into(), e.read(cx).text.clone());
                            }
                            l.chat.hydrate_link(&data["chat"]);
                            l.session_id.clear();
                            if let Some(c) = data["active"].as_str() {
                                self.agent.clear_bound_chat(c)
                            }
                            if let Some(e) = &l.composer {
                                let draft =
                                    l.drafts.remove(text(&data["active"])).unwrap_or_default();
                                e.update(cx, |c, cx| c.set(draft, cx))
                            }
                        }
                        if l.data["record"]["stage"] == "draft"
                            && data["record"]["stage"] == "confirmed"
                        {
                            l.tab = "execution";
                        }
                        l.choosing = false;
                        l.retry = None;
                        if data["proposal"].is_object() {
                            if l.mode == Mode::Discussion {
                                l.mode = Mode::Review
                            }
                            l.tab = documents::key(text(&data["proposal"]["document"]))
                                .unwrap_or("spec");
                        }
                        if data["proposal"].is_null()
                            && !documents::enabled(&data["record"]["definition"])
                                .any(|k| k == l.tab)
                        {
                            l.tab = "spec";
                        }
                        l.data = data;
                        let patch = json!({"record":l.data["record"],"active":l.data["active"],"history":l.data["history"]});
                        self.refresh_link_record(&patch);
                    }
                    Err(e) => l.notice = e,
                }
            }
            Update::Session(id) => l.session_id = id,
            Update::Chunk(event) => {
                l.chat.push_link(event);
                l.chat.busy = true;
            }
            Update::Cancelled(res) => {
                if let Err(e) = res {
                    l.notice = e
                }
            }
            Update::Complete(result) => {
                l.chat.busy = false;
                match result {
                    Ok(Some(p)) if p["action"] == "recommend" => {
                        if p["revision"] != l.data["record"]["revision"] {
                            l.notice = "Spec 已更新，请重新推荐".into();
                            return;
                        }
                        match recommend::parse(&p) {
                            Ok((nodes, docs)) => {
                                l.suggested_docs = docs;
                                if nodes.is_empty() && l.suggested_docs.is_empty() {
                                    l.notice = "暂无新增建议".into()
                                }
                                l.recommendations = nodes
                            }
                            Err(e) => l.notice = e.to_string(),
                        }
                    }
                    Ok(Some(proposal)) => self.link_request(proposal),
                    Ok(None) => {}
                    Err(e) => l.notice = e,
                }
            }
        }
    }
    fn link_cancel(&mut self) {
        let (client, tx, epoch, id) = (
            self.client.clone(),
            self.tx.clone(),
            self.agent_epoch,
            self.linked.session_id.clone(),
        );
        std::thread::spawn(move || {
            let r = client
                .acp("POST", &endpoint("sessions", &id, "/cancel"), json!({}))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::Link(epoch, Update::Cancelled(r)));
        });
    }
    fn link_send(&mut self, turn: Turn, cx: &mut Context<Self>) {
        let generate = turn == Turn::Document;
        let candidates =
            (turn == Turn::Recommend).then(|| self.candidate_nodes(&self.linked.data["record"]));
        let l = &mut self.linked;
        if l.waiting()
            || l.data["chat"].is_null()
            || matches!(text(&l.data["record"]["stage"]), "archived" | "cancelled")
        {
            return;
        }
        let Some(composer) = l.composer.clone() else {
            return;
        };
        let input = composer.read(cx).text.trim().to_owned();
        if input.is_empty() && turn == Turn::Message {
            return;
        }
        let mut body = l.request("propose");
        let section = l.section.clone();
        let content = if let Some(candidates) = candidates {
            let available = documents::KEYS
                .into_iter()
                .skip(2)
                .filter(|k| l.data["record"]["definition"]["supplements"][*k].is_null())
                .collect::<Vec<_>>();
            body["available"] = json!(available);
            l.recommendations.clear();
            l.suggested_docs.clear();
            body["action"] = json!("recommend");
            let prompt = recommend::prompt(&candidates, &available, &input);
            body["candidates"] = Value::Array(candidates);
            prompt
        } else if generate {
            if !l.data["proposal"].is_null() {
                l.notice = "请先处理当前提案".into();
                return;
            }
            let task=match l.tab{
             "execution"=>"根据已确认需求输出设计方案、任务清单、测试标准、风险和回滚。每项任务格式 - T1 [AC1] [N1] 内容，引用真实验收与节点编号，没有节点时省略节点。不得声称已经执行。".to_owned(),
             "spec"=>"输出背景、目标、功能需求、验收标准和不做什么。每项一行，格式 - FR1 功能需求 和 - AC1 [FR1] 验收条件。".to_owned(),
             key=>format!("只修订{}，保留未涉及的内容。结构参考 {}。当前正文 {}",self.specs.title(key),text(&self.specs.metadata(key)["template"]),documents::body(&l.data["record"]["definition"],key).chars().take(18000).collect::<String>())
            };
            body["document"] = json!(l.tab);
            body["section"] = json!(section);
            let range = section
                .as_ref()
                .map(|s| {
                    format!("仅返回以下原段落的替换内容，保留标题，勿输出其他章节。原文数据：\n{s}")
                })
                .unwrap_or_else(|| "返回完整文档。".into());
            format!(
                "请根据本次会话及关联 Spec 生成文档提案。{task}{range}只输出 Markdown 正文，不加外层代码围栏、文件头或解释。不得写文件。用户补充：{input}"
            )
        } else {
            input.clone()
        };
        let (client, tx, epoch) = (self.client.clone(), self.tx.clone(), self.agent_epoch);
        let start = json!({"agentId":l.data["chat"]["summary"]["agentId"],"scope":"workspace","profile":"spec","chatId":body["chatId"],"workspace":l.workspace});
        let prompt = json!({"content":content,"specId":body["id"],"revision":body["revision"]});
        l.chat.begin_link(if turn == Turn::Recommend {
            format!("推荐关联节点 {input}")
        } else if generate {
            format!("生成{}提案  {input}", self.specs.title(l.tab))
        } else {
            input
        });
        l.notice.clear();
        l.session_id.clear();
        composer.update(cx, |c, cx| c.set(String::new(), cx));
        std::thread::spawn(move || {
            let emit = |e| tx.send(AsyncMsg::Link(epoch, e)).is_ok();
            let result = run_turn(
                &client,
                start,
                prompt,
                (turn != Turn::Message).then_some(body),
                emit,
            )
            .map_err(|e| format!("{e:#}"));
            emit(Update::Complete(result));
        });
    }
}

fn run_turn(
    client: &CodialClient,
    start: Value,
    prompt: Value,
    proposal: Option<Value>,
    emit: impl Fn(Update) -> bool,
) -> anyhow::Result<Option<Value>> {
    let session = client.acp("POST", "sessions", start)?;
    let id = text(&session["sessionId"]);
    anyhow::ensure!(!id.is_empty(), "未获取会话编号");
    emit(Update::Session(id.to_owned()));
    let mut answer = String::new();
    let mut complete = false;
    client.turn(id, prompt, |event| {
        match text(&event["type"]) {
            "message" => answer.push_str(text(&event["text"])),
            "done" => {
                complete = matches!(
                    text(&event["stopReason"]),
                    "end_turn" | "endTurn" | "EndTurn" | "" | "completed"
                )
            }
            _ => {}
        }
        emit(Update::Chunk(event))
    })?;
    if complete && let Some(mut body) = proposal {
        anyhow::ensure!(
            !answer.trim().is_empty(),
            "本轮没有返回文档，请补充需求后重试"
        );
        body["replacement"] = json!(answer.trim_end().to_string() + "\n");
        return Ok(Some(body));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the authenticated local fixture from test-acp.mjs"]
    fn mock_spec_round_trip() -> anyhow::Result<()> {
        let url = std::env::var("CODIAL_FIXTURE_URL")?;
        anyhow::ensure!(url.starts_with("http://127.0.0.1:"));
        let client = CodialClient::new(url);
        let index: Value = client.get_json("/api/specs")?;
        assert_eq!(index["list"], json!([]));

        let create = json!({"action":"create","title":"New spec","workspace":index["workspace"],"associations":[],"spec":"","execution":""});
        let record: Value = client.post_json("/api/specs", &create)?;
        assert_eq!(record["definition"]["spec"], "");
        assert_eq!(record["definition"]["execution"], "");
        assert_eq!(record["definition"]["associations"], json!([]));
        let mut assignments = vec![];
        for target in list(&index["targets"]) {
            let role = match text(&target["scope"]["kind"]) {
                "module" | "project" => "core",
                _ => "reference",
            };
            assignments.push(json!({"scope":target["scope"],"role":role}));
        }
        assert!(assignments.len() >= 3);
        let attach = json!({"action":"associate","workspace":index["workspace"],"id":record["id"],"revision":record["revision"],"associations":assignments});
        let record: Value = client.post_json("/api/specs", &attach)?;
        let reloaded: Value = client.get_json("/api/specs")?;
        assert_eq!(list(&reloaded["list"]).len(), 1);
        assert_eq!(
            reloaded["list"][0]["associations"],
            record["definition"]["associations"]
        );
        let mut link = Linked {
            workspace: text(&index["workspace"]).into(),
            data: json!({"record":record}),
            ..Default::default()
        };
        let call = |body: &Value| client.post_json::<Value>("/api/specs/link", body);
        let mut bind = link.request("bind");
        bind["agentId"] = json!("desktop-fixture");
        link.data = call(&bind)?;
        let chat = link.data["active"].clone();
        let history = client.acp("GET", "chats", Value::Null)?;
        assert!(
            list(&history["chats"])
                .iter()
                .any(|row| row["id"] == chat && row["specId"] == record["id"])
        );
        let mut proposal = link.request("propose");
        proposal["document"] = json!("spec");
        let start = json!({"agentId":"desktop-fixture","scope":"workspace","profile":"spec","chatId":chat,"workspace":link.workspace});
        let prompt =
            json!({"content":"say-hello","specId":record["id"],"revision":record["revision"]});
        let body =
            run_turn(&client, start, prompt, Some(proposal), |_| true)?.expect("finished turn");
        assert_eq!(body["replacement"], "hello-codial\n");
        link.data = call(&body)?;
        assert_eq!(link.data["record"], record);
        let reopened = call(&link.request("load"))?;
        assert_eq!(reopened["proposal"]["replacement"], body["replacement"]);
        assert_eq!(reopened["active"], chat);
        link.data = call(&link.request("adopt"))?;
        let updated: Value = client.get_json(&format!(
            "/api/specs?workspace={}&id={}",
            link.workspace,
            text(&record["id"])
        ))?;
        assert_eq!(updated["record"]["definition"]["spec"], body["replacement"]);
        assert_eq!(updated["record"]["definition"]["execution"], "");
        assert_eq!(updated["record"]["stage"], "draft");
        assert!(call(&link.request("unlink"))?["active"].is_null());
        Ok(())
    }
}
