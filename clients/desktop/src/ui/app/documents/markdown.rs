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
    pub entries: Vec<SpecLineEntry>,
    pub checklist: Vec<(bool, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ui::app) struct StructuredItem {
    pub tag: String,
    pub summary: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ui::app) struct SpecLineEntry {
    pub kind: &'static str, // "FR" | "AC" | "T" | "V" | "CH"
    pub id: String,
    pub checked: Option<bool>,
    pub refs: Vec<String>,
    pub spec_ref: Option<String>,
    pub source_tag: Option<String>,
    pub project_id: Option<String>,
    pub file: Option<String>,
    pub case: Option<String>,
    pub summary: String,
    pub detail: String,
    pub cmd: Option<String>,
    pub result: Option<String>,
    pub status: &'static str, // "pass" | "fail" | "pending"
}

fn numbered(id: &str, prefix: &str) -> bool {
    id.strip_prefix(prefix)
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn classify_entry_id(id: &str) -> Option<&'static str> {
    if numbered(id, "FR") {
        Some("FR")
    } else if numbered(id, "AC") {
        Some("AC")
    } else if numbered(id, "T") {
        Some("T")
    } else if ["V", "TC", "TEST"].iter().any(|p| numbered(id, p)) {
        Some("V")
    } else if numbered(id, "CH") {
        Some("CH")
    } else {
        None
    }
}

fn parse_spec_list_header(line: &str) -> Option<(Option<bool>, &'static str, String, String)> {
    let trimmed = line.trim();
    let rest = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))?;
    let (checked, content) = if let Some(r) = rest.strip_prefix("[ ] ") {
        (Some(false), r.trim())
    } else if let Some(r) = rest
        .strip_prefix("[x] ")
        .or_else(|| rest.strip_prefix("[X] "))
    {
        (Some(true), r.trim())
    } else {
        (None, rest.trim())
    };
    let (id, text) = content.split_once(' ')?;
    let kind = classify_entry_id(id)?;
    Some((checked, kind, id.to_owned(), text.trim().to_owned()))
}

fn parse_entry_body(
    kind: &'static str,
    raw: &str,
) -> (
    Vec<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
) {
    let mut refs = Vec::new();
    let mut spec_ref = None;
    let mut source_tag = None;
    let mut project_id = None;
    let mut file = None;
    let mut case = None;

    let mut s = raw.trim();
    // Parse leading `[...]` bracket tags
    loop {
        if let Some(rest) = s.strip_prefix('[') {
            if let Some((inside, after)) = rest.split_once(']') {
                if !after.starts_with('(') {
                    let tag = inside.trim();
                    if let Some(sid) = tag
                        .strip_prefix("spec:")
                        .or_else(|| tag.strip_prefix("SPEC:"))
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                    {
                        spec_ref = Some(sid.to_owned());
                    } else if ["FR", "AC", "T", "N"].iter().any(|p| numbered(tag, p)) {
                        refs.push(tag.to_owned());
                    } else if kind == "CH" && !tag.is_empty() && !tag.contains(char::is_whitespace) {
                        source_tag = Some(tag.to_owned());
                    } else if kind == "V"
                        && project_id.is_none()
                        && !tag.is_empty()
                        && !tag.contains(char::is_whitespace)
                    {
                        project_id = Some(tag.to_owned());
                    }
                    s = after.trim();
                    continue;
                }
            }
        }
        break;
    }

    // For V* entries, extract leading backtick path `` `path/to/file#case` ``
    if kind == "V" {
        if let Some(rest) = s.strip_prefix('`') {
            if let Some((raw_path, after)) = rest.split_once('`') {
                let p = raw_path.trim();
                if !p.is_empty() {
                    if let Some((fp, cs)) = p.split_once('#') {
                        if !fp.trim().is_empty() {
                            file = Some(fp.trim().to_owned());
                        }
                        if !cs.trim().is_empty() {
                            case = Some(cs.trim().to_owned());
                        }
                    } else {
                        file = Some(p.to_owned());
                    }
                }
                s = after.trim();
            }
        }
        s = s.trim_start_matches(['—', '-', '·', ':', '：']).trim();
    }

    // Also collect any trailing inline `[FR1]` / `[AC1]` / `[N1]` references
    for part in s.split('[').skip(1) {
        if let Some((inside, tail)) = part.split_once(']') {
            if !tail.starts_with('(') && ["FR", "AC", "T", "N"].iter().any(|p| numbered(inside, p)) {
                let tag = inside.to_owned();
                if !refs.contains(&tag) {
                    refs.push(tag);
                }
            }
        }
    }

    (
        refs,
        spec_ref,
        source_tag,
        project_id,
        file,
        case,
        s.to_owned(),
    )
}

