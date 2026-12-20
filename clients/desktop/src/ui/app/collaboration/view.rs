use super::*;
use crate::ui::app::{
    agent::button,
    specs::{hint, row, stage},
};
use crate::ui::markdown::render_markdown;

fn panel() -> gpui::Div {
    div()
        .size_full()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden()
}
fn strip() -> gpui::Div {
    row()
        .flex_none()
        .p(px(9.))
        .border_b_1()
        .border_color(Theme::border())
}

impl CodialApp {
    pub(in crate::ui::app) fn agent_panel(&self, cx: &mut Context<Self>) -> gpui::Div {
        let l = &self.linked;
        let r = &l.data["record"];
        let mut root = panel()
            .text_size(px(12.))
            .text_color(Theme::text_primary())
            .bg(Theme::bg_panel());
        let readonly = self.health.as_ref().is_none_or(|h| h.read_only);
        let mut top = strip().bg(Theme::bg_panel_header()).child(button(
            "agent-general",
            "普通对话",
            l.mode == Mode::Ordinary,
            cx,
            |a, _| a.ordinary_agent(),
        ));
        if !readonly {
            top = top.child(button(
                "choose-spec",
                "选择 Spec",
                l.mode == Mode::Select,
                cx,
                |a, _| a.linked.mode = Mode::Select,
            ));
            if !r.is_null() && matches!(l.mode, Mode::Ordinary | Mode::Select) {
                top = top.child(button("last-spec", "继续 Spec", false, cx, |a, _| {
                    a.linked.mode = Mode::Discussion
                }))
            }
        }
        root = root.child(top);
        if l.mode == Mode::Ordinary || readonly {
            return root.child(div().flex_1().min_h_0().child(self.render_agent(cx)));
        }
        if l.mode == Mode::Select {
            let mut picker = div()
                .id("spec-session-picker")
                .flex_1()
                .min_h_0()
                .p(px(12.))
                .overflow_y_scroll();
            if l.waiting() {
                return root.child(picker.child(hint("请等待当前 Spec 回复完成后再切换")));
            }
            if self.specs.workspace().is_empty() {
                return root.child(picker.child(hint("正在读取工作区…")));
            }
            picker = picker.child(row().child(button(
                "agent-spec-new",
                "＋ 新建 Spec",
                false,
                cx,
                |a, cx| a.new_spec(true, None, cx),
            )));
            if let Some(cid) = self.agent.available_chat() {
                picker = picker.child(row().mt(px(8.)).child(button(
                    "spec-from-chat",
                    "从当前对话新建并绑定",
                    false,
                    cx,
                    move |a, cx| a.new_spec(true, Some(cid.clone()), cx),
                )));
            }
            picker = picker.child(hint("选择已有 Spec 继续讨论").mt(px(16.)));
            let mut options = self
                .specs
                .entries()
                .iter()
                .filter(|v| !matches!(text(&v["stage"]), "archived" | "cancelled"))
                .collect::<Vec<_>>();
            options.sort_by_key(|v| v["id"] != self.specs.record["id"]);
            for item in options {
                let record = item.clone();
                let id = text(&record["id"]);
                let current = record["id"] == self.specs.record["id"];
                picker = picker.child(
                    row()
                        .mt(px(8.))
                        .child(button(
                            format!("select-spec-{id}"),
                            text(&record["title"]).to_owned(),
                            current,
                            cx,
                            move |a, cx| a.open_link(a.specs.workspace(), record.clone(), None, cx),
                        ))
                        .child(hint(stage(item))),
                )
            }
            return root.child(picker);
        }
        let title = text(&r["definition"]["title"]);
        let title = if title.is_empty() {
            text(&r["title"])
        } else {
            title
        };
        let mut controls = strip()
            .child(
                div()
                    .w_full()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.to_owned()),
            )
            .child(hint(format!(
                "{} · {} 个节点",
                stage(r),
                self.specs.linked_count(r)
            )))
            .child(button(
                "discussion",
                "讨论",
                l.mode == Mode::Discussion,
                cx,
                |a, _| a.linked.mode = Mode::Discussion,
            ))
            .child(button(
                "review",
                if l.data["proposal"].is_object() {
                    "审阅提案"
                } else {
                    "文档"
                },
                l.mode == Mode::Review,
                cx,
                |a, _| a.linked.mode = Mode::Review,
            ));
        if !l.waiting() {
            controls = controls.child(button("reload-link", "刷新", false, cx, |a, _| {
                a.link_action("load")
            }))
        }
        root = root.child(controls);
        if l.pending {
            root = root.child(hint("同步中…"))
        }
        if !l.notice.is_empty() {
            root = root.child(
                div()
                    .px(px(10.))
                    .text_color(Theme::accent_amber())
                    .child(l.notice.clone()),
            )
        }
        if let Some(req) = &l.retry
            && !l.waiting()
        {
            let req = req.clone();
            root = root.child(
                strip()
                    .child(hint("提案尚未保存，刷新前请保留回复正文"))
                    .child(button("retry", "重试", false, cx, move |s, _| {
                        s.link_request(req.clone())
                    })),
            )
        }
        let content = if l.mode == Mode::Review {
            self.link_document(cx)
        } else {
            self.link_agent(cx)
        };
        root.child(div().flex_1().min_h_0().min_w_0().child(content))
    }
    fn link_document(&self, cx: &mut Context<Self>) -> gpui::Div {
        let l = &self.linked;
        let r = &l.data["record"];
        let p = &l.data["proposal"];
        let doc = text(&r["definition"][l.tab]);
        let mut nav = strip();
        for (key, name) in [("spec", "需求设计"), ("execution", "开发验证")] {
            let name = if p["document"] == key {
                format!("{name} · 提案")
            } else {
                name.to_owned()
            };
            nav = nav.child(button(key, name, l.tab == key, cx, move |s, _| {
                s.linked.tab = key;
                s.linked.section = None
            }));
        }
        let mut body = div()
            .id(SharedString::from(format!(
                "paired-{}-{}-{}",
                text(&r["id"]),
                l.tab,
                text(&p["id"])
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(13.));

        if p["document"] == l.tab {
            let stale = p["revision"] != r["revision"];
            let mut review = strip().child(hint(if stale {
                "版本已变化，旧提案不可采纳"
            } else {
                "待审提案 · 改动范围"
            }));
            if !l.waiting() {
                review = review.child(button("reject", "拒绝", false, cx, |a, _| {
                    a.link_action("reject")
                }));
                if !stale {
                    review = review.child(button(
                        "adopt",
                        if l.tab == "spec" {
                            "采纳为草稿"
                        } else {
                            "采纳计划"
                        },
                        true,
                        cx,
                        |a, _| a.link_action("adopt"),
                    ))
                }
            }
            body = body.child(review);
            let source = list(&l.data["links"])
                .iter()
                .find(|v| v["id"] == p["chatId"])
                .map(|v| text(&v["summary"]["agentName"]))
                .unwrap_or("已解除关联");
            body = body.child(hint(format!("来源  {} · 基于 v{}", source, p["revision"])));
            let old = p["section"].as_str().unwrap_or(doc);
            let (deleted, added) = if stale {
                ("", text(&p["replacement"]))
            } else {
                document::changes(old, text(&p["replacement"]))
            };
            for (what, content, color) in [
                ("− 原内容", deleted, Theme::accent_red()),
                ("＋ 提案", added, Theme::accent_green()),
            ] {
                if !content.is_empty() {
                    body = body
                        .child(div().mt(px(9.)).text_color(color).child(what))
                        .child(
                            div()
                                .pl(px(9.))
                                .border_l_1()
                                .border_color(color)
                                .child(content.to_owned()),
                        );
                }
            }
            body = body.child(div().mt(px(12.)).mb(px(6.)).child(hint("当前文档")));
        } else if !l.waiting() && p.is_null() {
            if !doc.trim().is_empty() && l.tab == "spec" && r["stage"] == "draft" {
                nav = nav.child(button("confirm", "确认需求设计", true, cx, |s, _| {
                    s.link_action("confirm")
                }))
            }
            if !doc.trim().is_empty() && l.tab == "execution" && r["stage"] == "confirmed" {
                nav = nav.child(button(
                    "start",
                    "确认计划并开始手工执行",
                    true,
                    cx,
                    |s, _| s.link_action("start"),
                ))
            }
            if l.tab == "execution" && r["stage"] == "draft" {
                body = body.child(hint("先确认需求设计，再生成计划。"))
            }
            let sections = document::sections(doc);
            if !sections.is_empty()
                && (r["stage"] == "confirmed" || (r["stage"] == "draft" && l.tab == "spec"))
            {
                let mut parts = row().mb(px(10.)).child(hint("修订范围")).child(button(
                    "whole",
                    "整篇",
                    l.section.is_none(),
                    cx,
                    |s, _| s.linked.section = None,
                ));
                for (i, (title, part)) in sections.into_iter().enumerate() {
                    let target = part.to_owned();
                    parts = parts.child(button(
                        format!("part-{i}"),
                        title.trim_start_matches('#').trim().to_owned(),
                        l.section.as_deref() == Some(part),
                        cx,
                        move |s, _| {
                            s.linked.section = Some(target.clone());
                            s.linked.mode = Mode::Discussion
                        },
                    ));
                }
                body = body.child(parts);
            }
        }
        if !doc.trim().is_empty() {
            body = body.child(render_markdown(8_000_000, doc, cx));
        } else if p.is_null() && (l.tab == "spec" || r["stage"] == "confirmed") {
            body = body.child(hint(if l.tab == "spec" {
                "在「讨论」中描述需求，生成并采纳设计后会显示在这里。"
            } else {
                "在「讨论」中生成开发计划，采纳后会显示在这里。"
            }))
        }
        panel().child(nav).child(body)
    }
    fn link_agent(&self, cx: &mut Context<Self>) -> gpui::Div {
        let l = &self.linked;
        let data = &l.data;
        let chat = &data["chat"];
        let r = &data["record"];
        let closed = matches!(text(&r["stage"]), "archived" | "cancelled");
        let mut head = strip().child(hint(if l.tab == "execution" {
            "开发验证"
        } else {
            "需求设计"
        }));
        if chat.is_object() {
            head = head.child(
                div()
                    .text_color(Theme::accent_blue())
                    .child(text(&chat["summary"]["agentName"]).to_owned()),
            )
        }
        if !l.waiting() && chat.is_object() {
            if r["stage"] == "confirmed" && data["proposal"].is_null() {
                head = head.child(button(
                    "switch-doc",
                    if l.tab == "spec" {
                        "切换到计划"
                    } else {
                        "切换到设计"
                    },
                    false,
                    cx,
                    |a, _| {
                        a.linked.tab = if a.linked.tab == "spec" {
                            "execution"
                        } else {
                            "spec"
                        };
                        a.linked.section = None;
                    },
                ));
            }
            head = head.child(button(
                "sessions",
                if l.choosing {
                    "返回对话"
                } else {
                    "管理会话"
                },
                false,
                cx,
                |a, _| a.linked.choosing ^= true,
            ))
        }
        let mut root = panel().child(head);
        if l.choosing || !chat.is_object() {
            let mut pane = div()
                .id("spec-session-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(12.));
            if !l.waiting() {
                if !closed && let Some(id) = self.agent.available_chat() {
                    pane = pane.child(row().mb(px(10.)).child(button(
                        "bind-current-chat",
                        "绑定当前独立对话",
                        false,
                        cx,
                        move |a, _| {
                            let mut req = a.linked.request("bind");
                            req["chatId"] = json!(id);
                            a.link_request(req)
                        },
                    )));
                }
                if !list(&data["links"]).is_empty() {
                    pane = pane.child(hint("关联会话 · 解除关联保留聊天记录"));
                }
                for (i, link) in list(&data["links"]).iter().enumerate() {
                    let key = link["id"].clone();
                    let selected = key == data["active"];
                    let mut line = row().mt(px(7.));
                    if link["summary"].is_object() {
                        let id = key.clone();
                        line = line.child(button(
                            format!("resume-{i}"),
                            format!(
                                "{} · {}",
                                text(&link["summary"]["agentName"]),
                                text(&link["summary"]["title"])
                            ),
                            selected,
                            cx,
                            move |s, _| {
                                let mut b = s.linked.request("resume");
                                b["chatId"] = id.clone();
                                s.link_request(b)
                            },
                        ));
                    } else {
                        line = line.child(hint("聊天记录已移除"))
                    }
                    pane = pane.child(line.child(button(
                        format!("unbind-{i}"),
                        "解除关联",
                        false,
                        cx,
                        move |s, _| {
                            let mut b = s.linked.request("unlink");
                            b["chatId"] = key.clone();
                            s.link_request(b)
                        },
                    )));
                }
                if closed {
                    return root.child(pane.child(hint("此 Spec 已结束")));
                }
                pane = pane.child(div().mt(px(14.)).child(hint("选择 Agent 新建协作会话")));
                for (id, name) in self.agent.available_for_spec() {
                    pane = pane.child(row().mt(px(7.)).child(button(
                        format!("new-{id}"),
                        format!("＋ {name}"),
                        false,
                        cx,
                        move |s, _| {
                            let mut b = s.linked.request("bind");
                            b["chatId"] = Value::Null;
                            b["agentId"] = json!(id);
                            s.link_request(b)
                        },
                    )));
                }
                pane = pane.child(row().mt(px(12.)).child(button(
                    "setup",
                    "Agent 设置",
                    false,
                    cx,
                    |a, cx| {
                        a.layout.show_settings();
                        a.open_settings(cx)
                    },
                )));
            }
            return root.child(pane);
        }
        root = root.child(
            div()
                .id("linked-chat-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(l.chat.link_scroll())
                .child(self.conversation_log(&l.chat, true, cx)),
        );
        if closed {
            return root.child(hint("此 Spec 已结束，仅供查阅").p(px(9.)));
        }
        let mut footer = row();
        if !l.waiting() {
            footer = footer.child(button("discuss", "发送", false, cx, |s, cx| {
                s.link_send(Turn::Message, cx)
            }));
            if !l.recommendations.is_empty() {
                footer = footer.child(button(
                    "preview-nodes",
                    format!("核对 {} 个推荐", l.recommendations.len()),
                    true,
                    cx,
                    |a, _| {
                        let l = &a.linked;
                        a.preview_recommendation(
                            l.data["record"].clone(),
                            l.data["history"].clone(),
                            l.recommendations.clone(),
                        )
                    },
                ));
            } else if data["proposal"].is_null()
                && matches!(text(&r["stage"]), "confirmed" | "draft")
            {
                footer = footer.child(button(
                    "recommend-nodes",
                    "推荐节点",
                    false,
                    cx,
                    |s, cx| s.link_send(Turn::Recommend, cx),
                ));
            }
            if data["proposal"].is_null()
                && (r["stage"] == "confirmed" || r["stage"] == "draft" && l.tab == "spec")
            {
                let name = if l.section.is_some() {
                    "修订选中章节"
                } else if l.tab == "execution" {
                    "生成开发计划"
                } else {
                    "生成需求设计"
                };
                footer = footer.child(button("generate", name, true, cx, |s, cx| {
                    s.link_send(Turn::Document, cx)
                }));
            }
        } else if l.chat.busy && !l.session_id.is_empty() {
            footer = footer.child(button("stop", "停止", false, cx, |s, _| s.link_cancel()))
        }
        let mut controls = div()
            .flex_none()
            .p(px(9.))
            .border_t_1()
            .border_color(Theme::border())
            .child(hint(l.chat.link_notice()));
        if let Some(input) = &l.composer {
            controls = controls.child(input.clone())
        }
        root.child(controls.child(footer))
    }
}
