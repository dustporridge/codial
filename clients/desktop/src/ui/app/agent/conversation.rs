//! Conversation message stream rendering (collapsible tool groups, 6-line user bubbles, Markdown).
use crate::ui::components::{Icon, icon, labeled};
use super::*;

impl CodialApp {
    pub(in crate::ui::app) fn conversation_log(
        &self,
        a: &Agent,
        linked: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut log = column().w_full().min_w_0().gap(px(10.0)).p(px(10.0));
        if a.messages.is_empty() {
            log = log
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if linked{crate::i18n::t("agent-spec-title")}else{crate::i18n::t("agent-empty-title")}),
                )
                .child(caption(
                    if linked{crate::i18n::t("agent-spec-help")}else{crate::i18n::t("agent-empty-hint")},
                ));
        }
        let mut i = 0;
        while i < a.messages.len() {
            if a.messages[i].0.starts_with("tool:") {
                let group_start = i;
                let mut tools: Vec<String> = Vec::new();
                while i < a.messages.len() && a.messages[i].0.starts_with("tool:") {
                    let raw = a.messages[i].1.as_str();
                    let name = raw
                        .split(" · ")
                        .next()
                        .unwrap_or(raw)
                        .trim()
                        .to_string();
                    if !name.is_empty() {
                        tools.push(name);
                    }
                    i += 1;
                }
                let count = tools.len();
                let mut codial_calls = 0usize;
                let mut excerpt_calls = 0usize;
                let mut ext_reads = 0usize;
                for t in &tools {
                    let low = t.to_ascii_lowercase();
                    if low.contains("codial_") || low.contains("codial:") {
                        codial_calls += 1;
                        if low.contains("source_excerpt") {
                            excerpt_calls += 1;
                        }
                    } else if [
                        "read",
                        "grep",
                        "glob",
                        "find",
                        "view_file",
                        "list_dir",
                        "search",
                        "cat ",
                    ]
                    .iter()
                    .any(|k| low.contains(k))
                    {
                        ext_reads += 1;
                    }
                }
                let audit_text = if codial_calls > 0 || excerpt_calls > 0 || ext_reads > 0 {
                    crate::i18n::t_with("conversation-audit", &[
                        ("count", count.to_string()),
                        ("codial", codial_calls.to_string()),
                        ("excerpts", excerpt_calls.to_string()),
                        ("reads", ext_reads.to_string()),
                    ])
                } else {
                    crate::i18n::t_with("conversation-tool-count", &[("value", count.to_string())])
                };
                let expanded = a.expanded_tool_groups.contains(&group_start);
                let mut group_box = div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .id(("tool-group", group_start))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(Theme::bg_panel_header())
                            .border_1()
                            .border_color(if ext_reads > 0 {
                                gpui::rgb(0xd97706)
                            } else {
                                Theme::border()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .text_size(px(10.5))
                            .text_color(if ext_reads > 0 {
                                gpui::rgb(0xd97706)
                            } else {
                                Theme::text_muted()
                            })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                let chat=if linked{&mut s.linked.chat}else{&mut s.agent};
                                if !chat.expanded_tool_groups.remove(&group_start) {
                                    chat.expanded_tool_groups.insert(group_start);
                                }
                                cx.notify();
                            }))
                            .child(icon(if expanded { Icon::Down } else { Icon::Right }))
                            .child(audit_text),
                    );
                if expanded {
                    let list = crate::ui::selectable::with_selection_group(
                        format!("tools-{group_start}"),
                        || {
                            let mut list = div()
                                .id(("tool-group-list", group_start))
                                .max_h(px(148.0))
                                .overflow_y_scroll()
                                .on_scroll(|_, _, cx| cx.stop_propagation())
                                .mt(px(2.0))
                                .pl(px(10.0))
                                .pr(px(6.0))
                                .py(px(4.0))
                                .rounded(px(4.0))
                                .bg(Theme::bg_canvas())
                                .border_1()
                                .border_color(Theme::border())
                                .flex()
                                .flex_col()
                                .gap(px(2.0));
                            for (ti, tool_name) in tools.into_iter().enumerate() {
                                list = list.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .text_size(px(10.5))
                                        .text_color(Theme::text_secondary())
                                        .child(div().text_color(Theme::text_muted()).child("•"))
                                        .child(
                                            crate::ui::selectable::selectable_styled_text_with_format(
                                                format!("tool-name-{group_start}-{ti}"),
                                                tool_name,
                                                Vec::new(),
                                                crate::ui::selectable::BlockFormat {
                                                    sep_before: "\n",
                                                    copy_prefix: "• ".into(),
                                                },
                                            )
                                            .min_w_0(),
                                        ),
                                );
                            }
                            list
                        },
                    );
                    group_box = group_box.child(list);
                }
                log = log.child(group_box);
                continue;
            }
            let (role, text) = &a.messages[i];
            let msg_idx = if linked {i+10_000_000}else{i};
            i += 1;
            let is_user = role == "user";
            let content = text.clone();
            if is_user {
                let estimated_lines: usize = content
                    .split('\n')
                    .map(|line| {
                        let units: usize = line
                            .chars()
                            .map(|c| if c.is_ascii() { 1 } else { 2 })
                            .sum();
                        (units / 44) + 1
                    })
                    .sum();
                let collapsible = estimated_lines > 6;
                let expanded = a.expanded_user_messages.contains(&msg_idx);
                let bubble_group = SharedString::from(format!("user-msg-grp-{msg_idx}"));

                // User input: proportional left margin (18%) and natural shrink-wrapped width.
                // Long user messages default to max 6 lines (114px + 14px padding) with hover expand button.
                let text_el = crate::ui::selectable::with_selection_group(
                    format!("msg-{msg_idx}"),
                    || {
                        crate::ui::selectable::selectable_styled_text_with_format(
                            format!("chat-user-{msg_idx}"),
                            content,
                            Vec::new(),
                            crate::ui::selectable::BlockFormat {
                                sep_before: "\n\n",
                                copy_prefix: String::new(),
                            },
                        )
                        .max_w_full()
                        .px(px(10.0))
                        .py(px(7.0))
                        .text_size(px(12.5))
                        .line_height(px(19.0))
                        .text_color(Theme::text_primary())
                    },
                );
                let mut bubble = div()
                    .relative()
                    .group(bubble_group.clone())
                    .max_w_full()
                    .rounded(px(8.0))
                    .bg(Theme::bg_selected())
                    .border_1()
                    .border_color(Theme::border())
                    .overflow_hidden()
                    .child(
                        div()
                            .max_w_full()
                            .when(collapsible && !expanded, |d| {
                                d.max_h(px(128.0)).overflow_hidden()
                            })
                            .child(text_el),
                    );
                if collapsible {
                    bubble = bubble.child(
                        div()
                            .id(SharedString::from(format!("user-msg-toggle-{msg_idx}")))
                            .invisible()
                            .group_hover(bubble_group, |s| s.visible())
                            .absolute()
                            .bottom(px(5.0))
                            .right(px(6.0))
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(99.0))
                            .bg(Theme::bg_popover())
                            .border_1()
                            .border_color(Theme::border_strong())
                            .cursor_pointer()
                            .text_size(px(10.5))
                            .text_color(Theme::accent_blue())
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                let chat = if linked { &mut s.linked.chat } else { &mut s.agent };
                                if !chat.expanded_user_messages.remove(&msg_idx) {
                                    chat.expanded_user_messages.insert(msg_idx);
                                }
                                cx.notify();
                            }))
                            .child(labeled(if expanded { Icon::Up } else { Icon::Down },if expanded { crate::i18n::t("conversation-collapse") } else { crate::i18n::t("conversation-expand") })),
                    );
                }
                log = log.child(
                    div()
                        .w_full()
                        .flex()
                        .justify_end()
                        .pl(gpui::relative(0.18))
                        .child(bubble),
                );
            } else {
                // Agent reply: full-width left-aligned native Markdown + optional interactive question card
                let parsed = questions::parse_question_message(text);
                let has_later_user = a.messages[i..].iter().any(|(r, _)| r == "user");
                let resolved = has_later_user
                    || a.question_answers
                        .get(&msg_idx)
                        .and_then(|d| d.submitted.as_ref())
                        .is_some();

                let mut reply = div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .px(px(2.0))
                    .py(px(2.0))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_muted())
                            .child("Agent"),
                    );

                if parsed.questions.is_empty() && !parsed.streaming_block {
                    let md_view = crate::ui::selectable::with_selection_group(
                        format!("msg-{msg_idx}"),
                        || crate::ui::markdown::render_markdown(msg_idx, text, cx),
                    );
                    reply = reply.child(md_view);
                } else {
                    if !parsed.before.is_empty() {
                        let md_before = crate::ui::selectable::with_selection_group(
                            format!("msg-{msg_idx}-pre"),
                            || crate::ui::markdown::render_markdown(msg_idx, &parsed.before, cx),
                        );
                        reply = reply.child(md_before);
                    }
                    if parsed.streaming_block {
                        reply = reply.child(
                            div()
                                .px(px(8.0))
                                .py(px(6.0))
                                .rounded(px(5.0))
                                .bg(Theme::bg_panel_header())
                                .border_1()
                                .border_color(Theme::border())
                                .text_size(px(11.5))
                                .text_color(Theme::text_muted())
                                .child(crate::i18n::t("conversation-preparing")),
                        );
                    } else {
                        reply = reply.child(self.render_question_card(
                            a,
                            linked,
                            msg_idx,
                            &parsed.questions,
                            resolved,
                            cx,
                        ));
                    }
                    if !parsed.after.is_empty() {
                        let md_after = crate::ui::selectable::with_selection_group(
                            format!("msg-{msg_idx}-post"),
                            || {
                                crate::ui::markdown::render_markdown(
                                    msg_idx.saturating_add(5_000_000),
                                    &parsed.after,
                                    cx,
                                )
                            },
                        );
                        reply = reply.child(md_after);
                    }
                }
                log = log.child(reply);
            }
        }
        log
    }
}
