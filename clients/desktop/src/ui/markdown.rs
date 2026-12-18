use crate::theme::Theme;
use gpui::{
    ClipboardItem, Context, ElementId, FontWeight, HighlightStyle, InteractiveElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledText, div, px,
};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Heading { level: u8, text: String },
    CodeBlock { lang: String, code: String },
    Bullet { text: String },
    Ordered { num: String, text: String },
    Quote { text: String },
    Rule,
    Paragraph { text: String },
}

pub fn parse_markdown_blocks(input: &str) -> Vec<MdBlock> {
    let mut blocks = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_lines: Vec<String> = Vec::new();
    let mut para_lines: Vec<String> = Vec::new();

    let flush_para = |para: &mut Vec<String>, out: &mut Vec<MdBlock>| {
        if !para.is_empty() {
            out.push(MdBlock::Paragraph {
                text: para.join("\n"),
            });
            para.clear();
        }
    };

    for raw_line in input.lines() {
        let trimmed = raw_line.trim();
        if let Some(rest) = trimmed.strip_prefix("```") {
            if in_code {
                blocks.push(MdBlock::CodeBlock {
                    lang: std::mem::take(&mut code_lang),
                    code: code_lines.join("\n"),
                });
                code_lines.clear();
                in_code = false;
            } else {
                flush_para(&mut para_lines, &mut blocks);
                in_code = true;
                code_lang = rest.trim().to_string();
            }
            continue;
        }
        if in_code {
            code_lines.push(raw_line.to_string());
            continue;
        }
        if trimmed.is_empty() {
            flush_para(&mut para_lines, &mut blocks);
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Rule);
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("### ") {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Heading {
                level: 3,
                text: h.trim().to_string(),
            });
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("## ") {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Heading {
                level: 2,
                text: h.trim().to_string(),
            });
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("# ") {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Heading {
                level: 1,
                text: h.trim().to_string(),
            });
            continue;
        }
        if let Some(q) = trimmed.strip_prefix("> ") {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Quote {
                text: q.trim().to_string(),
            });
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "))
        {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Bullet {
                text: item.trim().to_string(),
            });
            continue;
        }
        if let Some((num, rest)) = parse_ordered_prefix(trimmed) {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Ordered {
                num: num.to_string(),
                text: rest.trim().to_string(),
            });
            continue;
        }
        para_lines.push(raw_line.to_string());
    }

    if in_code {
        blocks.push(MdBlock::CodeBlock {
            lang: code_lang,
            code: code_lines.join("\n"),
        });
    }
    flush_para(&mut para_lines, &mut blocks);
    blocks
}

fn parse_ordered_prefix(s: &str) -> Option<(&str, &str)> {
    let dot = s.find(". ")?;
    let prefix = &s[..dot];
    if !prefix.is_empty() && prefix.bytes().all(|b| b.is_ascii_digit()) {
        Some((prefix, &s[dot + 2..]))
    } else {
        None
    }
}

