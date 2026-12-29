use crate::ui::components::{Icon, icon};
use crate::{
    theme::Theme,
    ui::selectable::{BlockFormat, selectable_styled_text_with_format},
};
use gpui::{
    Context, ElementId, FontWeight, HighlightStyle, InteractiveElement, ParentElement,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, div, point,
    prelude::FluentBuilder, px,
};
use std::{cell::RefCell, collections::HashMap, ops::Range};

thread_local! {
    static TABLE_SCROLLS: RefCell<HashMap<(usize, usize), ScrollHandle>> =
        RefCell::new(HashMap::new());
}

fn table_scroll_handle(msg_idx: usize, block_idx: usize) -> ScrollHandle {
    TABLE_SCROLLS.with(|map| {
        map.borrow_mut()
            .entry((msg_idx, block_idx))
            .or_insert_with(ScrollHandle::new)
            .clone()
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Heading {
        level: u8,
        text: String,
    },
    CodeBlock {
        lang: String,
        code: String,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Bullet {
        indent: usize,
        text: String,
    },
    Ordered {
        indent: usize,
        num: String,
        text: String,
    },
    Quote {
        text: String,
    },
    Rule,
    Paragraph {
        text: String,
    },
}

fn split_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    let inner = trimmed
        .strip_prefix('|')
        .unwrap_or(trimmed)
        .strip_suffix('|')
        .unwrap_or(trimmed.strip_prefix('|').unwrap_or(trimmed));
    inner.split('|').map(|c| c.trim().to_string()).collect()
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('|') || !trimmed.contains('-') {
        return false;
    }
    let cells = split_table_row(trimmed);
    !cells.is_empty()
        && cells.iter().all(|c| {
            let s = c.trim();
            !s.is_empty() && s.bytes().all(|b| matches!(b, b'-' | b':' | b' ')) && s.contains('-')
        })
}

fn leading_indent(line: &str) -> usize {
    let spaces = line.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
    (spaces / 2).min(4)
}

pub fn parse_markdown_blocks(input: &str) -> Vec<MdBlock> {
    let lines: Vec<&str> = input.lines().collect();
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

    let mut idx = 0;
    while idx < lines.len() {
        let raw_line = lines[idx];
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
            idx += 1;
            continue;
        }
        if in_code {
            code_lines.push(raw_line.to_string());
            idx += 1;
            continue;
        }
        if trimmed.is_empty() {
            flush_para(&mut para_lines, &mut blocks);
            idx += 1;
            continue;
        }
        // GFM Table: header row containing '|' followed by separator row `|---|---|`
        if trimmed.contains('|')
            && idx + 1 < lines.len()
            && is_table_separator(lines[idx + 1])
        {
            flush_para(&mut para_lines, &mut blocks);
            let headers = split_table_row(trimmed);
            idx += 2;
            let mut rows = Vec::new();
            while idx < lines.len() {
                let row_trim = lines[idx].trim();
                if row_trim.is_empty() || !row_trim.contains('|') {
                    break;
                }
                let mut cells = split_table_row(row_trim);
                while cells.len() < headers.len() {
                    cells.push(String::new());
                }
                cells.truncate(headers.len());
                rows.push(cells);
                idx += 1;
            }
            blocks.push(MdBlock::Table { headers, rows });
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Rule);
            idx += 1;
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("#### ") {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Heading {
                level: 4,
                text: h.trim().to_string(),
            });
            idx += 1;
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("### ") {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Heading {
                level: 3,
                text: h.trim().to_string(),
            });
            idx += 1;
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("## ") {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Heading {
                level: 2,
                text: h.trim().to_string(),
            });
            idx += 1;
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("# ") {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Heading {
                level: 1,
                text: h.trim().to_string(),
            });
            idx += 1;
            continue;
        }
        if let Some(q) = trimmed.strip_prefix("> ") {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Quote {
                text: q.trim().to_string(),
            });
            idx += 1;
            continue;
        }
        let indent = leading_indent(raw_line);
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "))
        {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Bullet {
                indent,
                text: item.trim().to_string(),
            });
            idx += 1;
            continue;
        }
        if let Some((num, rest)) = parse_ordered_prefix(trimmed) {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MdBlock::Ordered {
                indent,
                num: num.to_string(),
                text: rest.trim().to_string(),
            });
            idx += 1;
            continue;
        }
        para_lines.push(raw_line.to_string());
        idx += 1;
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

