//! Markdown section selection, structured Spec parsing, and bounded review of changed lines.

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ui::app) struct StructuredDoc {
    pub preamble: String,
    pub sections: Vec<StructuredSection>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ui::app) struct StructuredSection {
    pub title: String,
    pub intro: String,
    pub items: Vec<StructuredItem>,
    pub checklist: Vec<(bool, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ui::app) struct StructuredItem {
    pub tag: String,
    pub summary: String,
    pub detail: String,
}

fn strip_summary_prefix(s: &str) -> &str {
    let trimmed = s.trim();
    for prefix in ["概括：", "概括:", "摘要：", "摘要:", "Summary:", "Summary："] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return rest.trim();
        }
    }
    trimmed
}

fn split_inline_tag_summary(heading: &str) -> Option<(String, String)> {
    for sep in ["：", ": ", "｜", " | "] {
        if let Some((left, right)) = heading.split_once(sep) {
            let l = left.trim();
            let r = right.trim();
            if !l.is_empty() && !r.is_empty() {
                return Some((l.to_owned(), r.to_owned()));
            }
        }
    }
    None
}

fn fallback_summary(detail: &str) -> String {
    let mut fence: Option<&str> = None;
    for line in detail.lines() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            let marker = &t[..3];
            if fence == Some(marker) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(marker);
            }
            continue;
        }
        if fence.is_some() || t.is_empty() {
            continue;
        }
        let cleaned = t
            .trim_start_matches(['-', '*', '+', '>', '#'])
            .trim()
            .trim_start_matches("[ ]")
            .trim_start_matches("[x]")
            .trim_start_matches("[X]")
            .trim()
            .replace("**", "")
            .replace('`', "");
        if !cleaned.is_empty() {
            let mut chars = cleaned.chars();
            let preview: String = chars.by_ref().take(60).collect();
            return if chars.next().is_some() {
                format!("{preview}…")
            } else {
                preview
            };
        }
    }
    String::new()
}

fn extract_checklist(text: &str) -> Vec<(bool, String)> {
    let mut out = Vec::new();
    let mut fence: Option<&str> = None;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            let marker = &t[..3];
            if fence == Some(marker) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(marker);
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        if let Some(rest) = t.strip_prefix("- [ ] ").or_else(|| t.strip_prefix("* [ ] ")) {
            out.push((false, rest.trim().to_owned()));
        } else if let Some(rest) = t
            .strip_prefix("- [x] ")
            .or_else(|| t.strip_prefix("- [X] "))
            .or_else(|| t.strip_prefix("* [x] "))
            .or_else(|| t.strip_prefix("* [X] "))
        {
            out.push((true, rest.trim().to_owned()));
        }
    }
    out
}

fn parse_item(heading: &str, body: &str) -> StructuredItem {
    let heading = heading.trim();
    let lines: Vec<&str> = body.lines().collect();
    let mut idx = 0;
    while idx < lines.len() && lines[idx].trim().is_empty() {
        idx += 1;
    }

    // Strategy 1: leading blockquote `> ...` immediately under `###`
    if idx < lines.len() && lines[idx].trim_start().starts_with('>') {
        let mut quote_parts = Vec::new();
        while idx < lines.len() {
            let t = lines[idx].trim_start();
            if let Some(rest) = t.strip_prefix('>') {
                let piece = rest.trim();
                if !piece.is_empty() {
                    quote_parts.push(piece);
                }
                idx += 1;
            } else {
                break;
            }
        }
        let summary = strip_summary_prefix(&quote_parts.join(" ")).to_owned();
        let detail = lines[idx..].join("\n").trim().to_owned();
        let (tag, final_summary) = if summary.is_empty() {
            split_inline_tag_summary(heading)
                .unwrap_or_else(|| (heading.to_owned(), fallback_summary(&detail)))
        } else {
            (heading.to_owned(), summary)
        };
        return StructuredItem {
            tag,
            summary: final_summary,
            detail,
        };
    }

    let detail = body.trim().to_owned();
    // Strategy 2: inline separator `### 标签：一句话概括`
    if let Some((tag, summary)) = split_inline_tag_summary(heading) {
        return StructuredItem {
            tag,
            summary,
            detail,
        };
    }

    // Strategy 3: fallback to first non-empty detail line
    StructuredItem {
        tag: heading.to_owned(),
        summary: fallback_summary(&detail),
        detail,
    }
}

