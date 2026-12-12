import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type React from 'react';
import { api } from '../api/client';
import type { ActivityEntry } from '../api/types';
import { useAppActions, useAppState } from '../state/context';

const REVERTIBLE_ACTIONS = new Set(['classify.apply', 'chain.apply', 'plan.apply']);

function formatTime(iso: string): string {
  try {
    return new Date(iso).toLocaleString('zh-CN', {
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });
  } catch {
    return iso;
  }
}

function actorLabel(actor: ActivityEntry['actor']): string {
  if (actor === 'agent') return 'Agent';
  if (actor === 'human') return '人工';
  return '系统';
}

export function ActivityMenu(): React.ReactElement {
  const state = useAppState();
  const actions = useAppActions();
  const [open, setOpen] = useState(false);
  const [items, setItems] = useState<ActivityEntry[]>([]);
  const [total, setTotal] = useState(0);
  const [loading, setLoading] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [revertingId, setRevertingId] = useState<string | null>(null);
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);

  const load = useCallback(async () => {
    if (!state.current) {
      setItems([]);
      setTotal(0);
      return;
    }
    setLoading(true);
    setLoadError(null);
    try {
      const res = await api.activity({ limit: 30 });
      setItems(res.items);
      setTotal(res.total);
    } catch (err) {
      setLoadError((err as Error).message);
    } finally {
      setLoading(false);
    }
  }, [state.current]);

  // 工作区切换或 SSE 推送变更时自动刷新动态计数与列表（无需手动刷新页面）
  useEffect(() => {
    void load();
  }, [load, state.sseTick]);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener('pointerdown', onDown);
    return () => document.removeEventListener('pointerdown', onDown);
  }, [open]);

  const revertedIds = useMemo(() => {
    const set = new Set<string>();
    for (const entry of items) {
      if (entry.revertedEntryId) set.add(entry.revertedEntryId);
    }
    return set;
  }, [items]);

  const handleRevert = async (entryId: string) => {
    setRevertingId(entryId);
    try {
      await api.revertActivity(entryId);
      await actions.refresh();
      await load();
    } catch (err) {
      actions.reportError((err as Error).message);
    } finally {
      setRevertingId(null);
    }
  };

  return (
    <div className="rp-display-menu" ref={rootRef}>
      <button
        type="button"
        className="btn"
        disabled={!state.current}
        title="查看 Agent 与人工操作记录、Git 版本锚点，支持按批次回撤"
        onClick={() => setOpen((v) => !v)}
      >
        动态{total > 0 ? ` (${total})` : ''} ▾
      </button>
      {open && (
        <div
          className="rp-display-popover"
          style={{ right: 0, left: 'auto', width: 440, maxWidth: '92vw', maxHeight: '72vh', overflowY: 'auto' }}
          role="dialog"
          aria-label="工作区操作动态"
        >
          <div className="rp-dp-head">
            <span className="rp-dp-title">操作记录与回撤</span>
            <span className="rp-dp-note">{total > 0 ? `共 ${total} 条` : '暂无记录'}</span>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, padding: '8px 10px' }}>
            {loading && !items.length && (
              <div style={{ fontSize: 12, opacity: 0.7, padding: '8px 0' }}>加载中…</div>
            )}
            {loadError && (
              <div style={{ fontSize: 12, color: 'var(--danger, #dc2626)', padding: '6px 0' }}>
                拉取动态失败：{loadError}
              </div>
            )}
            {!loading && !loadError && !items.length && (
              <div style={{ fontSize: 12, opacity: 0.7, padding: '8px 0' }}>
                暂无操作记录。Agent 通过 MCP 分类、改链或扫描后会自动记录在此。
              </div>
            )}

            {items.map((entry) => {
              const canRevert =
                REVERTIBLE_ACTIONS.has(entry.action) && !revertedIds.has(entry.id);
              const isReverted = revertedIds.has(entry.id);
              const isExpanded = expandedId === entry.id;
              return (
                <div
                  key={entry.id}
                  style={{
                    border: '1px solid var(--border, rgba(127,127,127,0.22))',
                    borderRadius: 6,
                    padding: '8px 10px',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 6,
                    background: 'var(--bg-subtle, rgba(127,127,127,0.05))',
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
                      <span
                        style={{
                          fontSize: 11,
                          padding: '1px 6px',
                          borderRadius: 4,
                          background:
                            entry.actor === 'agent'
                              ? 'rgba(59, 130, 246, 0.16)'
                              : 'rgba(127, 127, 127, 0.16)',
                          fontWeight: 600,
                        }}
                      >
                        {actorLabel(entry.actor)}
                      </span>
                      <span style={{ fontSize: 11, opacity: 0.7 }}>{formatTime(entry.at)}</span>
                      {isReverted && (
                        <span style={{ fontSize: 11, opacity: 0.6 }}>[已回撤]</span>
                      )}
                    </div>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                      {Boolean(entry.items?.length) && (
                        <button
                          type="button"
                          className="btn sm"
                          onClick={() => setExpandedId(isExpanded ? null : entry.id)}
                        >
                          {isExpanded ? '收起' : `详情 (${entry.items!.length})`}
                        </button>
                      )}
                      {canRevert && (
                        <button
                          type="button"
                          className="btn sm"
                          disabled={revertingId === entry.id}
                          onClick={() => void handleRevert(entry.id)}
                        >
                          {revertingId === entry.id ? '回撤中…' : '回撤'}
                        </button>
                      )}
                    </div>
                  </div>

                  <div style={{ fontSize: 12, lineHeight: 1.4 }}>{entry.summary}</div>

                  {Boolean(entry.gitAnchors?.length) && (
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
                      {entry.gitAnchors!.map((g) => (
                        <span
                          key={`${entry.id}-${g.projectId}`}
                          style={{
                            fontSize: 10,
                            padding: '1px 6px',
                            borderRadius: 4,
                            border: '1px solid var(--border, rgba(127,127,127,0.25))',
                            opacity: 0.85,
                          }}
                          title={g.remoteUrl ?? g.projectId}
                        >
                          {g.projectId}
                          {g.branch ? ` @ ${g.branch}` : ''}
                          {g.commit ? ` · ${g.commit.slice(0, 7)}` : ''}
                          {g.dirty ? '*' : ''}
                        </span>
                      ))}
                    </div>
                  )}

                  {isExpanded && entry.items?.length && (
                    <div
                      style={{
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 4,
                        paddingTop: 4,
                        borderTop: '1px dashed var(--border, rgba(127,127,127,0.2))',
                        fontSize: 11,
                      }}
                    >
                      {entry.items.slice(0, 20).map((it, idx) => (
                        <div key={`${it.target}-${idx}`} style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
                          <code style={{ fontSize: 11, wordBreak: 'break-all' }}>{it.target}</code>
                          {it.reason && <span style={{ opacity: 0.75 }}>{it.reason}</span>}
                        </div>
                      ))}
                      {entry.items.length > 20 && (
                        <span style={{ opacity: 0.65 }}>其余 {entry.items.length - 20} 项已省略…</span>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
