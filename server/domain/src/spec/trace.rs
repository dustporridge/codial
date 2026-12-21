use super::*;
#[derive(Default, Serialize)]
pub struct Trace {
    pub nodes: BTreeMap<String, Target>,
    pub links: BTreeMap<String, BTreeSet<String>>,
    pub gaps: Vec<String>,
    pub errors: Vec<String>,
    pub rows: Vec<TraceRow>,
    #[serde(skip)]
    pub invalid_requirements: bool,
}
#[derive(Serialize)]
pub struct TraceRow {
    pub id: String,
    pub kind: &'static str,
    pub title: String,
}
fn numbered(id: &str, prefix: &str) -> bool {
    id.strip_prefix(prefix)
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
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
        t
    }
}
