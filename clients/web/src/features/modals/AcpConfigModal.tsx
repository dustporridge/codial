import { useCallback, useEffect, useState } from 'react';
import type React from 'react';
import {
  acpApi,
  type AcpAgentConfig,
  type AcpPermissionPolicy,
  type AcpTestResult,
  type DiscoveredAgent,
} from '@/api/acp';

interface AcpConfigModalProps {
  onClose: () => void;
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
 * 全局 ACP Agent 配置管理弹窗（本机级 .codial/acp-agents.json，跨工作区共用）。
 */
export function AcpConfigModal({ onClose, onChanged }: AcpConfigModalProps): React.ReactElement {
  const [agents, setAgents] = useState<AcpAgentConfig[]>([]);
  const [presets, setPresets] = useState<AcpAgentConfig[]>([]);
  const [discovered, setDiscovered] = useState<DiscoveredAgent[]>([]);
  const [discovering, setDiscovering] = useState(false);
  const [step, setStep] = useState('');
  const [connectingId, setConnectingId] = useState<string | null>(null);
  const [defaultId, setDefaultId] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [testingId, setTestingId] = useState<string | null>(null);
  const [testResults, setTestResults] = useState<Record<string, AcpTestResult>>({});
  const [error, setError] = useState<string | null>(null);

  const [form, setForm] = useState<AcpAgentConfig>(EMPTY_FORM);
  const [argsText, setArgsText] = useState('');
  const [envText, setEnvText] = useState('');
  const [editing, setEditing] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    setDiscovering(true);
    setError(null);
    try {
      const [data, disc] = await Promise.all([
        acpApi.listAgents(),
        acpApi.discoverAgents(),
      ]);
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

  const connect = async (id: string, install = false, methodId?: string) => {
    setConnectingId(id);
    setError(null);
    try {
      if (install) {
        setStep('下载安装中…');
        await acpApi.install(id);
        await refreshDiscover();
      }
      setStep(methodId ? '等待官方授权…' : '验证会话中…');
      const result = await acpApi.connect(id, methodId);
      setTestResults(prev => ({ ...prev, [id]: result }));
      if (result.ok) {
        await load();
        onChanged?.();
      }
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setConnectingId(null);
    }
  };

  const authActions = (id: string) => {
    const result = testResults[id];
    const methods = result?.authMethods ?? [];
    return (
      <div className="acp-login-options">
        {connectingId === id && <span role="status">{step}</span>}
        {methods.filter(m => !m.terminal).map(m => (
          <button className="btn sm" type="button" key={m.id} disabled={!!connectingId}
            onClick={() => void connect(id, false, m.id)}>{m.name}</button>
        ))}
        {(!result?.ok && (methods.some(m => m.terminal) || result?.authRequired && !methods.length)) &&
          <span>请在服务端本机通过官方 CLI 登录，再重新验证。</span>}
      </div>
    );
  };

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [onClose]);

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
      setTestResults({});
      onChanged?.();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async (id: string, name: string) => {
    if (!window.confirm(`删除 ACP Agent「${name}」？`)) return;
    setError(null);
    try {
      const data = await acpApi.deleteAgent(id);
      setAgents(data.agents);
      setDefaultId(data.defaultAgentId ?? null);
      setTestResults({});
      setDiscovered((prev) =>
        prev.map((d) => (d.id === id ? { ...d, configured: false } : d)),
      );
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

  const handleTest = async (id: string) => {
    setTestingId(id);
    setError(null);
    try {
      const res = await acpApi.testAgent(id);
      setTestResults((prev) => ({ ...prev, [id]: res }));
    } catch (e) {
      setTestResults((prev) => ({
        ...prev,
        [id]: { ok: false, error: (e as Error).message },
      }));
    } finally {
      setTestingId(null);
    }
  };

  return (
    <div
      className="modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="acp-modal-title"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-box acp-modal">
        <header>
          <div>
            <h3 id="acp-modal-title">Agent 管理</h3>
            <span className="acp-modal-sub">
              本机全局配置（跨工作区共用），发起会话时自动挂载当前工作区的 codial MCP
            </span>
          </div>
          <button type="button" className="btn-icon sm" title="关闭" onClick={onClose}>
            ×
          </button>
        </header>

        {error && <div className="error-box">{error}</div>}

        <div className="acp-modal-body">
          {/* 本机主流 Agent 自动探测与一键接入 */}
          <section className="acp-discover-section">
            <div className="acp-discover-head">
              <div>
                <h4>添加 Agent</h4>
                <span className="acp-modal-sub">
                  优先使用服务端本机程序。安装包由 Codial 独立管理，登录由 Agent 处理。
                </span>
              </div>
              <button
                type="button"
                className="btn sm"
                disabled={discovering}
                onClick={() => void refreshDiscover()}
              >
                {discovering ? '探测中…' : '↻ 重新探测'}
              </button>
            </div>
            <div className="acp-discover-grid">
              {discovered.filter(d => !agents.some(a => a.id === d.id)).map(d => {
                const installed = d.status === 'ready';
                const result = testResults[d.id];
                return (
                  <div key={d.id} className={`acp-discover-card is-${d.status}`}>
                    <div className="acp-discover-top">
                      <strong>{d.name}</strong>
                      <span className={`acp-status-pill is-${d.status}`}>
                        {installed ? d.source === 'system' ? '本机已有' : '已安装' : 'v' + d.version}
                      </span>
                    </div>
                    <div className="acp-discover-auth" title={d.executablePath}>
                      {installed ? d.executablePath : d.source === 'npm' ? '通过 npm 安装 · 需要 Node.js' : 'Google 官方下载 · SHA-256 校验'}
                    </div>
                    {result && !result.ok && <div role="alert" className="acp-test-res err">
                      {result.authRequired ? '需要登录后创建会话' : result.error}
                    </div>}
                    {authActions(d.id)}
                    <div className="acp-discover-foot">
                      <button type="button" className="btn sm primary" disabled={!!connectingId}
                        onClick={() => void connect(d.id, !installed)}>
                        {installed ? '验证并接入' : '安装并接入'}
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          </section>

          <details>
            <summary>高级设置 · 手动配置</summary>
          <div className="acp-preset-bar">
            <span className="acp-preset-label">手动添加 / 预设：</span>
            {presets.map((p) => (
              <button
                key={p.id}
                type="button"
                className="btn sm"
                onClick={() => startEdit(p)}
              >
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
              <div className="form-grid" style={{ padding: 0 }}>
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
                <label className="field span2">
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
                    {form.permissionPolicy !== 'ask-all' &&
                      <option value={form.permissionPolicy}>旧策略（当前逐次确认）</option>}
                  </select>
                </label>
                <label className="field span2">
                  <span>环境变量（每行 KEY=VALUE，本机明文保存，保留掩码可沿用原值）</span>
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

          {/* 已配置列表 */}
          <div className="acp-list">
            {loading ? (
              <div className="acp-empty">正在加载配置…</div>
            ) : agents.length === 0 ? (
              <div className="acp-empty">
                尚尚未配置任何 ACP Agent。请选择上方 Agent 安装或接入。
              </div>
            ) : (
              agents.map((a) => {
                const isDefault = defaultId === a.id;
                const test = testResults[a.id];
                return (
                  <div key={a.id} className={`acp-card ${isDefault ? 'is-default' : ''}`}>
                    <div className="acp-card-main">
                      <div className="acp-card-title">
                        <strong>{a.name}</strong>
                        <span className="acp-card-id">{a.id}</span>
                        {isDefault && <span className="acp-badge-default">默认</span>}

                      </div>
                      <div className="acp-card-cmd">
                        <code>
                          {a.command}
                          {a.args.length ? ` ${a.args.join(' ')}` : ''}
                        </code>
                      </div>
                      {test && (
                        <div className={`acp-test-res ${test.ok ? 'ok' : 'err'}`}>
                          {test.ok
                            ? `✓ 测试会话已创建${test.agentName ? ` · ${test.agentName}` : ''}${
                                test.agentVersion ? ` ${test.agentVersion}` : ''
                              }${test.protocolVersion ? ` (${test.protocolVersion})` : ''}`
                            : `✗ 验证失败：${test.error ?? '未知错误'}`}
                        </div>
                      )}
                    </div>
                    {authActions(a.id)}
                    <div className="acp-card-actions">
                      <button
                        type="button"
                        className="btn sm"
                        disabled={testingId === a.id}
                        onClick={() => void handleTest(a.id)}
                      >
                        {testingId === a.id ? '验证中…' : '验证 / 登录'}
                      </button>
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
                        title="删除"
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

        <footer>
          <div className="modal-actions">
            <button type="button" className="btn" onClick={onClose}>
              完成
            </button>
          </div>
        </footer>
      </div>
    </div>
  );
}
