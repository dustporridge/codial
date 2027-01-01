use std::{collections::BTreeMap, env, fs, path::PathBuf};

fn main() {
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