fn parse_subline_kv<'a>(line: &'a str, keys: &[&str]) -> Option<&'a str> {
    let s = line
        .trim()
        .strip_prefix("- ")
        .or_else(|| line.trim().strip_prefix("* "))
        .unwrap_or(line.trim())
        .trim();
    for k in keys {
        if let Some(rest) = s.strip_prefix(k) {
            let v = rest.trim();
            if !v.is_empty() {
                return Some(v.trim_matches('`'));
            }
        }
    }
    None
}

fn infer_test_status(checked: Option<bool>, result: Option<&str>) -> &'static str {
    if let Some(r) = result {
        let up = r.trim().to_ascii_uppercase();
        if up.starts_with("FAIL") || r.trim().starts_with("失败") || up.starts_with("ERROR") {
            return "fail";
        }
        if up.starts_with("PASS") || r.trim().starts_with("通过") || up.starts_with("OK") {
            return "pass";
        }
    }
    if checked == Some(true) {
        "pass"
    } else {
        "pending"
    }
}

impl SpecLineEntry {
    pub(in crate::ui::app) fn has_detail(&self) -> bool {
        !self.detail.trim().is_empty()
            || !self.refs.is_empty()
            || self.file.is_some()
            || self.cmd.is_some()
            || self.result.is_some()
    }
}

/// Strips inline Markdown emphasis/code markers (`**`, `__`, `` ` ``) for clean 1-line titles.
pub(in crate::ui::app) fn clean_inline_markdown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.trim().chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
            }
            '_' if chars.peek() == Some(&'_') => {
                chars.next();
            }
            '`' => {}
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Maps a primary section title to a compact short prefix (matching FR/AC/T/V style).
pub(in crate::ui::app) fn section_prefix(title: &str) -> &'static str {
    let t = title.trim();
    if t.contains("非目标") {
        "NG"
    } else if t.contains("定位") {
        "OV"
    } else if t.contains("变更") {
        "CH"
    } else if t.contains("背景") {
        "BG"
    } else if t.contains("目标") {
        "G"
    } else if t.contains("范围") {
        "SC"
    } else if t.contains("约束") || t.contains("边界") {
        "CS"
    } else if t.contains("风险") || t.contains("假设") {
        "RK"
    } else if t.contains("设计") {
        "D"
    } else if t.contains("改造") || t.contains("方案") {
        "P"
    } else if t.contains("架构") || t.contains("结构") {
        "ST"
    } else if t.contains("契约") || t.contains("依赖") || t.contains("接口") || t.to_ascii_uppercase().contains("API") {
        "CT"
    } else if t.contains("数据") || t.contains("模型") {
        "DM"
    } else if t.contains("安全") || t.contains("脱敏") {
        "SEC"
    } else if t.contains("职责") {
        "R"
    } else if t.contains("流程") || t.contains("链路") {
        "FL"
    } else if t.contains("协作") {
        "CO"
    } else if t.contains("决策") || t.contains("演进") || t.contains("历史") {
        "AD"
    } else if t.contains("注意") || t.contains("待确认") {
        "NT"
    } else if t.contains("需求") {
        "FR"
    } else if t.contains("验收") {
        "AC"
    } else if t.contains("任务") {
        "T"
    } else if t.contains("测试") || t.contains("验证") {
        "V"
    } else {
        "S"
    }
}

