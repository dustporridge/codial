//! System-first Node.js runtime discovery and Codial-managed fallback layout.
//!
//! Resolution order:
//! 1. System-installed Node.js (`PATH`, OS registry/package managers, nvm/fnm/volta)
//! 2. Codial-managed Node.js under `<CODIAL_HOME>/runtime/node/<version>/`

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

pub const DEFAULT_MANAGED_NODE_VERSION: &str = "v22.14.0";

/// Returns the configured managed Node.js version (always prefixed with `v`).
pub fn managed_node_version() -> String {
    if let Ok(raw) = std::env::var("CODIAL_NODE_VERSION") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return if trimmed.starts_with('v') {
                trimmed.to_owned()
            } else {
                format!("v{trimmed}")
            };
        }
    }
    DEFAULT_MANAGED_NODE_VERSION.to_owned()
}

/// Resolves Codial's user home directory, honoring `CODIAL_HOME` for test/sandbox isolation.
pub fn codial_home_dir() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("CODIAL_HOME") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?;
    Some(home.join(".codial"))
}

/// Root directory for a specific managed Node.js version: `<CODIAL_HOME>/runtime/node/<version>`.
pub fn managed_node_root() -> Option<PathBuf> {
    Some(
        codial_home_dir()?
            .join("runtime")
            .join("node")
            .join(managed_node_version()),
    )
}

/// Directory containing the managed `node` and `npm` executables, if already installed.
pub fn managed_node_bin_dir() -> Option<PathBuf> {
    let root = managed_node_root()?;
    #[cfg(windows)]
    let bin_dir = root;
    #[cfg(not(windows))]
    let bin_dir = root.join("bin");

    if has_node_binary(&bin_dir) {
        Some(bin_dir)
    } else {
        None
    }
}

/// Returns the official Node.js distribution archive filename for the current platform.
pub fn platform_archive_name(version: &str) -> Result<String, String> {
    let os = if cfg!(target_os = "windows") {
        "win"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        return Err("当前操作系统暂不支持自动下载托管 Node.js".to_owned());
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        return Err("当前 CPU 架构暂不支持自动下载托管 Node.js".to_owned());
    };
    let ext = if cfg!(target_os = "windows") {
        "zip"
    } else {
        "tar.gz"
    };
    Ok(format!("node-{version}-{os}-{arch}.{ext}"))
}

/// Base URLs (ordered by preference) for downloading Node.js archives and `SHASUMS256.txt`.
pub fn mirror_base_urls(version: &str) -> Vec<String> {
    if let Ok(custom) = std::env::var("CODIAL_NODE_MIRROR") {
        let trimmed = custom.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            return vec![format!("{trimmed}/{version}")];
        }
    }
    vec![
        format!("https://nodejs.org/dist/{version}"),
        format!("https://npmmirror.com/mirrors/node/{version}"),
    ]
}

/// Extracts the 64-char hex SHA-256 checksum for `filename` from Node's `SHASUMS256.txt`.
pub fn parse_shasums256(content: &str, filename: &str) -> Option<String> {
    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        let clean_name = name.trim_start_matches('*');
        if clean_name == filename
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn has_node_binary(dir: &Path) -> bool {
    #[cfg(windows)]
    {
        dir.join("node.exe").is_file()
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("node");
        p.is_file() && p.metadata().is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
}

#[cfg(not(windows))]
fn unix_node_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")];
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return dirs;
    };
    dirs.push(home.join(".volta").join("bin"));
    let nvm_versions = home.join(".nvm").join("versions").join("node");
    if let Ok(rd) = std::fs::read_dir(&nvm_versions) {
        let mut vers: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path().join("bin"))
            .filter(|p| p.is_dir())
            .collect();
        vers.sort();
        vers.reverse();
        dirs.extend(vers);
    }
    let fnm_versions = home.join(".fnm").join("node-versions");
    if let Ok(rd) = std::fs::read_dir(&fnm_versions) {
        let mut vers: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path().join("installation").join("bin"))
            .filter(|p| p.is_dir())
            .collect();
        vers.sort();
        vers.reverse();
        dirs.extend(vers);
    }
    dirs
}

