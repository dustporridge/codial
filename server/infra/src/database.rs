use anyhow::{bail, ensure, Context, Result};
use codial_application::query::items;
use rusqlite::{params, Connection, OpenFlags};
use serde_json::{json, Value};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn tbls() -> Command {
    let mut cmd = Command::new(std::env::var_os("CODIAL_TBLS").unwrap_or_else(|| "tbls".into()));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}
pub fn read(root: &Path, key: &str, id: &str) -> Result<Value> {
    if key == "tbls" {
        let version = tbls()
            .arg("version")
            .stdin(Stdio::null())
            .output()
            .ok()
            .filter(|r| r.status.success())
            .map(|r| String::from_utf8_lossy(&r.stdout).trim().to_string());
        return Ok(json!({"available":version.is_some(),"version":version}));
    }
    let path = root.join("codial/analysis.sqlite3");
    let db = if path.try_exists()? {
        Some(Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?)
    } else {
        None
    };
    let db = match db {
        Some(db) if super::reviews::has(&db, "external_databases")? => db,
        _ if matches!(key, "tables" | "list") => return Ok(json!([])),
        _ => bail!("未配置数据库"),
    };
    if matches!(key, "tables" | "list") {
        let mut stmt = db.prepare("SELECT options,snapshot FROM external_databases ORDER BY id")?;
        let mut rows = stmt.query([])?;
        let mut result = Vec::new();
        while let Some(row) = rows.next()? {
            let mut cfg: Value = serde_json::from_str(&row.get::<_, String>(0)?)?;
            let snapshot: Value = serde_json::from_str(&row.get::<_, String>(1)?)?;
            let tables = items(&snapshot, "tables");
            if key == "tables" {
                result.extend_from_slice(tables);
            } else {
                cfg["tableCount"] = json!(tables.len());
                if !snapshot.is_null() {
                    cfg["lastSnapshotAt"] = snapshot["generatedAt"].clone();
                }
                result.push(cfg);
            }
        }
        return Ok(Value::Array(result));
    }
    ensure!(
        matches!(key, "options" | "profile" | "snapshot"),
        "无效数据库字段"
    );
    let row: String = db
        .query_row(
            &format!("SELECT {key} FROM external_databases WHERE id=?"),
            [id],
            |r| r.get(0),
        )
        .context("找不到数据库")?;
    if key == "profile" {
        return super::credentials::decode(&row, id);
    }
    let v: Value = serde_json::from_str(&row)?;
    ensure!(key != "snapshot" || !v.is_null(), "尚未生成快照");
    Ok(v)
}
pub fn write(root: &Path, action: &str, id: &str, data: &Value) -> Result<()> {
    let mut db = Connection::open(root.join("codial/analysis.sqlite3"))?;
    let tx = db.transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS external_databases(id TEXT PRIMARY KEY,options TEXT NOT NULL,profile TEXT NOT NULL,snapshot TEXT NOT NULL DEFAULT 'null');")?;
    let changed=match action{
        "save"=>tx.execute("INSERT INTO external_databases(id,options,profile) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET
         options=json_patch(options,excluded.options), profile=CASE WHEN excluded.profile='null' THEN profile ELSE excluded.profile END,
         snapshot=CASE WHEN excluded.profile!='null' AND excluded.profile!=profile THEN 'null' ELSE snapshot END",
            params![id,data["options"].to_string(),super::credentials::encode(&data["profile"],id)?])?,
        "remove"=>tx.execute("DELETE FROM external_databases WHERE id=?",[id])?,
        "snapshot"=>tx.execute("UPDATE external_databases SET snapshot=? WHERE id=?",params![data.to_string(),id])?,
        _=>bail!("未知数据库操作")
    };
    ensure!(changed == 1, "数据库记录不存在");
    tx.commit()?;
    Ok(())
}

