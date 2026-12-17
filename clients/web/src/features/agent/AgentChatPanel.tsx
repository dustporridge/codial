import { modelError, preferredModel, rememberModel } from '@/domain/agentModel';
import { fetchCatalog, type Catalog } from './Capabilities';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type React from 'react';
import {
  acpApi,
  type AgentUpdate,
  type AcpAgentConfig,
  type AcpPermissionOption,
  type AcpScope,
  type AcpSessionInfo,
  type AcpStreamEvent,
} from '@/api/acp';

interface ToolCallItem {
  toolCallId: string;
  title: string;
  status: string;
  kind?: string;
}

interface PendingPermission {
  requestId: string;
  title: string;
  toolCallId?: string;
  options: AcpPermissionOption[];
  resolved?: string;
}

interface ChatMessage {
  id: string;
  role: 'user' | 'assistant' | 'system';
  text: string;
  thought?: string;
  toolCalls?: ToolCallItem[];
  permissions?: PendingPermission[];
  streaming?: boolean;
}

interface AgentChatPanelProps {
  scope: AcpScope;
  onScopeChange: (scope: AcpScope) => void;
  projectId?: string;
  projectName?: string;
  moduleId?: string;
  moduleTitle?: string;
  visible: boolean;
  onOpenConfig: (id?: string) => void;
  configRevision?: number;
}

const QUICK_PROMPTS: Record<AcpScope, Array<{ label: string; prompt: string }>> = {
  workspace: [
    {
      label: '梳理跨工程依赖',
      prompt:
        '请调用 codial_project_profile 和 codial_contract_matches 梳理当前工作区各工程之间的上下游依赖关系，并总结核心链路与风险点。',
    },
    {
      label: '排查未匹配接口',
      prompt:
        '请调用 codial_contract_matches 排查所有 candidate 和 unmatched 的跨工程 HTTP 出口，说明原因并给出服务映射建议。',
    },
  ],
  project: [
    {
      label: '整理未分类节点',
      prompt:
        '请调用 codial_classify_queue 查看本工程的待复核和未分类节点，先用 codial_classify_explain 核对静态证据与指纹，再提出或执行分类修正。',
    },
    {
      label: '优化业务模块划分',
      prompt:
        '请调用 codial_plan_get 和 codial_domains 检查本工程当前的业务模块归属，对不合理的自动分组提交优化后的模块提案。',
    },
  ],
  module: [
    {
      label: '生成模块设计文档',
      prompt:
        '请调用 codial_target_context 和 codial_relations 梳理当前业务模块的入口、核心链路、出口与数据表，并生成一份结构化的设计文档绑定到该模块。',
    },
    {
      label: '梳理链路与契约',
      prompt:
        '请基于当前业务模块的功能链路，整理其对外接口契约、核心实现类、外部资源依赖与潜在重构建议。',
    },
  ],
};

