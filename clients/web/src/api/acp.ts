/**
 * ACP（Agent Client Protocol）HTTP + SSE 客户端封装。
 * 对应 Rust 服务端 /api/acp/* 路由。
 */

export type AcpPermissionPolicy = 'ask-writes' | 'auto-codial' | 'ask-all';
export type AcpPermissionMode = 'review' | 'auto' | 'turbo';
export type AcpScope = 'workspace' | 'project' | 'module';

export interface AcpVerifiedSnapshot {
  verifiedAt: number;
  agentVersion?: string | null;
  runtimeSource?: string | null;
  runtimeVersion?: string | null;
  runtimePath?: string | null;
}

export interface AcpAgentConfig {
  id: string;
  name: string;
  command: string;
  args: string[];
  env: Record<string, string>;
  envFrom?: string[];
  permissionPolicy: AcpPermissionPolicy;
  authScope?: 'shared' | 'isolated';
  enabled?: boolean;
  packageId?: string | null;
  runtimePath?: string | null;
  lastVerified?: AcpVerifiedSnapshot | null;
}

export interface CachedAgentCapabilities {
  configOptions?: ConfigOption[];
  modes?: { currentModeId: string; availableModes: { id: string; name: string }[] };
  updatedAt?: number;
}

export interface AcpAgentsPayload {
  version: number;
  defaultAgentId?: string | null;
  npmRegistry?: string | null;
  proxyUrl?: string | null;
  permissionMode?: AcpPermissionMode;
  agents: AcpAgentConfig[];
  presets: AcpAgentConfig[];
  agentCapabilities?: Record<string, CachedAgentCapabilities>;
}

export interface DiscoveredAgent {
  id: string;
  name: string;
  description?: string;
  status: 'ready' | 'missing';
  executablePath?: string;
  version: string;
  source: 'system' | 'npm' | 'binary';
  configured: boolean;
  upgradeAvailable?: boolean;
  activeVersion?: string | null;
  latestVersion: string;
  installedVersions: string[];
  installedAt?: number | null;
  adapter: boolean;
  managed: boolean;
  localCli: boolean;
  desktopDetected: boolean;
  reusableAuthDetected?: boolean;
  authMode?: string | null;
  authWarning?: string | null;
  authHint: string;
}

export interface AcpTestResult {
  ok: boolean;
  authRequired?: boolean;
  authMethods?: { id: string; name: string; terminal: boolean; launchable?: boolean }[];
  protocolVersion?: string;
  agentName?: string;
  agentVersion?: string;
  runtime?: { source: string; path?: string; version?: string; warning?: string };
  error?: string;
}

export interface ConfigOption {
  id: string;
  name: string;
  type: string;
  currentValue: string | boolean;
  options?: { value: string; name: string; options?: { value: string; name: string }[] }[];
}
export interface AgentUpdate {
  sessionUpdate: string;
  availableCommands?: { name: string; description: string }[];
  configOptions?: ConfigOption[];
  currentModeId?: string;
  entries?: { content: string; status: string }[];
  used?: number;
  size?: number;
  content?: {
    type: string;
    path?: string;
    oldText?: string;
    newText?: string;
    content?: { text?: string };
  }[];
}
export interface AcpSessionInfo {
  capabilities?: {
    servers: string[];
    skipped: string[];
    session: {
      sessionId: string;
      configOptions?: ConfigOption[];
      modes?: { currentModeId: string; availableModes: { id: string; name: string }[] };
    };
  };
  sessionId: string;
  nativeSessionId?: string;
  chatId?: string | null;
  agentId: string;
  agentName: string;
  scope: AcpScope;
  projectId?: string | null;
  moduleId?: string | null;
  cwd: string;
  busy: boolean;
  permissionMode?: AcpPermissionMode;
}

export interface ChatToolCallRecord {
  toolCallId: string;
  title: string;
  status: string;
  kind?: string;
}

export interface ChatDiffRecord {
  path: string;
  oldText?: string;
  newText?: string;
}