fn sqlite(path: &Path, options: &Value) -> Result<Value> {
    ensure!(path.is_file(), "SQLite 文件不存在");
    let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let tx = db.transaction()?;
    let mut result = Vec::new();
    let mut names=tx.prepare("SELECT name FROM sqlite_schema WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY name")?;
    let mut columns =
        tx.prepare("SELECT name,type,\"notnull\",pk FROM pragma_table_info(?) ORDER BY cid")?;
    let mut foreign = tx.prepare(
        "SELECT id,\"table\",\"from\",\"to\" FROM pragma_foreign_key_list(?) ORDER BY id,seq",
    )?;
    for name in names.query_map([], |r| r.get::<_, String>(0))? {
        let key = name?;
        let matches = |field: &str| {
            items(options, field)
                .iter()
                .filter_map(Value::as_str)
                .any(|pattern| {
                    tx.query_row("SELECT ? GLOB ?", [key.as_str(), pattern], |r| {
                        r.get::<_, bool>(0)
                    })
                    .unwrap_or(false)
                })
        };
        if (!items(options, "include").is_empty() && !matches("include")) || matches("exclude") {
            continue;
        }
        let cols=columns.query_map([&key],|r|{
            let primary=r.get::<_,i64>(3)?>0;
            Ok(json!({"name":r.get::<_,String>(0)?,"type":r.get::<_,String>(1)?,"nullable":!primary&&!r.get::<_,bool>(2)?,"primaryKey":primary}))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut rel = std::collections::BTreeMap::new();
        let mut rows = foreign.query([&key])?;
        while let Some(row) = rows.next()? {
            let table = row.get::<_, String>(1)?;
            let item = rel
                .entry(row.get::<_, i64>(0)?)
                .or_insert_with(|| json!({"from":[],"to":[],"toTable":table}));
            item["from"]
                .as_array_mut()
                .unwrap()
                .push(json!(row.get::<_, String>(2)?));
            if let Some(column) = row.get::<_, Option<String>>(3)? {
                item["to"].as_array_mut().unwrap().push(json!(column));
            }
        }
        result.push(json!({"db":options["id"],"key":key,"schema":"main","columns":cols,"relations":rel.into_values().collect::<Vec<_>>()}));
    }
    Ok(Value::Array(result))
}

fn encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
fn connection(p: &Value, cfg: &Value) -> Result<String> {
    if let Some(env) = cfg["dsnEnv"]
        .as_str()
        .filter(|s| s.starts_with("CODIAL_DSN_"))
    {
        return std::env::var(env).context("找不到已配置的连接环境变量");
    }
    let field = |k: &str| p[k].as_str().unwrap_or_default();
    let driver = field("driver");
    if driver == "custom" {
        return Ok(field("dsn").to_owned());
    }
    let host = field("host");
    ensure!(
        !driver.is_empty() && !host.is_empty() && !host.contains(['@', '/', '?', '#']),
        "数据库连接信息不完整"
    );
    let mut url = format!("{driver}://");
    if !field("user").is_empty() {
        url += &format!("{}:{}@", encode(field("user")), encode(field("password")));
    }
    if host.contains(':') && !host.starts_with('[') {
        url += &format!("[{host}]");
    } else {
        url += host;
    }
    if let Some(port) = p["port"].as_u64() {
        url += &format!(":{port}");
    }
    url += &format!("/{}", encode(field("database")));
    let mut params = p["params"].as_object().cloned().unwrap_or_default();
    if let Some(security) = p["security"].as_str().filter(|s| !s.is_empty()) {
        let key = match driver {
            "postgres" | "redshift" => "sslmode",
            "sqlserver" => "encrypt",
            _ => "tls",
        };
        params.insert(key.into(), json!(security));
    }
    let args: Vec<_> = params
        .iter()
        .filter_map(|(k, v)| Some(format!("{}={}", encode(k), encode(v.as_str()?))))
        .collect();
    if !args.is_empty() {
        url.push('?');
        url += &args.join("&");
    }
    Ok(url)
}

pub fn inspect(root: &Path, profile: &Value, options: &Value) -> Result<Value> {
    if profile["driver"] == "sqlite" {
        let file = profile["file"].as_str().context("缺少 SQLite 文件")?;
        return sqlite(&root.join(file), options);
    }
    let dsn = connection(profile, options)?;
    let mut cmd = tbls();
    cmd.args(["out", "-t", "json", "--sort"]);
    for key in ["include", "exclude"] {
        for filter in items(options, key).iter().filter_map(Value::as_str) {
            cmd.arg(format!("--{key}")).arg(filter);
        }
    }
    let mut child = cmd
        .env("TBLS_DSN", dsn)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("无法运行 tbls，请配置 CODIAL_TBLS")?;
    let stdout = child.stdout.take().context("tbls 输出不可用")?;
    let reader = std::thread::spawn(move || {
        let mut raw = Vec::new();
        stdout
            .take(64 * 1024 * 1024)
            .read_to_end(&mut raw)
            .map(|_| raw)
    });
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "tbls 读取失败，请检查连接配置");
            break;
        }
        if start.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("tbls 超时");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let raw = reader
        .join()
        .map_err(|_| anyhow::anyhow!("无法处理 tbls 输出"))??;
    let data: Value = serde_json::from_slice(&raw)?;
    let tables = data["tables"].as_array().context("tbls 缺少表信息")?;
    let prefix = options["defaultSchema"].as_str().map(|s| format!("{s}."));
    let mut result = Vec::new();
    for t in tables {
        let Some(name) = t["name"].as_str().or_else(|| t["table_name"].as_str()) else {
            continue;
        };
        let key = prefix
            .as_ref()
            .and_then(|s| name.strip_prefix(s))
            .unwrap_or(name);
        let cols:Vec<_>=items(t,"columns").iter().map(|c|json!({"name":c["name"],"type":c["type"],"nullable":c["nullable"]!=false,"primaryKey":c["primary"]==true||c["primaryKey"]==true,"comment":c["comment"],"unique":c["unique"]==true})).collect();
        let relations:Vec<_>=items(t,"relations").iter().chain(items(&data,"relations").iter().filter(|r|r["table"]==name)).map(|r|json!({"from":r["columns"],"to":r["parent_columns"],"toTable":r["parent_table"]})).collect();
        result.push(json!({"db":options["id"],"key":key,"schema":options["defaultSchema"],"columns":cols,"relations":relations,"comment":t["comment"]}));
    }
    Ok(Value::Array(result))
}
