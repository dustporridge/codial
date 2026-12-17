/**
 * ACP（Agent Client Protocol）HTTP + SSE 客户端封装。
 * 对应 Rust 服务端 /api/acp/* 路由。
 */

export type AcpPermissionPolicy = 'ask-writes' | 'auto-codial' | 'ask-all';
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

export interface AcpAgentsPayload {
  version: number;
  defaultAgentId?: string | null;
  npmRegistry?: string | null;
  proxyUrl?: string | null;
  agents: AcpAgentConfig[];
  presets: AcpAgentConfig[];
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
  agentId: string;
  agentName: string;
  scope: AcpScope;
  projectId?: string | null;
  moduleId?: string | null;
  cwd: string;
  busy: boolean;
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

  testAgent: (id: string, draft?: AcpAgentConfig): Promise<AcpTestResult> =>
    requestJson<AcpTestResult>(`/api/acp/agents/${encodeURIComponent(id)}/test`, {
      method: 'POST',
      ...(draft ? { body: JSON.stringify(draft) } : {}),
    }),

  listSessions: (): Promise<{ sessions: AcpSessionInfo[] }> =>
    requestJson<{ sessions: AcpSessionInfo[] }>('/api/acp/sessions'),

  createSession: (body: {
    agentId?: string;
    scope: AcpScope;
    projectId?: string;
    moduleId?: string;
  }): Promise<AcpSessionInfo> =>
    requestJson<AcpSessionInfo>('/api/acp/sessions', {
      method: 'POST',
      body: JSON.stringify(body),
    }),

  closeSession: (sessionId: string): Promise<{ ok: boolean }> =>
    requestJson<{ ok: boolean }>(`/api/acp/sessions/${encodeURIComponent(sessionId)}`, {
      method: 'DELETE',
    }),

  configure: (id: string, key: string, value: string | boolean) =>
    requestJson<{ configOptions?: ConfigOption[]; mode?: string }>(
      `/api/acp/sessions/${encodeURIComponent(id)}/config`,
      { method: 'POST', body: JSON.stringify({ key, value }) },
    ),

  sendPrompt: (sessionId: string, content: string, skill?: string): Promise<{ ok: boolean }> =>
    requestJson<{ ok: boolean }>(`/api/acp/sessions/${encodeURIComponent(sessionId)}/prompt`, {
      method: 'POST',
      body: JSON.stringify({ content, skill }),
    }),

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
