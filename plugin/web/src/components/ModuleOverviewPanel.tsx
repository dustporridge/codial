import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type React from 'react';
import { api } from '../api/client';
import type { FunctionalChain, ModuleChainLink, ModuleOverview } from '../api/types';

export interface ModuleOverviewPanelProps {
  moduleId: string;
  highlightedChainId: string | null;
  onHighlightChain: (chainId: string | null, chain?: FunctionalChain) => void;
}

interface PositionedChain {
  fc: FunctionalChain;
  x: number;
  y: number;
  w: number;
  h: number;
}

const CARD_W = 228;
const CARD_H = 82;
const GAP_X = 76;
const GAP_Y = 34;
const PAD = 36;

function layoutFunctionalChains(
  chains: FunctionalChain[],
  links: ModuleChainLink[],
): { nodes: PositionedChain[]; w: number; h: number } {
  if (!chains.length) return { nodes: [], w: 400, h: 240 };

  // 按 call 边的拓扑层级分列；无调用关系的按均衡网格排布
  const idSet = new Set(chains.map((c) => c.id));
  const outMap = new Map<string, string[]>();
  const inDeg = new Map<string, number>();
  for (const c of chains) {
    outMap.set(c.id, []);
    inDeg.set(c.id, 0);
  }
  for (const l of links) {
    if (l.kind !== 'call') continue;
    if (!idSet.has(l.fromChainId) || !idSet.has(l.toChainId)) continue;
    outMap.get(l.fromChainId)!.push(l.toChainId);
    inDeg.set(l.toChainId, (inDeg.get(l.toChainId) ?? 0) + 1);
  }

  const level = new Map<string, number>();
  const queue: string[] = [];
  for (const c of chains) {
    if ((inDeg.get(c.id) ?? 0) === 0) {
      level.set(c.id, 0);
      queue.push(c.id);
    }
  }
  let head = 0;
  while (head < queue.length) {
    const cur = queue[head++]!;
    const curLv = level.get(cur) ?? 0;
    for (const nxt of outMap.get(cur) ?? []) {
      const nextLv = Math.max(level.get(nxt) ?? 0, curLv + 1);
      if (nextLv > 8) continue;
      if ((level.get(nxt) ?? -1) < nextLv) {
        level.set(nxt, nextLv);
        queue.push(nxt);
      }
    }
  }
  for (const c of chains) {
    if (!level.has(c.id)) level.set(c.id, 0);
  }

  const hasMultiLevel = [...level.values()].some((v) => v > 0);
  const positioned: PositionedChain[] = [];

  if (hasMultiLevel) {
    const byCol = new Map<number, FunctionalChain[]>();
    for (const c of chains) {
      const lv = level.get(c.id) ?? 0;
      const arr = byCol.get(lv) ?? [];
      arr.push(c);
      byCol.set(lv, arr);
    }
    const cols = [...byCol.keys()].sort((a, b) => a - b);
    let maxColRows = 0;
    for (const col of cols) {
      const list = byCol.get(col)!;
      maxColRows = Math.max(maxColRows, list.length);
      list.forEach((fc, row) => {
        positioned.push({
          fc,
          x: PAD + col * (CARD_W + GAP_X),
          y: PAD + row * (CARD_H + GAP_Y),
          w: CARD_W,
          h: CARD_H,
        });
      });
    }
    return {
      nodes: positioned,
      w: PAD * 2 + cols.length * CARD_W + Math.max(0, cols.length - 1) * GAP_X,
      h: PAD * 2 + maxColRows * CARD_H + Math.max(0, maxColRows - 1) * GAP_Y,
    };
  }

  const cols = Math.min(4, Math.max(1, Math.ceil(Math.sqrt(chains.length))));
  const rows = Math.ceil(chains.length / cols);
  chains.forEach((fc, idx) => {
    const col = idx % cols;
    const row = Math.floor(idx / cols);
    positioned.push({
      fc,
      x: PAD + col * (CARD_W + GAP_X),
      y: PAD + row * (CARD_H + GAP_Y),
      w: CARD_W,
      h: CARD_H,
    });
  });

  return {
    nodes: positioned,
    w: PAD * 2 + cols * CARD_W + Math.max(0, cols - 1) * GAP_X,
    h: PAD * 2 + rows * CARD_H + Math.max(0, rows - 1) * GAP_Y,
  };
}

