import { useMemo, useState } from 'react';
import type React from 'react';
import type { AcpScope, ChatSummary } from '@/api/acp';

interface ChatHistoryDrawerProps {
  chats: ChatSummary[];
  activeChatId: string | null;
  activeSessions: Record<string, string>;
  currentScope: AcpScope;
  currentProjectId?: string;
  currentModuleId?: string;
  onSelect: (chatId: string) => void;
  onNewChat: () => void;
  onRename: (chatId: string, title: string) => Promise<void>;
  onDelete: (chatId: string) => Promise<void>;
  onClose: () => void;
}

const SCOPE_TEXT: Record<AcpScope, string> = {
  workspace: '全工作区',
  project: '工程',
  module: '模块',
};

function groupLabel(ts: number): '今天' | '近 7 天' | '更早' {
  const now = new Date();
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  if (ts >= startOfToday) return '今天';
  if (ts >= startOfToday - 6 * 86_400_000) return '近 7 天';
  return '更早';
}

function formatTime(ts: number): string {
  const d = new Date(ts);
  const now = new Date();
  const hh = String(d.getHours()).padStart(2, '0');
  const mm = String(d.getMinutes()).padStart(2, '0');
  if (
    d.getFullYear() === now.getFullYear() &&
    d.getMonth() === now.getMonth() &&
    d.getDate() === now.getDate()
  ) {
    return `${hh}:${mm}`;
  }
  return `${d.getMonth() + 1}/${d.getDate()} ${hh}:${mm}`;
}

export function ChatHistoryDrawer({
  chats,
  activeChatId,
  activeSessions,
  currentScope,
  currentProjectId,
  currentModuleId,
  onSelect,
  onNewChat,
  onRename,
  onDelete,
  onClose,
}: ChatHistoryDrawerProps): React.ReactElement {
  const [query, setQuery] = useState('');
  const [onlyCurrentScope, setOnlyCurrentScope] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [draftTitle, setDraftTitle] = useState('');

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return chats.filter((c) => {
      if (onlyCurrentScope) {
        if (c.scope !== currentScope) return false;
        if (currentScope === 'project' && currentProjectId && c.projectId !== currentProjectId) {
          return false;
        }
        if (currentScope === 'module' && currentModuleId && c.moduleId !== currentModuleId) {
          return false;
        }
      }
      if (!q) return true;
      return (
        c.title.toLowerCase().includes(q) ||
        c.lastPreview.toLowerCase().includes(q) ||
        c.agentName.toLowerCase().includes(q)
      );
    });
  }, [chats, query, onlyCurrentScope, currentScope, currentProjectId, currentModuleId]);

  const groups = useMemo(() => {
    const order: Array<'今天' | '近 7 天' | '更早'> = ['今天', '近 7 天', '更早'];
    const map = new Map<string, ChatSummary[]>();
    for (const item of filtered) {
      const g = groupLabel(item.updatedAt);
      const list = map.get(g) ?? [];
      list.push(item);
      map.set(g, list);
    }
    return order
      .map((label) => ({ label, items: map.get(label) ?? [] }))
      .filter((g) => g.items.length > 0);
  }, [filtered]);

  const commitRename = async (id: string) => {
    const title = draftTitle.trim();
    setEditingId(null);
    if (!title) return;
    await onRename(id, title);
  };

  return (
    <div className="agent-history-drawer" role="region" aria-label="历史会话">
      <div className="agent-history-bar">
        <input
          type="search"
          className="agent-history-search"
          placeholder="搜索会话…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <button
          type="button"
          className={`agent-history-filter ${onlyCurrentScope ? 'active' : ''}`}
          onClick={() => setOnlyCurrentScope((v) => !v)}
          title="仅看当前作用域的会话"
        >
          当前范围
        </button>
        <button
          type="button"
          className="btn sm primary"
          onClick={() => {
            onNewChat();
            onClose();
          }}
        >
          + 新建
        </button>
      </div>

      <div className="agent-history-list">
        {groups.length === 0 ? (
          <div className="agent-history-empty">
            {chats.length === 0 ? '暂无历史会话，发送第一条消息即可自动保存' : '没有匹配的会话'}
          </div>
        ) : (
          groups.map((g) => (
            <div key={g.label} className="agent-history-group">
              <div className="agent-history-group-title">{g.label}</div>
              {g.items.map((c) => {
                const isActive = c.id === activeChatId;
                const isLive = Boolean(activeSessions[c.id]);
                const isEditing = editingId === c.id;
                return (
                  <div
                    key={c.id}
                    className={`agent-history-item ${isActive ? 'is-active' : ''}`}
                    onClick={() => {
                      if (!isEditing) {
                        onSelect(c.id);
                        onClose();
                      }
                    }}
                  >
                    <div className="agent-history-main">
                      {isEditing ? (
                        <input
                          className="agent-history-rename"
                          value={draftTitle}
                          autoFocus
                          onClick={(e) => e.stopPropagation()}
                          onChange={(e) => setDraftTitle(e.target.value)}
                          onBlur={() => void commitRename(c.id)}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter') void commitRename(c.id);
                            if (e.key === 'Escape') setEditingId(null);
                          }}
                        />
                      ) : (
                        <div className="agent-history-title-row">
                          {isLive && <span className="agent-live-dot" title="后台进程活跃中" />}
                          <span className="agent-history-title">{c.title}</span>
                        </div>
                      )}
                      <div className="agent-history-meta">
                        <span>{c.agentName}</span>
                        <span>·</span>
                        <span>{SCOPE_TEXT[c.scope] ?? c.scope}</span>
                        <span>·</span>
                        <span>{c.messageCount} 条</span>
                        <span>·</span>
                        <span>{formatTime(c.updatedAt)}</span>
                      </div>
                    </div>
                    <div
                      className="agent-history-acts"
                      onClick={(e) => e.stopPropagation()}
                    >
                      <button
                        type="button"
                        className="btn-icon sm"
                        title="重命名"
                        onClick={() => {
                          setEditingId(c.id);
                          setDraftTitle(c.title);
                        }}
                      >
                        ✎
                      </button>
                      <button
                        type="button"
                        className="btn-icon sm"
                        title="删除会话"
                        onClick={() => void onDelete(c.id)}
                      >
                        ×
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          ))
        )}
      </div>
    </div>
  );
}