fn split_bold_title_and_detail(text: &str) -> Option<(String, String)> {
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix("**")?;
    let (bold, after) = rest.split_once("**")?;
    let title = bold.trim();
    if title.is_empty() {
        return None;
    }
    let body = after
        .trim()
        .trim_start_matches(['：', ':', '—', '-'])
        .trim();
    if body.is_empty() {
        return None;
    }
    Some((title.to_owned(), body.to_owned()))
}

fn split_inline_entry_title(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    // 1. Leading bold title: `**标题**：详细说明`
    if let Some((title, detail)) = split_bold_title_and_detail(trimmed) {
        return (title, detail);
    }
    // 2. Short colon prefix: `标题：详细说明` (avoid splitting inside backticks or URLs)
    for sep in ["：", ": "] {
        if let Some((left, right)) = trimmed.split_once(sep) {
            let l = left.trim();
            let r = right.trim();
            let l_chars = l.chars().count();
            if !l.is_empty()
                && !r.is_empty()
                && l_chars <= 26
                && !l.contains('`')
                && !l.contains("http")
            {
                return (l.to_owned(), r.to_owned());
            }
        }
    }
    // 3. Long single-line legacy entry: concise title + full text as collapsible detail
    let char_count = trimmed.chars().count();
    if char_count > 38 {
        let mut cut = None;
        for (idx, (byte_i, ch)) in trimmed.char_indices().enumerate() {
            if idx >= 12 && idx <= 36 && matches!(ch, '。' | '；' | '，' | '（' | '(') {
                cut = Some(byte_i);
                break;
            }
        }
        let title = if let Some(byte_i) = cut {
            trimmed[..byte_i].trim().to_owned()
        } else {
            let prefix: String = trimmed.chars().take(34).collect();
            format!("{}…", prefix.trim_end())
        };
        return (title, trimmed.to_owned());
    }
    (trimmed.to_owned(), String::new())
}

fn strip_indent(line: &str, base_indent: usize) -> &str {
    let strip = base_indent.saturating_add(2);
    let mut removed = 0;
    let mut byte_idx = 0;
    for (i, ch) in line.char_indices() {
        if removed >= strip || ch != ' ' {
            byte_idx = i;
            break;
        }
        removed += 1;
        byte_idx = i + ch.len_utf8();
    }
    &line[byte_idx..]
}

