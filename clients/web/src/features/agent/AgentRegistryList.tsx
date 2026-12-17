import { useMemo, useState } from 'react';
import type React from 'react';
import { acpApi, type AcpAgentConfig, type DiscoveredAgent, type SetupTask } from '@/api/acp';
import { active, SetupProgress } from './SetupProgress';

type FilterMode = 'all' | 'installed' | 'not-installed';

interface RegistryEntry {
  id: string;
  name: string;
  description: string;
  versionLabel: string;
  configured?: AcpAgentConfig;
  discovered?: DiscoveredAgent;
  installed: boolean;
  loggedIn: boolean;
  isDefault: boolean;
  reusableAuth: boolean;
  sortTime: number;
  orderIndex: number;
}

interface AgentRegistryListProps {
  agents: AcpAgentConfig[];
  discovered: DiscoveredAgent[];
  defaultId: string | null;
  tasks: Record<string, SetupTask>;
  loading: boolean;
  checking: boolean;
  discovering: boolean;
  updateStatus: string;
  npmRegistry: string | null;
  proxyUrl: string | null;
  savingSettings: boolean;
  loginTarget?: string;
  activeLoginModalId: string | null;
  targetCardRef: React.RefObject<HTMLDivElement | null>;
  onCheckUpdates: () => void;
  onRefreshDiscover: () => void;
  onDownload: (id: string) => void;
  onOneClickLogin: (id: string) => void;
  onOpenDirectLogin: (entry: { id: string; name: string; info?: DiscoveredAgent }) => void;
  onLogout: (entry: { id: string; name: string; authScope: 'shared' | 'isolated' }) => void;
  onSetDefault: (id: string) => void;
  onUninstall: (entry: {
    id: string;
    name: string;
    configured?: AcpAgentConfig;
    discovered?: DiscoveredAgent;
  }) => void;
  onSaveGlobalSettings: (settings: {
    npmRegistry: string | null;
    proxyUrl: string | null;
  }) => Promise<void>;
  onError: (message: string) => void;
}

function badgeGlyph(id: string): string {
  switch (id) {
    case 'antigravity':
      return '✦';
    case 'codex':
      return '◎';
    case 'claude-code':
      return '✳';
    case 'gemini':
      return '◇';
    case 'copilot':
      return '⌘';
    case 'opencode':
      return '◈';
    case 'qwen':
      return 'Q';
    case 'kimi':
      return 'K';
    case 'codebuddy':
      return 'C';
    case 'minimax':
      return 'M';
    case 'qoder':
      return 'Qo';
    default:
      return id.slice(0, 2).toUpperCase();
  }
}