/// Parse lightweight inline markdown (`**bold**`, `` `code` ``, `[label](url)`)
/// into plain display text plus byte-range highlight styles for GPUI `StyledText`.
pub fn parse_inline_styled(input: &str) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
    let mut out = String::with_capacity(input.len());
    let mut styles: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        // Inline code: `...`
        if bytes[i] == b'`' {
            if let Some(end_rel) = input[i + 1..].find('`') {
                let start = out.len();
                out.push_str(&input[i + 1..i + 1 + end_rel]);
                let end = out.len();
                if end > start {
                    let mut bg = Theme::accent_blue();
                    bg.a = if Theme::dark() { 0.18 } else { 0.10 };
                    styles.push((
                        start..end,
                        HighlightStyle {
                            color: Some(Theme::accent_blue().into()),
                            background_color: Some(bg.into()),
                            ..Default::default()
                        },
                    ));
                }
                i = i + 1 + end_rel + 1;
                continue;
            }
        }

        // Bold: **...**
        if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            if let Some(end_rel) = input[i + 2..].find("**") {
                let start = out.len();
                out.push_str(&input[i + 2..i + 2 + end_rel]);
                let end = out.len();
                if end > start {
                    styles.push((
                        start..end,
                        HighlightStyle {
                            font_weight: Some(FontWeight::SEMIBOLD),
                            ..Default::default()
                        },
                    ));
                }
                i = i + 2 + end_rel + 2;
                continue;
            }
        }

        // Markdown link: [label](url) -> render highlighted label
        if bytes[i] == b'[' {
            if let Some(close_bracket) = input[i + 1..].find("](") {
                let after_mid = i + 1 + close_bracket + 2;
                if let Some(close_paren) = input[after_mid..].find(')') {
                    let start = out.len();
                    out.push_str(&input[i + 1..i + 1 + close_bracket]);
                    let end = out.len();
                    if end > start {
                        styles.push((
                            start..end,
                            HighlightStyle {
                                color: Some(Theme::accent_blue().into()),
                                ..Default::default()
                            },
                        ));
                    }
                    i = after_mid + close_paren + 1;
                    continue;
                }
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    (out, styles)
}

fn inline_element(text: &str) -> StyledText {
    let (plain, styles) = parse_inline_styled(text);
    if styles.is_empty() {
        StyledText::new(plain)
    } else {
        StyledText::new(plain).with_highlights(styles)
    }
}

pub fn render_markdown<T: 'static>(
    msg_idx: usize,
    input: &str,
    cx: &mut Context<T>,
) -> gpui::Div {
    let blocks = parse_markdown_blocks(input);
    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .text_size(px(12.5))
        .line_height(px(19.0))
        .text_color(Theme::text_primary());

    for (bi, block) in blocks.into_iter().enumerate() {
        match block {
            MdBlock::Heading { level, text } => {
                let size = match level {
                    1 => 15.0,
                    2 => 13.5,
                    _ => 12.5,
                };
                root = root.child(
                    div()
                        .pt(px(3.0))
                        .text_size(px(size))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_primary())
                        .child(inline_element(&text)),
                );
            }
            MdBlock::CodeBlock { lang, code } => {
                let copy_code = code.clone();
                let header_lang = if lang.is_empty() {
                    "code".to_string()
                } else {
                    lang
                };
                root = root.child(
                    div()
                        .flex()
                        .flex_col()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(Theme::border())
                        .bg(Theme::bg_canvas())
                        .overflow_hidden()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(8.0))
                                .py(px(3.0))
                                .bg(Theme::bg_panel_header())
                                .border_b_1()
                                .border_color(Theme::border())
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(Theme::text_muted())
                                        .child(SharedString::from(header_lang)),
                                )
                                .child(
                                    div()
                                        .id(ElementId::Name(SharedString::from(format!(
                                            "md-copy-{msg_idx}-{bi}"
                                        ))))
                                        .px(px(5.0))
                                        .py(px(1.0))
                                        .rounded(px(3.0))
                                        .cursor_pointer()
                                        .text_size(px(10.0))
                                        .text_color(Theme::text_secondary())
                                        .hover(|s| {
                                            s.bg(Theme::bg_hover())
                                                .text_color(Theme::text_primary())
                                        })
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                copy_code.clone(),
                                            ));
                                        }))
                                        .child("复制"),
                                ),
                        )
                        .child(
                            div()
                                .p(px(8.0))
                                .text_size(px(11.5))
                                .line_height(px(17.0))
                                .text_color(Theme::text_primary())
                                .child(SharedString::from(code)),
                        ),
                );
            }
            MdBlock::Bullet { text } => {
                root = root.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(6.0))
                        .pl(px(4.0))
                        .child(div().text_color(Theme::text_muted()).child("•"))
                        .child(div().flex_1().min_w_0().child(inline_element(&text))),
                );
            }
            MdBlock::Ordered { num, text } => {
                root = root.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(6.0))
                        .pl(px(4.0))
                        .child(
                            div()
                                .text_color(Theme::text_muted())
                                .child(format!("{num}.")),
                        )
                        .child(div().flex_1().min_w_0().child(inline_element(&text))),
                );
            }
            MdBlock::Quote { text } => {
                root = root.child(
                    div()
                        .pl(px(8.0))
                        .py(px(2.0))
                        .border_l_2()
                        .border_color(Theme::border_strong())
                        .text_color(Theme::text_secondary())
                        .child(inline_element(&text)),
                );
            }
            MdBlock::Rule => {
                root = root.child(div().h(px(1.0)).w_full().my(px(2.0)).bg(Theme::border()));
            }
            MdBlock::Paragraph { text } => {
                root = root.child(div().min_w_0().child(inline_element(&text)));
            }
        }
    }

    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_lists_fences_and_inline_styles() {
        let md = "# Title\n- item one\n1. first\n```rust\nlet x = 1;\n```\nUse **bold** and `code`";
        let blocks = parse_markdown_blocks(md);
        assert_eq!(blocks.len(), 5);
        assert!(matches!(&blocks[0], MdBlock::Heading { level: 1, text } if text == "Title"));
        assert!(matches!(&blocks[1], MdBlock::Bullet { text } if text == "item one"));
        assert!(matches!(&blocks[2], MdBlock::Ordered { num, text } if num == "1" && text == "first"));
        assert!(matches!(&blocks[3], MdBlock::CodeBlock { lang, code } if lang == "rust" && code == "let x = 1;"));
        let (plain, styles) = parse_inline_styled("Use **bold** and `code`");
        assert_eq!(plain, "Use bold and code");
        assert_eq!(styles.len(), 2);
    }
}
