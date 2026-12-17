import type React from 'react';
import type { AcpPermissionOption, AcpScope, ChatDiffRecord, ChatToolCallRecord } from '@/api/acp';
import { SimpleMarkdown } from './SimpleMarkdown';

export interface PendingPermission {
  requestId: string;
  title: string;
  toolCallId?: string;
  options: AcpPermissionOption[];
}

export interface ChatMessage {
  id: string;
  role: 'user' | 'assistant' | 'system';
  text: string;
  thought?: string;
  toolCalls?: ChatToolCallRecord[];
  diffs?: ChatDiffRecord[];
  streaming?: boolean;
}

interface ChatMessageListProps {
  messages: ChatMessage[];
  scope: AcpScope;
  projectId?: string;
  projectName?: string;
  moduleId?: string;
  moduleTitle?: string;
  quickPrompts: Array<{ label: string; prompt: string }>;
  busy: boolean;
  listRef: React.RefObject<HTMLDivElement | null>;
  onQuickPrompt: (prompt: string) => void;
}

function ToolCallGroup({ calls }: { calls: ChatToolCallRecord[] }): React.ReactElement {
  const running = calls.find(
    (c) =>
      c.status.toLowerCase() === 'in_progress' ||
      c.status.toLowerCase() === 'pending' ||
      c.status.toLowerCase() === 'running',
  );
  const failed = calls.filter((c) => c.status.toLowerCase() === 'failed').length;
  const summaryText = running
    ? `正在执行：${running.title}（${calls.length} 项）`
    : failed > 0
      ? `已执行 ${calls.length} 项工具（${failed} 项失败）`
      : `已执行 ${calls.length} 项工具`;

  return (
    <details className="agent-tool-group">
      <summary className="agent-tool-group-summary">
        <span
          className={`agent-tool-dot ${
            running ? 'is-running' : failed > 0 ? 'is-failed' : 'is-completed'
          }`}
        />
        <span className="agent-tool-group-label">{summaryText}</span>
        <span className="agent-tool-group-caret">▸</span>
      </summary>
      <div className="agent-tools">
        {calls.map((tc) => (
          <div
            key={tc.toolCallId}
            className={`agent-tool-card is-${tc.status.toLowerCase()}`}
          >
            <span className="agent-tool-dot" />
            <span className="agent-tool-title" title={tc.title}>
              {tc.title}
            </span>
            <span className="agent-tool-status">{tc.status}</span>
          </div>
        ))}
      </div>
    </details>
  );
}

export function ChatMessageList({
  messages,
  scope,
  projectId,
  projectName,
  moduleId,
  moduleTitle,
  quickPrompts,
  busy,
  listRef,
  onQuickPrompt,
}: ChatMessageListProps): React.ReactElement {
  return (
    <div className="agent-messages" ref={listRef}>
      {messages.length === 0 ? (
        <div className="agent-welcome">
          <div className="agent-welcome-title">
            {scope === 'workspace'
              ? '全工作区对话'
              : scope === 'project'
                ? `工程 · ${projectName ?? projectId}`
                : `模块 · ${moduleTitle ?? moduleId}`}
          </div>
          <p className="agent-welcome-desc">
            {scope === 'workspace'
              ? '可梳理跨工程上下游依赖、排查未匹配接口，自动附带 Codial MCP 能力。'
              : scope === 'project'
                ? '可整理未分类节点、复核静态证据或优化业务模块划分。'
                : '可围绕当前业务模块梳理链路契约、生成设计文档或编写代码。'}
          </p>
          <div className="agent-quick-list">
            {quickPrompts.map((q) => (
              <button
                key={q.label}
                type="button"
                className="agent-quick-chip"
                disabled={busy}
                onClick={() => onQuickPrompt(q.prompt)}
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
            {m.toolCalls && m.toolCalls.length > 0 && <ToolCallGroup calls={m.toolCalls} />}
            {m.text &&
              (m.role === 'assistant' ? (
                <div className="agent-msg-text is-markdown">
                  <SimpleMarkdown content={m.text} />
                </div>
              ) : (
                <div className="agent-msg-text">{m.text}</div>
              ))}
            {m.diffs && m.diffs.length > 0 && (
              <div className="agent-diffs">
                {m.diffs.map((d, idx) => (
                  <details key={`${d.path}-${idx}`} className="agent-diff-card">
                    <summary>文件变更 · {d.path}</summary>
                    {d.oldText && <pre className="agent-diff-old">{d.oldText}</pre>}
                    {d.newText && <pre className="agent-diff-new">{d.newText}</pre>}
                  </details>
                ))}
              </div>
            )}
            {m.streaming && !m.text && <div className="agent-typing">Agent 正在处理…</div>}
          </div>
        ))
      )}
    </div>
  );
}