export interface ChatMessageRecord {
  id: string;
  role: 'user' | 'assistant' | 'system';
  text: string;
  thought?: string;
  toolCalls?: ChatToolCallRecord[];
  diffs?: ChatDiffRecord[];
  createdAt: number;
}

export interface ChatSummary {
  id: string;
  title: string;
  agentId: string;
  agentName: string;
  scope: AcpScope;
  projectId?: string | null;
  moduleId?: string | null;
  createdAt: number;
  updatedAt: number;
  messageCount: number;
  lastPreview: string;
}

export interface NativeSessionInfo {
  sessionId: string;
  cwd: string;
  title?: string | null;
  updatedAt?: string | null;
}

export interface NativeSessionListResponse {
  supported: boolean;
  loadSupported: boolean;
  sessions: NativeSessionInfo[];
  nextCursor?: string | null;
}

export interface ReplayedMessage {
  id: string;
  role: 'user' | 'assistant' | 'system';
  text: string;
  thought?: string;
  toolCalls?: ChatToolCallRecord[];
}

export interface ChatRecord {
  summary: ChatSummary;
  messages: ChatMessageRecord[];
}

export interface AcpPermissionOption {
  optionId: string;
  name: string;
  kind: string;
}

export type AcpStreamEvent =
  | { type: 'update'; update: AgentUpdate }
  | { type: 'thought'; text: string }
  | { type: 'message'; text: string }
  | {
      type: 'tool_call';
      toolCallId: string;
      title: string;
      status: string;
      kind?: string;
    }
  | {
      type: 'permission_request';
      requestId: string;
      title: string;
      toolCallId?: string;
      options: AcpPermissionOption[];
    }
  | { type: 'done'; stopReason?: string }
  | { type: 'error'; message: string };

export async function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    headers: { 'Content-Type': 'application/json', ...(init?.headers ?? {}) },
    ...init,
  });
  const text = await res.text();
  let data: unknown = {};
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = { error: text };
    }
  }
  if (!res.ok) {
    const msg =
      typeof data === 'object' &&
      data &&
      'error' in data &&
      typeof (data as { error?: unknown }).error === 'string'
        ? (data as { error: string }).error
        : `HTTP ${res.status}`;
    throw new Error(msg);
  }
  return data as T;
}

export interface SetupTask {
  id: number;
  agentId: string;
  status: 'running' | 'saving' | 'cancelling' | 'waiting' | 'completed' | 'failed' | 'cancelled';
  stage: string;
  message: string;
  bytes: number;
  total?: number;
  startedAt: number;
  log: string[];
  targetVersion?: string;
  result?: AcpTestResult;
}

