//! Compile-time embedded Fluent (`.ftl`) message catalogs (`zh-CN` & `en-US`).
//!
//! Uses standard `.ftl` syntax (`key = text { $var }`) parsed once into `OnceLock<HashMap>`
//! with zero external crate dependencies, automatic fallback to `zh-CN`, and strict key/variable parity tests.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::locale::ActiveLocale;

const ZH_CN_FILES: &[(&str, &str)] = &[
    ("common.ftl", include_str!("../../../locales/zh-CN/common.ftl")),
    ("chrome.ftl", include_str!("../../../locales/zh-CN/chrome.ftl")),
    ("canvas.ftl", include_str!("../../../locales/zh-CN/canvas.ftl")),
    ("code_view.ftl", include_str!("../../../locales/zh-CN/code_view.ftl")),
    ("agent.ftl", include_str!("../../../locales/zh-CN/agent.ftl")),
    ("spec.ftl", include_str!("../../../locales/zh-CN/spec.ftl")),
    ("ui_design.ftl", include_str!("../../../locales/zh-CN/ui_design.ftl")),
    ("errors.ftl", include_str!("../../../locales/zh-CN/errors.ftl")),
];

const EN_US_FILES: &[(&str, &str)] = &[
    ("common.ftl", include_str!("../../../locales/en-US/common.ftl")),
    ("chrome.ftl", include_str!("../../../locales/en-US/chrome.ftl")),
    ("canvas.ftl", include_str!("../../../locales/en-US/canvas.ftl")),
    ("code_view.ftl", include_str!("../../../locales/en-US/code_view.ftl")),
    ("agent.ftl", include_str!("../../../locales/en-US/agent.ftl")),
    ("spec.ftl", include_str!("../../../locales/en-US/spec.ftl")),
    ("ui_design.ftl", include_str!("../../../locales/en-US/ui_design.ftl")),
    ("errors.ftl", include_str!("../../../locales/en-US/errors.ftl")),
];

static ZH_CN_CATALOG: OnceLock<HashMap<String, String>> = OnceLock::new();
static EN_US_CATALOG: OnceLock<HashMap<String, String>> = OnceLock::new();

fn parse_ftl_files(lang: &str, files: &[(&str, &str)]) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    for (name, src) in files {
        let mut current_key: Option<String> = None;
        for (line_no, raw_line) in src.lines().enumerate() {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                current_key = None;
                continue;
            }
            if (raw_line.starts_with(' ') || raw_line.starts_with('\t')) && current_key.is_some() {
                if let Some(key) = &current_key {
                    if let Some(val) = map.get_mut(key) {
                        if !val.is_empty() {
                            val.push('\n');
                        }
                        val.push_str(trimmed);
                    }
                }
                continue;
            }
            let Some((k, v)) = raw_line.split_once('=') else {
                panic!("invalid FTL syntax in {lang}/{name}:{}: {raw_line}", line_no + 1);
            };
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            if map.insert(key.clone(), val).is_some() {
                panic!("duplicate FTL key `{key}` in {lang}/{name}");
            }
            current_key = Some(key);
        }
    }
    map
}

fn catalog_for(locale: ActiveLocale) -> &'static HashMap<String, String> {
    match locale {
        ActiveLocale::ZhCn => ZH_CN_CATALOG.get_or_init(|| parse_ftl_files("zh-CN", ZH_CN_FILES)),
        ActiveLocale::EnUs => EN_US_CATALOG.get_or_init(|| parse_ftl_files("en-US", EN_US_FILES)),
    }
}

fn format_pattern(pattern: &str, args: &[(&str, String)]) -> String {
    if args.is_empty() || !pattern.contains('{') {
        return pattern.to_string();
    }
    let mut out = String::with_capacity(pattern.len() + 16);
    let mut rest = pattern;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let inner = after_open[..close].trim();
        if let Some(var_name) = inner.strip_prefix('$') {
            if let Some((_, val)) = args.iter().find(|(k, _)| *k == var_name) {
                out.push_str(val);
            } else {
                out.push('{');
                out.push_str(inner);
                out.push('}');
            }
        } else {
            out.push('{');
            out.push_str(inner);
            out.push('}');
        }
        rest = &after_open[close + 1..];
    }
    out.push_str(rest);
    out
}

