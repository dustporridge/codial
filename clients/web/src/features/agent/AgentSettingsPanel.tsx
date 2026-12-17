import { useCallback, useEffect, useRef, useState } from 'react';
import type React from 'react';
import { acpApi, type AcpAgentConfig, type DiscoveredAgent } from '@/api/acp';
import { buildMcpConfigJson, type McpLaunchMode, type McpScopeMode } from '@/domain/mcpConfig';
import { AgentLoginModal } from './AgentLoginModal';
import { AgentRegistryList } from './AgentRegistryList';
import { Capabilities } from './Capabilities';
import { useAcpSetupTasks } from './useAcpSetupTasks';

type SettingsSection = 'acp' | 'mcp' | 'skills' | 'tools';

interface AgentSettingsPanelProps {
  visible: boolean;
  loginTarget?: string;
  onLoggedIn: () => void;
  workspaceRoot?: string;
  workspaceName?: string;
  onChanged?: () => void;
}

/**
 * 右侧栏内嵌「Agent 设置」面板：统一管理 ACP Agent 接入、MCP、Skills 与工具权限。
 */
export function AgentSettingsPanel({
  workspaceRoot,
  workspaceName,
  visible,
  loginTarget,
  onLoggedIn,
  onChanged,
}: AgentSettingsPanelProps): React.ReactElement {
  const [section, setSection] = useState<SettingsSection>('acp');

  // --- ACP 状态 ---
  const [agents, setAgents] = useState<AcpAgentConfig[]>([]);
  const [discovered, setDiscovered] = useState<DiscoveredAgent[]>([]);
  const [defaultId, setDefaultId] = useState<string | null>(null);
  const [npmRegistry, setNpmRegistry] = useState<string | null>(null);
  const [proxyUrl, setProxyUrl] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [discovering, setDiscovering] = useState(false);
  const [checking, setChecking] = useState(false);
  const [savingSettings, setSavingSettings] = useState(false);
  const [updateStatus, setUpdateStatus] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [loginModal, setLoginModal] = useState<{
    id: string;
    name: string;
    info?: DiscoveredAgent;
  } | null>(null);
  const [logoutModal, setLogoutModal] = useState<{
    id: string;
    name: string;
    authScope: 'shared' | 'isolated';
    clearHostCli: boolean;
  } | null>(null);
  const [loggingOut, setLoggingOut] = useState(false);

  const targetCard = useRef<HTMLDivElement>(null);
  const afterLogin = useRef(onLoggedIn);
  afterLogin.current = onLoggedIn;
  const changed = useRef(onChanged);
  changed.current = onChanged;

  // --- MCP 状态 ---
  const [mcpMode, setMcpMode] = useState<McpLaunchMode>('npx');
  const [mcpScope, setMcpScope] = useState<McpScopeMode>('global');
  const [mcpCopied, setMcpCopied] = useState(false);

  const hasWorkspace = Boolean(workspaceRoot);
  const mcpJson = buildMcpConfigJson(
    workspaceRoot,
    workspaceName,
    mcpMode,
    hasWorkspace ? mcpScope : 'global',
  );

  const applyPayload = useCallback(
    (data: {
      agents: AcpAgentConfig[];
      defaultAgentId?: string | null;
      npmRegistry?: string | null;
      proxyUrl?: string | null;
    }) => {
      setAgents(data.agents);
      setDefaultId(data.defaultAgentId ?? null);
      setNpmRegistry(data.npmRegistry ?? null);
      setProxyUrl(data.proxyUrl ?? null);
    },
    [],
  );

  const load = useCallback(async () => {
    setLoading(true);
    setDiscovering(true);
    setError(null);
    try {
      const [data, disc] = await Promise.all([acpApi.listAgents(), acpApi.discoverAgents()]);
      applyPayload(data);
      setDiscovered(disc.discovered);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setLoading(false);
      setDiscovering(false);
    }
  }, [applyPayload]);

  useEffect(() => {
    void load();
  }, [load]);

  const checkUpdates = useCallback(async (force: boolean) => {
    setChecking(true);
    try {
      const disc = await acpApi.checkUpdates(force);
      setDiscovered(disc.discovered);
      setUpdateStatus(force ? '版本检查完成' : '');
    } catch (e) {
      setUpdateStatus('更新检查失败，保留本地版本信息。' + (e as Error).message);
    } finally {
      setChecking(false);
    }
  }, []);

  useEffect(() => {
    if (visible && section === 'acp') void checkUpdates(false);
  }, [checkUpdates, section, visible]);

  const refreshDiscover = useCallback(async () => {
    setDiscovering(true);
    try {
      const disc = await acpApi.discoverAgents();
      setDiscovered(disc.discovered);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setDiscovering(false);
    }
  }, []);

  const { tasks, pendingLoginRef } = useAcpSetupTasks({
    onCompleted: () => {
      void load();
      changed.current?.();
    },
    onOtherFinished: () => {
      void refreshDiscover();
    },
    onPendingLoginDone: () => {
      afterLogin.current();
    },
  });

  useEffect(() => {
    if (visible && loginTarget) setSection('acp');
    if (!visible) pendingLoginRef.current = undefined;
  }, [visible, loginTarget, pendingLoginRef]);

  useEffect(() => {
    if (visible && loginTarget && section === 'acp')
      targetCard.current?.scrollIntoView({ block: 'center' });
  }, [visible, loginTarget, section, discovered, agents]);

  const connect = useCallback(
    async (
      id: string,
      install = false,
      methodId?: string,
      targetVersion?: string,
      methodsOnly = false,
    ) => {
      setError(null);
      try {
        pendingLoginRef.current =
          loginTarget === id && !install && !targetVersion && !methodsOnly ? id : undefined;
        await acpApi.startSetup(id, install, methodId, targetVersion, methodsOnly);
      } catch (e) {
        setError((e as Error).message);
      }
    },
    [loginTarget, pendingLoginRef],
  );

  const handleSaveGlobalSettings = async (settings: {
    npmRegistry: string | null;
    proxyUrl: string | null;
  }) => {
    setSavingSettings(true);
    setError(null);
    try {
      const data = await acpApi.saveSettings(settings);
      applyPayload(data);
      setUpdateStatus('已保存全局网络代理与 npm 源设置');
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setSavingSettings(false);
    }
  };

  const confirmLogout = async () => {
    if (!logoutModal) return;
    setLoggingOut(true);
    setError(null);
    try {
      const data = await acpApi.logoutAgent(logoutModal.id, logoutModal.clearHostCli);
      applyPayload(data);
      setLogoutModal(null);
      await refreshDiscover();
      onChanged?.();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setLoggingOut(false);
    }
  };

  const handleUninstall = async ({
    id,
    name,
    configured,
    discovered: info,
  }: {
    id: string;
    name: string;
    configured?: AcpAgentConfig;
    discovered?: DiscoveredAgent;
  }) => {
    const managedVersions =
      info && (!configured || configured.id === info.id) ? info.installedVersions : [];
    const targetVersion = info?.activeVersion || managedVersions[0];
    if (!targetVersion) return;

    if (
      !window.confirm(
        `卸载「${name}」托管版 ${targetVersion}？将解除接入并删除 Codial 托管程序目录，保留官方账号。`,
      )
    )
      return;
    setError(null);
    try {
      if (configured) {
        const data = await acpApi.deleteAgent(id);
        applyPayload(data);
        onChanged?.();
      }
      await acpApi.uninstallVersion(id, targetVersion);
    } catch (e) {
      setError((e as Error).message);
      await load();
    }
  };

  const handleSetDefault = async (id: string) => {
    setError(null);
    try {
      const data = await acpApi.setDefaultAgent(id);
      applyPayload(data);
      onChanged?.();
    } catch (e) {
      setError((e as Error).message);
    }
  };

  const copyMcpConfig = async () => {
    if (!mcpJson) return;
    try {
      await navigator.clipboard.writeText(mcpJson);
    } catch {
      const ta = document.createElement('textarea');
      ta.value = mcpJson;
      ta.style.position = 'fixed';
      ta.style.opacity = '0';
      document.body.appendChild(ta);
      ta.select();
      document.execCommand('copy');
      document.body.removeChild(ta);
    }
    setMcpCopied(true);
    window.setTimeout(() => setMcpCopied(false), 1800);
  };

  return (
    <div className="agent-settings-panel">
      <div className="agent-settings-nav" role="tablist" aria-label="Agent 设置分类">
        <button
          type="button"
          role="tab"
          aria-selected={section === 'acp'}
          className={`btn sm ${section === 'acp' ? 'primary' : ''}`}
          onClick={() => setSection('acp')}
        >
          ✦ ACP 接入
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={section === 'mcp'}
          className={`btn sm ${section === 'mcp' ? 'primary' : ''}`}
          onClick={() => setSection('mcp')}
        >
          MCP
        </button>
        {(['skills', 'tools'] as const).map((key) => (
          <button
            key={key}
            type="button"
            role="tab"
            aria-selected={section === key}
            className={`btn sm ${section === key ? 'primary' : ''}`}
            onClick={() => setSection(key)}
          >
            {key === 'skills' ? 'Skills' : '工具与权限'}
          </button>
        ))}
      </div>

      {section === 'acp' ? (
        <div className="agent-settings-body">
          {error && <div className="error-box">{error}</div>}

          <AgentRegistryList
            key={`${npmRegistry ?? '__default__'}|${proxyUrl ?? '__noproxy__'}`}
            agents={agents}
            discovered={discovered}
            defaultId={defaultId}
            tasks={tasks}
            loading={loading}
            checking={checking}
            discovering={discovering}
            updateStatus={updateStatus}
            npmRegistry={npmRegistry}
            proxyUrl={proxyUrl}
            savingSettings={savingSettings}
            loginTarget={loginTarget}
            activeLoginModalId={loginModal?.id ?? null}
            targetCardRef={targetCard}
            onCheckUpdates={() => void checkUpdates(true)}
            onRefreshDiscover={() => void refreshDiscover()}
            onDownload={(id) => void connect(id, true)}
            onOneClickLogin={(id) => void connect(id)}
            onOpenDirectLogin={(entry) => {
              setError(null);
              setLoginModal(entry);
            }}
            onLogout={(entry) =>
              setLogoutModal({
                ...entry,
                clearHostCli: entry.id === 'antigravity',
              })
            }
            onSetDefault={(id) => void handleSetDefault(id)}
            onUninstall={(entry) => void handleUninstall(entry)}
            onSaveGlobalSettings={handleSaveGlobalSettings}
            onError={setError}
          />

          {loginModal && (
            <AgentLoginModal
              agentId={loginModal.id}
              agentName={loginModal.name}
              task={tasks[loginModal.id]}
              onClose={() => setLoginModal(null)}
              onFetchMethods={(id) => void connect(id, false, undefined, undefined, true)}
              onAuthenticate={(id, methodId) => void connect(id, false, methodId)}
              onError={setError}
            />
          )}

          {logoutModal && (
            <div
              className="acp-login-backdrop"
              role="dialog"
              aria-modal="true"
              aria-label={`登出 ${logoutModal.name}`}
              onClick={(e) => {
                if (e.target === e.currentTarget && !loggingOut) setLogoutModal(null);
              }}
            >
              <div className="acp-login-modal">
                <div className="acp-login-modal-head">
                  <div>
                    <h4>登出 {logoutModal.name}</h4>
                    <span className="acp-modal-sub">
                      {logoutModal.authScope === 'isolated'
                        ? '将关闭活跃会话并清空 Codial 独立登录目录，不影响本机外部 CLI / 桌面端。'
                        : '将关闭活跃会话并解除 Codial 接入，默认保留你本机外部 CLI / 桌面端的登录态。'}
                    </span>
                  </div>
                  <button
                    type="button"
                    className="btn-icon sm"
                    disabled={loggingOut}
                    onClick={() => setLogoutModal(null)}
                  >
                    ×
                  </button>
                </div>
                <div className="acp-login-modal-body">
                  <label style={{ display: 'flex', alignItems: 'flex-start', gap: 8, fontSize: 12, cursor: 'pointer' }}>
                    <input
                      type="checkbox"
                      checked={logoutModal.clearHostCli}
                      onChange={(e) =>
                        setLogoutModal({ ...logoutModal, clearHostCli: e.target.checked })
                      }
                    />
                    <span>
                      同时清理本机 CLI 登录凭据
                      {logoutModal.id === 'antigravity'
                        ? '（执行 agy logout，用于彻底切换其他 Google 账号）'
                        : '（仅在需要彻底清除本机旧认证方式时勾选）'}
                    </span>
                  </label>
                </div>
                <div className="acp-login-modal-foot">
                  <button
                    type="button"
                    className="btn sm"
                    disabled={loggingOut}
                    onClick={() => setLogoutModal(null)}
                  >
                    取消
                  </button>
                  <button
                    type="button"
                    className="btn sm primary"
                    disabled={loggingOut}
                    onClick={() => void confirmLogout()}
                  >
                    {loggingOut ? '登出中…' : '确认登出'}
                  </button>
                </div>
              </div>
            </div>
          )}
        </div>
      ) : (
        <div className="agent-settings-body">
          <Capabilities key={section} section={section} agents={agents} onChanged={onChanged} />
          {section === 'mcp' && (
            <details>
              <summary>Codial 对外服务 · 复制配置</summary>
              <p className="acp-modal-sub">
                {mcpScope === 'workspace' && workspaceName
                  ? `锁定当前工作区：${workspaceName}`
                  : '全局通用配置（外部 IDE / CLI Agent 接入 Codial MCP 时使用）'}
              </p>

              <div className="agent-mcp-controls">
                <div className="agent-mcp-row">
                  <button
                    type="button"
                    className={`btn sm ${mcpScope === 'global' ? 'primary' : ''}`}
                    onClick={() => {
                      setMcpScope('global');
                      setMcpCopied(false);
                    }}
                  >
                    全局通用（推荐）
                  </button>
                  <button
                    type="button"
                    className={`btn sm ${mcpScope === 'workspace' ? 'primary' : ''}`}
                    disabled={!hasWorkspace}
                    onClick={() => {
                      setMcpScope('workspace');
                      setMcpCopied(false);
                    }}
                  >
                    锁定当前工作区
                  </button>
                </div>

                <div className="agent-mcp-row">
                  {(
                    [
                      { id: 'npx', label: 'npx (通用)' },
                      { id: 'npx-win', label: 'npx.cmd (Win)' },
                      { id: 'global', label: 'codial (全局)' },
                    ] as { id: McpLaunchMode; label: string }[]
                  ).map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      className={`btn sm ${mcpMode === opt.id ? 'primary' : ''}`}
                      onClick={() => {
                        setMcpMode(opt.id);
                        setMcpCopied(false);
                      }}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>

                <pre className="agent-mcp-pre">{mcpJson}</pre>

                <button
                  type="button"
                  className="btn primary"
                  style={{ width: '100%' }}
                  onClick={() => void copyMcpConfig()}
                >
                  {mcpCopied ? '已复制 ✓' : '一键复制 MCP 配置'}
                </button>

                <p className="acp-modal-sub">
                  粘贴到 Claude Desktop / Cursor / Codex / Antigravity 等支持 MCP
                  的客户端配置中即可。
                  {mcpScope === 'global'
                    ? '使用全局配置时，Agent 可先调用 workspace_list / workspace_use 切换工作区。'
                    : '工作区移动后请重新复制。'}
                </p>
              </div>
            </details>
          )}
        </div>
      )}
    </div>
  );
}
