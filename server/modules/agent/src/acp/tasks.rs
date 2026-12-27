use crate::acp::{acp_config, agent_install::Monitor};
use crate::acp::{client, discover, AcpManager};
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;

pub use crate::acp::TaskAction;
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    id: u64,
    agent_id: String,
    status: String,
    stage: String,
    message: String,
    bytes: u64,
    total: Option<u64>,
    percent: Option<u8>,
    started_at: u64,
    target_version: Option<String>,
    log: Vec<String>,
    result: Option<client::HandshakeInfo>,
}
type Snapshot = BTreeMap<String, Progress>;
pub struct Tasks(watch::Sender<Snapshot>);
impl Default for Tasks {
    fn default() -> Self {
        Self(watch::channel(BTreeMap::new()).0)
    }
}
impl Tasks {
    pub fn subscribe(&self) -> watch::Receiver<Snapshot> {
        self.0.subscribe()
    }
    pub fn cancel(&self, id: u64) -> bool {
        self.0.send_if_modified(|map| {
            let Some(t) = map
                .values_mut()
                .find(|t| t.id == id && t.status == "running")
            else {
                return false;
            };
            t.status = "cancelling".into();
            true
        })
    }
    pub fn shutdown(&self) {
        self.0.send_modify(|m| {
            for t in m.values_mut() {
                if t.status == "running" {
                    t.status = "cancelling".into()
                }
            }
        });
    }
    pub fn clear_agent(&self, id: &str) {
        self.0.send_if_modified(|m| m.remove(id).is_some());
    }
}
struct Job {
    tasks: watch::Sender<Snapshot>,
    agent: String,
}
const MAX_TASK_LOG_LINES: usize = 80;

fn display_path(path: &std::path::Path) -> String {
    let raw = path.display().to_string();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_owned()
}

fn push_task_log(t: &mut Progress, line: impl Into<String>) {
    let line = line.into();
    if line.is_empty() {
        return;
    }
    if t.log.last().is_some_and(|prev| prev == &line) {
        return;
    }
    if t.log.len() >= MAX_TASK_LOG_LINES {
        t.log.remove(0);
    }
    eprintln!("[agent-task][{}][#{}] {}", t.agent_id, t.id, line);
    t.log.push(line);
}

