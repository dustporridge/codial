import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { FunctionalChain } from '../api/types';
import type { BrowseState } from './ModuleExplorer';
import {
  layoutUnifiedModules,
  resolveVisibleUnifiedEdges,
  type PositionedBox,
  type UnifiedModuleNode,
  type UnifiedRawEdge,
} from './unifiedCanvasLayout';
import '../styles/unifiedCanvas.css';

export interface UnifiedModuleCanvasProps {
  modules: UnifiedModuleNode[];
  edges: UnifiedRawEdge[];
  initialExpandedIds?: string[];
  memory?: BrowseState;
  onOpenChain: (chain: FunctionalChain) => void;
  toolbarExtra?: React.ReactNode;
}

function edgePathOf(a: PositionedBox, b: PositionedBox): { d: string; lx: number; ly: number } {
  const acx = a.x + a.w / 2;
  const acy = a.y + a.h / 2;
  const bcx = b.x + b.w / 2;
  const bcy = b.y + b.h / 2;

  let x1: number;
  let y1: number;
  let x2: number;
  let y2: number;

  if (Math.abs(bcx - acx) >= Math.abs(bcy - acy)) {
    const right = bcx >= acx;
    x1 = right ? a.x + a.w : a.x;
    y1 = acy;
    x2 = right ? b.x : b.x + b.w;
    y2 = bcy;
    const mx = (x1 + x2) / 2;
    return {
      d: `M ${x1} ${y1} C ${mx} ${y1}, ${mx} ${y2}, ${x2} ${y2}`,
      lx: mx,
      ly: (y1 + y2) / 2,
    };
  }

  const down = bcy >= acy;
  x1 = acx;
  y1 = down ? a.y + a.h : a.y;
  x2 = bcx;
  y2 = down ? b.y : b.y + b.h;
  const my = (y1 + y2) / 2;
  return {
    d: `M ${x1} ${y1} C ${x1} ${my}, ${x2} ${my}, ${x2} ${y2}`,
    lx: (x1 + x2) / 2,
    ly: my,
  };
}