export function ModuleOverviewPanel({
  moduleId,
  highlightedChainId,
  onHighlightChain,
}: ModuleOverviewPanelProps): React.ReactElement {
  const [overview, setOverview] = useState<ModuleOverview | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const canvasRef = useRef<HTMLDivElement | null>(null);
  const [scale, setScale] = useState(1);
  const [offset, setOffset] = useState({ x: 0, y: 0 });
  const [dragging, setDragging] = useState(false);
  const dragRef = useRef<{ x: number; y: number; ox: number; oy: number } | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    api
      .moduleOverview(moduleId)
      .then((res) => {
        if (!cancelled) setOverview(res);
      })
      .catch((e: Error) => {
        if (!cancelled) setError(e.message);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [moduleId]);

  const layout = useMemo(() => {
    if (!overview) return { nodes: [], w: 400, h: 240 };
    return layoutFunctionalChains(overview.functionalChains, overview.chainLinks ?? []);
  }, [overview]);

  // 切换模块时复原缩放与位置
  useEffect(() => {
    setScale(1);
    setOffset({ x: 0, y: 0 });
  }, [moduleId]);

  const posById = useMemo(() => new Map(layout.nodes.map((n) => [n.fc.id, n])), [layout.nodes]);

  const neighborIds = useMemo(() => {
    if (!highlightedChainId || !overview) return new Set<string>();
    const set = new Set<string>([highlightedChainId]);
    for (const l of overview.chainLinks ?? []) {
      if (l.fromChainId === highlightedChainId) set.add(l.toChainId);
      if (l.toChainId === highlightedChainId) set.add(l.fromChainId);
    }
    return set;
  }, [highlightedChainId, overview]);

  const highlightedChain = useMemo(
    () => overview?.functionalChains.find((c) => c.id === highlightedChainId) ?? null,
    [overview, highlightedChainId],
  );

  const fit = useCallback(() => {
    const el = canvasRef.current;
    if (!el || !layout.nodes.length) return;
    const rect = el.getBoundingClientRect();
    const s = Math.min((rect.width - 32) / layout.w, (rect.height - 32) / layout.h, 1.2);
    const next = Math.max(0.35, s);
    setScale(next);
    setOffset({
      x: Math.max(12, (rect.width - layout.w * next) / 2),
      y: Math.max(12, (rect.height - layout.h * next) / 2),
    });
  }, [layout]);

  const zoomAt = useCallback((factor: number, clientX?: number, clientY?: number) => {
    setScale((prev) => {
      const next = Math.min(2.2, Math.max(0.3, prev * factor));
      if (next === prev) return prev;
      if (clientX !== undefined && clientY !== undefined && canvasRef.current) {
        const rect = canvasRef.current.getBoundingClientRect();
        const px = clientX - rect.left;
        const py = clientY - rect.top;
        setOffset((o) => ({
          x: px - ((px - o.x) / prev) * next,
          y: py - ((py - o.y) / prev) * next,
        }));
      }
      return next;
    });
  }, []);

  useEffect(() => {
    const el = canvasRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      zoomAt(e.deltaY < 0 ? 1.12 : 0.89, e.clientX, e.clientY);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [zoomAt]);

  if (loading && !overview) {
    return <div className="empty">正在加载业务模块功能链路…</div>;
  }
  if (error) {
    return <div className="error-bar">{error}</div>;
  }
  if (!overview) {
    return <div className="empty">暂无业务模块数据</div>;
  }

  return (
    <div className="rc-wrap">
      <div className="rc-toolbar">
        <button type="button" className="rc-tool" title="缩小" onClick={() => zoomAt(0.85)}>
          −
        </button>
        <span className="rc-zoom">{Math.round(scale * 100)}%</span>
        <button type="button" className="rc-tool" title="放大" onClick={() => zoomAt(1.18)}>
          +
        </button>
        <button type="button" className="rc-tool" title="重置 100%" onClick={() => { setScale(1); setOffset({ x: 0, y: 0 }); }}>
          1:1
        </button>
        <button type="button" className="rc-tool" title="适配画布" onClick={fit}>
          适配
        </button>
        <span className="rc-sep" />
        <span style={{ fontSize: 11, color: 'var(--muted)' }}>
          {overview.functionalChains.length} 条功能链路 · {(overview.chainLinks ?? []).length} 条链路关联
        </span>
      </div>

      <div
        ref={canvasRef}
        className={`rc-canvas ${dragging ? 'dragging' : ''}`}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          if ((e.target as HTMLElement).closest('.mc-node')) return;
          setDragging(true);
          dragRef.current = { x: e.clientX, y: e.clientY, ox: offset.x, oy: offset.y };
          (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e) => {
          const d = dragRef.current;
          if (!d) return;
          setOffset({ x: d.ox + (e.clientX - d.x), y: d.oy + (e.clientY - d.y) });
        }}
        onPointerUp={(e) => {
          const d = dragRef.current;
          dragRef.current = null;
          setDragging(false);
          if (d && Math.hypot(e.clientX - d.x, e.clientY - d.y) < 4) {
            onHighlightChain(null);
          }
        }}
      >
        <div
          className="rc-stage"
          style={{ transform: `translate(${offset.x}px, ${offset.y}px) scale(${scale})` }}
        >
          <svg className="rc-edges" width={layout.w} height={layout.h}>
            <defs>
              <marker
                id="mc-arrow"
                viewBox="0 0 10 10"
                refX="8"
                refY="5"
                markerWidth="6"
                markerHeight="6"
                orient="auto-start-reverse"
              >
                <path d="M 0 1 L 10 5 L 0 9 z" fill="currentColor" />
              </marker>
            </defs>
            {(overview.chainLinks ?? []).map((lk, idx) => {
              const a = posById.get(lk.fromChainId);
              const b = posById.get(lk.toChainId);
              if (!a || !b) return null;
              const x1 = a.x + a.w / 2;
              const y1 = a.y + a.h / 2;
              const x2 = b.x + b.w / 2;
              const y2 = b.y + b.h / 2;
              const dx = x2 - x1;
              const dy = y2 - y1;
              const mx = (x1 + x2) / 2;
              const my = (y1 + y2) / 2 - (Math.abs(dy) < 20 ? 22 : 0);
              const d = `M ${x1} ${y1} Q ${mx} ${my} ${x2} ${y2}`;
              const isRelated =
                Boolean(highlightedChainId) &&
                (lk.fromChainId === highlightedChainId || lk.toChainId === highlightedChainId);
              const isDim = Boolean(highlightedChainId) && !isRelated;
              return (
                <g
                  key={`${lk.fromChainId}-${lk.toChainId}-${idx}`}
                  className={`mc-edge ${lk.kind} ${isRelated ? 'is-highlighted' : ''} ${isDim ? 'is-dimmed' : ''}`}
                >
                  <path
                    d={d}
                    fill="none"
                    stroke="currentColor"
                    strokeWidth={isRelated ? 2.2 : 1.4}
                    strokeDasharray={lk.kind === 'shared-table' ? '4 4' : undefined}
                    markerEnd={lk.kind === 'call' ? 'url(#mc-arrow)' : undefined}
                  />
                  {lk.label && (
                    <text x={mx} y={(y1 + y2) / 2 - (Math.abs(dy) < 20 ? 12 : 4)} textAnchor="middle" className="mc-edge-label">
                      {lk.label}
                    </text>
                  )}
                </g>
              );
            })}
          </svg>

          {layout.nodes.map(({ fc, x, y, w, h }) => {
            const isHi = highlightedChainId === fc.id;
            const isNeighbor = neighborIds.has(fc.id);
            const isDim = Boolean(highlightedChainId) && !isNeighbor;
            return (
              <button
                key={fc.id}
                type="button"
                className={`mc-node ${isHi ? 'is-highlighted' : ''} ${isNeighbor && !isHi ? 'is-neighbor' : ''} ${isDim ? 'is-dimmed' : ''}`}
                style={{ left: x, top: y, width: w, height: h }}
                onClick={(e) => {
                  e.stopPropagation();
                  onHighlightChain(fc.id, fc);
                }}
                title={`${fc.label}\n单击高亮链路并在下方子画布查看详情`}
              >
                <div className="mc-node-head">
                  <span className="mc-node-title">{fc.label}</span>
                  <span className="mc-node-badge">{fc.entries.length} 入口</span>
                </div>
                <div className="mc-node-sub">
                  <span>{fc.projectId}</span>
                  <span>基础 {fc.foundations.length}</span>
                  <span>表 {fc.tables.length}</span>
                  {fc.dataUnits.length > 0 && <span>数据 {fc.dataUnits.length}</span>}
                </div>
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
