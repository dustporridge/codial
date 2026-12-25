//! Independent javac oracle for named top-level and member types. No classpath required.
use anyhow::{ensure, Result};
use codial_classifier::{model::MethodOrigin, scan};
use std::{path::PathBuf, process::Command};

#[test]
#[ignore = "requires JDK 21 and CODIAL_JAVA_ROOT"]
fn declared_members_match_javac() -> Result<()> {
    let root = PathBuf::from(std::env::var("CODIAL_JAVA_ROOT")?).canonicalize()?;
    let files = scan::source_files(&root).collect::<Result<Vec<_>, _>>()?;
    let paths: Vec<_> = files
        .iter()
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|s| s == "java"))
        .map(|e| e.path().to_string_lossy().into_owned())
        .collect();
    ensure!(!paths.is_empty(), "no Java files");
    let tmp = tempfile::tempdir()?;
    let list = tmp.path().join("sources.txt");
    std::fs::write(&list, paths.join("\n"))?;
    let output = Command::new("java")
        .args(["tests/java/Declarations.java"])
        .arg(list)
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut expected = String::from_utf8(output.stdout)?
        .lines()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let result = scan::project("audit", &root, &["java".into()])?;
    let mut got = Vec::new();
    let mut inherited = 0;
    for u in &result.units {
        let kind = if u.declaration_kind == "annotation" {
            "ANNOTATION_TYPE".into()
        } else {
            u.declaration_kind.to_uppercase()
        };
        got.push(format!("{}\t{kind}", u.fqn));
        for m in &u.methods {
            if m.origin == Some(MethodOrigin::Declared) {
                let params = m
                    .params
                    .iter()
                    .map(|p| p.ty.replace(char::is_whitespace, ""))
                    .collect::<Vec<_>>()
                    .join(",");
                got.push(format!("{}#{}({params})", u.fqn, m.name));
            } else {
                inherited += 1;
            }
        }
    }
    got.sort();
    expected.sort();
    eprintln!(
        "files={} named={} declared={} derived={} diagnostics={:?}",
        paths.len(),
        result.units.len(),
        got.len() - result.units.len(),
        inherited,
        result.diagnostics()
    );
    let missing: Vec<_> = expected
        .iter()
        .filter(|x| got.binary_search(x).is_err())
        .take(12)
        .collect();
    let extra: Vec<_> = got
        .iter()
        .filter(|x| expected.binary_search(x).is_err())
        .take(12)
        .collect();
    ensure!(
        got == expected,
        "javac={} classifier={} missing={missing:?} extra={extra:?}",
        expected.len(),
        got.len()
    );
    Ok(())
}
