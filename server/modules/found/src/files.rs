use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};
use tempfile::NamedTempFile;

pub fn prepare(root: &Path) -> Result<()> {
    known_folder(root, "docs")?;
    known_folder(root, "skills")?;
    Ok(())
}
fn known_folder(root: &Path, name: &str) -> Result<std::path::PathBuf> {
    ensure!(!root.as_os_str().is_empty(), "请先打开工作区");
    let root = root.canonicalize()?;
    let codial_dir = root.join("codial");
    if !codial_dir.try_exists()? {
        fs::create_dir(&codial_dir)?;
    }
    let base = codial_dir.canonicalize()?;
    ensure!(base.starts_with(&root), "工作区数据目录已重定向");
    let dir = base.join(name);
    if !dir.try_exists()? {
        fs::create_dir(&dir)?;
    }
    let resolved = dir.canonicalize()?;
    ensure!(
        resolved.parent() == Some(&base)
            && resolved.is_dir()
            && resolved.file_name() == dir.file_name(),
        "知识目录不可用"
    );
    Ok(resolved)
}
pub fn create_asset(root: &Path, folder: &str, stem: &str, content: &str) -> Result<String> {
    ensure!(matches!(folder, "docs" | "skills"), "目标目录不可用");
    let dir = known_folder(root, folder)?;
    let mut temp = NamedTempFile::new_in(&dir)?;
    temp.write_all(content.as_bytes())?;
    temp.as_file().sync_all()?;
    for i in 1..=10000 {
        let file = if i == 1 {
            format!("{stem}.md")
        } else {
            format!("{stem}-{i}.md")
        };
        let path = dir.join(&file);
        if path.try_exists()? {
            continue;
        }
        temp.persist_noclobber(path)?;
        return Ok(format!("codial/{folder}/{file}"));
    }
    anyhow::bail!("同名文件过多")
}

pub fn directories(root: &Path, cwd: Option<&str>) -> Result<Value> {
    let path = cwd.filter(|p| !p.is_empty()).map(Path::new).unwrap_or(root);
    let path = std::path::absolute(path)?;
    let mut entries = Vec::new();
    for item in fs::read_dir(&path)?.flatten() {
        if item.file_name().to_string_lossy().starts_with('.')
            || !item.file_type().is_ok_and(|t| t.is_dir())
        {
            continue;
        }
        let next = item.path();
        let name = next.file_name().context("目录名不可用")?.to_string_lossy();
        let more = fs::read_dir(&next).is_ok_and(|mut iter| {
            iter.any(|f| f.is_ok_and(|e| e.file_type().is_ok_and(|t| t.is_dir())))
        });
        entries.push(json!({"name":name,"path":next,"hasChildren":more}));
    }
    entries.sort_by_key(|v| v["name"].as_str().unwrap_or_default().to_lowercase());
    #[cfg(windows)]
    let roots: Vec<_> = ('A'..='Z')
        .map(|c| format!("{c}:\\"))
        .filter(|r| Path::new(r).is_dir())
        .collect();
    #[cfg(not(windows))]
    let roots = vec!["/"];
    Ok(json!({"cwd":path,"parent":path.parent(),"entries":entries,"roots":roots}))
}

#[cfg(windows)]
pub fn pick(body: &Value, file: bool) -> Value {
    use windows_sys::Win32::{
        System::Com::*,
        UI::{Controls::Dialogs::*, Shell::*},
    };
    let wide = |v: &str| v.encode_utf16().chain([0]).collect::<Vec<_>>();
    let title = wide(body["title"].as_str().unwrap_or("选择路径"));
    let start = wide(body["startDir"].as_str().unwrap_or_default());
    let filter = body["filter"].as_str().unwrap_or("*.*").replace('\0', "");
    let filters = wide(&format!("文件\0{filter}\0所有文件\0*.*\0"));
    let mut buffer = vec![0u16; 32768];
    // SAFETY: The dialog calls are synchronous. All UTF-16 buffers outlive them,
    // the output has room for MAX_PATH and the PIDL is released on every success path.
    let ok = unsafe {
        if file {
            let mut spec = OPENFILENAMEW {
                lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
                lpstrFile: buffer.as_mut_ptr(),
                nMaxFile: buffer.len() as u32,
                lpstrTitle: title.as_ptr(),
                lpstrInitialDir: start.as_ptr(),
                lpstrFilter: filters.as_ptr(),
                Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST,
                ..Default::default()
            };
            GetOpenFileNameW(&mut spec) != 0
        } else {
            if CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) < 0 {
                return json!({"cancelled":false,"error":"无法初始化目录选择器，请输入路径"});
            }
            let dialog = BROWSEINFOW {
                lpszTitle: title.as_ptr(),
                ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX,
                ..Default::default()
            };
            let ptr = SHBrowseForFolderW(&dialog);
            let result = !ptr.is_null() && SHGetPathFromIDListW(ptr, buffer.as_mut_ptr()) != 0;
            CoTaskMemFree(ptr.cast());
            CoUninitialize();
            result
        }
    };
    let path = ok.then(|| {
        String::from_utf16_lossy(
            &buffer[..buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len())],
        )
    });
    json!({"cancelled":!ok,"path":path})
}
#[cfg(not(windows))]
pub fn pick(body: &Value, file: bool) -> Value {
    let mut command = if cfg!(target_os = "macos") {
        let mut cmd = std::process::Command::new("osascript");
        cmd.args([
            "-e",
            if file {
                "POSIX path of (choose file)"
            } else {
                "POSIX path of (choose folder)"
            },
        ]);
        cmd
    } else {
        let mut cmd = std::process::Command::new("zenity");
        cmd.arg("--file-selection");
        if !file {
            cmd.arg("--directory");
        }
        if let Some(title) = body["title"].as_str() {
            cmd.arg(format!("--title={title}"));
        }
        cmd
    };
    match command.output() {
        Ok(out) if out.status.success() => {
            json!({"cancelled":false,"path":String::from_utf8_lossy(&out.stdout).trim_end()})
        }
        Ok(_) => json!({"cancelled":true}),
        Err(_) => json!({"cancelled":false,"error":"缺少系统路径选择工具，请输入路径"}),
    }
}