export function UnifiedModuleCanvas({
  modules,
  edges,
  initialExpandedIds,
  memory,
  onOpenChain,
  toolbarExtra,
}: UnifiedModuleCanvasProps): React.ReactElement {
  const [expandedIds, setExpandedIds] = useState<Set<string>>(
    () => new Set(initialExpandedIds ?? []),
  );
  const [customPositions, setCustomPositions] = useState<Record<string, { x: number; y: number }>>({});
  const [selectedId, setSelectedId] = useState<string | null>(memory?.highlighted ?? null);
  const [selectedEdgeId, setSelectedEdgeId] = useState<string | null>(null);

  const canvasRef = useRef<HTMLDivElement | null>(null);
  const [scale, setScale] = useState(memory?.viewport?.scale ?? 1);
  const [offset, setOffset] = useState({
    x: memory?.viewport?.x ?? 0,
    y: memory?.viewport?.y ?? 0,
  });
  const panRef = useRef<{ x: number; y: number; ox: number; oy: number } | null>(null);
  const nodeDragRef = useRef<{
    id: string;
    startX: number;
    startY: number;
    origX: number;
    origY: number;
  } | null>(null);
  const [dragging, setDragging] = useState(false);

  useEffect(() => {
    setExpandedIds(new Set(initialExpandedIds ?? []));
    setCustomPositions({});
  }, [initialExpandedIds?.join('|'), modules.length]);

  useEffect(() => {
    if (memory) {
      memory.viewport = { scale, ...offset, page: memory.viewport?.page ?? 0 };
    }
  }, [memory, scale, offset]);

  const layout = useMemo(
    () => layoutUnifiedModules(modules, edges, expandedIds, customPositions),
    [modules, edges, expandedIds, customPositions],
  );

  const visibleEdges = useMemo(
    () => resolveVisibleUnifiedEdges(modules, edges, expandedIds, layout.boxesById),
    [modules, edges, expandedIds, layout.boxesById],
  );

  const neighborIds = useMemo(() => {
    const set = new Set<string>();
    if (selectedId) {
      set.add(selectedId);
      for (const e of visibleEdges) {
        if (e.fromId === selectedId) set.add(e.toId);
        if (e.toId === selectedId) set.add(e.fromId);
      }
    } else if (selectedEdgeId) {
      const edge = visibleEdges.find((e) => e.id === selectedEdgeId);
      if (edge) {
        set.add(edge.fromId);
        set.add(edge.toId);
      }
    }
    return set;
  }, [selectedId, selectedEdgeId, visibleEdges]);

  const zoomAt = useCallback((factor: number, clientX?: number, clientY?: number) => {
    setScale((prev) => {
      const next = Math.min(2.2, Math.max(0.3, prev * factor));
      if (next === prev) return prev;
      if (clientX !== undefined && clientY !== undefined && canvasRef.current) {
        const rect = canvasRef.current.getBoundingClientRect();
        const px = clientX - rect.left;
        const py = clientY - rect.top;
        const ratio = next / prev;
        setOffset((o) => ({
          x: px - (px - o.x) * ratio,
          y: py - (py - o.y) * ratio,
        }));
      }
      return next;
    });
  }, []);

  const wheelRef = useRef(zoomAt);
  wheelRef.current = zoomAt;

  useEffect(() => {
    const el = canvasRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? 100 : 1;
      const delta = e.deltaY * unit;
      if (delta !== 0) wheelRef.current(delta < 0 ? 1.12 : 0.89, e.clientX, e.clientY);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, []);

  const fit = useCallback(() => {
    const el = canvasRef.current;
    if (!el || !layout.modules.length) return;
    const rect = el.getBoundingClientRect();
    const s = Math.min((rect.width - 32) / layout.w, (rect.height - 32) / layout.h, 1.15);
    const next = Math.max(0.35, s);
    setScale(next);
    setOffset({
      x: Math.max(12, (rect.width - layout.w * next) / 2),
      y: Math.max(12, (rect.height - layout.h * next) / 2),
    });
  }, [layout]);

  const toggleExpand = useCallback((id: string, e: React.MouseEvent) => {
    e.stopPropagation();
    setExpandedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  const onCanvasPointerDown = useCallback((e: React.PointerEvent) => {
    if (e.button !== 0) return;
    if ((e.target as HTMLElement).closest('.umc-mod, .umc-chain, .umc-edge-hit')) return;
    setSelectedId(null);
    setSelectedEdgeId(null);
    panRef.current = { x: e.clientX, y: e.clientY, ox: offset.x, oy: offset.y };
    setDragging(true);
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }, [offset]);

  const onPointerMove = useCallback((e: React.PointerEvent) => {
    if (nodeDragRef.current) {
      const d = nodeDragRef.current;
      const dx = (e.clientX - d.startX) / scale;
      const dy = (e.clientY - d.startY) / scale;
      setCustomPositions((prev) => ({
        ...prev,
        [d.id]: { x: Math.max(12, Math.round(d.origX + dx)), y: Math.max(12, Math.round(d.origY + dy)) },
      }));
      return;
    }
    if (panRef.current) {
      const p = panRef.current;
      setOffset({ x: p.ox + (e.clientX - p.x), y: p.oy + (e.clientY - p.y) });
    }
  }, [scale]);

  const onPointerUp = useCallback((e: React.PointerEvent) => {
    panRef.current = null;
    nodeDragRef.current = null;
    setDragging(false);
    try {
      (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
    } catch {
      /* ignore */
    }
  }, []);

  const activeEdge = selectedEdgeId ? visibleEdges.find((e) => e.id === selectedEdgeId) : undefined;

  return (
    <div className="umc-wrap">
      <div className="rc-toolbar umc-toolbar">
        <div className="rc-zoom">
          <button type="button" onClick={() => zoomAt(0.85)} title="缩小">−</button>
          <span className="rc-zoom-val">{Math.round(scale * 100)}%</span>
          <button type="button" onClick={() => zoomAt(1.18)} title="放大">＋</button>
          <button type="button" onClick={fit} title="适应窗口">适应</button>
          <button
            type="button"
            onClick={() => {
              setScale(1);
              setOffset({ x: 0, y: 0 });
            }}
            title="重置为 100%"
          >
            重置
          </button>
        </div>
        <div className="umc-actions">
          <button
            type="button"
            className="btn-sm"
            onClick={() => setExpandedIds(new Set(modules.map((m) => m.id)))}
          >
            全部展开
          </button>
          <button
            type="button"
            className="btn-sm"
            onClick={() => {
              setExpandedIds(new Set());
              setCustomPositions({});
            }}
          >
            全部收起
          </button>
          {toolbarExtra}
        </div>
        <span className="umc-hint">
          单击高亮 · 拖动模块标题调整位置 · 展开模块查看功能链路 · 双击链路进入完整视图
        </span>
      </div>

      {activeEdge?.label && (
        <div className="umc-edge-banner">
          <span>关联依据：{activeEdge.label}</span>
          <button type="button" onClick={() => setSelectedEdgeId(null)}>×</button>
        </div>
      )}

      <div
        ref={canvasRef}
        className={`rc-canvas umc-canvas ${dragging ? 'dragging' : ''}`}
        onPointerDown={onCanvasPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
      >
        <div
          className="rc-stage"
          style={{
            transform: `translate(${offset.x}px, ${offset.y}px) scale(${scale})`,
          }}
        >
          <svg className="umc-edges" width={layout.w} height={layout.h}>
            <defs>
              <marker id="umc-arrow" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto">
                <path d="M 0 0 L 8 4 L 0 8 z" fill="var(--accent)" />
              </marker>
              <marker id="umc-arrow-muted" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto">
                <path d="M 0 0 L 8 4 L 0 8 z" fill="var(--muted)" />
              </marker>
            </defs>
            {visibleEdges.map((e) => {
              const { d, lx, ly } = edgePathOf(e.fromBox, e.toBox);
              const isSelected = selectedEdgeId === e.id;
              const isRelated = selectedId ? e.fromId === selectedId || e.toId === selectedId : false;
              const isDim = Boolean((selectedId || selectedEdgeId) && !isSelected && !isRelated);
              return (
                <g
                  key={e.id}
                  className={`umc-edge-group ${e.kind} ${isSelected || isRelated ? 'is-active' : ''} ${
                    isDim ? 'is-dimmed' : ''
                  }`}
                >
                  <path
                    d={d}
                    className="umc-edge-hit"
                    onClick={(ev) => {
                      ev.stopPropagation();
                      setSelectedId(null);
                      setSelectedEdgeId((prev) => (prev === e.id ? null : e.id));
                    }}
                  />
                  <path
                    d={d}
                    className={`umc-edge umc-edge-${e.kind}`}
                    markerEnd={e.kind === 'shared-table' ? 'url(#umc-arrow-muted)' : 'url(#umc-arrow)'}
                  />
                  {e.label && (
                    <text x={lx} y={ly - 6} className="umc-edge-label" textAnchor="middle">
                      {e.label}
                    </text>
                  )}
                </g>
              );
            })}
          </svg>

          {layout.modules.map((m) => {
            const isSel = selectedId === m.id;
            const isDim = Boolean((selectedId || selectedEdgeId) && !neighborIds.has(m.id));
            return (
              <div
                key={m.id}
                className={`umc-mod ${m.expanded ? 'is-expanded' : 'is-collapsed'} ${
                  isSel ? 'is-selected' : ''
                } ${isDim ? 'is-dimmed' : ''}`}
                style={{ left: m.x, top: m.y, width: m.w, height: m.h }}
                onClick={(ev) => {
                  ev.stopPropagation();
                  setSelectedEdgeId(null);
                  setSelectedId((prev) => (prev === m.id ? null : m.id));
                }}
              >
                <div
                  className="umc-mod-head"
                  onPointerDown={(ev) => {
                    if (ev.button !== 0 || (ev.target as HTMLElement).closest('button')) return;
                    ev.stopPropagation();
                    nodeDragRef.current = {
                      id: m.id,
                      startX: ev.clientX,
                      startY: ev.clientY,
                      origX: m.x,
                      origY: m.y,
                    };
                    setDragging(true);
                    canvasRef.current?.setPointerCapture(ev.pointerId);
                  }}
                >
                  <span className="umc-mod-title" title={m.module.title}>
                    {m.module.title}
                  </span>
                  <span className="umc-mod-count">{m.module.chains.length} 项功能</span>
                  <button
                    type="button"
                    className="umc-mod-toggle"
                    onClick={(ev) => toggleExpand(m.id, ev)}
                  >
                    {m.expanded ? '收起 ▴' : '展开 ▾'}
                  </button>
                </div>

                {!m.expanded ? (
                  <div className="umc-mod-preview">
                    {m.module.projectId && <span className="umc-tag">{m.module.projectId}</span>}
                    {m.module.status === 'automatic' && <span className="umc-tag">自动归纳</span>}
                  </div>
                ) : (
                  <div className="umc-mod-body">
                    {m.children.map((ch) => {
                      const cSel = selectedId === ch.id;
                      const cDim = Boolean(
                        (selectedId || selectedEdgeId) &&
                          !neighborIds.has(ch.id) &&
                          !neighborIds.has(m.id),
                      );
                      const fc = ch.item;
                      return (
                        <div
                          key={fc.id}
                          className={`umc-chain ${cSel ? 'is-selected' : ''} ${cDim ? 'is-dimmed' : ''}`}
                          style={{
                            left: ch.x - m.x,
                            top: ch.y - m.y,
                            width: ch.w,
                            height: ch.h,
                          }}
                          onClick={(ev) => {
                            ev.stopPropagation();
                            setSelectedEdgeId(null);
                            setSelectedId((prev) => (prev === fc.id ? null : fc.id));
                          }}
                          onDoubleClick={(ev) => {
                            ev.stopPropagation();
                            onOpenChain(fc.chain);
                          }}
                          title="双击进入完整功能链路视图"
                        >
                          <div className="umc-chain-head">
                            <span className="umc-chain-title">{fc.label}</span>
                            <span className="umc-chain-stack">{fc.stack}</span>
                          </div>
                          <div className="umc-chain-rows">
                            {fc.entryText && (
                              <div className="umc-chain-row">
                                <span className="umc-layer-tag entry">入口</span>
                                <span className="umc-row-val">{fc.entryText}</span>
                                {fc.entryExtra > 0 && (
                                  <span className="umc-row-extra">+{fc.entryExtra}</span>
                                )}
                              </div>
                            )}
                            {fc.functionText && (
                              <div className="umc-chain-row">
                                <span className="umc-layer-tag func">功能</span>
                                <span className="umc-row-val">{fc.functionText}</span>
                              </div>
                            )}
                            {fc.foundationText && (
                              <div className="umc-chain-row">
                                <span className="umc-layer-tag found">基础</span>
                                <span className="umc-row-val">{fc.foundationText}</span>
                                {fc.foundationExtra > 0 && (
                                  <span className="umc-row-extra">+{fc.foundationExtra}</span>
                                )}
                              </div>
                            )}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
