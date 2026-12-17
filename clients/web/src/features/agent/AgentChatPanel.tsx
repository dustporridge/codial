import { modelError, preferredModel, rememberModel } from '@/domain/agentModel';
import { fetchCatalog, type Catalog } from './Capabilities';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type React from 'react';
import {
  acpApi,
  type AgentUpdate,
  type AcpAgentConfig,
  type AcpPermissionMode,
  type AcpScope,
  type AcpSessionInfo,
  type AcpStreamEvent,
  type CachedAgentCapabilities,
  type ChatDiffRecord,
  type ChatToolCallRecord,
  type NativeSessionInfo,
} from '@/api/acp';
import { ChatHistoryDrawer } from './ChatHistoryDrawer';
import { ChatMessageList, type ChatMessage, type PendingPermission } from './ChatMessageList';
import {
  AgentPicker,
  ModelPicker,
  classifyConfigOptions,
} from './AgentComposerPickers';

const PERMISSION_MODES: Array<{
  id: AcpPermissionMode;
  icon: string;
  label: string;
  shortLabel: string;
  desc: string;
}> = [
  {
    id: 'review',
    icon: '🔒',
    label: 'Request Review',
    shortLabel: '审慎确认',
    desc: '敏感或受限操作前均询问确认',
  },
  {
    id: 'auto',
    icon: '🛡',
    label: 'Auto',
    shortLabel: '智能自动',
    desc: '自动放行只读查询，写入或执行命令前询问',
  },
  {
    id: 'turbo',
    icon: '⚡',
    label: 'Turbo',
    shortLabel: '全自动',
    desc: '自动放行全部操作，不再反复弹窗确认',
  },
];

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
      label: '规划业务模块',
      prompt:
        '请用 codial_module_plan_context 分页读取本工程全部功能链路。以核心实现方法为锚点，根据直接入口、直接访问表和必要的源码证据归纳业务模块，给功能起中文业务名。保留合理的已有归属，跳过人工锁定项和证据不足的链路。用 codial_module_plan_propose 提交一份增量提案，列出提案编号、模块、功能、调整依据及未归类项，先不应用。',
    },
    {
      label: '规划并应用业务模块',
      prompt:
        '请分页读取 codial_module_plan_context，按核心实现方法、直接入口和直接访问表归纳本工程业务模块，必要时核对源码。保留合理归属，跳过人工锁定项和不确定项，为功能命名。通过 codial_module_plan_propose 提交增量提案，仅用本次返回的 proposalId 调用 codial_module_plan_apply 应用。重新读取核验，报告调整和未归类项。无变化时不要写入。',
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
 * 右侧功能栏「Agent」对话区：
 * - 单行精简顶栏 + 内嵌历史会话管理（列表/搜索/重命名/删除/续聊）
 * - 后台静默预热 + 能力缓存 + 懒建连，打开即写不锁输入框
 * - 画布切换工程/模块不杀进程，改为上下文 Chip 随消息注入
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
  const [cachedCaps, setCachedCaps] = useState<Record<string, CachedAgentCapabilities>>({});
  const [expired, setExpired] = useState('');
  const [selectedAgentId, setSelectedAgentId] = useState<string>('');
  const [selectedModel, setSelectedModel] = useState<string>('');
  const [pendingOverrides, setPendingOverrides] = useState<Record<string, string | boolean>>({});
  const [warmState, setWarmState] = useState<'idle' | 'warming' | 'ready'>('idle');

  const [nativeSessions, setNativeSessions] = useState<NativeSessionInfo[]>([]);
  const [nativeSupported, setNativeSupported] = useState(true);
  const [nativeLoadSupported, setNativeLoadSupported] = useState(true);
  const [nativeCursor, setNativeCursor] = useState<string | null>(null);
  const [nativeLoading, setNativeLoading] = useState(false);
  const [loadingNativeId, setLoadingNativeId] = useState<string | null>(null);
  const [nativeError, setNativeError] = useState<string | null>(null);
  const [activeChatTitle, setActiveChatTitle] = useState<string>('新对话');
  const [historyOpen, setHistoryOpen] = useState(false);
  const [moreOpen, setMoreOpen] = useState(false);
  const [permOpen, setPermOpen] = useState(false);
  const [permissionMode, setPermissionMode] = useState<AcpPermissionMode>('auto');
  const [pendingPermissions, setPendingPermissions] = useState<PendingPermission[]>([]);

  const [session, setSession] = useState<AcpSessionInfo | null>(null);
  const [updates, setUpdates] = useState<Record<string, AgentUpdate>>({});
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [catalog, setCatalog] = useState<Catalog>();
  const [skill, setSkill] = useState('');
  const [input, setInput] = useState('');
  const [busy, setBusy] = useState(false);
  const [connecting, setConnecting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const generation = useRef(0);
  const loadSeq = useRef(0);
  const unsubRef = useRef<(() => void) | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);
  const moreRef = useRef<HTMLDivElement | null>(null);
  const permRef = useRef<HTMLDivElement | null>(null);
  const lastSentScopeRef = useRef<string>('');

  const sessionScopeKey = [
    scope,
    scope === 'workspace' ? '' : projectId,
    scope === 'module' ? moduleId : '',
  ].join(':');

  const needsLogin = !!selectedAgentId && expired === selectedAgentId;

  const reportFailure = useCallback(
    (message: string) => {
      if (
        /ACP_AUTH_REQUIRED|authentication required|auth_required|login required|please sign in|token expired/i.test(
          message,
        )
      ) {
        setExpired(selectedAgentId);
        setError('请登录后继续使用。');
      } else {
        setError(modelError(message));
      }
    },
    [selectedAgentId],
  );

  // 加载技能目录
  useEffect(() => {
    let live = true;
    void fetchCatalog()
      .then((c) => {
        if (live) setCatalog(c);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [configRevision]);

  // 加载已登录的 Agent 列表与缓存能力
  const loadAgents = useCallback(async () => {
    try {
      const request = ++loadSeq.current;
      const data = await acpApi.listAgents();
      if (request !== loadSeq.current) return;
      const enabledAgents = data.agents.filter((a) => a.enabled !== false);
      setAgents(enabledAgents);
      setCachedCaps(data.agentCapabilities ?? {});
      if (data.permissionMode) {
        setPermissionMode(data.permissionMode);
      }
      setSelectedAgentId((prev) => {
        if (prev && enabledAgents.some((a) => a.id === prev)) return prev;
        const preferred =
          data.defaultAgentId && enabledAgents.some((a) => a.id === data.defaultAgentId)
            ? data.defaultAgentId
            : undefined;
        return preferred ?? enabledAgents[0]?.id ?? '';
      });
    } catch (e) {
      setError((e as Error).message);
    }
  }, []);

  const loadNativeSessions = useCallback(
    async (agentId: string, cursor?: string) => {
      if (!agentId) return;
      setNativeLoading(true);
      setNativeError(null);
      try {
        const res = await acpApi.listNativeSessions(agentId, cursor ? { cursor } : undefined);
        setNativeSupported(res.supported);
        setNativeLoadSupported(res.loadSupported);
        setNativeCursor(res.nextCursor ?? null);
        setNativeSessions((prev) => (cursor ? [...prev, ...res.sessions] : res.sessions));
      } catch (e) {
        setNativeError((e as Error).message);
      } finally {
        setNativeLoading(false);
      }
    },
    [],
  );

  useEffect(() => {
    setExpired('');
    void loadAgents();
  }, [loadAgents, configRevision]);

  // 静默后台预热（绝不阻塞输入）
  useEffect(() => {
    if (!selectedAgentId || needsLogin || session) return;
    let live = true;
    setWarmState('warming');
    void acpApi
      .warmSession(selectedAgentId)
      .then((res) => {
        if (!live) return;
        setWarmState(res.status === 'ready' ? 'ready' : res.status === 'warming' ? 'warming' : 'idle');
      })
      .catch(() => {
        if (live) setWarmState('idle');
      });
    return () => {
      live = false;
    };
  }, [selectedAgentId, needsLogin, session, configRevision]);

  // 展开会话抽屉时拉取当前 Agent 的原生会话列表
  useEffect(() => {
    if (visible && historyOpen && selectedAgentId && !needsLogin) {
      void loadNativeSessions(selectedAgentId);
    }
  }, [visible, historyOpen, selectedAgentId, needsLogin, loadNativeSessions]);

  // 点击外部关闭「更多」与「权限」浮层
  useEffect(() => {
    if (!moreOpen && !permOpen) return;
    const onDocClick = (e: MouseEvent) => {
      if (moreOpen && moreRef.current && !moreRef.current.contains(e.target as Node)) {
        setMoreOpen(false);
      }
      if (permOpen && permRef.current && !permRef.current.contains(e.target as Node)) {
        setPermOpen(false);
      }
    };
    document.addEventListener('mousedown', onDocClick);
    return () => document.removeEventListener('mousedown', onDocClick);
  }, [moreOpen, permOpen]);

  // 自动滚动到最新消息
  useEffect(() => {
    const el = listRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [messages]);

  // 卸载时仅断开 SSE 订阅（不杀死服务端会话，便于刷新或切回时复用）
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
        if (update.content?.some((c) => c.type === 'diff' && c.path)) {
          setMessages((prev) => {
            const next = [...prev];
            const last = next[next.length - 1];
            if (!last || last.role !== 'assistant') return prev;
            const diffs: ChatDiffRecord[] = [...(last.diffs ?? [])];
            for (const c of update.content ?? []) {
              if (c.type === 'diff' && c.path) {
                const rec: ChatDiffRecord = {
                  path: c.path,
                  oldText: c.oldText,
                  newText: c.newText,
                };
                const idx = diffs.findIndex((d) => d.path === c.path);
                if (idx >= 0) diffs[idx] = rec;
                else diffs.push(rec);
              }
            }
            next[next.length - 1] = { ...last, diffs };
            return next;
          });
        }
        return;
      }

      if (ev.type === 'permission_request') {
        setPendingPermissions((prev) =>
          prev.some((p) => p.requestId === ev.requestId)
            ? prev
            : [
                ...prev,
                {
                  requestId: ev.requestId,
                  title: ev.title,
                  toolCallId: ev.toolCallId,
                  options: ev.options,
                },
              ],
        );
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
            const calls: ChatToolCallRecord[] = last.toolCalls ?? [];
            const idx = calls.findIndex((c) => c.toolCallId === ev.toolCallId);
            const item: ChatToolCallRecord = {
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
          case 'done':
            last.streaming = false;
            setBusy(false);
            setPendingPermissions([]);
            break;
          case 'error':
            last.streaming = false;
            setBusy(false);
            setPendingPermissions([]);
            reportFailure(ev.message);
            break;
        }
        return next;
      });
    },
    [reportFailure],
  );

  const detachStream = useCallback(() => {
    generation.current++;
    unsubRef.current?.();
    unsubRef.current = null;
  }, []);

  const attachSession = useCallback(
    async (targetSession: AcpSessionInfo, ticket: number) => {
      const stream = acpApi.subscribeEvents(
        targetSession.sessionId,
        (ev) => {
          if (ticket === generation.current) handleStreamEvent(ev);
        },
        () => {
          if (ticket !== generation.current) return;
          setMessages((old) => old.map((m) => (m.streaming ? { ...m, streaming: false } : m)));
          setBusy(false);
          setSession(null);
          unsubRef.current?.();
          unsubRef.current = null;
        },
      );
      unsubRef.current = () => stream.close();
      await stream.ready;
      if (ticket !== generation.current) {
        stream.close();
        throw new Error('会话已切换');
      }
      setSession(targetSession);
      setWarmState('ready');
      if (targetSession.capabilities?.session) {
        setCachedCaps((prev) => ({
          ...prev,
          [targetSession.agentId]: {
            configOptions: targetSession.capabilities?.session.configOptions ?? prev[targetSession.agentId]?.configOptions,
            modes: targetSession.capabilities?.session.modes ?? prev[targetSession.agentId]?.modes,
          },
        }));
      }
      const wantedModel =
        selectedModel ||
        preferredModel(targetSession.agentId, targetSession.capabilities?.session.configOptions);
      if (wantedModel) {
        const result = await acpApi
          .configure(targetSession.sessionId, 'model', wantedModel)
          .catch(() => null);
        if (result?.configOptions && ticket === generation.current) {
          setUpdates((old) => ({
            ...old,
            config_option_update: {
              sessionUpdate: 'config_option_update',
              configOptions: result.configOptions,
            },
          }));
        }
      }
      for (const [k, v] of Object.entries(pendingOverrides)) {
        const result = await acpApi
          .configure(targetSession.sessionId, k, v)
          .catch(() => null);
        if (result?.configOptions && ticket === generation.current) {
          setUpdates((old) => ({
            ...old,
            config_option_update: {
              sessionUpdate: 'config_option_update',
              configOptions: result.configOptions,
            },
          }));
        }
      }
    },
    [handleStreamEvent, selectedModel, pendingOverrides],
  );

  const ensureSession = useCallback(async (): Promise<AcpSessionInfo> => {
    if (session && session.agentId === selectedAgentId) {
      return session;
    }
    detachStream();
    const ticket = generation.current;
    setConnecting(true);
    try {
      const created = await acpApi.createSession({
        agentId: selectedAgentId || undefined,
        scope,
        projectId: scope === 'workspace' ? undefined : projectId,
        moduleId: scope === 'module' ? moduleId : undefined,
        permissionMode,
      });
      if (ticket !== generation.current) {
        throw new Error('会话已切换');
      }
      setUpdates({});
      await attachSession(created, ticket);
      lastSentScopeRef.current = sessionScopeKey;
      return created;
    } finally {
      if (ticket === generation.current) setConnecting(false);
    }
  }, [
    session,
    selectedAgentId,
    detachStream,
    scope,
    projectId,
    moduleId,
    permissionMode,
    attachSession,
    sessionScopeKey,
  ]);

  const startNewChat = useCallback(() => {
    detachStream();
    setSession(null);
    setActiveChatTitle('新对话');
    setMessages([]);
    setPendingPermissions([]);
    setUpdates({});
    setBusy(false);
    setConnecting(false);
    setError(null);
    lastSentScopeRef.current = '';
  }, [detachStream]);

  const selectNativeSession = useCallback(
    async (item: NativeSessionInfo) => {
      detachStream();
      const ticket = generation.current;
      setLoadingNativeId(item.sessionId);
      setError(null);
      setBusy(false);
      setPendingPermissions([]);
      setUpdates({});
      try {
        const res = await acpApi.loadNativeSession({
          agentId: selectedAgentId || undefined,
          nativeSessionId: item.sessionId,
          cwd: item.cwd,
          scope,
          projectId: scope === 'workspace' ? undefined : projectId,
          moduleId: scope === 'module' ? moduleId : undefined,
          permissionMode,
        });
        if (ticket !== generation.current) return;
        setActiveChatTitle(item.title?.trim() || `会话 · ${item.sessionId.slice(0, 8)}`);
        setMessages(
          res.messages.map((m) => ({
            id: m.id,
            role: m.role,
            text: m.text,
            thought: m.thought,
            toolCalls: m.toolCalls,
          })),
        );
        await attachSession(res.session, ticket);
        lastSentScopeRef.current = sessionScopeKey;
        setHistoryOpen(false);
      } catch (e) {
        if (ticket === generation.current) {
          setError((e as Error).message);
        }
      } finally {
        if (ticket === generation.current) {
          setLoadingNativeId(null);
        }
      }
    },
    [
      detachStream,
      selectedAgentId,
      scope,
      projectId,
      moduleId,
      permissionMode,
      attachSession,
      sessionScopeKey,
    ],
  );

  const sendMessage = useCallback(
    async (rawText?: string) => {
      const content = (rawText ?? input).trim();
      if (!content || busy) return;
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
      if (activeChatTitle === '新对话' && messages.length === 0) {
        const preview = content.split('\n')[0].trim();
        setActiveChatTitle(preview.length > 28 ? `${preview.slice(0, 28)}…` : preview);
      }
      setMessages((prev) => [
        ...prev,
        { id: makeId(), role: 'user', text: content },
        { id: makeId(), role: 'assistant', text: '', streaming: true },
      ]);
      try {
        const active = await ensureSession();
        const scopeChanged = lastSentScopeRef.current !== sessionScopeKey;
        await acpApi.sendPrompt(active.sessionId, content, {
          skill: skill || undefined,
          ...(scopeChanged
            ? {
                scope,
                projectId: scope === 'workspace' ? undefined : projectId,
                moduleId: scope === 'module' ? moduleId : undefined,
              }
            : {}),
        });
        lastSentScopeRef.current = sessionScopeKey;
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
      needsLogin,
      selectedAgentId,
      agents.length,
      onOpenConfig,
      activeChatTitle,
      messages.length,
      ensureSession,
      sessionScopeKey,
      skill,
      scope,
      projectId,
      moduleId,
      reportFailure,
    ],
  );

  // 合并实时能力与缓存能力，并按功能分组去重
  const cap = session?.capabilities;
  const cached = cachedCaps[selectedAgentId];
  const rawOptions =
    updates.config_option_update?.configOptions ??
    cap?.session.configOptions ??
    cached?.configOptions ??
    [];
  const options = useMemo(
    () =>
      rawOptions.map((o) =>
        o.id in pendingOverrides ? { ...o, currentValue: pendingOverrides[o.id] } : o,
      ),
    [rawOptions, pendingOverrides],
  );
  const modes = cap?.session.modes ?? cached?.modes;
  const commands = updates.available_commands_update?.availableCommands ?? [];
  const { modelOption, effortOption, speedOption, collabMode, extraOptions } = useMemo(
    () =>
      classifyConfigOptions(
        options,
        modes,
        updates.current_mode_update?.currentModeId ??
          (typeof pendingOverrides.$mode === 'string' ? pendingOverrides.$mode : undefined),
      ),
    [options, modes, updates.current_mode_update?.currentModeId, pendingOverrides.$mode],
  );

  const skills =
    catalog?.skills.filter(
      (s) => s.enabled && (!s.agents.length || s.agents.includes(selectedAgentId)),
    ) ?? [];
  useEffect(() => {
    if (skill && catalog && !skills.some((s) => s.name === skill)) setSkill('');
  }, [skill, catalog, selectedAgentId, skills]);

  const currentModelValue =
    selectedModel ||
    (modelOption ? String(modelOption.currentValue) : '') ||
    preferredModel(selectedAgentId, options) ||
    '';

  const configure = async (key: string, value: string | boolean) => {
    if (key === 'model' && typeof value === 'string') {
      setSelectedModel(value);
      rememberModel(selectedAgentId, value);
      setError(null);
    } else {
      setPendingOverrides((prev) => ({ ...prev, [key]: value }));
    }
    if (!session) return;
    try {
      const result = await acpApi.configure(session.sessionId, key, value);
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
    }
  };

  const handleSelectModelWithEffort = async (modelValue: string, effortValue?: string) => {
    await configure('model', modelValue);
    if (effortValue && effortOption) {
      await configure(effortOption.id, effortValue);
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

  const handlePermissionModeChange = async (mode: AcpPermissionMode) => {
    setPermissionMode(mode);
    setPermOpen(false);
    try {
      await acpApi.savePermissionMode(mode);
      if (session) {
        await acpApi.setSessionPermissionMode(session.sessionId, mode);
      }
    } catch (e) {
      setError((e as Error).message);
    }
  };

  const handlePermission = async (requestId: string, optionId?: string) => {
    if (!session) return;
    try {
      await acpApi.respondPermission(session.sessionId, {
        requestId,
        optionId,
        cancelled: !optionId,
      });
      setPendingPermissions((prev) => prev.filter((p) => p.requestId !== requestId));
    } catch (e) {
      setError((e as Error).message);
    }
  };

  const handleApproveAndTurbo = async (perm: PendingPermission) => {
    const allowOpt =
      perm.options.find((o) => o.kind.toLowerCase().includes('allowonce')) ??
      perm.options.find((o) => o.kind.toLowerCase().includes('allow'));
    await handlePermissionModeChange('turbo');
    await handlePermission(perm.requestId, allowOpt?.optionId);
  };

  const quickPrompts = useMemo(() => QUICK_PROMPTS[scope], [scope]);
  const planEntries = updates.plan?.entries ?? [];
  const activePerm = pendingPermissions[0] ?? null;
  const activePermModeMeta =
    PERMISSION_MODES.find((m) => m.id === permissionMode) ?? PERMISSION_MODES[1];
  const hasMoreExtras =
    Boolean(collabMode) ||
    skills.length > 0 ||
    extraOptions.length > 0 ||
    commands.length > 0 ||
    Boolean(cap) ||
    Boolean(updates.usage_update);

  const statusTone = connecting
    ? 'is-warming'
    : session
      ? 'is-ready'
      : warmState === 'ready'
        ? 'is-ready'
        : warmState === 'warming'
          ? 'is-warming'
          : 'is-idle';
  const statusLabel = connecting
    ? '连接中'
    : session
      ? '已连接'
      : warmState === 'ready'
        ? '已就绪'
        : warmState === 'warming'
          ? '预热中'
          : '就绪';

  const currentAgentName =
    agents.find((a) => a.id === selectedAgentId)?.name ?? selectedAgentId ?? 'Agent';

  return (
    <div className="agent-panel">
      {/* ── 单行精简顶栏：左上角会话列表按钮 + 当前标题 | 右侧状态点 ── */}
      <div className="agent-topbar">
        <div className="agent-topbar-left">
          <button
            type="button"
            className={`btn-icon sm agent-drawer-toggle ${historyOpen ? 'active' : ''}`}
            onClick={() => setHistoryOpen((v) => !v)}
            title="展开会话列表"
            aria-label="展开会话列表"
            aria-expanded={historyOpen}
          >
            ☰
          </button>
          <span className="agent-topbar-title" title={activeChatTitle}>
            {activeChatTitle}
          </span>
        </div>

        <div className="agent-topbar-right">
          <span
            className={`agent-conn-pill ${statusTone}`}
            title={
              session
                ? `活跃会话：${session.agentName}`
                : warmState === 'ready'
                  ? '后台已预热，发送消息零等待'
                  : '发送消息时自动连接，无需等待'
            }
          >
            <span className="agent-conn-dot" />
            <span>{statusLabel}</span>
          </span>
        </div>
      </div>

      {/* ── 覆盖式侧滑会话抽屉（最上方为整行 + 新建会话） ── */}
      {historyOpen && (
        <ChatHistoryDrawer
          agentName={currentAgentName}
          sessions={nativeSessions}
          activeNativeSessionId={session?.nativeSessionId ?? null}
          supported={nativeSupported}
          loadSupported={nativeLoadSupported}
          loading={nativeLoading}
          loadingSessionId={loadingNativeId}
          error={nativeError}
          hasMore={Boolean(nativeCursor)}
          onSelect={(item) => void selectNativeSession(item)}
          onNewChat={startNewChat}
          onRefresh={() => void loadNativeSessions(selectedAgentId)}
          onLoadMore={() => {
            if (nativeCursor) void loadNativeSessions(selectedAgentId, nativeCursor);
          }}
          onClose={() => setHistoryOpen(false)}
        />
      )}

      {error && (
        <div className="agent-error-bar">
          <span>{error}</span>
          <button type="button" className="btn-icon sm" onClick={() => setError(null)}>
            ×
          </button>
        </div>
      )}

      {/* ── 消息流 ── */}
      <ChatMessageList
        messages={messages}
        scope={scope}
        projectId={projectId}
        projectName={projectName}
        moduleId={moduleId}
        moduleTitle={moduleTitle}
        quickPrompts={quickPrompts}
        busy={busy}
        listRef={listRef}
        onQuickPrompt={(p) => void sendMessage(p)}
      />

      {/* ── 待审批浮条（处理完即消失，不再污染消息流） ── */}
      {activePerm && (
        <div className="agent-approval-dock" role="alertdialog" aria-label="权限审批">
          <div className="agent-approval-head">
            <span className="agent-approval-badge">
              {pendingPermissions.length > 1
                ? `待确认 1/${pendingPermissions.length}`
                : '待确认操作'}
            </span>
            <span className="agent-approval-title" title={activePerm.title}>
              {activePerm.title}
            </span>
          </div>
          <div className="agent-approval-actions">
            {activePerm.options.map((opt) => (
              <button
                key={opt.optionId}
                type="button"
                className={`btn sm ${opt.kind.toLowerCase().includes('allow') ? 'primary' : ''}`}
                onClick={() => void handlePermission(activePerm.requestId, opt.optionId)}
              >
                {opt.name}
              </button>
            ))}
            {permissionMode !== 'turbo' && (
              <button
                type="button"
                className="btn sm"
                title="允许本次并将权限切换为全自动（Turbo），后续不再反复确认"
                onClick={() => void handleApproveAndTurbo(activePerm)}
              >
                ⚡ 全部自动允许
              </button>
            )}
            <button
              type="button"
              className="btn sm"
              onClick={() => void handlePermission(activePerm.requestId, undefined)}
            >
              取消
            </button>
          </div>
        </div>
      )}

      {/* ── 执行计划（仅 Agent 返回计划时显示） ── */}
      {planEntries.length > 0 && (
        <details className="agent-plan-bar">
          <summary>执行计划 · {planEntries.length} 步</summary>
          <ul className="agent-plan-list">
            {planEntries.map((entry, idx) => (
              <li key={idx} className={`is-${entry.status.toLowerCase()}`}>
                <span>{entry.status}</span>
                <span>{entry.content}</span>
              </li>
            ))}
          </ul>
        </details>
      )}

      {/* ── 极简卡片式底部输入区 ── */}
      <div className="agent-composer">
        <div className="agent-composer-card">
          {/* 上下文作用域 Chip + 已选 Skill */}
          <div className="agent-context-row">
            <button
              type="button"
              className={`agent-ctx-chip ${scope === 'workspace' ? 'active' : ''}`}
              onClick={() => onScopeChange('workspace')}
            >
              @全工作区
            </button>
            <button
              type="button"
              className={`agent-ctx-chip ${scope === 'project' ? 'active' : ''}`}
              disabled={!projectId}
              onClick={() => onScopeChange('project')}
              title={projectName ?? projectId ?? '请先在左侧选择工程'}
            >
              @{projectName ? `工程·${projectName}` : '单工程'}
            </button>
            <button
              type="button"
              className={`agent-ctx-chip ${scope === 'module' ? 'active' : ''}`}
              disabled={!moduleId}
              onClick={() => onScopeChange('module')}
              title={moduleTitle ?? moduleId ?? '请先在左侧选择模块'}
            >
              @{moduleTitle ? `模块·${moduleTitle}` : '单模块'}
            </button>
            {skill && (
              <span className="agent-skill-tag">
                <span>Skill: {skill}</span>
                <button
                  type="button"
                  className="agent-skill-clear"
                  onClick={() => setSkill('')}
                  aria-label="移除 Skill"
                >
                  ×
                </button>
              </span>
            )}
          </div>

          <textarea
            className="agent-input"
            rows={2}
            value={input}
            disabled={busy}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && !e.shiftKey) {
                e.preventDefault();
                void sendMessage();
              }
            }}
            placeholder={
              needsLogin
                ? '请先登录 Agent 后发送…'
                : agents.length === 0
                  ? '请先前往「Agent 设置」安装并登录 Agent…'
                  : '输入指令（Enter 发送，Shift+Enter 换行）…'
            }
          />

          {/* 输入卡片底栏：Agent + 模型(含思考深度) + 权限 + 更多浮层 | 发送 */}
          <div className="agent-composer-foot">
            <div className="agent-composer-controls">
              <AgentPicker
                agents={agents}
                selectedAgentId={selectedAgentId}
                disabled={busy}
                onSelect={(nextId) => {
                  if (session && session.agentId !== nextId) {
                    detachStream();
                    setSession(null);
                    setUpdates({});
                  }
                  setSelectedAgentId(nextId);
                  setSelectedModel('');
                  setPendingOverrides({});
                  setNativeSessions([]);
                  setNativeCursor(null);
                  setNativeError(null);
                  setSkill('');
                }}
                onOpenManage={() => onOpenConfig()}
              />

              <ModelPicker
                modelOption={modelOption}
                effortOption={effortOption}
                speedOption={speedOption}
                currentModelValue={currentModelValue}
                disabled={busy}
                onSelectModel={(m, ef) => void handleSelectModelWithEffort(m, ef)}
                onSelectEffort={(id, val) => void configure(id, val)}
                onSelectSpeed={(id, val) => void configure(id, val)}
              />

              {/* 三档本地权限模式选择器 */}
              <div className="agent-perm-wrap" ref={permRef}>
                <button
                  type="button"
                  className={`agent-perm-trigger is-${permissionMode} ${permOpen ? 'active' : ''}`}
                  title={`本地权限：${activePermModeMeta.label}（${activePermModeMeta.desc}）`}
                  onClick={() => setPermOpen((v) => !v)}
                >
                  <span>{activePermModeMeta.icon}</span>
                  <span>{activePermModeMeta.shortLabel}</span>
                </button>
                {permOpen && (
                  <div className="agent-perm-popover" role="menu" aria-label="本地权限策略">
                    <div className="agent-perm-popover-head">Local Permissions</div>
                    {PERMISSION_MODES.map((item) => {
                      const active = item.id === permissionMode;
                      return (
                        <button
                          key={item.id}
                          type="button"
                          role="menuitemradio"
                          aria-checked={active}
                          className={`agent-perm-option ${active ? 'is-active' : ''}`}
                          onClick={() => void handlePermissionModeChange(item.id)}
                        >
                          <span className="agent-perm-option-icon">{item.icon}</span>
                          <span className="agent-perm-option-body">
                            <strong>
                              {item.label}
                              <span className="agent-perm-option-cn"> · {item.shortLabel}</span>
                            </strong>
                            <span>{item.desc}</span>
                          </span>
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>

              {hasMoreExtras && (
                <div className="agent-more-wrap" ref={moreRef}>
                  <button
                    type="button"
                    className={`btn-icon sm ${moreOpen ? 'active' : ''}`}
                    title="更多选项（模式、Skill、命令、MCP 与用量）"
                    onClick={() => setMoreOpen((v) => !v)}
                  >
                    ⋯
                  </button>
                  {moreOpen && (
                    <div className="agent-more-popover">
                      {collabMode && (
                        <label className="agent-more-field">
                          <span>{collabMode.label}</span>
                          <select
                            disabled={busy}
                            value={collabMode.currentValue}
                            onChange={(e) => void configure(collabMode.key, e.target.value)}
                          >
                            {collabMode.options.map((m) => (
                              <option key={m.value} value={m.value}>
                                {m.name}
                              </option>
                            ))}
                          </select>
                        </label>
                      )}
                      {skills.length > 0 && (
                        <label className="agent-more-field">
                          <span>公共 Skill</span>
                          <select
                            disabled={busy}
                            value={skill}
                            onChange={(e) => setSkill(e.target.value)}
                          >
                            <option value="">不使用</option>
                            {skills.map((s) => (
                              <option key={s.name} value={s.name}>
                                {s.name}
                              </option>
                            ))}
                          </select>
                        </label>
                      )}
                      {extraOptions.map((o) =>
                        o.options ? (
                          <label key={o.id} className="agent-more-field">
                            <span>{o.name}</span>
                            <select
                              disabled={busy}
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
                          </label>
                        ) : typeof o.currentValue === 'boolean' ? (
                          <label key={o.id} className="agent-more-check">
                            <input
                              type="checkbox"
                              disabled={busy}
                              checked={o.currentValue}
                              onChange={(e) => void configure(o.id, e.target.checked)}
                            />
                            <span>{o.name}</span>
                          </label>
                        ) : null,
                      )}
                      {commands.length > 0 && (
                        <label className="agent-more-field">
                          <span>快捷命令</span>
                          <select
                            value=""
                            disabled={busy}
                            onChange={(e) => {
                              if (!e.target.value) return;
                              setInput('/' + e.target.value + ' ');
                              setMoreOpen(false);
                            }}
                          >
                            <option value="">插入 / 命令…</option>
                            {commands.map((c) => (
                              <option key={c.name} value={c.name}>
                                /{c.name} · {c.description}
                              </option>
                            ))}
                          </select>
                        </label>
                      )}
                      {(cap || updates.usage_update) && (
                        <div className="agent-more-meta">
                          {cap && (
                            <div>
                              MCP：{cap.servers.join('、') || '无'}
                              {cap.skipped.length > 0 && `（已跳过 ${cap.skipped.join('、')}）`}
                            </div>
                          )}
                          {updates.usage_update && (
                            <div>
                              上下文：{updates.usage_update.used} / {updates.usage_update.size}
                            </div>
                          )}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              )}
            </div>

            <div className="agent-composer-actions">
              {needsLogin ? (
                <button
                  type="button"
                  className="btn sm primary"
                  onClick={() => onOpenConfig(selectedAgentId)}
                >
                  前往登录
                </button>
              ) : busy ? (
                <button type="button" className="btn sm" onClick={() => void handleCancel()}>
                  停止
                </button>
              ) : (
                <button
                  type="button"
                  className="btn primary sm"
                  disabled={!input.trim() && agents.length > 0}
                  onClick={() => void sendMessage()}
                >
                  发送
                </button>
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