function makeId(): string {
  return `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

/**
 * 右侧功能栏「Agent」Tab —— 支持三颗粒度作用域、流式输出、工具卡片与权限审批。
 */
export function AgentChatPanel({
  scope,
  onScopeChange,
  projectId,
  projectName,
  moduleId,
  moduleTitle,
  visible,
  onOpenConfig,
  configRevision = 0,
}: AgentChatPanelProps): React.ReactElement {
  const [agents, setAgents] = useState<AcpAgentConfig[]>([]);
  const [installed, setInstalled] = useState<{ id: string; name: string }[]>([]);
  const [expired, setExpired] = useState('');
  const [retry, setRetry] = useState(0);
  const generation = useRef(0);
  const attempt = useRef('');
  const recovered = useRef(false);
  const loadSeq = useRef(0);
  const [updates, setUpdates] = useState<Record<string, AgentUpdate>>({});
  const [catalog, setCatalog] = useState<Catalog>();
  const [skill, setSkill] = useState('');
  const [preparing, setPreparing] = useState(false);
  useEffect(() => {
    let live = true;
    void fetchCatalog()
      .then((c) => {
        if (live) setCatalog(c);
      })
      .catch((e) => {
        if (live) setError(e.message);
      });
    return () => {
      live = false;
    };
  }, [configRevision]);
  const [selectedAgentId, setSelectedAgentId] = useState<string>('');
  const [session, setSession] = useState<AcpSessionInfo | null>(null);
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [input, setInput] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const unsubRef = useRef<(() => void) | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);
  const sessionScopeKey = [
    scope,
    scope === 'workspace' ? '' : projectId,
    scope === 'module' ? moduleId : '',
  ].join(':');
  const needsLogin =
    !!selectedAgentId &&
    (expired === selectedAgentId || installed.some((a) => a.id === selectedAgentId));
  const reportFailure = useCallback(
    (message: string) => {
      if (
        /ACP_AUTH_REQUIRED|authentication required|auth_required|login required|please sign in|token expired/i.test(
          message,
        )
      ) {
        setExpired(selectedAgentId);
        setError('请登录后继续使用。');
      } else setError(modelError(message));
    },
    [selectedAgentId],
  );
  const activeScopeKeyRef = useRef<string>(sessionScopeKey);

  const loadAgents = useCallback(async () => {
    try {
      const request = ++loadSeq.current;
      const [data, disc] = await Promise.all([acpApi.listAgents(), acpApi.discoverAgents()]);
      if (request !== loadSeq.current) return;
      const pending = disc.discovered.filter((d) => d.status === 'ready' && !d.configured);
      const enabledAgents = data.agents.filter((a) => a.enabled !== false);
      setInstalled(pending);
      setAgents(enabledAgents);
      setSelectedAgentId((prev) => {
        if (prev && [...enabledAgents, ...pending].some((a) => a.id === prev)) return prev;
        const preferred =
          data.defaultAgentId && enabledAgents.some((a) => a.id === data.defaultAgentId)
            ? data.defaultAgentId
            : undefined;
        return preferred ?? enabledAgents[0]?.id ?? pending[0]?.id ?? '';
      });
    } catch (e) {
      setError((e as Error).message);
    }
  }, []);

  useEffect(() => {
    setExpired('');
    void loadAgents();
  }, [loadAgents, configRevision]);

  // 自动滚动到最新消息
  useEffect(() => {
    const el = listRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [messages]);

  // 卸载时清理 SSE 订阅
  useEffect(() => {
    return () => {
      generation.current++;
      unsubRef.current?.();
      unsubRef.current = null;
    };
  }, []);

  const handleStreamEvent = useCallback(
    (ev: AcpStreamEvent) => {
      if (ev.type === 'update') {
        const update = ev.update;
        setUpdates((prev) => ({ ...prev, [update.sessionUpdate]: update }));
        return;
      }
      setMessages((prev) => {
        const next = [...prev];
        let last = next[next.length - 1];
        if (!last || last.role !== 'assistant') {
          last = { id: makeId(), role: 'assistant', text: '', streaming: true };
          next.push(last);
        } else {
          last = {
            ...last,
            toolCalls: last.toolCalls ? [...last.toolCalls] : undefined,
            permissions: last.permissions ? [...last.permissions] : undefined,
          };
          next[next.length - 1] = last;
        }

        switch (ev.type) {
          case 'message':
            last.text += ev.text;
            break;
          case 'thought':
            last.thought = (last.thought ?? '') + ev.text;
            break;
          case 'tool_call': {
            const calls = last.toolCalls ?? [];
            const idx = calls.findIndex((c) => c.toolCallId === ev.toolCallId);
            const item: ToolCallItem = {
              toolCallId: ev.toolCallId,
              title: ev.title,
              status: ev.status,
              kind: ev.kind,
            };
            if (idx >= 0) calls[idx] = item;
            else calls.push(item);
            last.toolCalls = calls;
            break;
          }
          case 'permission_request': {
            const perms = last.permissions ?? [];
            if (!perms.some((p) => p.requestId === ev.requestId)) {
              perms.push({
                requestId: ev.requestId,
                title: ev.title,
                toolCallId: ev.toolCallId,
                options: ev.options,
              });
            }
            last.permissions = perms;
            break;
          }
          case 'done':
            last.streaming = false;
            setBusy(false);
            break;
          case 'error':
            last.streaming = false;
            setBusy(false);
            reportFailure(ev.message);
            break;
        }
        if (!last.streaming && last.permissions) {
          last.permissions = last.permissions.map((p) =>
            p.resolved ? p : { ...p, resolved: '已结束' },
          );
        }
        return next;
      });
    },
    [reportFailure],
  );

  const resetSession = useCallback(async () => {
    generation.current++;
    setPreparing(false);
    recovered.current = false;
    setRetry((n) => n + 1);
    unsubRef.current?.();
    unsubRef.current = null;
    setSession(null);
    setMessages([]);
    setUpdates({});
    setBusy(false);
    setError(null);
  }, [session]);

  const ensureSession = useCallback(async (): Promise<AcpSessionInfo> => {
    if (
      session &&
      activeScopeKeyRef.current === sessionScopeKey &&
      session.agentId === selectedAgentId
    ) {
      return session;
    }
    unsubRef.current?.();
    unsubRef.current = null;
    const ticket = ++generation.current;
    const created = await acpApi.createSession({
      agentId: selectedAgentId || undefined,
      scope,
      projectId: scope === 'workspace' ? undefined : projectId,
      moduleId: scope === 'module' ? moduleId : undefined,
    });
    if (ticket !== generation.current) {
      void acpApi.closeSession(created.sessionId).catch(() => {});
      throw new Error('会话已切换');
    }
    setUpdates({});
    const stream = acpApi.subscribeEvents(
      created.sessionId,
      (ev) => {
        if (ticket === generation.current) handleStreamEvent(ev);
      },
      () => {
        if (ticket !== generation.current) return;
        if (!recovered.current) {
          recovered.current = true;
          setRetry((n) => n + 1);
        }
        setMessages((old) => old.map((m) => (m.streaming ? { ...m, streaming: false } : m)));
        setBusy(false);
        setSession(null);
        setError('Agent 事件流中断，请重新发送。');
        unsubRef.current?.();
        unsubRef.current = null;
      },
    );
    const close = () => {
      stream.close();
      void acpApi.closeSession(created.sessionId).catch(() => {});
    };
    unsubRef.current = close;
    try {
      await stream.ready;
      if (unsubRef.current !== close) throw new Error('会话已关闭');
    } catch (e) {
      close();
      if (unsubRef.current === close) unsubRef.current = null;
      throw e;
    }
    activeScopeKeyRef.current = sessionScopeKey;
    setSession(created);
    const model = preferredModel(created.agentId, created.capabilities?.session.configOptions);
    if (model) {
      const result = await acpApi.configure(created.sessionId, 'model', model);
      if (result.configOptions && ticket === generation.current) {
        setUpdates((old) => ({
          ...old,
          config_option_update: {
            sessionUpdate: 'config_option_update',
            configOptions: result.configOptions,
          },
        }));
      }
    }
    return created;
  }, [session, sessionScopeKey, selectedAgentId, scope, projectId, moduleId, handleStreamEvent]);

  useEffect(() => {
    if (!needsLogin && selectedAgentId && (!session || session.agentId === selectedAgentId)) return;
    generation.current++;
    attempt.current = '';
    unsubRef.current?.();
    unsubRef.current = null;
    setSession(null);
    setUpdates({});
    setBusy(false);
    setMessages((old) => old.map((m) => (m.streaming ? { ...m, streaming: false } : m)));
    setPreparing(false);
  }, [needsLogin, selectedAgentId, session]);
  useEffect(() => {
    if (!visible) {
      if (!preparing) attempt.current = '';
      return;
    }
    if (
      busy ||
      !selectedAgentId ||
      needsLogin ||
      (scope !== 'workspace' && !projectId) ||
      (scope === 'module' && !moduleId)
    )
      return;
    if (session?.agentId === selectedAgentId && activeScopeKeyRef.current === sessionScopeKey)
      return;
    const key = JSON.stringify([selectedAgentId, sessionScopeKey, retry, configRevision]);
    if (attempt.current === key) return;
    attempt.current = key;
    setPreparing(true);
    setError(null);
    setSession(null);
    const promise = ensureSession();
    const ticket = generation.current;
    void promise
      .catch((e) => {
        if (ticket === generation.current) reportFailure(e.message);
      })
      .finally(() => {
        if (ticket === generation.current) setPreparing(false);
      });
  }, [
    visible,
    preparing,
    busy,
    selectedAgentId,
    needsLogin,
    sessionScopeKey,
    retry,
    configRevision,
    ensureSession,
    reportFailure,
    session,
    scope,
    projectId,
    moduleId,
  ]);

  const sendMessage = useCallback(
    async (rawText?: string) => {
      const content = (rawText ?? input).trim();
      if (!content || busy || preparing) return;
      if (needsLogin) {
        onOpenConfig(selectedAgentId);
        return;
      }
      if (agents.length === 0) {
        onOpenConfig();
        return;
      }
      setError(null);
      setInput('');
      setBusy(true);
      setMessages((prev) => [
        ...prev,
        { id: makeId(), role: 'user', text: content },
        { id: makeId(), role: 'assistant', text: '', streaming: true },
      ]);
      try {
        const active = await ensureSession();
        recovered.current = false;
        await acpApi.sendPrompt(active.sessionId, content, skill || undefined);
      } catch (e) {
        setBusy(false);
        reportFailure((e as Error).message);
        setInput(content);
        setMessages((prev) => {
          const next = [...prev];
          const last = next[next.length - 1];
          if (last && last.role === 'assistant' && last.streaming) {
            next[next.length - 1] = { ...last, streaming: false };
          }
          return next;
        });
      }
    },
    [
      input,
      busy,
      preparing,
      needsLogin,
      selectedAgentId,
      reportFailure,
      agents.length,
      onOpenConfig,
      ensureSession,
      skill,
    ],
  );

  const cap = session?.capabilities;
  const options = updates.config_option_update?.configOptions ?? cap?.session.configOptions ?? [];
  const modes = cap?.session.modes;
  const commands = updates.available_commands_update?.availableCommands ?? [];
  const skills =
    catalog?.skills.filter(
      (s) => s.enabled && (!s.agents.length || s.agents.includes(selectedAgentId)),
    ) ?? [];
  useEffect(() => {
    if (skill && catalog && !skills.some((s) => s.name === skill)) setSkill('');
  }, [skill, catalog, selectedAgentId]);
  const configure = async (key: string, value: string | boolean) => {
    if (!session) return;
    setPreparing(true);
    try {
      const result = await acpApi.configure(session.sessionId, key, value);
      if (key === 'model' && typeof value === 'string') {
        rememberModel(session.agentId, value);
        setError(null);
      }
      setUpdates((old) =>
        result.mode
          ? {
              ...old,
              current_mode_update: {
                sessionUpdate: 'current_mode_update',
                currentModeId: result.mode,
              },
            }
          : {
              ...old,
              config_option_update: {
                sessionUpdate: 'config_option_update',
                configOptions:
                  result.configOptions ??
                  options.map((o) => (o.id === key ? { ...o, currentValue: value } : o)),
              },
            },
      );
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setPreparing(false);
    }
  };

  const handleCancel = async () => {
    if (!session) return;
    try {
      await acpApi.cancelPrompt(session.sessionId);
    } catch (e) {
      setError((e as Error).message);
    }
  };

  const handlePermission = async (
    msgId: string,
    requestId: string,
    optionId?: string,
    label?: string,
  ) => {
    if (!session) return;
    try {
      await acpApi.respondPermission(session.sessionId, {
        requestId,
        optionId,
        cancelled: !optionId,
      });
      setMessages((prev) =>
        prev.map((m) =>
          m.id !== msgId
            ? m
            : {
                ...m,
                permissions: m.permissions?.map((p) =>
                  p.requestId === requestId ? { ...p, resolved: label ?? '已处理' } : p,
                ),
              },
        ),
      );
    } catch (e) {
      setError((e as Error).message);
    }
  };

  const quickPrompts = useMemo(() => QUICK_PROMPTS[scope], [scope]);

  return (
    <div className="agent-panel">
      {/* ── 作用域胶囊栏 ── */}
      <div className="cb-agent-scope-bar">
        <button
          type="button"
          className={`cb-scope-pill ${scope === 'workspace' ? 'active' : ''}`}
          onClick={() => onScopeChange('workspace')}
        >
          全工作区
        </button>
        <button
          type="button"
          className={`cb-scope-pill ${scope === 'project' ? 'active' : ''}`}
          disabled={!projectId}
          onClick={() => onScopeChange('project')}
        >
          {projectName ? `工程 · ${projectName}` : '单工程'}
        </button>
        <button
          type="button"
          className={`cb-scope-pill ${scope === 'module' ? 'active' : ''}`}
          disabled={!moduleId}
          onClick={() => onScopeChange('module')}
        >
          {moduleTitle ? `模块 · ${moduleTitle}` : '单模块'}
        </button>
      </div>

      {/* ── Agent 选择与会话控制条 ── */}
      <div className="agent-toolbar">
        {agents.length + installed.length > 0 ? (
          <select
            className="agent-select"
            value={selectedAgentId}
            disabled={busy || preparing}
            onChange={(e) => {
              void resetSession();
              setSelectedAgentId(e.target.value);
              setSkill('');
            }}
            title="选择 ACP Agent"
          >
            {installed.map((a) => (
              <option key={a.id} value={a.id}>
                {a.name} · 待登录
              </option>
            ))}
            {agents.map((a) => (
              <option key={a.id} value={a.id}>
                {a.name}
              </option>
            ))}
          </select>
        ) : (
          <button type="button" className="btn sm primary" onClick={() => onOpenConfig()}>
            + 安装 Agent
          </button>
        )}
        <div className="agent-toolbar-actions">
          <button
            type="button"
            className="btn-icon sm"
            title="新建会话"
            disabled={busy}
            onClick={() => void resetSession()}
          >
            ↻
          </button>
          <button
            type="button"
            className="btn-icon sm"
            title="全局 ACP Agent 管理"
            onClick={() => onOpenConfig()}
          >
            ⚙
          </button>
        </div>
      </div>

      {error && (
        <div className="agent-error-bar">
          <span>{error}</span>
          <button type="button" className="btn-icon sm" onClick={() => setError(null)}>
            ×
          </button>
        </div>
      )}

      {/* ── 消息流 ── */}
      <div className="agent-messages" ref={listRef}>
        {messages.length === 0 ? (
          <div className="agent-welcome">
            <span className="cb-slot-badge">ACP + 自动注入 codial MCP</span>
            <p className="agent-welcome-desc">
              {scope === 'workspace'
                ? '当前聚焦全工作区：可让 Agent 梳理跨工程上下游依赖、排查未匹配接口。'
                : scope === 'project'
                  ? `当前聚焦工程「${projectName ?? projectId}」：可整理未分类节点与业务模块划分。`
                  : `当前聚焦模块「${moduleTitle ?? moduleId}」：可围绕模块撰写设计文档、Skill 或开展代码创作。`}
            </p>
            <div className="agent-quick-list">
              {quickPrompts.map((q) => (
                <button
                  key={q.label}
                  type="button"
                  className="agent-quick-chip"
                  disabled={busy}
                  onClick={() => void sendMessage(q.prompt)}
                >
                  ✦ {q.label}
                </button>
              ))}
            </div>
          </div>
        ) : (
          messages.map((m) => (
            <div key={m.id} className={`agent-msg is-${m.role}`}>
              {m.thought && (
                <details className="agent-thought">
                  <summary>思考过程</summary>
                  <pre>{m.thought}</pre>
                </details>
              )}
              {m.toolCalls && m.toolCalls.length > 0 && (
                <div className="agent-tools">
                  {m.toolCalls.map((tc) => (
                    <div
                      key={tc.toolCallId}
                      className={`agent-tool-card is-${tc.status.toLowerCase()}`}
                    >
                      <span className="agent-tool-dot" />
                      <span className="agent-tool-title">{tc.title}</span>
                      <span className="agent-tool-status">{tc.status}</span>
                    </div>
                  ))}
                </div>
              )}
              {m.permissions && m.permissions.length > 0 && (
                <div className="agent-perms">
                  {m.permissions.map((p) => (
                    <div key={p.requestId} className="agent-perm-card">
                      <div className="agent-perm-title">权限审批：{p.title}</div>
                      {p.resolved ? (
                        <div className="agent-perm-done">已选择：{p.resolved}</div>
                      ) : (
                        <div className="agent-perm-btns">
                          {p.options.map((opt) => (
                            <button
                              key={opt.optionId}
                              type="button"
                              className={`btn sm ${opt.kind.toLowerCase().includes('allow') ? 'primary' : ''}`}
                              onClick={() =>
                                void handlePermission(m.id, p.requestId, opt.optionId, opt.name)
                              }
                            >
                              {opt.name}
                            </button>
                          ))}
                          <button
                            type="button"
                            className="btn sm"
                            onClick={() =>
                              void handlePermission(m.id, p.requestId, undefined, '已取消')
                            }
                          >
                            取消
                          </button>
                        </div>
                      )}
                    </div>
                  ))}
                </div>
              )}
              {m.text && <div className="agent-msg-text">{m.text}</div>}
              {m.streaming && !m.text && <div className="agent-typing">Agent 正在处理…</div>}
            </div>
          ))
        )}
      </div>

      {/* ── 底部输入区 ── */}
      <div className="agent-composer">
        <div className="cap-actions">
          {skills.length > 0 && (
            <select
              aria-label="公共技能"
              value={skill}
              disabled={busy}
              onChange={(e) => setSkill(e.target.value)}
            >
              <option value="">选择 Skill</option>
              {skills.map((s) => (
                <option key={s.name} value={s.name}>
                  {s.name}
                </option>
              ))}
            </select>
          )}
          {needsLogin ? (
            <button className="btn sm primary" onClick={() => onOpenConfig(selectedAgentId)}>
              前往登录
            </button>
          ) : (
            preparing && <small role="status">正在加载模型…</small>
          )}
          {modes && (
            <select
              aria-label="工作模式"
              disabled={busy || preparing}
              value={updates.current_mode_update?.currentModeId ?? modes.currentModeId}
              onChange={(e) => void configure('$mode', e.target.value)}
            >
              {modes.availableModes.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name}
                </option>
              ))}
            </select>
          )}
          {options.map((o) =>
            o.options ? (
              <select
                key={o.id}
                aria-label={o.name}
                title={o.id === 'model' ? '选择模型，后续会话将优先使用你的选择' : o.name}
                disabled={busy || preparing}
                value={String(o.currentValue)}
                onChange={(e) => void configure(o.id, e.target.value)}
              >
                {o.options
                  .flatMap((v) => v.options ?? [v])
                  .map((v) => (
                    <option key={v.value} value={v.value}>
                      {v.name}
                    </option>
                  ))}
              </select>
            ) : typeof o.currentValue === 'boolean' ? (
              <label key={o.id}>
                <input
                  type="checkbox"
                  disabled={busy || preparing}
                  checked={o.currentValue}
                  onChange={(e) => void configure(o.id, e.target.checked)}
                />
                {o.name}
              </label>
            ) : null,
          )}
          {commands.length > 0 && (
            <select
              value=""
              aria-label="原生命令"
              disabled={busy}
              onChange={(e) => setInput('/' + e.target.value + ' ')}
            >
              <option value="">/ 命令</option>
              {commands.map((c) => (
                <option key={c.name} value={c.name}>
                  /{c.name} · {c.description}
                </option>
              ))}
            </select>
          )}
        </div>
        {cap && (
          <details className="session-info">
            <summary>会话能力 · {cap.servers.length} 个 MCP 已传入</summary>
            {cap.servers.join(' · ')}
            {!!cap.skipped.length && (
              <div>当前 Agent 未声明 HTTP 支持，跳过 {cap.skipped.join(' · ')}</div>
            )}
            {updates.usage_update && (
              <div>
                上下文 {updates.usage_update.used} / {updates.usage_update.size}
              </div>
            )}
            {updates.plan?.entries?.map((e, i) => (
              <div key={i}>
                {e.status} · {e.content}
              </div>
            ))}
          </details>
        )}
        {(updates.tool_call_update ?? updates.tool_call)?.content?.map((v, i) =>
          v.type === 'diff' ? (
            <details key={i} className="session-info">
              <summary>文件变更 · {v.path}</summary>
              <pre>{v.oldText}</pre>
              <pre>{v.newText}</pre>
            </details>
          ) : null,
        )}
        <textarea
          className="agent-input"
          rows={2}
          value={input}
          disabled={busy || preparing}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && !e.shiftKey) {
              e.preventDefault();
              void sendMessage();
            }
          }}
          placeholder={
            needsLogin
              ? '请先登录 Agent'
              : agents.length === 0
                ? '请先点击上方按钮配置本机 ACP Agent…'
                : '输入指令（Enter 发送，Shift+Enter 换行）…'
          }
        />
        <div className="agent-composer-actions">
          {busy ? (
            <button type="button" className="btn sm" onClick={() => void handleCancel()}>
              停止
            </button>
          ) : (
            <button
              type="button"
              className="btn primary sm"
              disabled={preparing || needsLogin || (!input.trim() && agents.length > 0)}
              onClick={() => void sendMessage()}
            >
              发送
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
