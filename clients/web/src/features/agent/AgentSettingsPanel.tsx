import { Capabilities } from './Capabilities';
import { active, SetupProgress } from './SetupProgress';
import { useCallback, useEffect, useRef, useState } from 'react';
import type React from 'react';
import {
  acpApi,
  type AcpAgentConfig,
  type AcpPermissionPolicy,
  type SetupTask,
  type DiscoveredAgent,
} from '@/api/acp';
import { buildMcpConfigJson, type McpLaunchMode, type McpScopeMode } from '@/domain/mcpConfig';

type SettingsSection = 'acp' | 'mcp' | 'skills' | 'tools';

interface AgentSettingsPanelProps {
  visible: boolean;
  loginTarget?: string;
  onLoggedIn: () => void;
  workspaceRoot?: string;
  workspaceName?: string;
  onChanged?: () => void;
}

const EMPTY_FORM: AcpAgentConfig = {
  id: '',
  name: '',
  command: '',
  args: [],
  env: {},
  permissionPolicy: 'ask-all',
};

function parseEnvText(raw: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const line of raw.split('\n')) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith('#')) continue;
    const eq = trimmed.indexOf('=');
    if (eq <= 0) continue;
    out[trimmed.slice(0, eq).trim()] = trimmed.slice(eq + 1).trim();
  }
  return out;
}

function formatEnvText(env: Record<string, string>): string {
  return Object.entries(env)
    .map(([k, v]) => `${k}=${v}`)
    .join('\n');
}