/// Probes common system locations for a pre-installed `node` binary directory.
pub fn find_system_node_bin_dir() -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    #[cfg(windows)]
    {
        if let Ok(pf) = std::env::var("ProgramFiles") {
            dirs.push(PathBuf::from(pf).join("nodejs"));
        }
        if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
            dirs.push(PathBuf::from(pf86).join("nodejs"));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Programs").join("nodejs"));
        }
        if let Ok(nvm) = std::env::var("NVM_SYMLINK") {
            dirs.push(PathBuf::from(nvm));
        }
        if let Ok(home) = std::env::var("USERPROFILE") {
            dirs.push(PathBuf::from(&home).join(".volta").join("bin"));
            dirs.push(PathBuf::from(&home).join("scoop").join("shims"));
        }
    }
    #[cfg(not(windows))]
    {
        dirs.extend(unix_node_dirs());
    }
    dirs.into_iter()
        .filter(|d| d.is_absolute())
        .find(|d| has_node_binary(d))
}

/// Resolves the active Node.js bin directory: system first, then Codial-managed fallback.
pub fn resolve_node_bin_dir() -> Option<PathBuf> {
    find_system_node_bin_dir().or_else(managed_node_bin_dir)
}

/// Resolves the `node` executable path (system first, then managed, then bare `"node"`).
pub fn resolve_node_executable() -> PathBuf {
    let exe_name = if cfg!(windows) { "node.exe" } else { "node" };
    if let Some(dir) = resolve_node_bin_dir() {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from(exe_name)
}

/// Builds a child `PATH` prepending `preferred` (if any) and the resolved Node.js bin directory.
pub fn enriched_path_with_dir(preferred: Option<&Path>) -> Option<OsString> {
    let mut combined: Vec<PathBuf> = Vec::new();
    let mut push_unique = |dir: PathBuf| {
        if dir.is_absolute() && !combined.iter().any(|existing| existing == &dir) {
            combined.push(dir);
        }
    };
    if let Some(dir) = preferred {
        push_unique(dir.to_path_buf());
    }
    if let Some(dir) = resolve_node_bin_dir() {
        push_unique(dir);
    }
    if let Some(existing) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&existing) {
            push_unique(dir);
        }
    }
    std::env::join_paths(combined).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_official_shasums256_format() {
        let text = "\
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  node-v22.14.0-darwin-arm64.tar.gz
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  node-v22.14.0-win-x64.zip
";
        assert_eq!(
            parse_shasums256(text, "node-v22.14.0-win-x64.zip").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(parse_shasums256(text, "missing.zip"), None);
    }

    #[test]
    fn builds_platform_archive_name() {
        let name = platform_archive_name("v22.14.0").unwrap();
        assert!(name.starts_with("node-v22.14.0-"));
        if cfg!(target_os = "windows") {
            assert!(name.ends_with(".zip"));
        } else {
            assert!(name.ends_with(".tar.gz"));
        }
    }

    #[test]
    fn default_mirrors_include_official_and_npmmirror() {
        let urls = mirror_base_urls("v22.14.0");
        assert!(urls.iter().any(|u| u.contains("nodejs.org/dist/v22.14.0")));
        assert!(urls
            .iter()
            .any(|u| u.contains("npmmirror.com/mirrors/node/v22.14.0")));
    }

    #[test]
    fn has_node_binary_detects_executable_in_temp_dir() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!has_node_binary(tmp.path()));
        #[cfg(windows)]
        std::fs::write(tmp.path().join("node.exe"), b"").unwrap();
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let p = tmp.path().join("node");
            std::fs::write(&p, b"#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(has_node_binary(tmp.path()));
    }
}
