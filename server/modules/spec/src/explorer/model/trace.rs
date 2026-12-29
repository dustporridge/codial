use super::*;

#[derive(Default, Serialize)]
pub struct Trace {
    pub nodes: BTreeMap<String, Target>,
    pub links: BTreeMap<String, BTreeSet<String>>,
    pub gaps: Vec<String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub rows: Vec<TraceRow>,
    pub tests: Vec<TestEntry>,
    #[serde(skip)]
    pub invalid_requirements: bool,
}

#[derive(Serialize)]
pub struct TraceRow {
    pub id: String,
    pub kind: &'static str,
    pub title: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestEntry {
    pub id: String,
    pub title: String,
    pub checked: Option<bool>,
    pub ac_refs: Vec<String>,
    pub project_id: Option<String>,
    pub file: Option<String>,
    pub case: Option<String>,
    pub cmd: Option<String>,
    pub result: Option<String>,
    pub status: &'static str,
}

fn numbered(id: &str, prefix: &str) -> bool {
    id.strip_prefix(prefix)
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn is_test_id(id: &str) -> bool {
    ["V", "TC", "TEST"].iter().any(|p| numbered(id, p))
}

fn references(text: &str) -> BTreeSet<String> {
    text.split('[')
        .skip(1)
        .filter_map(|s| s.split_once(']'))
        .filter(|(s, tail)| {
            !tail.starts_with('(') && ["N", "AC", "FR", "T"].iter().any(|p| numbered(s, p))
        })
        .map(|(s, _)| s.into())
        .collect()
}

fn extract_bracket_project(text: &str) -> Option<String> {
    for part in text.split('[').skip(1) {
        let Some((inside, tail)) = part.split_once(']') else {
            continue;
        };
        if tail.starts_with('(') {
            continue;
        }
        let s = inside.trim();
        if s.is_empty()
            || s.contains(char::is_whitespace)
            || ["N", "AC", "FR", "T", "V", "TC", "TEST"]
                .iter()
                .any(|p| numbered(s, p))
        {
            continue;
        }
        return Some(s.to_owned());
    }
    None
}

fn extract_backtick_file(text: &str) -> (Option<String>, Option<String>) {
    let Some((_, after_open)) = text.split_once('`') else {
        return (None, None);
    };
    let Some((raw, _)) = after_open.split_once('`') else {
        return (None, None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (None, None);
    }
    if let Some((path, case)) = trimmed.split_once('#') {
        let p = path.trim();
        let c = case.trim();
        (
            (!p.is_empty()).then(|| p.to_owned()),
            (!c.is_empty()).then(|| c.to_owned()),
        )
    } else {
        (Some(trimmed.to_owned()), None)
    }
}

fn strip_test_tokens(text: &str) -> String {
    // Strip leading `[...]` tags and first backtick path to get clean description
    let mut s = text.trim();
    loop {
        if let Some(rest) = s.strip_prefix('[') {
            if let Some((_, after)) = rest.split_once(']') {
                s = after.trim();
                continue;
            }
        }
        break;
    }
    if let Some(rest) = s.strip_prefix('`') {
        if let Some((_, after)) = rest.split_once('`') {
            s = after.trim();
        }
    }
    s.trim_start_matches(['—', '-', '·', ':', '：'])
        .trim()
        .to_owned()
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

fn collect_h2_headings(body: &str) -> Vec<String> {
    let mut fence = None;
    let mut out = Vec::new();
    for line in body.lines() {
        let s = line.trim_start();
        if let Some(f) = fence {
            if s.starts_with(f) {
                fence = None;
            }
            continue;
        }
        if let Some(f) = ["```", "~~~"].into_iter().find(|f| s.starts_with(f)) {
            fence = Some(f);
            continue;
        }
        if let Some(h) = s.strip_prefix("## ") {
            out.push(h.trim().to_lowercase());
        }
    }
    out
}

fn has_heading(headings: &[String], keywords: &[&str]) -> bool {
    headings
        .iter()
        .any(|h| keywords.iter().any(|kw| h.contains(kw)))
}

impl Record {
    pub fn trace(&self) -> Trace {
        let mut t = Trace::default();
        let d = &self.definition;
        for (i, a) in d.nodes.associations().iter().enumerate() {
            let number = d
                .node_keys
                .iter()
                .position(|s| s == &a.target.scope)
                .unwrap_or(i)
                + 1;
            t.nodes.insert(format!("N{number}"), a.target.clone());
        }
        for (prefix, body, parent) in [
            ("FR", &d.spec, ""),
            ("AC", &d.spec, "FR"),
            ("T", &d.execution, "AC"),
        ] {
            for (id, text) in entries(body)
                .into_iter()
                .filter(|(id, _)| numbered(id, prefix))
            {
                let refs = references(&text);
                t.rows.push(TraceRow {
                    id: id.clone(),
                    kind: prefix,
                    title: text.clone(),
                });
                if text.trim().is_empty()
                    || text
                        .split_whitespace()
                        .all(|s| references(s).contains(s.trim_matches(['[', ']'])))
                {
                    t.errors.push(format!("{id} 缺少说明"))
                }
                for r in &refs {
                    if !(t.nodes.contains_key(r)
                        || (!parent.is_empty() && numbered(r, parent) && t.links.contains_key(r)))
                    {
                        t.errors.push(format!("{id} 引用无效 [{r}]"));
                    }
                }
                if !parent.is_empty() && !refs.iter().any(|r| numbered(r, parent)) {
                    t.gaps.push(format!("{id} 未关联 {parent}"))
                }
                if prefix == "T" && !refs.iter().any(|r| numbered(r, "N")) {
                    t.gaps.push(format!("{id} 未指定节点"))
                }
                if t.links.insert(id.clone(), refs).is_some() {
                    t.errors.push(format!("{id} 重复"))
                }
            }
            if prefix == "AC" {
                t.invalid_requirements = !t.errors.is_empty()
            }
            if !t.links.keys().any(|id| numbered(id, prefix)) {
                t.gaps.push(format!("尚未填写 {prefix} 条目"));
            }
        }

        // Parse structured test entries (`V1`, `TC1`, `TEST1`) from execution doc
        let mut seen_tests = BTreeSet::new();
        for item in entries_with_meta(&d.execution)
            .into_iter()
            .filter(|e| is_test_id(&e.id))
        {
            let refs = references(&item.text);
            let mut ac_refs = Vec::new();
            for r in &refs {
                if numbered(r, "AC") {
                    if !t.links.contains_key(r) {
                        t.errors.push(format!("{} 引用无效 [{}]", item.id, r));
                    } else {
                        ac_refs.push(r.clone());
                    }
                }
            }
            if !seen_tests.insert(item.id.clone()) {
                t.errors.push(format!("{} 重复", item.id));
            }
            let project_id = extract_bracket_project(&item.text);
            let (file, case) = extract_backtick_file(&item.text);
            let title = strip_test_tokens(&item.text);
            let mut cmd = None;
            let mut result = None;
            for sub in &item.sublines {
                if cmd.is_none() {
                    if let Some(v) = parse_subline_kv(sub, &["cmd:", "command:", "命令:", "命令："])
                    {
                        cmd = Some(v.to_owned());
                    }
                }
                if result.is_none() {
                    if let Some(v) = parse_subline_kv(sub, &["result:", "结果:", "结果："]) {
                        result = Some(v.to_owned());
                    }
                }
            }
            let status = infer_test_status(item.checked, result.as_deref());
            t.rows.push(TraceRow {
                id: item.id.clone(),
                kind: "V",
                title: item.text.clone(),
            });
            t.tests.push(TestEntry {
                id: item.id,
                title,
                checked: item.checked,
                ac_refs,
                project_id,
                file,
                case,
                cmd,
                result,
                status,
            });
        }

        let referenced: BTreeSet<_> = t.links.values().flatten().collect();
        for id in t
            .links
            .keys()
            .filter(|id| !numbered(id, "T") && !referenced.contains(id))
        {
            t.gaps.push(format!(
                "{id} 未被{}覆盖",
                if id.starts_with("FR") {
                    "验收标准"
                } else {
                    "任务"
                }
            ))
        }

        // Advisory section completeness warnings (do not block legacy draft creation)
        let req_headings = collect_h2_headings(&d.spec);
        for (label, kws) in [
            ("需求·背景", &["背景", "background"][..]),
            ("需求·目标", &["目标", "goal"][..]),
            ("需求·功能需求", &["功能需求", "requirement"][..]),
            ("需求·验收标准", &["验收", "acceptance"][..]),
            ("需求·非目标", &["非目标", "不做什么", "non-goal"][..]),
        ] {
            if !has_heading(&req_headings, kws) {
                t.warnings.push(format!("缺少标准章节：{label}"));
            }
        }
        let dev_headings = collect_h2_headings(&d.execution);
        for (label, kws) in [
            ("开发·设计", &["设计", "design", "architecture"][..]),
            ("开发·改造方案", &["改造", "实现", "implementation", "plan"][..]),
            ("开发·任务清单", &["任务", "task"][..]),
            ("开发·测试", &["测试", "test", "verification"][..]),
            ("开发·风险与回滚", &["风险", "回滚", "risk", "rollback"][..]),
        ] {
            if !has_heading(&dev_headings, kws) {
                t.warnings.push(format!("缺少标准章节：{label}"));
            }
        }

        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_record(spec: &str, execution: &str) -> Record {
        Record {
            id: "0".repeat(32),
            revision: 1,
            updated: 0,
            stage: Stage::Draft,
            definition: Definition {
                title: "Test Spec".into(),
                nodes: Nodes::Current {
                    associations: vec![Association {
                        target: Target {
                            scope: Scope::Project {
                                project_id: "backend".into(),
                            },
                            label: "backend".into(),
                        },
                        role: Role::Core,
                    }],
                },
                spec: spec.into(),
                execution: execution.into(),
                supplements: Default::default(),
                format_version: 4,
                node_keys: vec![Scope::Project {
                    project_id: "backend".into(),
                }],
            },
            evidence: Default::default(),
            done: Default::default(),
            action: String::new(),
            source: None,
        }
    }

    #[test]
    fn checkbox_tasks_and_structured_tests_are_traced() {
        let spec = "\
## 背景
说明
## 目标
达成
## 功能需求
- FR1 支持刷新令牌
## 验收标准
- AC1 [FR1] 过期后可刷新
## 非目标
不做 SSO
";
        let exec = "\
## 设计
状态机
## 改造方案
改 AuthService
## 任务清单
- [ ] T1 [AC1] [N1] 实现刷新逻辑
## 测试
- [x] V1 [AC1] [backend] `src/test/AuthServiceTest.java#refresh` — 刷新单测
  - cmd: `mvn test -Dtest=AuthServiceTest#refresh`
  - result: PASS (3/3, 1.2s) @ 2026-12-27
- [ ] V2 [AC1] `tests/e2e.rs` — 端到端回归
  - result: FAIL (0/1) @ 2026-12-27 · 超时
## 风险与回滚
回滚开关
";
        let r = sample_record(spec, exec);
        let tr = r.trace();
        assert!(tr.errors.is_empty(), "errors: {:?}", tr.errors);
        assert!(tr.gaps.is_empty(), "gaps: {:?}", tr.gaps);
        assert!(tr.warnings.is_empty(), "warnings: {:?}", tr.warnings);
        assert_eq!(tr.tests.len(), 2);

        let v1 = &tr.tests[0];
        assert_eq!(v1.id, "V1");
        assert_eq!(v1.status, "pass");
        assert_eq!(v1.project_id.as_deref(), Some("backend"));
        assert_eq!(v1.file.as_deref(), Some("src/test/AuthServiceTest.java"));
        assert_eq!(v1.case.as_deref(), Some("refresh"));
        assert_eq!(v1.title, "刷新单测");
        assert_eq!(v1.ac_refs, vec!["AC1"]);
        assert!(v1.cmd.as_deref().unwrap().contains("mvn test"));
        assert!(v1.result.as_deref().unwrap().starts_with("PASS"));

        let v2 = &tr.tests[1];
        assert_eq!(v2.id, "V2");
        assert_eq!(v2.status, "fail");
        assert_eq!(v2.file.as_deref(), Some("tests/e2e.rs"));
    }
}
