import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type React from 'react';
import { api } from '@/api/client';
import type {
  FchainPreviewRow,
  FunctionalChain,
  ModuleChainLink,
  ModuleFchainsPreview,
} from '@/api/types';

export interface ModuleOverviewPanelProps {
  memory?: import('@/features/explorer/ModuleExplorer').BrowseState;
  moduleId: string;
  chains: FunctionalChain[];
  names?: Map<string, string>;
  highlightedChainId: string | null;
  onHighlightChain: (chainId: string | null, chain?: Pick<FunctionalChain, 'id' | 'label'>) => void;
}

interface PositionedChain {
  fc: FchainPreviewRow;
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

// 同一页的交互分布在页面两侧，避免有很多按钮的页面排成一条长列。
function pageLayout(chains: FchainPreviewRow[], links: ModuleChainLink[]) {
  const children = new Map<string, FchainPreviewRow[]>();
  const actions = new Set<string>();
  const rows = new Map(chains.map(c => [c.id, c]));
  for (const link of links) {
    const child = rows.get(link.toChainId);
    if (link.kind !== 'interaction' || !child || !rows.has(link.fromChainId)) continue;
    if (!children.has(link.fromChainId)) children.set(link.fromChainId, []);
    children.get(link.fromChainId)!.push(child);
    actions.add(child.id);
  }
  if (!children.size) return;
  const nodes: PositionedChain[] = [];
  const step = CARD_H + GAP_Y;
  let top = PAD;
  function push(fc: FchainPreviewRow, col: number, row: number) {
    nodes.push({ fc, x: PAD + col * (CARD_W + GAP_X), y: top + row * step, w: CARD_W, h: CARD_H });
  }
  for (const page of chains) {
    if (actions.has(page.id)) continue;
    const group = children.get(page.id) ?? [];
    const count = Math.max(1, Math.ceil(group.length / 2));
    push(page, 1, Math.min(1, (count - 1) / 2));
    group.forEach((child, i) => push(child, i % 2 ? 0 : 2, Math.floor(i / 2)));
    top += count * step;
  }
  return { nodes, w: PAD * 2 + CARD_W * 3 + GAP_X * 2, h: top + PAD - GAP_Y };
}

export function layoutFunctionalChains(
  chains: FchainPreviewRow[],
  links: ModuleChainLink[],
): { nodes: PositionedChain[]; w: number; h: number } {
  if (!chains.length) return { nodes: [], w: 400, h: 240 };

  if (chains.every(c => c.stack === 'vue')) {
    const grouped = pageLayout(chains, links);
    if (grouped) return grouped;
  }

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
    const byCol = new Map<number, FchainPreviewRow[]>();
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
  memory, names,
  moduleId,
  chains,
  highlightedChainId,
  onHighlightChain,
}: ModuleOverviewPanelProps): React.ReactElement {
  const [preview, setOverview] = useState<ModuleFchainsPreview | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const canvasRef = useRef<HTMLDivElement | null>(null);
  const [scale, setScale] = useState(memory?.viewport?.scale ?? 1);
  const [offset, setOffset] = useState({ x: memory?.viewport?.x ?? 0, y: memory?.viewport?.y ?? 0 });
  const [dragging, setDragging] = useState(false);
  const dragRef = useRef<{ x: number; y: number; ox: number; oy: number } | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    api
      .moduleFchains(moduleId)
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

  // 左侧和画布共享工程内链路集合。历史模块可能同时包含多个工程。
  const pageSize = 80;
  const [page, setPage] = useState(memory?.viewport?.page ?? 0);
  const previousChains = useRef(chains);
  useEffect(() => {
    if (previousChains.current === chains) return;
    previousChains.current = chains;
    setPage(0);
    setScale(1);
    setOffset({ x: 0, y: 0 });
  }, [chains]);
  const pages = Math.max(1, Math.ceil(chains.length / pageSize));
  const currentPage = Math.min(page, pages - 1);
  useEffect(() => {
    if (!highlightedChainId) return;
    const at = chains.findIndex(fc => fc.id === highlightedChainId);
    if (at >= 0) setPage(Math.floor(at / pageSize));
  }, [highlightedChainId, chains]);
  const overview = useMemo(() => {
    if (!preview) return null;
    const visible = chains.slice(currentPage * pageSize, (currentPage + 1) * pageSize);
    const ids = new Set(visible.map(fc => fc.id));
    const rows = new Map(preview.chains.map(row => [row.id, row]));
    return {
      chains: visible.map(fc => rows.get(fc.id) ?? {
        id: fc.id, projectId: fc.projectId, stack: fc.stack, label: fc.label,
        anchorKind: fc.anchorKind, anchorUnit: fc.anchorUnitId, anchorMethod: fc.anchorMethod ?? null,
        anchorFile: fc.anchorFile, entryCount: fc.entries.length, foundationCount: fc.foundations.length,
        tableCount: fc.tables.length, dataCount: fc.dataUnits.length, supportCount: fc.supportUnits.length,
      }),
      links: preview.links.filter(l => ids.has(l.fromChainId) && ids.has(l.toChainId)),
    };
  }, [preview, chains, currentPage]);

  const layout = useMemo(() => {
    if (!overview) return { nodes: [], w: 400, h: 240 };
    return layoutFunctionalChains(overview.chains, overview.links ?? []);
  }, [overview]);

  // 切换模块时复原缩放与位置
  const lastPage = useRef(currentPage);
  useEffect(() => {
    if (lastPage.current === currentPage) return;
    lastPage.current = currentPage;
    setScale(1);
    setOffset({ x: 0, y: 0 });
  }, [moduleId, currentPage]);
  useEffect(() => {
    if (memory) memory.viewport = { scale, ...offset, page: currentPage };
  }, [memory, scale, offset, currentPage]);

  const fullChains = useMemo(() => new Map(chains.map(fc => [fc.id, fc])), [chains]);
  const posById = useMemo(() => new Map(layout.nodes.map((n) => [n.fc.id, n])), [layout.nodes]);

  const neighborIds = useMemo(() => {
    if (!highlightedChainId || !overview) return new Set<string>();
    const set = new Set<string>([highlightedChainId]);
    for (const l of overview.links ?? []) {
      if (l.fromChainId === highlightedChainId) set.add(l.toChainId);
      if (l.toChainId === highlightedChainId) set.add(l.fromChainId);
    }
    return set;
  }, [highlightedChainId, overview]);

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
  }, [zoomAt, !!overview]);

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
        <button type="button" className="rc-tool" style={{ width: 40 }} title="适配画布" onClick={fit}>
          适配
        </button>
        <span className="rc-sep" />
        <span style={{ fontSize: 11, color: 'var(--muted)' }}>
          {chains.length} 条功能链路 · 当前页 {overview.links.length} 条关联
        </span>
        {pages > 1 && <>
          <button className="rc-tool" disabled={!currentPage} onClick={() => { onHighlightChain(null); setPage(currentPage - 1); }}>上一页</button>
          <span>{currentPage + 1} / {pages}</span>
          <button className="rc-tool" disabled={currentPage + 1 >= pages} onClick={() => { onHighlightChain(null); setPage(currentPage + 1); }}>下一页</button>
        </>}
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
            {(overview.links ?? []).map((lk, idx) => {
              const a = posById.get(lk.fromChainId);
              const b = posById.get(lk.toChainId);
              if (!a || !b) return null;
              const direction = Math.sign(b.x - a.x);
              const side = direction ? 0 : Math.sign(b.y - a.y);
              const x1 = a.x + a.w * (1 + direction) / 2;
              const y1 = a.y + a.h * (1 + side) / 2;
              const x2 = b.x + b.w * (1 - direction) / 2;
              const y2 = b.y + b.h * (1 - side) / 2;
              const dy = y2 - y1;
              const mx = (x1 + x2) / 2;
              const d = `M ${x1} ${y1} C ${mx} ${y1}, ${mx} ${y2}, ${x2} ${y2}`;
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
                    strokeDasharray={lk.kind === 'shared-table' ? '4 4' : lk.kind === 'interaction' ? '2 3' : undefined}
                    markerEnd={lk.kind === 'call' ? 'url(#mc-arrow)' : undefined}
                  />
                  {lk.label && lk.kind !== 'interaction' && (
                    <text x={mx} y={(y1 + y2) / 2 - (Math.abs(dy) < 20 ? 12 : 4)} textAnchor="middle" className="mc-edge-label">
                      {lk.label}
                    </text>
                  )}
                </g>
              );
            })}
          </svg>

          {layout.nodes.map(({ fc, x, y, w, h }) => {
            const full = fullChains.get(fc.id);
            const vue = fc.stack === 'vue';
            const isHi = highlightedChainId === fc.id;
            const isNeighbor = neighborIds.has(fc.id);
            const isDim = Boolean(highlightedChainId) && !isNeighbor;
            return (
              <button
                key={fc.id}
                type="button"
                className={`mc-node${vue && fc.anchorMethod ? ' mc-action' : ''} ${isHi ? 'is-highlighted' : ''} ${isNeighbor && !isHi ? 'is-neighbor' : ''} ${isDim ? 'is-dimmed' : ''}`}
                style={{ left: x, top: y, width: w, height: h }}
                onClick={(e) => {
                  e.stopPropagation();
                  onHighlightChain(fc.id, fc);
                }}
                title={`${fc.label}\n打开完整功能链路`}
              >
                <div className="mc-node-head">
                  <span className="mc-node-title">{names?.get(fc.id) ?? fc.label}</span>
                  <span className="mc-node-badge">{vue ? fc.anchorMethod ? '交互' : '页面' : fc.entryCount + ' 入口'}</span>
                </div>
                <div className="mc-node-sub">
                  {vue ? <>
                    <span>{full?.entries.find(e => e.path)?.path ?? fc.anchorFile.split('/').pop()}</span>
                    {!!full?.requests?.length && <span>请求 {full.requests.length}</span>}
                  </> : <>
                    <span>{fc.anchorMethod ?? fc.projectId}</span>
                    <span>出口 {fc.foundationCount}</span>
                    <span>表 {fc.tableCount}</span>
                  </>}
                  {fc.dataCount > 0 && <span>数据 {fc.dataCount}</span>}
                </div>
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
