use crate::{query::items, Workspace};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};

pub fn drivers() -> Value {
    let mut choices = Vec::new();
    for (id, label, port) in [
        ("postgres", "PostgreSQL", 5432),
        ("mysql", "MySQL", 3306),
        ("mariadb", "MariaDB", 3306),
        ("sqlserver", "SQL Server", 1433),
        ("clickhouse", "ClickHouse", 9000),
        ("redshift", "Amazon Redshift", 5439),
    ] {
        choices.push(json!({"id":id,"label":label,"scheme":id,"defaultPort":port,"fields":["host","port","database","user","password"]}));
    }
    choices.push(json!({"id":"sqlite","label":"SQLite","scheme":"sqlite","fields":["file"],"note":"使用 Rust 服务端内置的 SQLite 只读连接"}));
    choices.push(json!({"id":"custom","label":"自定义连接串","fields":["dsn"]}));
    json!({"drivers":choices,"dsnExamples":[{"label":"PostgreSQL","example":"postgres://user@localhost:5432/example"}]})
}

fn endpoint(profile: &Value) -> String {
    let text = |key: &str| profile[key].as_str().unwrap_or("");
    match text("driver") {
        "sqlite" => std::path::Path::new(text("file"))
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        "custom" => "自定义连接串".into(),
        _ => format!("{}/{}", text("host"), text("database")),
    }
}
fn validate(p: &Value) -> Result<()> {
    let driver = p["driver"].as_str().context("缺少驱动")?;
    ensure!(
        items(&drivers(), "drivers")
            .iter()
            .any(|d| d["id"] == driver),
        "不支持的数据库驱动"
    );
    let required = match driver {
        "sqlite" => "file",
        "custom" => "dsn",
        _ => "host",
    };
    ensure!(
        p[required].as_str().is_some_and(|s| !s.trim().is_empty()),
        "缺少连接参数 {required}"
    );
    if let Some(port) = p.get("port").filter(|p| !p.is_null()) {
        ensure!(
            port.as_u64().is_some_and(|p| (1..=65535).contains(&p)),
            "端口不可用"
        );
    }
    Ok(())
}

impl Workspace {
    pub fn databases(&self) -> Result<Value> {
        if self.root.as_os_str().is_empty() {
            return Ok(json!([]));
        }
        self.repo.database_read(&self.root, "list", "")
    }
    pub fn tables(&self) -> Result<Value> {
        if self.root.as_os_str().is_empty() {
            return Ok(json!([]));
        }
        self.repo.database_read(&self.root, "tables", "")
    }
    pub fn database_get(&self, key: &str, id: &str) -> Result<Value> {
        ensure!(!self.root.as_os_str().is_empty(), "请先打开工作区");
        match key {
            "connections" => {
                let mut p = self.repo.database_read(&self.root, "profile", id)?;
                let desc = endpoint(&p);
                if let Some(fields) = p.as_object_mut() {
                    for k in ["password", "dsn", "params"] {
                        fields.remove(k);
                    }
                }
                Ok(json!({"profile":p,"endpoint":desc}))
            }
            "databases" => self.repo.database_read(&self.root, "snapshot", id),
            "drivers" => Ok(drivers()),
            "tbls/status" => self.repo.database_read(&self.root, "tbls", ""),
            _ => bail!("未知数据库查询"),
        }
    }
    pub fn database_change(&self, op: &str, body: &Value) -> Result<Value> {
        ensure!(!self.root.as_os_str().is_empty(), "请先打开工作区");
        let supplied = body["id"].as_str().filter(|s| !s.is_empty());
        let generated = format!("db-{}", chrono::Utc::now().timestamp_micros());
        let id = supplied.unwrap_or(&generated);
        let read = |k: &str| self.repo.database_read(&self.root, k, id);
        let write = |action: &str, v: &Value| self.repo.database_write(&self.root, action, id, v);
        let mut options = json!({"id":id});
        for key in [
            "name",
            "driver",
            "defaultSchema",
            "include",
            "exclude",
            "dsnEnv",
        ] {
            if let Some(v) = body.get(key) {
                options[key] = v.clone();
            }
        }
        match op {
            "connections/test" => {
                validate(&body["profile"])?;
                let result = self
                    .repo
                    .inspect_tables(&self.root, &body["profile"], &options);
                Ok(match result {
                    Ok(tables) => {
                        json!({"ok":true,"tableCount":tables.as_array().map_or(0,Vec::len)})
                    }
                    Err(e) => json!({"ok":false,"message":e.to_string()}),
                })
            }
            "databases" | "connections/save" => {
                let mut p = if op == "connections/save" {
                    body["profile"].clone()
                } else {
                    Value::Null
                };
                if op == "connections/save" {
                    if supplied.is_some() {
                        if let Ok(old) = read("profile") {
                            if old["driver"] == p["driver"]
                                && old["host"] == p["host"]
                                && old["user"] == p["user"]
                                && old["port"] == p["port"]
                            {
                                for k in ["password", "dsn", "params"] {
                                    if p.get(k).is_none() && !old[k].is_null() {
                                        p[k] = old[k].clone();
                                    }
                                }
                            }
                        }
                    }
                    validate(&p)?;
                    options["driver"] = p["driver"].clone();
                    options["endpoint"] = json!(endpoint(&p));
                } else if let Some(env) = body["dsnEnv"].as_str() {
                    ensure!(
                        env.starts_with("CODIAL_DSN_")
                            && env.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
                        "请使用 CODIAL_DSN_ 开头的环境变量"
                    );
                }
                write("save", &json!({"options":options,"profile":p}))?;
                if op == "connections/save" {
                    Ok(json!({"id":id}))
                } else {
                    self.databases()
                }
            }
            "databases/remove" => {
                write("remove", &Value::Null)?;
                self.databases()
            }
            "databases/snapshot" => {
                let cfg = read("options")?;
                let p = read("profile")?;
                let tables = self.repo.inspect_tables(&self.root, &p, &cfg)?;
                let snap = json!({"db":id,"generatedAt":chrono::Utc::now().to_rfc3339(),"source":cfg["endpoint"],"tables":tables});
                write("snapshot", &snap)?;
                Ok(snap)
            }
            _ => bail!("未知数据库操作"),
        }
    }
}