fn extract_spec_entries(text: &str) -> (Vec<SpecLineEntry>, String) {
    let mut entries: Vec<SpecLineEntry> = Vec::new();
    let mut detail_bufs: Vec<Vec<String>> = Vec::new();
    let mut leftover_lines: Vec<&str> = Vec::new();
    let mut fence: Option<&str> = None;
    let mut active_indent: Option<usize> = None;

    for line in text.lines() {
        let s = line.trim_start();
        if s.starts_with("```") || s.starts_with("~~~") {
            let marker = &s[..3];
            if fence == Some(marker) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(marker);
            }
            active_indent = None;
            leftover_lines.push(line);
            continue;
        }
        if fence.is_some() {
            leftover_lines.push(line);
            continue;
        }
        let indent = line.len() - s.len();
        if let Some(base) = active_indent {
            if !s.is_empty() && indent > base {
                if let Some(last) = entries.last_mut() {
                    if last.cmd.is_none() {
                        if let Some(v) = parse_subline_kv(s, &["cmd:", "command:", "命令:", "命令："]) {
                            last.cmd = Some(v.to_owned());
                            continue;
                        }
                    }
                    if last.result.is_none() {
                        if let Some(v) = parse_subline_kv(s, &["result:", "结果:", "结果："]) {
                            last.result = Some(v.to_owned());
                            last.status = infer_test_status(last.checked, last.result.as_deref());
                            continue;
                        }
                    }
                    if let Some(buf) = detail_bufs.last_mut() {
                        buf.push(strip_indent(line, base).to_owned());
                    }
                    continue;
                }
            }
        }
        if let Some((checked, kind, id, raw_text)) = parse_spec_list_header(line) {
            let (refs, spec_ref, source_tag, project_id, file, case, summary) =
                parse_entry_body(kind, &raw_text);
            let status = if kind == "V" {
                infer_test_status(checked, None)
            } else if checked == Some(true) {
                "pass"
            } else {
                "pending"
            };
            active_indent = Some(indent);
            entries.push(SpecLineEntry {
                kind,
                id,
                checked,
                refs,
                spec_ref,
                source_tag,
                project_id,
                file,
                case,
                summary,
                detail: String::new(),
                cmd: None,
                result: None,
                status,
            });
            detail_bufs.push(Vec::new());
        } else {
            if !s.is_empty() {
                active_indent = None;
            }
            leftover_lines.push(line);
        }
    }

    for (entry, buf) in entries.iter_mut().zip(detail_bufs.into_iter()) {
        let explicit_detail = buf.join("\n").trim().to_owned();
        if !explicit_detail.is_empty() {
            let clean_title = entry
                .summary
                .trim()
                .strip_prefix("**")
                .and_then(|s| s.strip_suffix("**"))
                .map(|s| s.trim().to_owned())
                .unwrap_or_else(|| entry.summary.trim().to_owned());
            entry.summary = clean_title;
            entry.detail = explicit_detail;
        } else {
            let (title, detail) = split_inline_entry_title(&entry.summary);
            entry.summary = title;
            entry.detail = detail;
        }
    }

    (entries, leftover_lines.join("\n").trim().to_owned())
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

    // Collect any leading blockquote (`> 概括：...`) into detail so collapsed items stay strictly 1-line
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
    let quote_text = strip_summary_prefix(&quote_parts.join(" ")).to_owned();
    let rest_body = lines[idx..].join("\n").trim().to_owned();
    let detail = match (quote_text.is_empty(), rest_body.is_empty()) {
        (true, true) => String::new(),
        (false, true) => quote_text,
        (true, false) => rest_body,
        (false, false) => format!("{quote_text}\n\n{rest_body}"),
    };

    // Split `### 短标签：一句话标题` so `tag` renders like `FR1` and `summary` is the 1-line title
    if let Some((tag, summary)) = split_inline_tag_summary(heading) {
        if tag.chars().count() <= 16 {
            return StructuredItem {
                tag,
                summary,
                detail,
            };
        }
    }

    StructuredItem {
        tag: heading.to_owned(),
        summary: String::new(),
        detail,
    }
}

fn strip_list_marker(line: &str) -> Option<&str> {
    let s = line.trim_start();
    if let Some(rest) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")) {
        return Some(rest.trim());
    }
    let digit_len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len > 0 {
        let after = &s[digit_len..];
        if let Some(rest) = after.strip_prefix(". ").or_else(|| after.strip_prefix(") ")) {
            return Some(rest.trim());
        }
    }
    None
}

