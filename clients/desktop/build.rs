use std::{collections::BTreeMap, env, fs, path::PathBuf, process::Command};

fn emit_build_version() {
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string());
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let repo_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .unwrap_or(&manifest_dir);
    let git_dir = repo_root.join(".git");
    let head_path = git_dir.join("HEAD");
    if head_path.exists() {
        println!("cargo:rerun-if-changed={}", head_path.display());
        if let Ok(head) = fs::read_to_string(&head_path) {
            if let Some(rest) = head.trim().strip_prefix("ref: ") {
                let ref_path = git_dir.join(rest);
                if ref_path.exists() {
                    println!("cargo:rerun-if-changed={}", ref_path.display());
                }
            }
        }
    }

    let hash = Command::new("git")
        .args(["rev-parse", "--short=7", "HEAD"])
        .current_dir(repo_root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());

    let label = if hash == "unknown" {
        format!("v{version}")
    } else {
        format!("v{version} ({hash})")
    };
    println!("cargo:rustc-env=CODIAL_GIT_HASH={hash}");
    println!("cargo:rustc-env=CODIAL_BUILD_LABEL={label}");
}

fn main() {
    emit_build_version();
    println!("cargo:rerun-if-changed=assets/icons");
    let manifest = fs::read_to_string("assets/icons/manifest.json").unwrap();
    let names: BTreeMap<String, String> = serde_json::from_str(&manifest).unwrap();
    let mut variants = String::new();
    let mut paths = String::new();
    let mut files = BTreeMap::new();
    for (name, file) in names {
        assert!(name.chars().all(|c| c.is_ascii_alphanumeric()));
        assert!(
            file.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        );
        variants.push_str(&format!("{name},"));
        let path = format!("lucide/{file}.svg");
        paths.push_str(&format!("Self::{name} => {path:?},"));
        files.insert(path.clone(), format!("({path:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/assets/icons/{path}\"))),"));
    }
    let entries = files.into_values().collect::<String>();
    let output = format!(
        r#"
        #[allow(dead_code)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum IconName {{ {variants} }}
        impl IconName {{
            pub fn path(self) -> &'static str {{ match self {{ {paths} }} }}
        }}
        static FILES: &[(&str, &[u8])] = &[{entries}];
    "#
    );
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("icons.rs"),
        output,
    )
    .unwrap();
}
