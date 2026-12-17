import { useMemo, useState } from 'react';
import type React from 'react';
import type { NativeSessionInfo } from '@/api/acp';

interface ChatHistoryDrawerProps {
  agentName: string;
  sessions: NativeSessionInfo[];
  activeNativeSessionId: string | null;
  supported: boolean;
  loadSupported: boolean;
  loading: boolean;
  loadingSessionId: string | null;
  error: string | null;
  hasMore: boolean;
  onSelect: (session: NativeSessionInfo) => void;
  onNewChat: () => void;
  onRefresh: () => void;
  onLoadMore: () => void;
  onClose: () => void;
}

function parseTimestamp(iso?: string | null): number | null {
  if (!iso) return null;
  const t = Date.parse(iso);
  return Number.isNaN(t) ? null : t;
}

function groupLabel(iso?: string | null): '今天' | '近 7 天' | '更早' {
  const ts = parseTimestamp(iso);
  if (!ts) return '更早';
  const now = new Date();
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  if (ts >= startOfToday) return '今天';
  if (ts >= startOfToday - 6 * 86_400_000) return '近 7 天';
  return '更早';
}

function formatTime(iso?: string | null): string {
  const ts = parseTimestamp(iso);
  if (!ts) return '';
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

function pathBasename(p: string): string {
  const parts = p.replace(/\\/g, '/').split('/').filter(Boolean);
  return parts[parts.length - 1] ?? p;
}

export function ChatHistoryDrawer({
  agentName,
  sessions,
  activeNativeSessionId,
  supported,
  loadSupported,
  loading,
  loadingSessionId,
  error,
  hasMore,
  onSelect,
  onNewChat,
  onRefresh,
  onLoadMore,
  onClose,
}: ChatHistoryDrawerProps): React.ReactElement {
  const [query, setQuery] = useState('');

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return sessions;
    return sessions.filter(
      (s) =>
        (s.title ?? '').toLowerCase().includes(q) ||
        s.cwd.toLowerCase().includes(q) ||
        s.sessionId.toLowerCase().includes(q),
    );
  }, [sessions, query]);

  const groups = useMemo(() => {
    const order: Array<'今天' | '近 7 天' | '更早'> = ['今天', '近 7 天', '更早'];
    const map = new Map<string, NativeSessionInfo[]>();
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

  return (
    <div className="agent-drawer-backdrop" onClick={onClose} role="presentation">
      <aside
        className="agent-drawer-panel"
        role="dialog"
        aria-label="Agent 原生会话列表"
        onClick={(e) => e.stopPropagation()}
      >
        {/* 抽屉最上方：醒目的整行新增会话按钮 */}
        <div className="agent-drawer-top">
          <button
            type="button"
            className="btn primary agent-drawer-new-btn"
            onClick={() => {
              onNewChat();
              onClose();
            }}
          >
            + 新建会话
          </button>
          <button
            type="button"
            className="btn-icon sm"
            title="收起会话列表"
            onClick={onClose}
          >
            ×
          </button>
        </div>

        {/* 搜索 + 刷新 */}
        <div className="agent-drawer-search-row">
          <input
            type="search"
            className="agent-history-search"
            placeholder={`搜索 ${agentName || 'Agent'} 会话…`}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
          <button
            type="button"
            className="btn-icon sm"
            title="刷新原生会话列表"
            disabled={loading}
            onClick={onRefresh}
          >
            ↻
          </button>
        </div>

        {/* 会话列表主体 */}
        <div className="agent-drawer-list">
          {error && <div className="agent-drawer-notice is-error">{error}</div>}
          {loading && sessions.length === 0 ? (
            <div className="agent-history-empty">正在读取 {agentName || 'Agent'} 原生会话…</div>
          ) : !supported ? (
            <div className="agent-history-empty">
              {agentName || '当前 Agent'} 暂未通过 ACP 暴露原生会话列表（session/list）
            </div>
          ) : groups.length === 0 ? (
            <div className="agent-history-empty">
              {sessions.length === 0 ? '暂无原生历史会话' : '没有匹配的会话'}
            </div>
          ) : (
            <>
              {groups.map((g) => (
                <div key={g.label} className="agent-history-group">
                  <div className="agent-history-group-title">{g.label}</div>
                  {g.items.map((s) => {
                    const isActive = s.sessionId === activeNativeSessionId;
                    const isLoadingThis = loadingSessionId === s.sessionId;
                    const title = s.title?.trim() || `会话 · ${s.sessionId.slice(0, 8)}`;
                    const timeStr = formatTime(s.updatedAt);
                    return (
                      <button
                        key={s.sessionId}
                        type="button"
                        className={`agent-drawer-item ${isActive ? 'is-active' : ''}`}
                        disabled={!loadSupported || Boolean(loadingSessionId)}
                        title={
                          loadSupported
                            ? `${title}\n${s.cwd}`
                            : '当前 Agent 不支持通过 ACP 加载历史会话（loadSession）'
                        }
                        onClick={() => onSelect(s)}
                      >
                        <div className="agent-history-title-row">
                          {isActive && <span className="agent-live-dot" title="当前会话" />}
                          <span className="agent-history-title">
                            {isLoadingThis ? '正在加载会话…' : title}
                          </span>
                        </div>
                        <div className="agent-history-meta">
                          <span>{pathBasename(s.cwd)}</span>
                          {timeStr && (
                            <>
                              <span>·</span>
                              <span>{timeStr}</span>
                            </>
                          )}
                        </div>
                      </button>
                    );
                  })}
                </div>
              ))}
              {hasMore && (
                <button
                  type="button"
                  className="agent-drawer-more"
                  disabled={loading}
                  onClick={onLoadMore}
                >
                  {loading ? '加载中…' : '加载更多会话'}
                </button>
              )}
            </>
          )}
        </div>
      </aside>
    </div>
  );
}
