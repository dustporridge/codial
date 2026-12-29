//! Interactive multiple-choice question card parsing and rendering for Agent replies.
use crate::ui::components::{Icon, icon, labeled};
use super::*;
use crate::ui::composer::Composer;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct QuestionOption {
    pub(super) label: String,
    pub(super) description: Option<String>,
    pub(super) recommended: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct QuestionItem {
    pub(super) question: String,
    pub(super) multi_select: bool,
    pub(super) options: Vec<QuestionOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ParsedQuestionMessage {
    pub(super) before: String,
    pub(super) questions: Vec<QuestionItem>,
    pub(super) after: String,
    pub(super) streaming_block: bool,
}

#[derive(Clone, Default)]
pub(in super::super) struct QuestionDraft {
    /// Per-question selected option indices. Absent key means untouched (falls back to recommended).
    pub(super) selected: BTreeMap<usize, Vec<usize>>,
    /// Per-question optional custom note input.
    pub(super) custom: BTreeMap<usize, gpui::Entity<Composer>>,
    /// Summary recorded once the user submits this card.
    pub(super) submitted: Option<String>,
}

impl QuestionDraft {
    pub(super) fn effective_indices(&self, q_idx: usize, item: &QuestionItem) -> Vec<usize> {
        if let Some(sel) = self.selected.get(&q_idx) {
            return sel.clone();
        }
        item.options
            .iter()
            .enumerate()
            .filter_map(|(i, o)| o.recommended.then_some(i))
            .collect()
    }

    pub(super) fn toggle_option(&mut self, q_idx: usize, opt_idx: usize, item: &QuestionItem) {
        let mut current = self.effective_indices(q_idx, item);
        if item.multi_select {
            if let Some(pos) = current.iter().position(|&i| i == opt_idx) {
                current.remove(pos);
            } else {
                current.push(opt_idx);
                current.sort_unstable();
            }
        } else {
            current = vec![opt_idx];
        }
        self.selected.insert(q_idx, current);
    }
}

pub(super) fn parse_question_message(text: &str) -> ParsedQuestionMessage {
    if let Some(parsed) = parse_fenced_questions(text) {
        return parsed;
    }
    if let Some(parsed) = parse_numbered_fallback(text) {
        return parsed;
    }
    ParsedQuestionMessage {
        before: text.to_owned(),
        questions: Vec::new(),
        after: String::new(),
        streaming_block: false,
    }
}

fn parse_fenced_questions(text: &str) -> Option<ParsedQuestionMessage> {
    let fence = "```codial-questions";
    let start = text.find(fence)?;
    let before = text[..start].trim_end().to_owned();
    let after_fence = &text[start + fence.len()..];
    let body_start = after_fence.find('\n').map(|i| i + 1)?;
    let rest = &after_fence[body_start..];
    let Some(end_rel) = find_closing_fence(rest) else {
        return Some(ParsedQuestionMessage {
            before,
            questions: Vec::new(),
            after: String::new(),
            streaming_block: true,
        });
    };
    let raw_json = rest[..end_rel].trim();
    let tail_start = rest[end_rel..]
        .find('\n')
        .map(|n| end_rel + n + 1)
        .unwrap_or(rest.len());
    let after = rest[tail_start..].trim().to_owned();
    let questions = parse_questions_json(raw_json)?;
    if questions.is_empty() {
        return None;
    }
    Some(ParsedQuestionMessage {
        before,
        questions,
        after,
        streaming_block: false,
    })
}

fn find_closing_fence(s: &str) -> Option<usize> {
    let mut offset = 0;
    for line in s.split_inclusive('\n') {
        if line.trim() == "```" {
            return Some(offset);
        }
        offset += line.len();
    }
    if s.trim_end().ends_with("```") {
        let idx = s.rfind("```")?;
        if idx == 0 || s[..idx].ends_with('\n') {
            return Some(idx);
        }
    }
    None
}

fn parse_questions_json(raw: &str) -> Option<Vec<QuestionItem>> {
    let val: Value = serde_json::from_str(raw).ok()?;
    let arr = val
        .get("questions")
        .and_then(Value::as_array)
        .or_else(|| val.as_array())?;
    let mut out = Vec::new();
    for item in arr {
        let q = item
            .get("question")
            .or_else(|| item.get("title"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        let multi = item
            .get("multiSelect")
            .or_else(|| item.get("multi_select"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let opts_arr = item.get("options").and_then(Value::as_array)?;
        let mut options = Vec::new();
        for o in opts_arr {
            if let Some(s) = o.as_str() {
                let (label, recommended) = strip_recommended_tag(s);
                if !label.is_empty() {
                    options.push(QuestionOption {
                        label,
                        description: None,
                        recommended,
                    });
                }
            } else if let Some(obj) = o.as_object() {
                let raw_label = obj
                    .get("label")
                    .or_else(|| obj.get("title"))
                    .or_else(|| obj.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let (label, tag_rec) = strip_recommended_tag(raw_label);
                if label.is_empty() {
                    continue;
                }
                let description = obj
                    .get("description")
                    .or_else(|| obj.get("detail"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let recommended = obj
                    .get("recommended")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    || tag_rec;
                options.push(QuestionOption {
                    label,
                    description,
                    recommended,
                });
            }
        }
        if options.len() >= 2 {
            out.push(QuestionItem {
                question: q.to_owned(),
                multi_select: multi,
                options,
            });
        }
    }
    (!out.is_empty()).then_some(out)
}

fn strip_recommended_tag(raw: &str) -> (String, bool) {
    let mut s = raw.trim().to_owned();
    let mut rec = false;
    for tag in ["(Recommended)", "（Recommended）", "(推荐)", "（推荐）", "[推荐]"] {
        if s.contains(tag) {
            rec = true;
            s = s.replace(tag, "");
        }
    }
    (s.trim().to_owned(), rec)
}

/// Fallback parser for plain-text numbered multiple-choice blocks such as:
///   问题标题？
///   • [1] (Recommended) 选项A
///   • [2] 选项B
fn parse_numbered_fallback(text: &str) -> Option<ParsedQuestionMessage> {
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    let mut first_q_line: Option<usize> = None;
    let mut last_opt_line: usize = 0;
    let mut questions: Vec<QuestionItem> = Vec::new();

    while i < lines.len() {
        let trimmed = lines[i].trim();
        let is_question = !trimmed.is_empty()
            && !is_bracket_option(trimmed)
            && (trimmed.ends_with('？') || trimmed.ends_with('?'));
        if is_question {
            let mut j = i + 1;
            let mut opts: Vec<QuestionOption> = Vec::new();
            while j < lines.len() {
                let candidate = lines[j].trim();
                if candidate.is_empty() {
                    if opts.is_empty() {
                        j += 1;
                        continue;
                    }
                    break;
                }
                if let Some((num, rest)) = parse_bracket_option(candidate) {
                    if num == opts.len() + 1 {
                        let (label, recommended) = strip_recommended_tag(rest);
                        if !label.is_empty() {
                            opts.push(QuestionOption {
                                label,
                                description: None,
                                recommended,
                            });
                            last_opt_line = j;
                            j += 1;
                            continue;
                        }
                    }
                }
                break;
            }
            if opts.len() >= 2 {
                if first_q_line.is_none() {
                    first_q_line = Some(i);
                }
                let q_text = trimmed
                    .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '、' || c == ' ')
                    .trim();
                let multi = q_text.contains("多选");
                questions.push(QuestionItem {
                    question: if q_text.is_empty() { trimmed.to_owned() } else { q_text.to_owned() },
                    multi_select: multi,
                    options: opts,
                });
                i = j;
                continue;
            }
        }
        i += 1;
    }

    let start_line = first_q_line?;
    if questions.is_empty() {
        return None;
    }
    let before = lines[..start_line].join("\n").trim().to_owned();
    let after = if last_opt_line + 1 < lines.len() {
        lines[last_opt_line + 1..].join("\n").trim().to_owned()
    } else {
        String::new()
    };
    Some(ParsedQuestionMessage {
        before,
        questions,
        after,
        streaming_block: false,
    })
}

fn is_bracket_option(line: &str) -> bool {
    parse_bracket_option(line).is_some()
}

fn parse_bracket_option(line: &str) -> Option<(usize, &str)> {
    let s = line
        .trim_start_matches(['•', '-', '*', '·', ' '])
        .trim_start();
    let s = s.strip_prefix('[')?;
    let close = s.find(']')?;
    let num: usize = s[..close].trim().parse().ok()?;
    let rest = s[close + 1..].trim();
    (!rest.is_empty()).then_some((num, rest))
}

fn format_reply_lines(
    questions: &[QuestionItem],
    selections: &[Vec<usize>],
    customs: &[String],
) -> String {
    let mut lines = vec!["已确认以下选项：".to_owned()];
    for (i, q) in questions.iter().enumerate() {
        let mut chosen: Vec<String> = selections
            .get(i)
            .into_iter()
            .flatten()
            .filter_map(|&idx| q.options.get(idx).map(|o| o.label.clone()))
            .collect();
        if let Some(extra) = customs.get(i).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            chosen.push(format!("补充：{extra}"));
        }
        if chosen.is_empty() {
            chosen.push("按默认推荐处理".to_owned());
        }
        lines.push(format!("{}. {} → {}", i + 1, q.question, chosen.join("；")));
    }
    lines.join("\n")
}

impl CodialApp {
    pub(super) fn render_question_card(
        &self,
        a: &Agent,
        linked: bool,
        msg_idx: usize,
        questions: &[QuestionItem],
        resolved: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let draft = a.question_answers.get(&msg_idx);
        let has_any_recommended = questions
            .iter()
            .any(|q| q.options.iter().any(|o| o.recommended));

        if resolved {
            let mut box_el = div()
                .w_full()
                .mt(px(4.0))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .bg(Theme::bg_panel_header())
                .border_1()
                .border_color(Theme::border())
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.0))
                        .text_color(Theme::text_muted())
                        .child(format!("已确认 · {} 项决策", questions.len())),
                );
            if let Some(summary) = draft.and_then(|d| d.submitted.as_ref()) {
                for line in summary.lines().skip(1) {
                    box_el = box_el.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(Theme::text_secondary())
                            .child(line.to_owned()),
                    );
                }
            } else {
                for (qi, q) in questions.iter().enumerate() {
                    box_el = box_el.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(Theme::text_secondary())
                            .child(format!("{}. {}", qi + 1, q.question)),
                    );
                }
            }
            return box_el;
        }

        let mut card = div()
            .w_full()
            .mt(px(4.0))
            .p(px(10.0))
            .rounded(px(7.0))
            .bg(Theme::bg_card())
            .border_1()
            .border_color(Theme::border_strong())
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .pb(px(6.0))
                    .border_b_1()
                    .border_color(Theme::border())
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child(format!("待确认选项 · 共 {} 项", questions.len())),
                    )
                    .when(has_any_recommended && !a.busy, |d| {
                        let qs = questions.to_vec();
                        d.child(
                            div()
                                .id(("q-card-accept-rec-top", msg_idx))
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .text_size(px(11.0))
                                .text_color(Theme::accent_blue())
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.submit_question_card_recommended(linked, msg_idx, &qs, cx);
                                }))
                                .child("全部按推荐"),
                        )
                    }),
            );

        for (qi, q) in questions.iter().enumerate() {
            let selected = draft
                .map(|d| d.effective_indices(qi, q))
                .unwrap_or_else(|| {
                    q.options
                        .iter()
                        .enumerate()
                        .filter_map(|(i, o)| o.recommended.then_some(i))
                        .collect()
                });
            let custom_entity = draft.and_then(|d| d.custom.get(&qi).cloned());

            let mut q_block = div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .when(qi > 0, |d| d.pt(px(6.0)).border_t_1().border_color(Theme::border()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Theme::text_primary())
                                .child(format!("{}. {}", qi + 1, q.question)),
                        )
                        .when(q.multi_select, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .bg(Theme::bg_panel_header())
                                    .text_size(px(10.0))
                                    .text_color(Theme::text_muted())
                                    .child("多选"),
                            )
                        }),
                );

            for (oi, opt) in q.options.iter().enumerate() {
                let is_sel = selected.contains(&oi);
                let q_clone = q.clone();
                let indicator = if q.multi_select {
                    if is_sel {
                        Icon::Checked
                    } else {
                        Icon::Unchecked
                    }
                } else if is_sel {
                    Icon::Dot
                } else {
                    Icon::Circle
                };
                let mut row_el = div()
                    .id(SharedString::from(format!("q-opt-{msg_idx}-{qi}-{oi}")))
                    .w_full()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(if is_sel {
                        Theme::accent_blue()
                    } else {
                        Theme::border()
                    })
                    .bg(if is_sel {
                        Theme::bg_selected()
                    } else {
                        Theme::bg_panel()
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let chat = if linked { &mut s.linked.chat } else { &mut s.agent };
                        let entry = chat.question_answers.entry(msg_idx).or_default();
                        entry.toggle_option(qi, oi, &q_clone);
                        cx.notify();
                    }))
                    .flex()
                    .items_start()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_none()
                            .pt(px(1.0))
                            .text_size(px(11.0))
                            .text_color(if is_sel {
                                Theme::accent_blue()
                            } else {
                                Theme::text_muted()
                            })
                            .child(icon(indicator)),
                    );

                let mut label_col = div().flex_1().min_w_0().flex().flex_col().gap(px(2.0)).child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap(px(5.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(Theme::text_primary())
                                .child(opt.label.clone()),
                        )
                        .when(opt.recommended, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .px(px(4.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .bg(Theme::bg_selected())
                                    .text_size(px(10.0))
                                    .text_color(Theme::accent_blue())
                                    .child("推荐"),
                            )
                        }),
                );
                if let Some(desc) = &opt.description {
                    label_col = label_col.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(Theme::text_muted())
                            .child(desc.clone()),
                    );
                }
                row_el = row_el.child(label_col);
                q_block = q_block.child(row_el);
            }

            if let Some(input) = custom_entity {
                q_block = q_block.child(div().w_full().pt(px(2.0)).child(input));
            } else {
                q_block = q_block.child(
                    div()
                        .id(SharedString::from(format!("q-custom-open-{msg_idx}-{qi}")))
                        .self_start()
                        .px(px(4.0))
                        .py(px(1.0))
                        .cursor_pointer()
                        .text_size(px(10.5))
                        .text_color(Theme::text_muted())
                        .hover(|s| s.text_color(Theme::accent_blue()))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            let input = cx.new(|cx| {
                                Composer::field(String::new(), "输入自定义补充说明…", 28.0, cx)
                            });
                            let chat = if linked { &mut s.linked.chat } else { &mut s.agent };
                            chat.question_answers
                                .entry(msg_idx)
                                .or_default()
                                .custom
                                .insert(qi, input);
                            cx.notify();
                        }))
                        .child(labeled(Icon::Add, "补充说明")),
                );
            }

            card = card.child(q_block);
        }

        let qs_submit = questions.to_vec();
        let qs_rec = questions.to_vec();
        let mut footer = div()
            .pt(px(6.0))
            .border_t_1()
            .border_color(Theme::border())
            .flex()
            .items_center()
            .justify_end()
            .gap(px(6.0));
        if has_any_recommended {
            footer = footer.child(button(
                format!("q-submit-rec-{msg_idx}"),
                "全部按推荐",
                false,
                cx,
                move |s, cx| s.submit_question_card_recommended(linked, msg_idx, &qs_rec, cx),
            ));
        }
        footer = footer.child(button(
            format!("q-submit-{msg_idx}"),
            if a.busy { "等待回复中…" } else { "提交选择" },
            !a.busy,
            cx,
            move |s, cx| s.submit_question_card(linked, msg_idx, &qs_submit, cx),
        ));

        card.child(footer)
    }

    fn submit_question_card(
        &mut self,
        linked: bool,
        msg_idx: usize,
        questions: &[QuestionItem],
        cx: &mut Context<Self>,
    ) {
        if linked {
            return;
        }
        if self.agent.busy || self.agent.loading {
            return;
        }
        let draft = self.agent.question_answers.get(&msg_idx).cloned().unwrap_or_default();
        let selections: Vec<Vec<usize>> = questions
            .iter()
            .enumerate()
            .map(|(qi, q)| draft.effective_indices(qi, q))
            .collect();
        let customs: Vec<String> = (0..questions.len())
            .map(|qi| {
                draft
                    .custom
                    .get(&qi)
                    .map(|e| e.read(cx).text.clone())
                    .unwrap_or_default()
            })
            .collect();
        let reply = format_reply_lines(questions, &selections, &customs);
        self.agent
            .question_answers
            .entry(msg_idx)
            .or_default()
            .submitted = Some(reply.clone());
        self.dispatch_turn(QueuedTurn::plain(reply));
    }

    fn submit_question_card_recommended(
        &mut self,
        linked: bool,
        msg_idx: usize,
        questions: &[QuestionItem],
        cx: &mut Context<Self>,
    ) {
        if linked {
            return;
        }
        if self.agent.busy || self.agent.loading {
            return;
        }
        let selections: Vec<Vec<usize>> = questions
            .iter()
            .map(|q| {
                let rec: Vec<usize> = q
                    .options
                    .iter()
                    .enumerate()
                    .filter_map(|(i, o)| o.recommended.then_some(i))
                    .collect();
                if rec.is_empty() && !q.options.is_empty() {
                    vec![0]
                } else {
                    rec
                }
            })
            .collect();
        let customs = vec![String::new(); questions.len()];
        let reply = format_reply_lines(questions, &selections, &customs);
        let entry = self.agent.question_answers.entry(msg_idx).or_default();
        for (qi, sel) in selections.into_iter().enumerate() {
            entry.selected.insert(qi, sel);
        }
        entry.submitted = Some(reply.clone());
        self.dispatch_turn(QueuedTurn::plain(reply));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_codial_questions_json_block() {
        let msg = "规划前请确认以下两项：\n\n```codial-questions\n{\n  \"questions\": [\n    {\n      \"question\": \"产品形态偏好？\",\n      \"multiSelect\": false,\n      \"options\": [\n        {\"label\": \"Web 后台服务\", \"description\": \"REST API + 前端管理页\", \"recommended\": true},\n        {\"label\": \"纯命令行工具\"}\n      ]\n    },\n    {\n      \"question\": \"通知渠道？\",\n      \"multiSelect\": true,\n      \"options\": [\"站内看板 (Recommended)\", \"飞书机器人\", \"邮件\"]\n    }\n  ]\n}\n```\n\n确认后立即生成 Spec 草稿。";
        let parsed = parse_question_message(msg);
        assert_eq!(parsed.before, "规划前请确认以下两项：");
        assert_eq!(parsed.after, "确认后立即生成 Spec 草稿。");
        assert!(!parsed.streaming_block);
        assert_eq!(parsed.questions.len(), 2);
        assert_eq!(parsed.questions[0].options[0].label, "Web 后台服务");
        assert!(parsed.questions[0].options[0].recommended);
        assert_eq!(
            parsed.questions[0].options[0].description.as_deref(),
            Some("REST API + 前端管理页")
        );
        assert!(parsed.questions[1].multi_select);
        assert_eq!(parsed.questions[1].options[0].label, "站内看板");
        assert!(parsed.questions[1].options[0].recommended);
    }

    #[test]
    fn handles_unclosed_streaming_question_block() {
        let msg = "先确认几个问题：\n```codial-questions\n{\"questions\":[{\"question\":\"正在生成";
        let parsed = parse_question_message(msg);
        assert_eq!(parsed.before, "先确认几个问题：");
        assert!(parsed.streaming_block);
        assert!(parsed.questions.is_empty());
    }

    #[test]
    fn falls_back_to_numbered_bracket_options() {
        let msg = "数据接入方式与首期范围如何确定？\n• [1] (Recommended) 先按统一适配器设计 MVP\n• [2] 全部 4 个平台官方 API 同步接入\n\n目标工具的产品形态偏好是什么？\n• [1] (Recommended) Web 后台服务\n• [2] 桌面客户端";
        let parsed = parse_question_message(msg);
        assert_eq!(parsed.questions.len(), 2);
        assert_eq!(parsed.questions[0].question, "数据接入方式与首期范围如何确定？");
        assert_eq!(parsed.questions[0].options.len(), 2);
        assert!(parsed.questions[0].options[0].recommended);
        assert_eq!(parsed.questions[0].options[0].label, "先按统一适配器设计 MVP");
        assert_eq!(parsed.questions[1].options[1].label, "桌面客户端");
    }
}
