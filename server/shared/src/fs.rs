use crate::{CodialError, Result};
use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};

/// Atomically writes bytes to `target` using a sibling temporary file + rename.
pub fn atomic_write(target: &Path, bytes: &[u8]) -> Result<()> {
    let parent = target
        .parent()
        .ok_or_else(|| CodialError::invalid_input("target path has no parent directory"))?;
    fs::create_dir_all(parent).map_err(|e| {
        CodialError::internal(format!("failed to create dir {}: {e}", parent.display()))
    })?;

    let file_name = target.file_name().and_then(|n| n.to_str()).unwrap_or("tmp");
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = parent.join(format!(".{file_name}.{pid}.{nanos}.tmp"));

    let write_res = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(CodialError::internal(format!(
            "failed to write temp file {}: {err}",
            tmp_path.display()
        )));
    }

    if let Err(err) = fs::rename(&tmp_path, target) {
        // Windows rename does not overwrite existing files atomically via std::fs::rename in some cases
        if target.exists() {
            let _ = fs::remove_file(target);
            if let Err(err2) = fs::rename(&tmp_path, target) {
                let _ = fs::remove_file(&tmp_path);
                return Err(CodialError::internal(format!(
                    "failed to replace {}: {err2}",
                    target.display()
                )));
            }
        } else {
            let _ = fs::remove_file(&tmp_path);
            return Err(CodialError::internal(format!(
                "failed to rename {} -> {}: {err}",
                tmp_path.display(),
                target.display()
            )));
        }
    }
    Ok(())
}

/// Lexically normalizes a path without requiring it to exist on disk.
pub fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Resolves the deepest existing ancestor via `fs::canonicalize` and appends remaining normalized components.
fn canonical_or_normalized(path: &Path) -> PathBuf {
    let norm = normalize_path(path);
    if let Ok(canon) = fs::canonicalize(&norm) {
        return canon;
    }
    let mut tail = Vec::new();
    let mut cur = norm.as_path();
    while let Some(parent) = cur.parent() {
        if let Some(name) = cur.file_name() {
            tail.push(name.to_os_string());
        }
        if let Ok(canon) = fs::canonicalize(parent) {
            let mut out = canon;
            for part in tail.into_iter().rev() {
                out.push(part);
            }
            return out;
        }
        cur = parent;
    }
    norm
}

/// Checks whether `candidate` is strictly inside or equal to `root` after canonicalization/normalization.
pub fn is_within_root(root: &Path, candidate: &Path) -> bool {
    let norm_root = canonical_or_normalized(root);
    let norm_cand = canonical_or_normalized(candidate);
    norm_cand.starts_with(&norm_root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_creates_and_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("nested").join("note.md");
        atomic_write(&target, b"hello").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "hello");
        atomic_write(&target, b"updated").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "updated");
    }

    #[test]
    fn within_root_rejects_escape() {
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("a").join("b");
        let outside = dir.path().join("..").join("escape");
        assert!(is_within_root(dir.path(), &inside));
        assert!(!is_within_root(dir.path(), &outside));
    }
}
