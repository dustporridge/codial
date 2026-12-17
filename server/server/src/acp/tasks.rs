use super::{client, discover, AcpManager};
use anyhow::{ensure, Context, Result};
use codial_infra::{acp_config, agent_install::Monitor};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum TaskAction {
    Install,
    Verify,
    ListAuthMethods,
    Authenticate {
        #[serde(rename = "methodId")]
        method_id: String,
        #[serde(default, rename = "targetVersion")]
        target_version: Option<String>,
    },
    SwitchVersion {
        #[serde(rename = "targetVersion")]
        target_version: String,
    },
    UninstallVersion {
        #[serde(rename = "uninstallVersion")]
        uninstall_version: String,
    },
}

impl TaskAction {
    pub fn from_legacy(
        install: bool,
        method_id: Option<String>,
        target_version: Option<String>,
        methods_only: bool,
        uninstall_version: Option<String>,
    ) -> Result<Self> {
        ensure!(
            uninstall_version.is_none()
                || (!methods_only && !install && method_id.is_none() && target_version.is_none()),
            "卸载不能与其他操作组合"
        );
        ensure!(
            !methods_only || (!install && method_id.is_none() && target_version.is_none()),
            "登录方式查询不能同时安装或授权"
        );
        ensure!(
            !install || (method_id.is_none() && target_version.is_none()),
            "安装不能同时授权或切换版本"
        );
        if let Some(version) = uninstall_version {
            return Ok(Self::UninstallVersion {
                uninstall_version: version,
            });
        }
        if methods_only {
            return Ok(Self::ListAuthMethods);
        }
        if install {
            return Ok(Self::Install);
        }
        if let Some(method_id) = method_id {
            return Ok(Self::Authenticate {
                method_id,
                target_version,
            });
        }
        if let Some(target_version) = target_version {
            return Ok(Self::SwitchVersion { target_version });
        }
        Ok(Self::Verify)
    }

    fn target_version(&self) -> Option<String> {
        match self {
            Self::Authenticate { target_version, .. } => target_version.clone(),
            Self::SwitchVersion { target_version } => Some(target_version.clone()),
            _ => None,
        }
    }
}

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
impl Monitor for Job {
    fn cancelled(&self) -> bool {
        self.tasks.borrow()[&self.agent].status == "cancelling"
    }
    fn report(&self, stage: &str, message: &str, bytes: u64, total: Option<u64>) {
        self.tasks.send_if_modified(|map| {
            let t = map.get_mut(&self.agent).unwrap();
            if t.message == message && t.bytes == bytes && t.total == total {
                return false;
            }
            if t.message != message {
                if t.log.len() >= 24 {
                    t.log.remove(0);
                }
                t.log.push(message.into());
            }
            t.stage = stage.into();
            t.message = message.into();
            t.bytes = bytes;
            t.total = total;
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
        let _guard = manager.setup.lock().await;
        let package = codial_infra::agent_install::PACKAGES
            .iter()
            .find(|p| p.id == self.agent)
            .context("未知托管程序")?;
        let dir = package.version_dir(&version)?.canonicalize()?;
        for cfg in acp_config::load()?.agents {
            let command = std::path::Path::new(&cfg.command);
            ensure!(
                cfg.id != self.agent && !command.canonicalize().is_ok_and(|p| p.starts_with(&dir)),
                "请先解除对应 Agent 的接入"
            );
        }
        ensure!(
            !manager
                .sessions
                .read()
                .await
                .values()
                .any(|s| s.agent_id == self.agent),
            "仍有活动会话，请先关闭"
        );
        if !self.tasks.send_if_modified(|map| {
            let t = map.get_mut(&self.agent).unwrap();
            if t.status != "running" {
                return false;
            }
            t.status = "saving".into();
            t.stage = "uninstall".into();
            t.message = format!("正在卸载托管版本 {version}");
            true
        }) {
            return Ok(None);
        }
        tokio::task::spawn_blocking(move || package.uninstall_version(&version)).await??;
        self.report("uninstalled", "已卸载托管版本，保留本机账号", 0, None);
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
            let p = codial_infra::agent_install::PACKAGES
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
            self.report("detect", super::auth::hint(&self.agent), 0, None);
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
            || codial_infra::agent_install::PACKAGES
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
                            super::auth::hint(&id).to_owned()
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
                t.message = "已取消".into()
            } else {
                t.status = status.into();
                t.message = msg;
            }
            t.log.push(t.message.clone());
        })
    });
    Ok(seq)
}