fn parse_section(title: &str, body: &str) -> StructuredSection {
    let mut sub_headings = Vec::new();
    let mut offset = 0;
    let mut fence: Option<&str> = None;
    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = &trimmed[..3];
            if fence == Some(marker) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(marker);
            }
        } else if fence.is_none() && trimmed.starts_with("### ") {
            let heading_text = trimmed.trim_start_matches("### ").trim();
            sub_headings.push((offset, offset + line.len(), heading_text));
        }
        offset += line.len();
    }

    let intro = if let Some((first_start, _, _)) = sub_headings.first() {
        body[..*first_start].trim().to_owned()
    } else {
        body.trim().to_owned()
    };

    let items: Vec<StructuredItem> = sub_headings
        .iter()
        .enumerate()
        .map(|(i, (_, body_start, heading))| {
            let end = sub_headings.get(i + 1).map_or(body.len(), |x| x.0);
            parse_item(heading, &body[*body_start..end])
        })
        .collect();

    let checklist = if items.is_empty() {
        extract_checklist(&intro)
    } else {
        Vec::new()
    };

    StructuredSection {
        title: title.trim().to_owned(),
        intro,
        items,
        checklist,
    }
}

/// Parses a Spec Markdown document into `##` primary sections and `###` secondary items
/// (with `tag + summary + detail`), ignoring headings inside fenced code blocks.
pub(in crate::ui::app) fn parse_structured(body: &str) -> StructuredDoc {
    let mut headings = Vec::new();
    let mut offset = 0;
    let mut fence: Option<&str> = None;
    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = &trimmed[..3];
            if fence == Some(marker) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(marker);
            }
        } else if fence.is_none() && trimmed.starts_with("## ") {
            let title = trimmed.trim_start_matches("## ").trim();
            headings.push((offset, offset + line.len(), title));
        }
        offset += line.len();
    }

    let preamble = if let Some((first_start, _, _)) = headings.first() {
        body[..*first_start].trim().to_owned()
    } else {
        body.trim().to_owned()
    };

    let sections = headings
        .iter()
        .enumerate()
        .map(|(i, (_, body_start, title))| {
            let end = headings.get(i + 1).map_or(body.len(), |x| x.0);
            parse_section(title, &body[*body_start..end])
        })
        .collect();

    StructuredDoc { preamble, sections }
}

pub(in crate::ui::app) fn sections(body: &str) -> Vec<(&str, &str)> {
    let mut headings = Vec::new();
    let mut offset = 0;
    let mut fence = None;
    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = &trimmed[..3];
            if fence == Some(marker) {
                fence = None
            } else if fence.is_none() {
                fence = Some(marker)
            }
        } else if fence.is_none() && trimmed.starts_with("## ") {
            headings.push((offset, trimmed.trim()))
        }
        offset += line.len()
    }
    headings
        .iter()
        .enumerate()
        .map(|(i, (start, title))| {
            (
                *title,
                &body[*start..headings.get(i + 1).map_or(body.len(), |x| x.0)],
            )
        })
        .collect()
}

pub(in crate::ui::app) fn changes<'a>(before: &'a str, after: &'a str) -> (&'a str, &'a str) {
    let prefix = before
        .split_inclusive('\n')
        .zip(after.split_inclusive('\n'))
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum::<usize>();
    let (a, b) = (&before[prefix..], &after[prefix..]);
    let suffix = a
        .split_inclusive('\n')
        .rev()
        .zip(b.split_inclusive('\n').rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum::<usize>();
    (&a[..a.len() - suffix], &b[..b.len() - suffix])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sections_ignore_examples() {
        let doc = "## 需求\n```md\n## 示例\n```\n## 验证\n内容";
        let sections = sections(doc);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[1].1, "## 验证\n内容");
        assert_eq!(
            changes("首行\n旧\n末尾", "首行\n新\n末尾"),
            ("旧\n", "新\n")
        );
    }

    #[test]
    fn structured_parser_supports_quote_inline_fallback_and_checklist() {
        let doc = "\
# 标题

## 背景与现状

### 前端
> 概括：交互体验幂等性优化

详细说明前端重复提交问题。

### 中台：接口防重校验

中台幂等 key 方案。

### 执行侧
执行侧兜底正文第一句。

## 任务清单
- [x] T1 [AC1] [N1] 前端防抖
- [ ] T2 [AC2] [N1] 中台校验
";
        let parsed = parse_structured(doc);
        assert_eq!(parsed.preamble, "# 标题");
        assert_eq!(parsed.sections.len(), 2);

        let bg = &parsed.sections[0];
        assert_eq!(bg.title, "背景与现状");
        assert_eq!(bg.items.len(), 3);
        assert_eq!(bg.items[0].tag, "前端");
        assert_eq!(bg.items[0].summary, "交互体验幂等性优化");
        assert_eq!(bg.items[0].detail, "详细说明前端重复提交问题。");

        assert_eq!(bg.items[1].tag, "中台");
        assert_eq!(bg.items[1].summary, "接口防重校验");
        assert_eq!(bg.items[1].detail, "中台幂等 key 方案。");

        assert_eq!(bg.items[2].tag, "执行侧");
        assert_eq!(bg.items[2].summary, "执行侧兜底正文第一句。");

        let tasks = &parsed.sections[1];
        assert_eq!(tasks.checklist.len(), 2);
        assert!(tasks.checklist[0].0);
        assert!(!tasks.checklist[1].0);
    }
}
