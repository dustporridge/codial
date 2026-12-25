//! Locale preference, OS system locale detection (zero extra crates), and `~/.codial/desktop-locale.json` persistence.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// User-facing locale preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LocalePref {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en-US")]
    EnUs,
}

/// Resolved runtime locale used to select the Fluent message catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveLocale {
    ZhCn,
    EnUs,
}

impl LocalePref {
    pub fn resolve(self) -> ActiveLocale {
        match self {
            Self::System => detect_system_locale(),
            Self::ZhCn => ActiveLocale::ZhCn,
            Self::EnUs => ActiveLocale::EnUs,
        }
    }

    #[allow(dead_code)]
    pub fn cycle(self) -> Self {
        match self {
            Self::System => Self::ZhCn,
            Self::ZhCn => Self::EnUs,
            Self::EnUs => Self::System,
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            Self::System => 0,
            Self::ZhCn => 1,
            Self::EnUs => 2,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::ZhCn,
            2 => Self::EnUs,
            _ => Self::System,
        }
    }
}

impl ActiveLocale {
    pub fn lang_tag(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::EnUs => "en-US",
        }
    }
}

/// Detect OS UI locale natively without extra crate dependencies.
pub fn detect_system_locale() -> ActiveLocale {
    if let Ok(override_lang) = std::env::var("CODIAL_LANG") {
        let lower = override_lang.to_ascii_lowercase();
        if lower.starts_with("en") {
            return ActiveLocale::EnUs;
        }
        if lower.starts_with("zh") {
            return ActiveLocale::ZhCn;
        }
    }

    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // Primary language ID is lower 10 bits; LANG_CHINESE = 0x04.
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        if (lang_id & 0x03FF) == 0x04 {
            ActiveLocale::ZhCn
        } else {
            ActiveLocale::EnUs
        }
    }

    #[cfg(not(windows))]
    {
        let raw = std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LC_MESSAGES"))
            .or_else(|_| std::env::var("LANG"))
            .unwrap_or_else(|_| "zh_CN".to_string());
        if raw.to_ascii_lowercase().starts_with("zh") {
            ActiveLocale::ZhCn
        } else {
            ActiveLocale::EnUs
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct LocaleConfigFile {
    locale: LocalePref,
}

fn locale_prefs_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".codial").join("desktop-locale.json"))
}

pub fn load_locale_pref() -> LocalePref {
    let Some(path) = locale_prefs_path() else {
        return LocalePref::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<LocaleConfigFile>(&s).ok())
        .map(|cfg| cfg.locale)
        .unwrap_or_default()
}

pub fn save_locale_pref(pref: LocalePref) {
    let Some(path) = locale_prefs_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(&LocaleConfigFile { locale: pref }) {
        let _ = std::fs::write(path, json);
    }
}
