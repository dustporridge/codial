use super::{registry::*, traits::ActiveFrameworks};
use crate::model::ProfileSelection;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
#[derive(Default, Debug)]
pub struct Manifest {
    pub stacks: Vec<String>,
    pub languages: BTreeSet<&'static str>,
    pub frameworks: BTreeSet<&'static str>,
    hints: String,
}
impl Manifest {
    pub(crate) fn has(&self, names: &[&str]) -> bool {
        names.iter().any(|k| self.hints.contains(k))
    }
    pub(crate) fn active(&self, stack: &str, settings: &ProfileSelection) -> ActiveFrameworks {
        if !settings.enhanced(stack) {
            return vec![];
        }
        FRAMEWORKS
            .iter()
            .copied()
            .filter(|p| {
                p.language() == family(stack)
                    && settings
                        .enabled
                        .get(p.id())
                        .copied()
                        .unwrap_or_else(|| p.common() || self.frameworks.contains(p.id()))
            })
            .collect()
    }
}
pub fn project(root: &Path) -> anyhow::Result<Manifest> {
    let mut m = Manifest::default();
    let mut extensions = BTreeSet::new();
    let mut hints: BTreeMap<&str, String> = BTreeMap::new();
    for entry in crate::analysis::scan::source_files(root) {
        let e = entry?;
        if !e.file_type().is_file() {
            continue;
        }
        let path = e.path();
        let name = e.file_name().to_str().unwrap_or("");
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        for framework in FRAMEWORKS.iter() {
            if !m.frameworks.contains(framework.id()) && framework.detect_file(path) {
                m.frameworks.insert(framework.id());
            }
        }
        if let Some(d) = by_ext(ext) {
            m.languages.insert(d.id());
            extensions.insert(ext.to_owned());
            let evidence = hints.entry(d.id()).or_default();
            // Keep only import and decorator evidence. Never put file contents in the registry.
            if let Ok(src) = fs::read_to_string(path) {
                for line in src.lines().map(str::trim_start).filter(|l| {
                    l.starts_with("import ")
                        || l.starts_with("from ")
                        || d.manifest_hint(l)
                        || l.starts_with('@')
                        || l.contains("; import ")
                        || l.contains("; @")
                        || l.contains(" @")
                        || l.contains("require(")
                }) {
                    evidence.push_str(line);
                    evidence.push('\n');
                }
            }
        } else if let Some(d) = LANGUAGES
            .iter()
            .find(|d| d.manifest_names().contains(&name))
        {
            if let Ok(text) = fs::read_to_string(path) {
                let evidence = hints.entry(d.id()).or_default();
                evidence.push_str(&text);
                evidence.push('\n')
            }
        }
    }
    for ext in &extensions {
        let d = by_ext(ext).unwrap();
        let host = d.stack(ext, &[]);
        if host != d.id() || d.hosts().len() == 1 {
            m.stacks.push(host.into())
        }
    }
    m.frameworks.retain(|id| {
        FRAMEWORKS
            .iter()
            .any(|p| p.id() == *id && m.languages.contains(p.language()))
    });
    // Match framework hints only inside the owning language family.
    for (lang, evidence) in hints {
        if !m.languages.contains(lang) {
            continue;
        }
        m.hints = evidence;
        for p in FRAMEWORKS.iter() {
            if p.language() == lang && p.detect(&m) {
                m.frameworks.insert(p.id());
            }
        }
    }
    for d in LANGUAGES.iter() {
        if !m.languages.contains(d.id()) {
            continue;
        }
        for &host in d.hosts() {
            if m.frameworks.contains(host) && host != d.id() {
                m.stacks.push(host.into());
            }
        }
        if !m.stacks.iter().any(|s| family(s) == d.id()) {
            m.stacks.push(d.id().into())
        }
    }
    m.stacks.sort();
    m.stacks.dedup();
    m.hints = String::new();
    Ok(m)
}

impl ProfileSelection {
    pub fn enhanced(&self, stack: &str) -> bool {
        let key = language(stack)
            .and_then(|driver| driver.profile_key(stack))
            .unwrap_or(stack);
        !self.generic_only && self.enabled.get(key).copied().unwrap_or(true)
    }
}
