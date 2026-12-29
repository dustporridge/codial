//! Desktop application internationalization (i18n) using standard Fluent (`.ftl`) resources.
//!
//! - Supports `System` (OS auto-detect), `zh-CN`, and `en-US`.
//! - Persists preference in `~/.codial/desktop-locale.json`.
//! - Zero-lock hot read via `AtomicU8`; changing locale + `cx.notify()` refreshes the entire GPUI tree immediately.

mod bundle;
pub mod locale;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

pub use locale::{ActiveLocale, LocalePref};

static LOCALE_PREF: OnceLock<AtomicU8> = OnceLock::new();

fn pref_atomic() -> &'static AtomicU8 {
    LOCALE_PREF.get_or_init(|| AtomicU8::new(locale::load_locale_pref().to_u8()))
}

pub fn pref() -> LocalePref {
    LocalePref::from_u8(pref_atomic().load(Ordering::Relaxed))
}

pub fn active() -> ActiveLocale {
    pref().resolve()
}

#[allow(dead_code)]
pub fn is_en() -> bool {
    active() == ActiveLocale::EnUs
}

pub fn lang_tag() -> &'static str {
    active().lang_tag()
}

pub fn set_pref(next: LocalePref) {
    pref_atomic().store(next.to_u8(), Ordering::Relaxed);
    locale::save_locale_pref(next);
}

#[allow(dead_code)]
pub fn cycle_pref() -> LocalePref {
    let next = pref().cycle();
    set_pref(next);
    next
}

/// Human-readable label for the currently selected `LocalePref`.
pub fn pref_display_name() -> String {
    match pref() {
        LocalePref::System => match active() {
            ActiveLocale::ZhCn => t("locale-name-system-zh"),
            ActiveLocale::EnUs => t("locale-name-system-en"),
        },
        LocalePref::ZhCn => t("locale-name-zh"),
        LocalePref::EnUs => t("locale-name-en"),
    }
}

/// Compact topbar button label for the current locale preference.
pub fn topbar_badge() -> String {
    match pref() {
        LocalePref::System => t("topbar-locale-system"),
        LocalePref::ZhCn => t("topbar-locale-zh"),
        LocalePref::EnUs => t("topbar-locale-en"),
    }
}

/// Translate a message key without arguments.
pub fn t(key: &str) -> String {
    bundle::translate(active(), key, &[])
}

/// Translate a message key with named arguments.
pub fn t_with(key: &str, args: &[(&str, String)]) -> String {
    bundle::translate(active(), key, args)
}

/// Translate a structured server error (`code` + optional JSON `args`), falling back to `fallback`.
pub fn translate_server_error(
    code: Option<&str>,
    args: Option<&serde_json::Value>,
    fallback: &str,
) -> String {
    let Some(code) = code.filter(|c| !c.is_empty()) else {
        return fallback.to_string();
    };
    let ftl_key = format!("err-{}", code.replace(['.', '_'], "-"));
    if !bundle::has_key(active(), &ftl_key) && !bundle::has_key(ActiveLocale::ZhCn, &ftl_key) {
        return fallback.to_string();
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    if let Some(obj) = args.and_then(|v| v.as_object()) {
        for (k, v) in obj {
            let val = match v {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Number(n) => n.to_string(),
                serde_json::Value::Bool(b) => b.to_string(),
                other => other.to_string(),
            };
            pairs.push((k.clone(), val));
        }
    }
    let refs: Vec<(&str, String)> = pairs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    bundle::translate(active(), &ftl_key, &refs)
}

/// Localized display label for a Classifier role identifier (`entry`, `core`, `exit`, `support`, `data`, `unclassified`).
pub fn role_label(role: &str) -> String {
    match role {
        "entry" => t("role-entry"),
        "core" => t("role-core"),
        "exit" => t("role-exit"),
        "support" => t("role-support"),
        "data" => t("role-data"),
        "unclassified" | "unknown" => t("role-unclassified"),
        other => other.to_string(),
    }
}

/// Convenience macro for Fluent lookups:
/// - `tr!("key")`
/// - `tr!("key", count = n, name = s)`
#[macro_export]
macro_rules! tr {
    ($key:expr $(,)?) => {
        $crate::i18n::t($key)
    };
    ($key:expr, $($k:ident = $v:expr),+ $(,)?) => {{
        let args: &[(&str, String)] = &[
            $(
                (stringify!($k), ($v).to_string()),
            )+
        ];
        $crate::i18n::t_with($key, args)
    }};
}
