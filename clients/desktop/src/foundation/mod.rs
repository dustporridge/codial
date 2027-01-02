pub mod i18n;
pub mod icons;
pub mod theme;

/// Returns Codial's global home directory (`CODIAL_HOME` if set, otherwise `~/.codial`).
pub fn codial_home_dir() -> Option<std::path::PathBuf> {
    if let Some(custom) = std::env::var_os("CODIAL_HOME").filter(|s| !s.is_empty()) {
        return Some(std::path::PathBuf::from(custom));
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(std::path::PathBuf::from(home).join(".codial"))
}

/// Default parent directory for newly created projects (`~/CodialProjects`).
pub fn default_projects_dir() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(std::path::PathBuf::from(home).join("CodialProjects"))
}