impl Monitor for Job {
    fn cancelled(&self) -> bool {
        self.tasks.borrow()[&self.agent].status == "cancelling"
    }
    fn report(&self, stage: &str, message: &str, bytes: u64, total: Option<u64>) {
        self.report_percent(stage, message, bytes, total, None);
    }
    fn report_percent(
        &self,
        stage: &str,
        message: &str,
        bytes: u64,
        total: Option<u64>,
        percent: Option<u8>,
    ) {
        self.tasks.send_if_modified(|map| {
            let t = map.get_mut(&self.agent).unwrap();
            let next_percent = percent.or(t.percent);
            if t.message == message
                && t.bytes == bytes
                && t.total == total
                && t.percent == next_percent
            {
                return false;
            }
            if t.message != message {
                push_task_log(t, message);
            }
            t.stage = stage.into();
            t.message = message.into();
            t.bytes = bytes;
            t.total = total;
            t.percent = next_percent;
            true
        });
    }
}
impl Job {
    async fn uninstall(
        &self,
        manager: Arc<AcpManager>,
        version: String,
    ) -> Result<Option<client::HandshakeInfo>> {
        self.report_percent(
            "uninstall",
            &format!("准备卸载 {} 托管版本 {version}", self.agent),
            0,
            None,
            Some(15),
        );
        let _guard = manager.setup.lock().await;
        let package = crate::acp::agent_install::PACKAGES
            .iter()
            .find(|p| p.id == self.agent)
            .context("未知托管程序")?;
        let dir = package.version_dir(&version)?.canonicalize()?;
        let exe = package.installed_path(&version).ok();
        let pretty_dir = display_path(&dir);
        self.report_percent(
            "uninstall",
            &format!("检查托管目录：{pretty_dir}"),
            0,
            None,
            Some(30),
        );
        ensure!(
            !manager
                .sessions
                .read()
                .await
                .values()
                .any(|s| s.agent_id == self.agent),
            "仍有活动会话，请先关闭"
        );
        for cfg in acp_config::load()?.agents {
            let command = std::path::Path::new(&cfg.command);
            let points_to_dir = command.canonicalize().is_ok_and(|p| p.starts_with(&dir));
            if cfg.id != self.agent && points_to_dir {
                anyhow::bail!("请先解除关联自定义 Agent ({}) 的接入", cfg.id);
            }
        }
        if !self.tasks.send_if_modified(|map| {
            let t = map.get_mut(&self.agent).unwrap();
            if t.status != "running" {
                return false;
            }
            t.status = "saving".into();
            t.stage = "uninstall".into();
            t.percent = Some(55);
            let msg = format!("正在清理 {} 的登录信息", self.agent);
            push_task_log(t, msg.clone());
            t.message = msg;
            true
        }) {
            return Ok(None);
        }
        let _ = acp_config::remove(&self.agent);
        let _ = acp_config::clear_isolated_auth_dir(&self.agent);
        let _ = crate::acp::auth::clear_host_cli_auth(&self.agent, exe.as_deref()).await;
        self.report_percent(
            "uninstall",
            &format!("正在删除托管目录：{pretty_dir}"),
            0,
            None,
            Some(80),
        );
        tokio::task::spawn_blocking(move || package.uninstall_version(&version)).await??;
        self.report_percent(
            "uninstalled",
            "已卸载托管版本并清理登录信息",
            0,
            None,
            Some(100),
        );
        Ok(None)
    }
    async fn run(
        self: Arc<Self>,
        manager: Arc<AcpManager>,
        install: bool,
        methods_only: bool,
        method: Option<String>,
    ) -> Result<Option<client::HandshakeInfo>> {
        let existing = acp_config::load()?
            .agents
            .into_iter()
            .find(|c| c.id == self.agent);
        let migrate = existing.as_ref().is_some_and(discover::legacy_codex);
        ensure!(
            !install || migrate || existing.is_none(),
            "请先解除已有接入"
        );
        let target = self.tasks.borrow()[&self.agent].target_version.clone();
        let switching = target.is_some();
        let mut cfg = if let Some(version) = target {
            let mut cfg = existing.clone().context("请先接入 Agent")?;
            let p = crate::acp::agent_install::PACKAGES
                .iter()
                .find(|p| p.id == self.agent)
                .context("不支持更换自定义程序")?;
            ensure!(
                p.managed_version(std::path::Path::new(&cfg.command))
                    .is_some(),
                "仅允许切换托管版本"
            );
            self.report(
                "upgrade",
                &format!("准备验证 {version}，保留原版本"),
                0,
                None,
            );
            let job = self.clone();
            let path =
                tokio::task::spawn_blocking(move || p.install_version(&version, job.as_ref()))
                    .await??;
            cfg.command = path.to_str().context("路径编码无效")?.to_owned();
            cfg
        } else if migrate {
            ensure!(
                install || method.is_some(),
                "请在 Agent 设置中选择升级并验证"
            );
            self.report("upgrade", "升级 Codex ACP 适配器", 0, None);
            let job = self.clone();
            let old = existing.clone().unwrap();
            tokio::task::spawn_blocking(move || discover::upgrade_codex(&old, job.as_ref()))
                .await??
        } else if let Some(cfg) = existing.as_ref() {
            cfg.clone()
        } else {
            let job = self.clone();
            tokio::task::spawn_blocking(move || {
                discover::prepare_with(&job.agent, install, job.as_ref())
            })
            .await??
        };
        // Explicit direct login uses a Codial-isolated auth directory so users can sign in
        // with a different account without touching their host CLI/desktop credentials.
        let scope_changed = if method.is_some() {
            let prev = cfg.auth_scope;
            cfg.auth_scope = acp_config::AuthScope::Isolated;
            prev != cfg.auth_scope
        } else {
            false
        };
        if self.cancelled() {
            return Ok(None);
        }
        if install && !migrate {
            self.report("installed", "已安装，等待登录", 0, None);
            return Ok(None);
        }
        if methods_only {
            self.report("initialize", "读取登录方式", 0, None)
        } else if method.is_some() {
            self.report("authenticate", "等待官方授权", 0, None)
        } else {
            self.report("detect", crate::acp::auth::hint(&self.agent), 0, None);
            self.report("initialize", "验证本机认证并协商 ACP", 0, None)
        }
        let mut rx = self.tasks.subscribe();
        let cancelled = async {
            while !self.cancelled() {
                if rx.changed().await.is_err() {
                    break;
                }
            }
        };
        let info = tokio::select! {
            result=client::probe_with(&cfg,method,Some(self.clone()),methods_only)=>result,
            _=cancelled=>return Ok(None)
        };
        if info.ok {
            let snapshot = AcpManager::snapshot_from_handshake(&info);
            if existing.is_none() || migrate || switching || scope_changed {
                let _guard = manager.setup.lock().await;
                ensure!(
                    acp_config::load()?
                        .agents
                        .into_iter()
                        .find(|a| a.id == self.agent)
                        == existing,
                    "配置已变更，请重新验证"
                );
                let mut save = false;
                self.tasks.send_modify(|map| {
                    let t = map.get_mut(&self.agent).unwrap();
                    if t.status == "running" {
                        t.status = "saving".into();
                        save = true;
                    }
                });
                if !save {
                    return Ok(None);
                }
                cfg.last_verified = Some(snapshot);
                acp_config::upsert(cfg)?;
            } else {
                let _ = acp_config::record_verification(&self.agent, snapshot);
            }
        }
        Ok(Some(info))
    }
}
static SEQ: AtomicU64 = AtomicU64::new(1);
pub fn start(manager: Arc<AcpManager>, id: String, action: TaskAction) -> Result<u64> {
    ensure!(
        acp_config::load()?.agents.iter().any(|a| a.id == id)
            || crate::acp::agent_install::PACKAGES
                .iter()
                .any(|p| p.id == id),
        "未知 Agent"
    );
    let target_version = action.target_version();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let job = Arc::new(Job {
        tasks: manager.tasks.0.clone(),
        agent: id.clone(),
    });
    ensure!(
        job.tasks.send_if_modified(|map| {
            if map
                .get(&id)
                .is_some_and(|t| matches!(t.status.as_str(), "running" | "saving" | "cancelling"))
            {
                return false;
            }
            map.insert(
                id.clone(),
                Progress {
                    id: seq,
                    target_version,
                    agent_id: id.clone(),
                    status: "running".into(),
                    stage: "detect".into(),
                    message: "检测本机环境".into(),
                    bytes: 0,
                    total: None,
                    percent: Some(5),
                    started_at: SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64,
                    log: vec!["检测本机环境".into()],
                    result: None,
                },
            );
            true
        }),
        "该 Agent 已有接入任务"
    );
    let methods_only = matches!(action, TaskAction::ListAuthMethods);
    tokio::spawn(async move {
        let result = match action {
            TaskAction::UninstallVersion { uninstall_version } => {
                job.uninstall(manager, uninstall_version).await
            }
            TaskAction::Install => job.clone().run(manager, true, false, None).await,
            TaskAction::ListAuthMethods => job.clone().run(manager, false, true, None).await,
            TaskAction::Authenticate { method_id, .. } => {
                job.clone()
                    .run(manager, false, false, Some(method_id))
                    .await
            }
            TaskAction::Verify | TaskAction::SwitchVersion { .. } => {
                job.clone().run(manager, false, false, None).await
            }
        };
        job.tasks.send_modify(|map| {
            let t = map.get_mut(&id).unwrap();
            let (status, msg) = match result {
                Ok(None) if t.stage == "uninstalled" => ("completed", t.message.clone()),
                Ok(None) if t.stage == "installed" => ("completed", "已安装，等待登录".into()),
                Ok(None) => ("cancelled", "已取消".into()),
                Ok(Some(info)) => {
                    let outcome = if info.ok {
                        ("completed", "会话验证通过".into())
                    } else if info.auth_required {
                        let msg = if methods_only {
                            "请选择登录方式".to_owned()
                        } else if let Some(err) = info
                            .error
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            err.to_owned()
                        } else {
                            crate::acp::auth::hint(&id).to_owned()
                        };
                        ("waiting", msg)
                    } else {
                        ("failed", info.error.clone().unwrap_or_default())
                    };
                    t.result = Some(info);
                    outcome
                }
                Err(e) => ("failed", format!("{e:#}")),
            };
            if t.status == "cancelling" {
                t.status = "cancelled".into();
                t.message = "已取消".into();
                push_task_log(t, "任务已取消");
            } else {
                t.status = status.into();
                t.message = msg.clone();
                if status == "completed" {
                    t.percent = Some(100);
                }
                let final_line = match status {
                    "failed" => format!("失败：{msg}"),
                    "completed" => format!("完成：{msg}"),
                    _ => msg,
                };
                push_task_log(t, final_line);
            }
        })
    });
    Ok(seq)
}