export const acpApi = {
  checkUpdates: (force: boolean) =>
    requestJson<{ discovered: DiscoveredAgent[] }>('/api/acp/updates', {
      method: 'POST',
      body: JSON.stringify({ force }),
    }),
  startSetup: (
    id: string,
    install: boolean,
    methodId?: string,
    targetVersion?: string,
    methodsOnly = false,
  ) =>
    requestJson<{ id: number }>(`/api/acp/agents/${encodeURIComponent(id)}/tasks`, {
      method: 'POST',
      body: JSON.stringify({ install, methodId, targetVersion, methodsOnly }),
    }),
  uninstallVersion: (id: string, uninstallVersion: string) =>
    requestJson<{ id: number }>(`/api/acp/agents/${encodeURIComponent(id)}/tasks`, {
      method: 'POST',
      body: JSON.stringify({ uninstallVersion }),
    }),
  cancelSetup: (id: number) =>
    requestJson(`/api/acp/tasks/${id}/cancel`, { method: 'POST', body: '{}' }),
  listAgents: (): Promise<AcpAgentsPayload> => requestJson<AcpAgentsPayload>('/api/acp/agents'),

  install: (id: string) =>
    requestJson<{ installed: true }>(`/api/acp/agents/${encodeURIComponent(id)}/setup`, {
      method: 'POST',
      body: JSON.stringify({ install: true }),
    }),

  connect: (id: string, methodId?: string) =>
    requestJson<AcpTestResult>(`/api/acp/agents/${encodeURIComponent(id)}/setup`, {
      method: 'POST',
      body: JSON.stringify({ methodId }),
    }),

  discoverAgents: (): Promise<{ discovered: DiscoveredAgent[] }> =>
    requestJson<{ discovered: DiscoveredAgent[] }>('/api/acp/discover'),

  saveAgent: (agent: AcpAgentConfig): Promise<AcpAgentsPayload> =>
    requestJson<AcpAgentsPayload>(`/api/acp/agents/${encodeURIComponent(agent.id)}`, {
      method: 'PUT',
      body: JSON.stringify(agent),
    }),

  deleteAgent: (id: string): Promise<AcpAgentsPayload> =>
    requestJson<AcpAgentsPayload>(`/api/acp/agents/${encodeURIComponent(id)}`, {
      method: 'DELETE',
    }),

  logoutAgent: (id: string, clearHostCli = false): Promise<AcpAgentsPayload> =>
    requestJson<AcpAgentsPayload>(`/api/acp/agents/${encodeURIComponent(id)}/logout`, {
      method: 'POST',
      body: JSON.stringify({ clearHostCli }),
    }),

  setDefaultAgent: (id: string): Promise<AcpAgentsPayload> =>
    requestJson<AcpAgentsPayload>(`/api/acp/agents/${encodeURIComponent(id)}/default`, {
      method: 'POST',
    }),

  saveSettings: (settings: {
    npmRegistry: string | null;
    proxyUrl: string | null;
  }): Promise<AcpAgentsPayload> =>
    requestJson<AcpAgentsPayload>('/api/acp/settings', {
      method: 'PUT',
      body: JSON.stringify(settings),
    }),

  savePermissionMode: (mode: AcpPermissionMode): Promise<AcpAgentsPayload> =>
    requestJson<AcpAgentsPayload>('/api/acp/permission-mode', {
      method: 'PUT',
      body: JSON.stringify({ mode }),
    }),

  testAgent: (id: string, draft?: AcpAgentConfig): Promise<AcpTestResult> =>
    requestJson<AcpTestResult>(`/api/acp/agents/${encodeURIComponent(id)}/test`, {
      method: 'POST',
      ...(draft ? { body: JSON.stringify(draft) } : {}),
    }),

  listSessions: (): Promise<{ sessions: AcpSessionInfo[] }> =>
    requestJson<{ sessions: AcpSessionInfo[] }>('/api/acp/sessions'),

  listNativeSessions: (
    agentId?: string,
    opts?: { cwd?: string; cursor?: string },
  ): Promise<NativeSessionListResponse> => {
    const params = new URLSearchParams();
    if (agentId) params.set('agentId', agentId);
    if (opts?.cwd) params.set('cwd', opts.cwd);
    if (opts?.cursor) params.set('cursor', opts.cursor);
    const qs = params.toString();
    return requestJson<NativeSessionListResponse>(
      `/api/acp/native-sessions${qs ? `?${qs}` : ''}`,
    );
  },

  loadNativeSession: (body: {
    agentId?: string;
    nativeSessionId: string;
    cwd?: string;
    scope: AcpScope;
    projectId?: string;
    moduleId?: string;
    permissionMode?: AcpPermissionMode;
  }): Promise<{ session: AcpSessionInfo; messages: ReplayedMessage[] }> =>
    requestJson<{ session: AcpSessionInfo; messages: ReplayedMessage[] }>(
      '/api/acp/sessions/load',
      {
        method: 'POST',
        body: JSON.stringify(body),
      },
    ),

  warmSession: (agentId?: string): Promise<{ status: 'ready' | 'warming' | 'skipped' }> =>
    requestJson<{ status: 'ready' | 'warming' | 'skipped' }>('/api/acp/sessions/warm', {
      method: 'POST',
      body: JSON.stringify(agentId ? { agentId } : {}),
    }),

  createSession: (body: {
    agentId?: string;
    scope: AcpScope;
    projectId?: string;
    moduleId?: string;
    chatId?: string;
    permissionMode?: AcpPermissionMode;
  }): Promise<AcpSessionInfo> =>
    requestJson<AcpSessionInfo>('/api/acp/sessions', {
      method: 'POST',
      body: JSON.stringify(body),
    }),

  closeSession: (sessionId: string): Promise<{ ok: boolean }> =>
    requestJson<{ ok: boolean }>(`/api/acp/sessions/${encodeURIComponent(sessionId)}`, {
      method: 'DELETE',
    }),

  listChats: (): Promise<{ chats: ChatSummary[]; activeSessions: Record<string, string> }> =>
    requestJson<{ chats: ChatSummary[]; activeSessions: Record<string, string> }>('/api/acp/chats'),

  getChat: (id: string): Promise<{ chat: ChatRecord; activeSession?: AcpSessionInfo | null }> =>
    requestJson<{ chat: ChatRecord; activeSession?: AcpSessionInfo | null }>(
      `/api/acp/chats/${encodeURIComponent(id)}`,
    ),

  renameChat: (id: string, title: string): Promise<{ summary: ChatSummary }> =>
    requestJson<{ summary: ChatSummary }>(`/api/acp/chats/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify({ title }),
    }),

  deleteChat: (id: string): Promise<{ ok: boolean }> =>
    requestJson<{ ok: boolean }>(`/api/acp/chats/${encodeURIComponent(id)}`, {
      method: 'DELETE',
    }),

  configure: (id: string, key: string, value: string | boolean) =>
    requestJson<{ configOptions?: ConfigOption[]; mode?: string }>(
      `/api/acp/sessions/${encodeURIComponent(id)}/config`,
      { method: 'POST', body: JSON.stringify({ key, value }) },
    ),

  sendPrompt: (
    sessionId: string,
    content: string,
    opts?: {
      skill?: string;
      scope?: AcpScope;
      projectId?: string;
      moduleId?: string;
    },
  ): Promise<{ ok: boolean; chatId?: string }> =>
    requestJson<{ ok: boolean; chatId?: string }>(
      `/api/acp/sessions/${encodeURIComponent(sessionId)}/prompt`,
      {
        method: 'POST',
        body: JSON.stringify({
          content,
          skill: opts?.skill,
          scope: opts?.scope,
          projectId: opts?.projectId,
          moduleId: opts?.moduleId,
        }),
      },
    ),

  cancelPrompt: (sessionId: string): Promise<{ ok: boolean }> =>
    requestJson<{ ok: boolean }>(`/api/acp/sessions/${encodeURIComponent(sessionId)}/cancel`, {
      method: 'POST',
    }),

  respondPermission: (
    sessionId: string,
    body: { requestId: string; optionId?: string; cancelled?: boolean },
  ): Promise<{ ok: boolean }> =>
    requestJson<{ ok: boolean }>(`/api/acp/sessions/${encodeURIComponent(sessionId)}/permission`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),

  setSessionPermissionMode: (
    sessionId: string,
    mode: AcpPermissionMode,
  ): Promise<{ ok: boolean; permissionMode: AcpPermissionMode }> =>
    requestJson<{ ok: boolean; permissionMode: AcpPermissionMode }>(
      `/api/acp/sessions/${encodeURIComponent(sessionId)}/permission-mode`,
      {
        method: 'POST',
        body: JSON.stringify({ mode }),
      },
    ),

  subscribeEvents: (
    sessionId: string,
    onEvent: (ev: AcpStreamEvent) => void,
    onError?: () => void,
  ): { ready: Promise<void>; close: () => void } => {
    const es = new EventSource(`/api/acp/sessions/${encodeURIComponent(sessionId)}/events`);
    const ready = new Promise<void>((resolve, reject) => {
      const timeout = setTimeout(() => reject(new Error('Agent 事件连接超时')), 10000);
      es.onopen = () => {
        clearTimeout(timeout);
        resolve();
      };
      es.onerror = () => {
        clearTimeout(timeout);
        reject(new Error('Agent 事件流连接失败'));
        onError?.();
      };
    });
    es.onmessage = (msg) => {
      try {
        const parsed = JSON.parse(msg.data) as AcpStreamEvent;
        onEvent(parsed);
      } catch {
        // ignore malformed chunk
      }
    };
    return { ready, close: () => es.close() };
  },
};