/**
 * 右侧栏内嵌「Agent 设置」面板：统一管理 ACP Agent 接入与外部 MCP 配置。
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
  const [presets, setPresets] = useState<AcpAgentConfig[]>([]);
  const [discovered, setDiscovered] = useState<DiscoveredAgent[]>([]);
  const [discovering, setDiscovering] = useState(false);
  const [tasks, setTasks] = useState<Record<string, SetupTask>>({});
  const targetCard = useRef<HTMLDivElement>(null);
  const pendingLogin = useRef<string | undefined>(undefined);
  const afterLogin = useRef(onLoggedIn);
  afterLogin.current = onLoggedIn;
  useEffect(() => {
    if (visible && loginTarget) setSection('acp');
    if (!visible) pendingLogin.current = undefined;
  }, [visible, loginTarget]);
  useEffect(() => {
    if (visible && loginTarget && section === 'acp')
      targetCard.current?.scrollIntoView({ block: 'center' });
  }, [visible, loginTarget, section, discovered, agents]);
  const changed = useRef(onChanged);
  changed.current = onChanged;
  const [defaultId, setDefaultId] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [form, setForm] = useState<AcpAgentConfig>(EMPTY_FORM);
  const [argsText, setArgsText] = useState('');
  const [envText, setEnvText] = useState('');
  const [editing, setEditing] = useState(false);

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

  const load = useCallback(async () => {
    setLoading(true);
    setDiscovering(true);
    setError(null);
    try {
      const [data, disc] = await Promise.all([acpApi.listAgents(), acpApi.discoverAgents()]);
      setAgents(data.agents);
      setPresets(data.presets);
      setDefaultId(data.defaultAgentId ?? null);
      setDiscovered(disc.discovered);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setLoading(false);
      setDiscovering(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const [checking, setChecking] = useState(false);
  const [updateStatus, setUpdateStatus] = useState('');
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

  useEffect(() => {
    const events = new EventSource('/api/acp/tasks/events');
    const finished = new Set<number>();
    events.onmessage = ({ data }) => {
      const snapshot = JSON.parse(data) as Record<string, SetupTask>;
      setTasks(snapshot);
      for (const task of Object.values(snapshot)) {
        if (active(task) || finished.has(task.id)) continue;
        finished.add(task.id);
        if (task.status === 'completed') {
          void load();
          changed.current?.();
          if (task.result?.ok && pendingLogin.current === task.agentId) {
            pendingLogin.current = undefined;
            afterLogin.current();
          }
        } else void refreshDiscover();
      }
    };
    return () => events.close();
  }, [load, refreshDiscover]);

  const connect = async (
    id: string,
    install = false,
    methodId?: string,
    targetVersion?: string,
    methodsOnly = false,
  ) => {
    setError(null);
    try {
      pendingLogin.current =
        loginTarget === id && !install && !targetVersion && !methodsOnly ? id : undefined;
      await acpApi.startSetup(id, install, methodId, targetVersion, methodsOnly);
    } catch (e) {
      setError((e as Error).message);
    }
  };

  const authActions = (id: string) => {
    const task = tasks[id];
    const result = task?.result;
    const methods = result?.authMethods ?? [];
    const info = discovered.find((d) => d.id === id);
    return (
      <div className="acp-login-options">
        {task && !(task.result?.ok && !agents.some((a) => a.id === id)) && (
          <SetupProgress
            key={task.id}
            task={task}
            cancel={() => void acpApi.cancelSetup(task.id).catch((e) => setError(e.message))}
          />
        )}
        {info &&
          !result?.ok &&
          (task?.status === 'failed' || result?.authRequired) &&
          info.authHint !== task?.message && <small>{info.authHint}</small>}
        {!result?.ok &&
          methods
            .filter((m) => !m.terminal || m.launchable)
            .map((m) => (
              <button
                className="btn sm"
                type="button"
                key={m.id}
                disabled={active(tasks[id])}
                onClick={() => {
                  if (
                    id === 'gemini' &&
                    !window.confirm('Gemini CLI 可能将所选登录方式保存为本机默认设置。继续吗？')
                  )
                    return;
                  void connect(id, false, m.id, task?.targetVersion);
                }}
              >
                {id === 'gemini' && m.id === 'oauth-personal' ? '使用 Google 账号登录' : m.name}
                {m.terminal ? ' · 打开登录终端' : ''}
              </button>
            ))}
        {!result?.ok &&
          (methods.some((m) => m.terminal && !m.launchable) ||
            (result?.authRequired && !methods.length)) && (
            <span>请在服务端通过官方 CLI 登录后点击一键登录。</span>
          )}
      </div>
    );
  };

  const loginButtons = (id: string) => (
    <>
      <button
        type="button"
        className="btn sm primary"
        disabled={active(tasks[id])}
        title="尝试使用 Agent 已有的本机认证，不读取账号令牌"
        onClick={() => void connect(id)}
      >
        一键登录
      </button>
      <button
        type="button"
        className="btn sm"
        disabled={active(tasks[id])}
        onClick={() => void connect(id, false, undefined, undefined, true)}
      >
        直接登录
      </button>
    </>
  );

  const startEdit = (agent: AcpAgentConfig) => {
    setForm(agent);
    setArgsText(agent.args.join(' '));
    setEnvText(formatEnvText(agent.env));
    setEditing(true);
    setError(null);
  };

  const startNew = () => {
    setForm({ ...EMPTY_FORM });
    setArgsText('');
    setEnvText('');
    setEditing(true);
    setError(null);
  };

  const handleSave = async () => {
    const id = form.id.trim();
    const name = form.name.trim();
    const command = form.command.trim();
    if (!id || !name || !command) {
      setError('ID、名称和启动命令不能为空');
      return;
    }
    setSaving(true);
    setError(null);
    try {
      const payload: AcpAgentConfig = {
        id,
        name,
        command,
        args: argsText
          .split(/\s+/)
          .map((s) => s.trim())
          .filter(Boolean),
        env: parseEnvText(envText),
        permissionPolicy: form.permissionPolicy,
      };
      const data = await acpApi.saveAgent(payload);
      setAgents(data.agents);
      setDefaultId(data.defaultAgentId ?? null);
      setEditing(false);
      onChanged?.();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setSaving(false);
    }
  };

  const uninstall = async (agent: DiscoveredAgent, version: string) => {
    if (
      !window.confirm(
        `卸载 Codial 托管的 ${agent.name} ${version}？仅删除该版本的程序目录，保留本机账号与外部程序。`,
      )
    )
      return;
    setError(null);
    try {
      await acpApi.uninstallVersion(agent.id, version);
    } catch (e) {
      setError((e as Error).message);
    }
  };
  const handleDelete = async (id: string, name: string) => {
    if (!window.confirm(`解除「${name}」的接入？已安装的程序和账号将保留。`)) return;
    setError(null);
    try {
      const data = await acpApi.deleteAgent(id);
      setAgents(data.agents);
      setDefaultId(data.defaultAgentId ?? null);
      await refreshDiscover();
      onChanged?.();
    } catch (e) {
      setError((e as Error).message);
    }
  };

  const handleSetDefault = async (id: string) => {
    setError(null);
    try {
      const data = await acpApi.setDefaultAgent(id);
      setAgents(data.agents);
      setDefaultId(data.defaultAgentId ?? null);
      onChanged?.();
    } catch (e) {
      setError((e as Error).message);
    }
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
          <p className="acp-modal-sub">
            本机全局配置（跨工作区共用），发起会话时自动挂载当前工作区的 codial MCP。
          </p>

          {error && <div className="error-box">{error}</div>}

          <section className="acp-discover-section">
            <div className="acp-discover-head">
              <div>
                <h4>添加 Agent</h4>
                <span className="acp-modal-sub">
                  仅安装到 Codial 托管目录。已有本机程序可尝试复用，不修改系统 PATH。
                </span>
              </div>
              <button
                type="button"
                className="btn sm"
                disabled={checking}
                onClick={() => void checkUpdates(true)}
              >
                {checking ? '检查中…' : '检查更新'}
              </button>
              <button
                type="button"
                className="btn sm"
                disabled={discovering}
                onClick={() => void refreshDiscover()}
              >
                {discovering ? '探测中…' : '↻ 重新探测'}
              </button>
            </div>
            {updateStatus && <small role="status">{updateStatus}</small>}
            <div className="acp-discover-grid is-panel">
              {discovered
                .filter((d) => !agents.some((a) => a.id === d.id))
                .map((d) => {
                  const installed = d.status === 'ready';
                  return (
                    <div
                      key={d.id}
                      ref={loginTarget === d.id ? targetCard : undefined}
                      className={`acp-discover-card is-${d.status}`}
                    >
                      <div className="acp-discover-top">
                        <strong>{d.name}</strong>
                        <span className={`acp-status-pill is-${d.status}`}>
                          {installed
                            ? d.source === 'system'
                              ? '本机已有'
                              : '已安装'
                            : `v${d.version}`}
                        </span>
                      </div>
                      <div className="acp-discover-auth" title={d.executablePath}>
                        {installed
                          ? d.managed
                            ? 'Codial 托管 · 待登录'
                            : '本机程序 · 待登录'
                          : d.source === 'npm'
                            ? '通过 npm 安装 · 需要 Node.js'
                            : 'Google 官方下载 · SHA-256 校验'}
                      </div>
                      {d.desktopDetected && <small>已检测到桌面应用，登录状态需验证</small>}
                      {d.adapter && d.localCli && (
                        <small>检测到本机 CLI，适配器将检查是否兼容</small>
                      )}
                      {installed && d.id === 'gemini' && !tasks[d.id]?.result && (
                        <small>{d.authHint}</small>
                      )}
                      {authActions(d.id)}
                      <div className="acp-discover-foot">
                        {installed ? (
                          loginButtons(d.id)
                        ) : (
                          <button
                            type="button"
                            className="btn sm primary"
                            disabled={active(tasks[d.id])}
                            onClick={() => void connect(d.id, true)}
                          >
                            {d.adapter ? '安装适配器' : '安装'}
                          </button>
                        )}
                      </div>
                      {installed && (d.managed || d.source === 'system') && (
                        <details>
                          <summary>安装管理</summary>
                          {d.source === 'system' && (
                            <button
                              className="btn sm"
                              disabled={active(tasks[d.id])}
                              onClick={() => void connect(d.id, true)}
                            >
                              改用托管安装
                            </button>
                          )}
                          {d.installedVersions.map((version) => (
                            <button
                              key={version}
                              type="button"
                              className="btn sm"
                              disabled={active(tasks[d.id])}
                              onClick={() => void uninstall(d, version)}
                            >
                              卸载托管版 {version}
                            </button>
                          ))}
                        </details>
                      )}
                    </div>
                  );
                })}
            </div>
          </section>

          <details className="acp-advanced-details">
            <summary>高级设置 · 手动配置</summary>
            <div className="acp-preset-bar">
              <span className="acp-preset-label">预设：</span>
              {presets.map((p) => (
                <button key={p.id} type="button" className="btn sm" onClick={() => startEdit(p)}>
                  + {p.name}
                </button>
              ))}
              <button type="button" className="btn sm" onClick={startNew}>
                + 自定义 ACP
              </button>
            </div>
          </details>

          {editing && (
            <div className="acp-form-card">
              <div className="form-grid is-panel-grid" style={{ padding: 0 }}>
                <label className="field">
                  <span>标识 ID</span>
                  <input
                    value={form.id}
                    onChange={(e) => setForm({ ...form, id: e.target.value })}
                    placeholder="如 codex / claude-code"
                  />
                </label>
                <label className="field">
                  <span>显示名称</span>
                  <input
                    value={form.name}
                    onChange={(e) => setForm({ ...form, name: e.target.value })}
                    placeholder="如 Codex / Claude Code"
                  />
                </label>
                <label className="field">
                  <span>启动命令 (command)</span>
                  <input
                    value={form.command}
                    onChange={(e) => setForm({ ...form, command: e.target.value })}
                    placeholder="如 codex-acp / claude-code-acp / gemini"
                  />
                </label>
                <label className="field">
                  <span>参数 (空格分隔)</span>
                  <input
                    value={argsText}
                    onChange={(e) => setArgsText(e.target.value)}
                    placeholder="如 --experimental-acp"
                  />
                </label>
                <label className="field">
                  <span>权限策略</span>
                  <select
                    value={form.permissionPolicy}
                    onChange={(e) =>
                      setForm({
                        ...form,
                        permissionPolicy: e.target.value as AcpPermissionPolicy,
                      })
                    }
                  >
                    <option value="ask-all">逐次确认权限请求</option>
                    {form.permissionPolicy !== 'ask-all' && (
                      <option value={form.permissionPolicy}>旧策略（当前逐次确认）</option>
                    )}
                  </select>
                </label>
                <label className="field">
                  <span>环境变量（每行 KEY=VALUE）</span>
                  <textarea
                    className="acp-env-textarea"
                    rows={2}
                    value={envText}
                    onChange={(e) => setEnvText(e.target.value)}
                    placeholder="RUST_LOG=info"
                  />
                </label>
              </div>
              <div className="acp-form-actions">
                <button type="button" className="btn sm" onClick={() => setEditing(false)}>
                  取消
                </button>
                <button
                  type="button"
                  className="btn primary sm"
                  disabled={saving}
                  onClick={() => void handleSave()}
                >
                  {saving ? '保存中…' : '保存 Agent'}
                </button>
              </div>
            </div>
          )}

          <div className="acp-list">
            {loading ? (
              <div className="acp-empty">正在加载配置…</div>
            ) : agents.length === 0 ? (
              <div className="acp-empty">尚未配置任何 ACP Agent。请选择上方 Agent 安装或接入。</div>
            ) : (
              agents.map((a) => {
                const isDefault = defaultId === a.id;
                const info = discovered.find((item) => item.id === a.id);
                const upgrade = !!info?.upgradeAvailable;
                const result = tasks[a.id]?.result;
                const runtime = result?.runtime;
                const current = info?.activeVersion;
                const newer = (v: string) =>
                  !!current && v.localeCompare(current, 'en', { numeric: true }) > 0;
                const versions = new Set(info?.installedVersions ?? []);
                if (info?.latestVersion && newer(info.latestVersion))
                  versions.add(info.latestVersion);
                if (current) versions.delete(current);
                return (
                  <div
                    key={a.id}
                    ref={loginTarget === a.id ? targetCard : undefined}
                    className={`acp-card is-panel ${isDefault ? 'is-default' : ''}`}
                  >
                    <div className="acp-card-main">
                      <div className="acp-card-title">
                        <strong>{a.name}</strong>
                        <span className="acp-card-id">{a.id}</span>
                        <span className="acp-status-pill">
                          {result?.ok ? '已验证' : result?.authRequired ? '待登录' : '已接入'}
                        </span>
                        {isDefault && <span className="acp-badge-default">默认</span>}
                      </div>
                      <details>
                        <summary>运行信息</summary>
                        <div className="acp-card-cmd">
                          <code>
                            {a.command}
                            {a.args.length ? ` ${a.args.join(' ')}` : ''}
                          </code>
                        </div>
                      </details>
                    </div>
                    {upgrade && (
                      <div role="alert" className="acp-modal-sub">
                        旧版 Codex 适配器可能返回过期模型。升级到 {info?.version}
                        ，验证通过后替换，已有会话需新建。
                      </div>
                    )}
                    <small>
                      {info?.managed ? 'Codial 托管' : '外部程序'} ·{' '}
                      {info?.adapter ? '适配器' : 'Agent'}{' '}
                      {current || result?.agentVersion || '版本待验证'}
                    </small>
                    {runtime && runtime.source !== 'agent' && (
                      <small title={runtime.path}>
                        运行时 ·{' '}
                        {runtime.source === 'system'
                          ? '本机'
                          : runtime.source === 'explicit'
                            ? '指定路径'
                            : '适配器内置'}{' '}
                        {runtime.version} {runtime.path}
                      </small>
                    )}
                    {runtime?.warning && <small role="alert">{runtime.warning}</small>}
                    {current && versions.size > 0 && (
                      <div className="acp-card-actions">
                        {[...versions].map((v) => (
                          <button
                            key={v}
                            type="button"
                            className="btn sm"
                            disabled={active(tasks[a.id])}
                            onClick={() => void connect(a.id, false, undefined, v)}
                          >
                            {newer(v) ? '升级' : '回滚'}到 {v} 并验证
                          </button>
                        ))}
                        <small>验证成功后对新会话生效</small>
                      </div>
                    )}
                    {authActions(a.id)}
                    <div className="acp-card-actions">
                      {upgrade ? (
                        <button
                          type="button"
                          className="btn sm"
                          disabled={active(tasks[a.id])}
                          onClick={() => void connect(a.id, true)}
                        >
                          升级并验证
                        </button>
                      ) : loginTarget === a.id ||
                        result?.authRequired ||
                        tasks[a.id]?.status === 'failed' ? (
                        loginButtons(a.id)
                      ) : (
                        <button
                          type="button"
                          className="btn sm"
                          onClick={() => void connect(a.id, false, undefined, undefined, true)}
                        >
                          重新登录
                        </button>
                      )}
                      {!isDefault && (
                        <button
                          type="button"
                          className="btn sm"
                          onClick={() => void handleSetDefault(a.id)}
                        >
                          设为默认
                        </button>
                      )}
                      <button type="button" className="btn sm" onClick={() => startEdit(a)}>
                        编辑
                      </button>
                      <button
                        type="button"
                        className="btn-icon sm"
                        title="解除接入，保留账号和程序"
                        disabled={active(tasks[a.id])}
                        onClick={() => void handleDelete(a.id, a.name)}
                      >
                        ×
                      </button>
                    </div>
                  </div>
                );
              })
            )}
          </div>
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