pub fn translate(locale: ActiveLocale, key: &str, args: &[(&str, String)]) -> String {
    if let Some(pat) = catalog_for(locale).get(key) {
        return format_pattern(pat, args);
    }
    if locale != ActiveLocale::ZhCn {
        if let Some(pat) = catalog_for(ActiveLocale::ZhCn).get(key) {
            return format_pattern(pat, args);
        }
    }
    key.to_string()
}

pub fn has_key(locale: ActiveLocale, key: &str) -> bool {
    catalog_for(locale).contains_key(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    fn extract_vars(pattern: &str) -> BTreeSet<String> {
        let mut vars = BTreeSet::new();
        let mut rest = pattern;
        while let Some(open) = rest.find('{') {
            let after_open = &rest[open + 1..];
            let Some(close) = after_open.find('}') else {
                break;
            };
            let inner = after_open[..close].trim();
            if let Some(name) = inner.strip_prefix('$') {
                vars.insert(name.to_string());
            }
            rest = &after_open[close + 1..];
        }
        vars
    }

    #[test]
    fn ftl_keys_and_variables_match_between_locales() {
        let zh: BTreeMap<_, _> = parse_ftl_files("zh-CN", ZH_CN_FILES)
            .into_iter()
            .map(|(k, v)| (k, extract_vars(&v)))
            .collect();
        let en: BTreeMap<_, _> = parse_ftl_files("en-US", EN_US_FILES)
            .into_iter()
            .map(|(k, v)| (k, extract_vars(&v)))
            .collect();

        let missing_in_en: Vec<_> = zh.keys().filter(|k| !en.contains_key(*k)).collect();
        let missing_in_zh: Vec<_> = en.keys().filter(|k| !zh.contains_key(*k)).collect();
        assert!(
            missing_in_en.is_empty(),
            "keys present in zh-CN but missing in en-US: {missing_in_en:?}"
        );
        assert!(
            missing_in_zh.is_empty(),
            "keys present in en-US but missing in zh-CN: {missing_in_zh:?}"
        );

        for (k, zh_vars) in &zh {
            let en_vars = &en[k];
            assert_eq!(
                zh_vars, en_vars,
                "variable mismatch for key `{k}`: zh={zh_vars:?} vs en={en_vars:?}"
            );
        }
    }

    #[test]
    fn desktop_labels_resolve_in_both_languages() {
        for key in [
            "explorer-business-modules", "explorer-base-categories", "chrome-terminal",
            "agent-new-session", "agent-add-session", "agent-empty-title", "agent-empty-hint",
            "agent-input-placeholder", "chrome-design", "uidesign-inspect-hint",
        ] {
            let zh = translate(ActiveLocale::ZhCn, key, &[]);
            let en = translate(ActiveLocale::EnUs, key, &[]);
            assert_ne!(zh, key);
            assert_ne!(en, key);
            assert_ne!(zh, en, "{key}");
        }
        let args = [("selected", "2".into()), ("total", "5".into())];
        for locale in [ActiveLocale::ZhCn, ActiveLocale::EnUs] {
            let text = translate(locale, "uidesign-snapshot-selection", &args);
            assert!(text.contains("2/5"), "{text}");
        }
    }

    #[test]
    fn formats_placeholders_cleanly() {
        let zh = translate(
            ActiveLocale::ZhCn,
            "code-lines-count",
            &[("count", "42".to_string())],
        );
        let en = translate(
            ActiveLocale::EnUs,
            "code-lines-count",
            &[("count", "42".to_string())],
        );
        assert_eq!(zh, "42 行");
        assert_eq!(en, "42 lines");
    }
}