export function AgentRegistryList({
  agents,
  discovered,
  defaultId,
  tasks,
  loading,
  checking,
  discovering,
  updateStatus,
  npmRegistry,
  proxyUrl,
  savingSettings,
  loginTarget,
  activeLoginModalId,
  targetCardRef,
  onCheckUpdates,
  onRefreshDiscover,
  onDownload,
  onOneClickLogin,
  onOpenDirectLogin,
  onLogout,
  onSetDefault,
  onUninstall,
  onSaveGlobalSettings,
  onError,
}: AgentRegistryListProps): React.ReactElement {
  const [filter, setFilter] = useState<FilterMode>('all');
  const [query, setQuery] = useState('');
  const [showNetworkSettings, setShowNetworkSettings] = useState(false);
  const [registryInput, setRegistryInput] = useState(npmRegistry ?? '');
  const [proxyInput, setProxyInput] = useState(proxyUrl ?? '');

  const entries = useMemo<RegistryEntry[]>(() => {
    const byId = new Map<string, AcpAgentConfig>();
    for (const a of agents) byId.set(a.id, a);

    const list: RegistryEntry[] = [];
    const seen = new Set<string>();

    discovered.forEach((d, index) => {
      seen.add(d.id);
      const cfg = byId.get(d.id);
      const taskResult = tasks[d.id]?.result;
      const installed = Boolean(cfg) || d.status === 'ready';
      const loggedIn = Boolean(
        cfg &&
          (cfg.authScope === 'isolated' || !d.authWarning) &&
          !taskResult?.authRequired &&
          (taskResult?.ok || cfg.lastVerified || !taskResult),
      );
      const version =
        d.activeVersion || taskResult?.agentVersion || cfg?.lastVerified?.agentVersion || d.version;
      list.push({
        id: d.id,
        name: cfg?.name || d.name,
        description: d.description || (d.adapter ? '官方 ACP 适配器' : '原生 ACP 编程 Agent'),
        versionLabel: version ? `v${version.replace(/^v/, '')}` : '',
        configured: cfg,
        discovered: d,
        installed,
        loggedIn,
        isDefault: defaultId === d.id,
        reusableAuth: Boolean(d.reusableAuthDetected),
        sortTime: Math.max(d.installedAt ?? 0, cfg?.lastVerified?.verifiedAt ?? 0),
        orderIndex: index,
      });
    });

    agents.forEach((cfg, idx) => {
      if (seen.has(cfg.id)) return;
      const taskResult = tasks[cfg.id]?.result;
      const loggedIn = Boolean(!taskResult?.authRequired);
      const version = taskResult?.agentVersion || cfg.lastVerified?.agentVersion || '';
      list.push({
        id: cfg.id,
        name: cfg.name,
        description: `ACP Agent · ${cfg.command}`,
        versionLabel: version ? `v${version.replace(/^v/, '')}` : '',
        configured: cfg,
        installed: true,
        loggedIn,
        isDefault: defaultId === cfg.id,
        reusableAuth: false,
        sortTime: cfg.lastVerified?.verifiedAt ?? 0,
        orderIndex: 1000 + idx,
      });
    });

    list.sort((a, b) => {
      if (a.isDefault !== b.isDefault) return a.isDefault ? -1 : 1;
      if (a.installed !== b.installed) return a.installed ? -1 : 1;
      if (a.installed && b.installed) {
        if (a.loggedIn !== b.loggedIn) return a.loggedIn ? -1 : 1;
        if (a.sortTime !== b.sortTime) return b.sortTime - a.sortTime;
      }
      return a.orderIndex - b.orderIndex;
    });

    return list;
  }, [agents, discovered, defaultId, tasks]);

  const counts = useMemo(() => {
    let installed = 0;
    for (const e of entries) if (e.installed) installed++;
    return { all: entries.length, installed, notInstalled: entries.length - installed };
  }, [entries]);

  const visibleEntries = useMemo(() => {
    const q = query.trim().toLowerCase();
    return entries.filter((e) => {
      if (filter === 'installed' && !e.installed) return false;
      if (filter === 'not-installed' && e.installed) return false;
      if (!q) return true;
      return (
        e.name.toLowerCase().includes(q) ||
        e.id.toLowerCase().includes(q) ||
        e.description.toLowerCase().includes(q)
      );
    });
  }, [entries, filter, query]);

  return (
    <div className="acp-registry-shell">
      <div className="acp-registry-toolbar">
        <input
          type="search"
          className="acp-registry-search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="搜索 Agent…"
        />
        <div className="acp-seg-tabs" role="tablist" aria-label="Agent 筛选">
          {(
            [
              { id: 'all', label: `全部 ${counts.all}` },
              { id: 'installed', label: `已安装 ${counts.installed}` },
              { id: 'not-installed', label: `未安装 ${counts.notInstalled}` },
            ] as { id: FilterMode; label: string }[]
          ).map((tab) => (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={filter === tab.id}
              className={`acp-seg-btn ${filter === tab.id ? 'is-active' : ''}`}
              onClick={() => setFilter(tab.id)}
            >
              {tab.label}
            </button>
          ))}
        </div>
        <div className="acp-toolbar-icons">
          <button
            type="button"
            className="btn sm"
            disabled={discovering}
            title="重新探测本机 Agent 与登录状态"
            onClick={onRefreshDiscover}
          >
            {discovering ? '…' : '↻'}
          </button>
          <button
            type="button"
            className="btn sm"
            disabled={checking}
            title="检查最新版本"
            onClick={onCheckUpdates}
          >
            {checking ? '…' : '↑'}
          </button>
          <button
            type="button"
            className={`btn sm ${showNetworkSettings ? 'primary' : ''}`}
            title="网络代理与 npm 镜像源设置"
            onClick={() => setShowNetworkSettings((v) => !v)}
          >
            网络
          </button>
        </div>
      </div>

      {updateStatus && (
        <small className="acp-modal-sub" role="status">
          {updateStatus}
        </small>
      )}

      {showNetworkSettings && (
        <div className="acp-global-drawer">
          <div className="acp-registry-box">
            <div className="acp-catalog-label">
              网络代理（自动注入 ACP 子进程与安装器，解决 OAuth 回调换 Token 超时）
            </div>
            <div className="acp-registry-row">
              <input
                value={proxyInput}
                onChange={(e) => setProxyInput(e.target.value)}
                placeholder="如 http://127.0.0.1:7890 或 socks5://127.0.0.1:7890"
              />
            </div>
            <div className="acp-preset-bar">
              <button
                type="button"
                className="btn sm"
                onClick={() => setProxyInput('http://127.0.0.1:7890')}
              >
                7890
              </button>
              <button
                type="button"
                className="btn sm"
                onClick={() => setProxyInput('http://127.0.0.1:7897')}
              >
                7897
              </button>
              <button type="button" className="btn sm" onClick={() => setProxyInput('')}>
                清除代理
              </button>
            </div>
          </div>
          <div className="acp-registry-box">
            <div className="acp-catalog-label">npm 镜像源（托管下载时生效）</div>
            <div className="acp-registry-row">
              <input
                value={registryInput}
                onChange={(e) => setRegistryInput(e.target.value)}
                placeholder="留空官方源，或填 https://registry.npmmirror.com / system"
              />
              <button
                type="button"
                className="btn sm primary"
                disabled={savingSettings}
                onClick={() =>
                  void onSaveGlobalSettings({
                    npmRegistry: registryInput.trim() || null,
                    proxyUrl: proxyInput.trim() || null,
                  })
                }
              >
                {savingSettings ? '保存中…' : '保存'}
              </button>
            </div>
            <div className="acp-preset-bar">
              <button
                type="button"
                className="btn sm"
                onClick={() => setRegistryInput('https://registry.npmmirror.com')}
              >
                npmmirror
              </button>
              <button
                type="button"
                className="btn sm"
                onClick={() => setRegistryInput('system')}
              >
                跟随本机 npm
              </button>
              <button type="button" className="btn sm" onClick={() => setRegistryInput('')}>
                官方源
              </button>
            </div>
          </div>
        </div>
      )}

      <div className="acp-reg-list">
        {loading ? (
          <div className="acp-empty">正在加载 Agent 列表…</div>
        ) : visibleEntries.length === 0 ? (
          <div className="acp-empty">没有符合条件的 Agent</div>
        ) : (
          visibleEntries.map((entry) => {
            const task = tasks[entry.id];
            const busy = active(task);
            const info = entry.discovered;
            const cfg = entry.configured;
            const canUninstallManaged = Boolean(
              info && (!cfg || cfg.id === info.id) && info.installedVersions.length > 0,
            );
            const showInlineProgress =
              Boolean(task) &&
              activeLoginModalId !== entry.id &&
              (busy || task?.status === 'failed' || task?.stage === 'installed' || task?.stage === 'uninstalled');

            return (
              <div
                key={entry.id}
                ref={loginTarget === entry.id ? targetCardRef : undefined}
                className={`acp-reg-card ${entry.isDefault ? 'is-default' : ''}`}
              >
                <div className="acp-reg-row1">
                  <div className="acp-reg-title">
                    <span className="acp-reg-glyph" aria-hidden="true">
                      {badgeGlyph(info?.id || entry.id)}
                    </span>
                    <strong>{entry.name}</strong>
                    {entry.versionLabel && (
                      <span className="acp-reg-version">{entry.versionLabel}</span>
                    )}
                    {entry.isDefault && <span className="acp-badge-default">默认</span>}
                    {info?.authWarning && cfg?.authScope !== 'isolated' ? (
                      <span className="acp-status-pill is-missing" title={info.authWarning}>
                        {info.authMode || '需重新登录'}
                      </span>
                    ) : entry.loggedIn ? (
                      <span className="acp-status-pill is-ready">
                        {cfg?.authScope === 'isolated'
                          ? '已登录 · 独立账号'
                          : info?.authMode
                            ? `已登录 · ${info.authMode}`
                            : '已登录'}
                      </span>
                    ) : entry.installed && info?.authMode ? (
                      <span className="acp-status-pill">{info.authMode}</span>
                    ) : entry.installed && info?.source === 'system' ? (
                      <span className="acp-status-pill">本机已有</span>
                    ) : null}
                  </div>

                  <div className="acp-reg-actions">
                    {!entry.installed ? (
                      <button
                        type="button"
                        className="btn sm primary"
                        disabled={busy}
                        onClick={() => onDownload(entry.id)}
                      >
                        ↓ 下载
                      </button>
                    ) : entry.loggedIn ? (
                      <>
                        {!entry.isDefault && (
                          <button
                            type="button"
                            className="btn sm"
                            disabled={busy}
                            onClick={() => onSetDefault(entry.id)}
                          >
                            设为默认
                          </button>
                        )}
                        <button
                          type="button"
                          className="btn sm"
                          disabled={busy}
                          title="登出当前账号"
                          onClick={() =>
                            onLogout({
                              id: entry.id,
                              name: entry.name,
                              authScope: cfg?.authScope === 'isolated' ? 'isolated' : 'shared',
                            })
                          }
                        >
                          登出
                        </button>
                      </>
                    ) : (
                      <>
                        {entry.reusableAuth && (
                          <button
                            type="button"
                            className="btn sm primary"
                            disabled={busy}
                            title={`检测到本机 ${info?.authMode || '登录态'}，尝试一键复用`}
                            onClick={() => onOneClickLogin(entry.id)}
                          >
                            一键登录
                          </button>
                        )}
                        <button
                          type="button"
                          className={`btn sm ${entry.reusableAuth ? '' : 'primary'}`}
                          disabled={busy}
                          onClick={() =>
                            onOpenDirectLogin({ id: entry.id, name: entry.name, info })
                          }
                        >
                          直接登录
                        </button>
                      </>
                    )}

                    {canUninstallManaged && (
                      <button
                        type="button"
                        className="btn sm"
                        disabled={busy}
                        title="卸载托管安装目录"
                        onClick={() =>
                          onUninstall({
                            id: entry.id,
                            name: entry.name,
                            configured: cfg,
                            discovered: info,
                          })
                        }
                      >
                        卸载
                      </button>
                    )}
                  </div>
                </div>

                <div className="acp-reg-row2">
                  <span className="acp-reg-desc">{entry.description}</span>
                  <span className="acp-reg-meta">ID: {entry.id}</span>
                </div>

                {info?.authWarning && (
                  <small className="acp-modal-sub" role="alert">
                    ⚠ {info.authWarning}
                  </small>
                )}

                {showInlineProgress && task && (
                  <SetupProgress
                    key={task.id}
                    task={task}
                    cancel={() =>
                      void acpApi.cancelSetup(task.id).catch((e) => onError((e as Error).message))
                    }
                  />
                )}
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