fn selectable_inline_fmt(
    id: String,
    text: &str,
    sep_before: &'static str,
    copy_prefix: impl Into<String>,
) -> gpui::Stateful<gpui::Div> {
    let (plain, styles) = parse_inline_styled(text);
    selectable_styled_text_with_format(
        id,
        plain,
        styles,
        BlockFormat {
            sep_before,
            copy_prefix: copy_prefix.into(),
        },
    )
}

fn estimate_col_width(header: &str, col_idx: usize, rows: &[Vec<String>]) -> f32 {
    let max_chars = rows
        .iter()
        .filter_map(|r| r.get(col_idx))
        .map(|s| s.chars().count())
        .chain(std::iter::once(header.chars().count()))
        .max()
        .unwrap_or(4);
    if max_chars <= 4 {
        44.0
    } else if max_chars <= 10 {
        86.0
    } else if max_chars <= 20 {
        136.0
    } else {
        196.0
    }
}

pub fn render_markdown<T: 'static>(
    msg_idx: usize,
    input: &str,
    cx: &mut Context<T>,
) -> gpui::Div {
    let blocks = parse_markdown_blocks(input);
    let mut root = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .text_size(px(12.5))
        .line_height(px(19.0))
        .text_color(Theme::text_primary());

    for (bi, block) in blocks.into_iter().enumerate() {
        match block {
            MdBlock::Heading { level, text } => {
                let size = match level {
                    1 => 15.0,
                    2 => 13.5,
                    3 => 13.0,
                    _ => 12.5,
                };
                root = root.child(
                    selectable_inline_fmt(format!("md-h-{msg_idx}-{bi}"), &text, "\n\n", "")
                        .pt(px(4.0))
                        .text_size(px(size))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_primary()),
                );
            }
            MdBlock::Table { headers, rows } => {
                let col_widths: Vec<f32> = headers
                    .iter()
                    .enumerate()
                    .map(|(ci, h)| estimate_col_width(h, ci, &rows))
                    .collect();
                let total_w: f32 = col_widths.iter().sum::<f32>().max(260.0);

                let mut head_row = div()
                    .flex()
                    .items_stretch()
                    .bg(Theme::bg_panel_header())
                    .border_b_1()
                    .border_color(Theme::border());
                for (ci, h) in headers.iter().enumerate() {
                    head_row = head_row.child(
                        selectable_inline_fmt(
                            format!("md-th-{msg_idx}-{bi}-{ci}"),
                            h,
                            if ci == 0 { "\n\n" } else { "\t" },
                            "",
                        )
                            .w(px(col_widths[ci]))
                            .flex_none()
                            .px(px(7.0))
                            .py(px(5.0))
                            .when(ci > 0, |d| d.border_l_1().border_color(Theme::border()))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary()),
                    );
                }

                let mut table_inner = div()
                    .w(px(total_w))
                    .flex()
                    .flex_col()
                    .child(head_row);

                for (ri, row) in rows.iter().enumerate() {
                    let mut tr = div()
                        .flex()
                        .items_stretch()
                        .bg(if ri % 2 == 1 {
                            Theme::bg_canvas()
                        } else {
                            Theme::bg_card()
                        })
                        .when(ri + 1 < rows.len(), |d| {
                            d.border_b_1().border_color(Theme::border())
                        });
                    for (ci, cell) in row.iter().enumerate() {
                        tr = tr.child(
                            selectable_inline_fmt(
                                format!("md-td-{msg_idx}-{bi}-{ri}-{ci}"),
                                cell,
                                if ci == 0 { "\n" } else { "\t" },
                                "",
                            )
                                .w(px(col_widths[ci]))
                                .flex_none()
                                .px(px(7.0))
                                .py(px(5.0))
                                .when(ci > 0, |d| d.border_l_1().border_color(Theme::border()))
                                .text_size(px(11.5))
                                .line_height(px(17.0))
                                .text_color(Theme::text_primary()),
                        );
                    }
                    table_inner = table_inner.child(tr);
                }

                let scroll_handle = table_scroll_handle(msg_idx, bi);
                let left_handle = scroll_handle.clone();
                let right_handle = scroll_handle.clone();
                let wheel_handle = scroll_handle.clone();

                root = root.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(Theme::border())
                        .bg(Theme::bg_card())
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
                                        .child(format!("{} 列 · {} 行", headers.len(), rows.len())),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .id(ElementId::Name(SharedString::from(format!(
                                                    "md-tbl-l-{msg_idx}-{bi}"
                                                ))))
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(3.0))
                                                .cursor_pointer()
                                                .text_size(px(11.0))
                                                .text_color(Theme::text_secondary())
                                                .hover(|s| s.bg(Theme::bg_hover()))
                                                .on_click(cx.listener(move |_, _, _, cx| {
                                                    let cur = left_handle.offset();
                                                    let next_x = (f32::from(cur.x) + 140.0).min(0.0);
                                                    left_handle.set_offset(point(px(next_x), cur.y));
                                                    cx.notify();
                                                }))
                                                .child(icon(Icon::Left)),
                                        )
                                        .child(
                                            div()
                                                .id(ElementId::Name(SharedString::from(format!(
                                                    "md-tbl-r-{msg_idx}-{bi}"
                                                ))))
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(3.0))
                                                .cursor_pointer()
                                                .text_size(px(11.0))
                                                .text_color(Theme::text_secondary())
                                                .hover(|s| s.bg(Theme::bg_hover()))
                                                .on_click(cx.listener(move |_, _, _, cx| {
                                                    let cur = right_handle.offset();
                                                    let max_x = f32::from(right_handle.max_offset().x);
                                                    let next_x = (f32::from(cur.x) - 140.0).max(-max_x);
                                                    right_handle.set_offset(point(px(next_x), cur.y));
                                                    cx.notify();
                                                }))
                                                .child(icon(Icon::Right)),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .id(ElementId::Name(SharedString::from(format!(
                                    "md-table-{msg_idx}-{bi}"
                                ))))
                                .w_full()
                                .min_w_0()
                                .overflow_x_scroll()
                                .track_scroll(&scroll_handle)
                                .on_scroll(cx.listener(move |_, ev: &gpui::ScrollEvent, _, cx| {
                                    let delta = ev.delta.pixel_delta(px(24.0));
                                    let dx = if f32::from(delta.x).abs() > 0.1 {
                                        f32::from(delta.x)
                                    } else if ev.modifiers.shift {
                                        f32::from(delta.y)
                                    } else {
                                        0.0
                                    };
                                    if dx.abs() > 0.1 {
                                        let cur = wheel_handle.offset();
                                        let max_x = f32::from(wheel_handle.max_offset().x);
                                        let next_x = (f32::from(cur.x) + dx).clamp(-max_x, 0.0);
                                        wheel_handle.set_offset(point(px(next_x), cur.y));
                                        cx.stop_propagation();
                                        cx.notify();
                                    }
                                }))
                                .child(table_inner),
                        ),
                );
            }
            MdBlock::CodeBlock { lang, code } => {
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
                                ),
                        )
                        .child(
                            selectable_styled_text_with_format(
                                format!("md-code-{msg_idx}-{bi}"),
                                code,
                                Vec::new(),
                                BlockFormat {
                                    sep_before: "\n\n",
                                    copy_prefix: String::new(),
                                },
                            )
                                .p(px(8.0))
                                .text_size(px(11.5))
                                .line_height(px(17.0))
                                .text_color(Theme::text_primary()),
                        ),
                );
            }
            MdBlock::Bullet { indent, text } => {
                let pad_left = 4.0 + indent as f32 * 14.0;
                let bullet = if indent > 0 { "◦" } else { "•" };
                root = root.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(6.0))
                        .pl(px(pad_left))
                        .child(div().text_color(Theme::text_muted()).child(bullet))
                        .child(
                            selectable_inline_fmt(
                                format!("md-li-{msg_idx}-{bi}"),
                                &text,
                                "\n",
                                format!("{}{bullet} ", "  ".repeat(indent)),
                            )
                                .flex_1()
                                .min_w_0(),
                        ),
                );
            }
            MdBlock::Ordered { indent, num, text } => {
                let pad_left = 4.0 + indent as f32 * 14.0;
                root = root.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(6.0))
                        .pl(px(pad_left))
                        .child(
                            div()
                                .text_color(Theme::text_muted())
                                .child(format!("{num}.")),
                        )
                        .child(
                            selectable_inline_fmt(
                                format!("md-ol-{msg_idx}-{bi}"),
                                &text,
                                "\n",
                                format!("{}{num}. ", "  ".repeat(indent)),
                            )
                                .flex_1()
                                .min_w_0(),
                        ),
                );
            }
            MdBlock::Quote { text } => {
                root = root.child(
                    selectable_inline_fmt(format!("md-q-{msg_idx}-{bi}"), &text, "\n", "> ")
                        .pl(px(8.0))
                        .py(px(2.0))
                        .border_l_2()
                        .border_color(Theme::border_strong())
                        .text_color(Theme::text_secondary()),
                );
            }
            MdBlock::Rule => {
                root = root.child(div().h(px(1.0)).w_full().my(px(3.0)).bg(Theme::border()));
            }
            MdBlock::Paragraph { text } => {
                root = root.child(
                    selectable_inline_fmt(format!("md-p-{msg_idx}-{bi}"), &text, "\n\n", "")
                        .min_w_0(),
                );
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
        let md = "# Title\n- item one\n  - nested\n1. first\n```rust\nlet x = 1;\n```\nUse **bold** and `code`";
        let blocks = parse_markdown_blocks(md);
        assert_eq!(blocks.len(), 6);
        assert!(matches!(&blocks[0], MdBlock::Heading { level: 1, text } if text == "Title"));
        assert!(matches!(&blocks[1], MdBlock::Bullet { indent: 0, text } if text == "item one"));
        assert!(matches!(&blocks[2], MdBlock::Bullet { indent: 1, text } if text == "nested"));
        assert!(matches!(&blocks[3], MdBlock::Ordered { num, text, .. } if num == "1" && text == "first"));
        assert!(matches!(&blocks[4], MdBlock::CodeBlock { lang, code } if lang == "rust" && code == "let x = 1;"));
        let (plain, styles) = parse_inline_styled("Use **bold** and `code`");
        assert_eq!(plain, "Use bold and code");
        assert_eq!(styles.len(), 2);
    }

    #[test]
    fn parses_gfm_table_with_inline_formatting() {
        let md = "| # | 模块 | 链路数 |\n|---|---|---|\n| 1 | **认证** (`auth`) | 53 |\n| 2 | **股票** | 47 |";
        let blocks = parse_markdown_blocks(md);
        assert_eq!(blocks.len(), 1);
        match &blocks[0] {
            MdBlock::Table { headers, rows } => {
                assert_eq!(headers, &["#", "模块", "链路数"]);
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[0][1], "**认证** (`auth`)");
                assert_eq!(rows[1][2], "47");
            }
            other => panic!("expected Table, got {other:?}"),
        }
    }
}