fn extract_titled_list_items(text: &str) -> (Vec<StructuredItem>, String) {
    let mut items: Vec<StructuredItem> = Vec::new();
    let mut intro_lines: Vec<&str> = Vec::new();
    let mut fence: Option<&str> = None;
    let mut active_indent: Option<usize> = None;

    for line in text.lines() {
        let s = line.trim_start();
        if s.starts_with("```") || s.starts_with("~~~") {
            let marker = &s[..3];
            if fence == Some(marker) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(marker);
            }
            active_indent = None;
            if let Some(last) = items.last_mut() {
                if !last.detail.is_empty() {
                    last.detail.push('\n');
                }
                last.detail.push_str(line);
            } else {
                intro_lines.push(line);
            }
            continue;
        }
        if fence.is_some() {
            if let Some(last) = items.last_mut() {
                if !last.detail.is_empty() {
                    last.detail.push('\n');
                }
                last.detail.push_str(line);
            } else {
                intro_lines.push(line);
            }
            continue;
        }
        let indent = line.len() - s.len();
        if let Some(base) = active_indent {
            if !s.is_empty() && indent > base {
                if let Some(last) = items.last_mut() {
                    if !last.detail.is_empty() {
                        last.detail.push('\n');
                    }
                    last.detail.push_str(strip_indent(line, base));
                    continue;
                }
            }
        }
        if indent == 0 {
            if let Some(content) = strip_list_marker(line) {
                let parsed = split_bold_title_and_detail(content).or_else(|| {
                    split_inline_tag_summary(content)
                        .filter(|(t, _)| t.chars().count() <= 20 && !t.contains('`'))
                });
                if let Some((title, detail)) = parsed {
                    active_indent = Some(0);
                    items.push(StructuredItem {
                        tag: title,
                        summary: String::new(),
                        detail,
                    });
                    continue;
                }
            }
        }
        if !s.is_empty() {
            active_indent = None;
        }
        if items.is_empty() {
            intro_lines.push(line);
        } else if !s.is_empty() {
            // Non-titled line after titled items: keep in intro so nothing is lost
            intro_lines.push(line);
        }
    }

    if items.is_empty() {
        return (Vec::new(), text.trim().to_owned());
    }
    (items, intro_lines.join("\n").trim().to_owned())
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

    let raw_intro = if let Some((first_start, _, _)) = sub_headings.first() {
        body[..*first_start].trim().to_owned()
    } else {
        body.trim().to_owned()
    };

    let mut items: Vec<StructuredItem> = sub_headings
        .iter()
        .enumerate()
        .map(|(i, (_, body_start, heading))| {
            let end = sub_headings.get(i + 1).map_or(body.len(), |x| x.0);
            parse_item(heading, &body[*body_start..end])
        })
        .collect();

    let (entries, mut intro) = if items.is_empty() {
        extract_spec_entries(&raw_intro)
    } else {
        (Vec::new(), raw_intro)
    };

    if items.is_empty() && entries.is_empty() {
        let (list_items, rest_intro) = extract_titled_list_items(&intro);
        if !list_items.is_empty() {
            items = list_items;
            intro = rest_intro;
        }
    }

    let checklist = if items.is_empty() && entries.is_empty() {
        extract_checklist(&intro)
    } else {
        Vec::new()
    };

    StructuredSection {
        title: title.trim().to_owned(),
        intro,
        items,
        entries,
        checklist,
    }
}

