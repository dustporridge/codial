use anyhow::{ensure, Result};
use serde::Deserialize;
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

    pub fn target_version(&self) -> Option<String> {
        match self {
            Self::Authenticate { target_version, .. } => target_version.clone(),
            Self::SwitchVersion { target_version } => Some(target_version.clone()),
            _ => None,
        }
    }
}