/// Parses a Spec Markdown document into `##` primary sections, `###` secondary items,
/// and structured `FR / AC / T / V` entries, ignoring headings inside fenced code blocks.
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
    fn structured_parser_supports_quote_inline_fallback_entries_and_tests() {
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

## 测试
- [x] V1 [AC1] [backend] `src/test/AuthTest.java#refresh` — 刷新单测
  - cmd: `mvn test -Dtest=AuthTest#refresh`
  - result: PASS (3/3, 1.2s) @ 2026-12-27
";
        let parsed = parse_structured(doc);
        assert_eq!(parsed.preamble, "# 标题");
        assert_eq!(parsed.sections.len(), 3);

        let bg = &parsed.sections[0];
        assert_eq!(bg.title, "背景与现状");
        assert_eq!(bg.items.len(), 3);
        assert_eq!(bg.items[0].tag, "前端");
        assert_eq!(bg.items[0].summary, "");
        assert!(bg.items[0].detail.contains("交互体验幂等性优化"));
        assert!(bg.items[0].detail.contains("详细说明前端重复提交问题。"));
        assert_eq!(bg.items[1].tag, "中台");
        assert_eq!(bg.items[1].summary, "接口防重校验");
        assert_eq!(bg.items[1].detail, "中台幂等 key 方案。");

        let tasks = &parsed.sections[1];
        assert_eq!(tasks.entries.len(), 2);
        assert_eq!(tasks.entries[0].id, "T1");
        assert_eq!(tasks.entries[0].checked, Some(true));
        assert_eq!(tasks.entries[0].refs, vec!["AC1", "N1"]);
        assert_eq!(tasks.entries[0].summary, "前端防抖");

        let tests = &parsed.sections[2];
        assert_eq!(tests.entries.len(), 1);
        let v1 = &tests.entries[0];
        assert_eq!(v1.id, "V1");
        assert_eq!(v1.kind, "V");
        assert_eq!(v1.status, "pass");
        assert_eq!(v1.project_id.as_deref(), Some("backend"));
        assert_eq!(v1.file.as_deref(), Some("src/test/AuthTest.java"));
        assert_eq!(v1.case.as_deref(), Some("refresh"));
        assert_eq!(v1.summary, "刷新单测");
        assert!(v1.result.as_deref().unwrap().starts_with("PASS"));
        assert!(v1.has_detail());
    }

    #[test]
    fn structured_parser_extracts_entry_sublines_legacy_titles_and_titled_bullets() {
        let doc = "\
## 目标
> 概括：交付售后智能分析台

- **每日看板**：展示单量、退款额、环比与 AI 建议。
- **数据同步**：支持按平台与时间区间手动同步。

## 功能需求
- FR1 **后台框架与导航**：提供统一侧边栏与顶栏标题，默认进入看板页。

## 任务清单
- [x] T1 [AC1] [N1] 搭建项目骨架与配置加载
  - 创建 `app/config.py` 与 `app/db.py`
  - 初始化 SQLite/WAL 迁移脚本
";
        let parsed = parse_structured(doc);
        assert_eq!(parsed.sections.len(), 3);

        let goals = &parsed.sections[0];
        assert_eq!(goals.items.len(), 2);
        assert_eq!(goals.items[0].tag, "每日看板");
        assert_eq!(goals.items[0].detail, "展示单量、退款额、环比与 AI 建议。");

        let fr = &parsed.sections[1];
        assert_eq!(fr.entries.len(), 1);
        assert_eq!(fr.entries[0].summary, "后台框架与导航");
        assert_eq!(
            fr.entries[0].detail,
            "提供统一侧边栏与顶栏标题，默认进入看板页。"
        );
        assert!(fr.entries[0].has_detail());

        let tasks = &parsed.sections[2];
        assert_eq!(tasks.entries.len(), 1);
        assert_eq!(tasks.entries[0].summary, "搭建项目骨架与配置加载");
        assert!(tasks.entries[0].detail.contains("`app/config.py`"));
        assert!(tasks.entries[0].has_detail());
    }

    #[test]
    fn structured_parser_parses_node_status_doc_changes_and_spec_refs() {
        let doc = "\
## 定位与边界
### 工作台定位
项目级多工程开发工作台。

## 变更记录
- CH2 [spec:sp-123] 2026-12-29 收敛三层状态文档并接入按需同步
  - 去掉模块级状态文档
  - 新增 codial_note_sync_state 与 codial_note_save
- CH1 [sync] 2026-12-26 初始架构基线建立
  - 完成多工程扫描接入
";
        let parsed = parse_structured(doc);
        assert_eq!(parsed.sections.len(), 2);
        assert_eq!(section_prefix(&parsed.sections[0].title), "OV");
        assert_eq!(section_prefix(&parsed.sections[1].title), "CH");

        let changes = &parsed.sections[1];
        assert_eq!(changes.entries.len(), 2);
        assert_eq!(changes.entries[0].kind, "CH");
        assert_eq!(changes.entries[0].id, "CH2");
        assert_eq!(changes.entries[0].spec_ref.as_deref(), Some("sp-123"));
        assert_eq!(changes.entries[0].source_tag, None);
        assert!(changes.entries[0].summary.contains("2026-12-29"));
        assert!(changes.entries[0].has_detail());

        assert_eq!(changes.entries[1].id, "CH1");
        assert_eq!(changes.entries[1].spec_ref, None);
        assert_eq!(changes.entries[1].source_tag.as_deref(), Some("sync"));
    }
}
