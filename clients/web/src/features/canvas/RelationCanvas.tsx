import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type React from 'react';

import {
  routeIntraLaneEdges,
  routeMountGroupBus,
  routeTrunkToMountBus,
} from '@/features/canvas/routing/routingPipeline';

export { routeIntraLaneEdges, routeMountGroupBus, routeTrunkToMountBus };
import { useCanvasEdgeRouting } from '@/features/canvas/hooks/useCanvasEdgeRouting';
import { CanvasToolbar } from '@/features/canvas/components/CanvasToolbar';
import { CanvasLaneLayer } from '@/features/canvas/components/CanvasLaneLayer';
import { unitKindLabel } from '@/domain/projectTree';
import { CanvasEdgeLayer, CanvasMarkerDefs } from '@/features/canvas/components/CanvasEdgeLayer';
import { CanvasLegend } from '@/features/canvas/components/CanvasLegend';
import type { FunctionalChain } from '@/api/types';
import {
  layoutUnifiedModules,
  resolveVisibleUnifiedEdges,
  type UnifiedModuleNode,
  type UnifiedRawEdge,
} from '@/features/canvas/layout/unifiedCanvasLayout';
import '@/styles/unifiedCanvas.css';

/**
 * ★★★ 关系画布 —— 「可缩放、可平移、可换方向」的关系图。
 *
 * ══════════════════════════════════════════════════════════════
 * 为什么是画布而不是表格
 * ══════════════════════════════════════════════════════════════
 *
 *   关系是**网状的**，不是列表。
 *   一个功能层单元同时连着上游的入口层、下游的基础层、
 *   横向的数据体 —— 表格表达不了「同时连着谁」。
 *
 * ══════════════════════════════════════════════════════════════
 * 交互
 * ══════════════════════════════════════════════════════════════
 *
 *   缩放  —— 滚轮（以光标为锚点）+ 工具栏按钮 + Ctrl+滚轮
 *   平移  —— 拖拽空白处
 *   方向  —— 横向（自左而右）/ 纵向（自上而下）
 *
 *   ★ 缩放以**光标为锚点** —— 这是缩放手感的关键：
 *     光标下的内容保持在原地，手指/鼠标不用追。
 */


import {
  classifyMountSlots,
  groupCorridorColumns,
  sliceTrunkSwimlanes,
  TRUNK_LANE_WINDOW_SIZE,
  type CanvasDirection,
  type MountSlotKey,
  type SlicedSwimlaneResult,
  type TrunkLaneWindowMeta,
} from '@/features/canvas/layout/swimlaneWindow';
import {
  edgeDisplayLabel,
  edgeMarkerId,
  edgeSemantics,
  FIELD_CONTAINER_MAX_H,
  HELPER_CONTAINER_MAX_H,
  MAX_SELFREFS,
  METHOD_CONTAINER_MAX_H,
  partitionNodeMethods,
  resolveCanvasNodeLabels,
  resolveEffectiveNodeMode,
  resolveHighlightedNodeIds,
  selfRefGeometry,
  shortUnitDisplayName,
  UML_MARKER_OF,
  UML_MARKERS,
  UML_RELATION_LABEL,
  type CanvasData,
  type CanvasEdge,
  type CanvasEdgeKind,
  type CanvasField,
  type CanvasLaneSlot,
  type CanvasMethod,
  type CanvasMount,
  type CanvasNode,
  type CanvasNodeMode,
  type CanvasSelfRef,
  type EdgeSemantics,
  type PartitionedNodeMethods,
} from '@/features/canvas/layout/canvasMeta';
import { layoutCanvas } from '@/features/canvas/layout/relationLayout';

export {
  classifyMountSlots,
  edgeDisplayLabel,
  edgeMarkerId,
  edgeSemantics,
  groupCorridorColumns,
  layoutCanvas,
  partitionNodeMethods,
  resolveCanvasNodeLabels,
  resolveEffectiveNodeMode,
  resolveHighlightedNodeIds,
  selfRefGeometry,
  shortUnitDisplayName,
  sliceTrunkSwimlanes,
  TRUNK_LANE_WINDOW_SIZE,
  UML_MARKER_OF,
  UML_MARKERS,
  UML_RELATION_LABEL,
};
export type {
  CanvasData,
  CanvasDirection,
  CanvasEdge,
  CanvasEdgeKind,
  CanvasField,
  CanvasLaneSlot,
  CanvasMethod,
  CanvasMount,
  CanvasNode,
  CanvasNodeMode,
  CanvasSelfRef,
  EdgeSemantics,
  MountSlotKey,
  PartitionedNodeMethods,
  SlicedSwimlaneResult,
  TrunkLaneWindowMeta,
};

// ══════════════════════════════════════════════════════════
// 组件
// ══════════════════════════════════════════════════════════

export interface RelationCanvasProps {
  memory?: import('@/features/explorer/ModuleExplorer').BrowseState;
  nodes: {
    id: string;
    label: string;
    layer: string;
    kind: 'entry' | 'unit' | 'table' | 'method';
    unitKind?: string;
    sub?: string;
    focus?: boolean;
    /** ★ 类框里的方法槽位 */
    methods?: CanvasMethod[];
  /** 折叠待按需展开的辅助方法（点击右上角展开后在独立辅助容器内展示） */
  helperMethods?: CanvasMethod[];
    /** ★ 数据体框里的字段 */
    fields?: CanvasField[];
    /** ★★★ v31：类内关联 —— 结构化，前端画框内箭头 */
    selfRefs?: CanvasSelfRef[];
  }[];
  edges: CanvasEdge[];
  /**
   * ★★★ v10：**横切挂载点** —— 「数据体 / 工具挂在链路的哪一段」。
   *
   *   ★ 没有挂载点时，布局退化成「纯主干分列」——
   *     老数据（没 mounts 字段）也能正常显示。
   */
  mounts?: CanvasMount[];
  /** 当前焦点节点 id */
  focusId?: string | null;
  /**
   * ★ 单击节点 —— **只高亮，不切换画布中心**。
   *
   *   为什么：画布上节点挨得近，点一下就换中心，
   *   用户的注意力会被拽走 —— 误触率高得没法用。
   *   所以单击只做「我看看这个」，真正要换中心去点左边的树。
   */
  onHighlight?: (id: string | null) => void;
  /**
   * ★ 双击节点 —— **让左边的树展开并定位到这个对象**。
   *
   *   同样不切换画布中心 —— 展开是「去看原始出处」，
   *   和「以它为中心重画关系」是两件事，混在一起会让人失去方向感。
   */
  onRevealInTree?: (id: string) => void;
  /** 布局方向 */
  direction: CanvasDirection;
  /** 切换方向 */
  onDirectionChange: (d: CanvasDirection) => void;
  /** 外部联动高亮的节点 id 集合（如业务模块视图下选中功能链路时） */
  externalHighlightIds?: string[];
  moduleMethods?: Set<string>;
  externalEdges?: Set<string>;
  /**
   * ★★★ 工具栏右侧的**扩展插槽** —— 深度（1/2/3 跳）控件。
   *
   *   ★ 为什么做成插槽而不是直接写死在画布里？
   *     深度控件**有状态**（选中几跳）且**要重新拉数据**，
   *     它属于面板层，不属于画布层。
   *     但它**必须和缩放按钮排在同一行** —— 它们是「同一组视图控制」。
   *
   *   ★ 用插槽（render prop）而不是 children 节点：
   *     这样父组件能精确控制它在工具栏里的位置（右侧），
   *     而不用把整个工具栏的结构暴露给父组件。
   */
  toolbarExtra?: React.ReactNode;
  /** 节点全局显示模式：精简链路（minimal）/ 标准链路（standard）/ 完整链路（full） */
  nodeMode?: CanvasNodeMode;
  /** 业务模块画布数据（L3 可展开模块容器 + L2 浓缩功能链路） */
  unifiedModules?: {
    modules: UnifiedModuleNode[];
    edges: UnifiedRawEdge[];
    initialExpandedIds?: string[];
    onOpenChain: (chain: FunctionalChain) => void;
    onOpenModule?: (moduleId: string) => void;
  };
}

/**
 * ★★★ 关系画布组件。
 */
export function RelationCanvas({
  memory,
  nodes,
  edges,
  mounts,
  focusId,
  onHighlight,
  onRevealInTree,
  direction,
  onDirectionChange,
  externalHighlightIds, moduleMethods, externalEdges,
  toolbarExtra,
  nodeMode = 'standard',
  unifiedModules,
}: RelationCanvasProps): React.ReactElement {
  // ── 视口状态 ──
  function methodHighlight(unit: string, name: string, onChain?: boolean) {
    if (moduleMethods) return moduleMethods.has(unit + '#' + name) ? ' rc-module-method' : '';
    return onChain ? ' rc-method-onchain' : '';
  }
  const [scale, setScale] = useState(memory?.viewport?.scale ?? 1);
  const [offset, setOffset] = useState({ x: memory?.viewport?.x ?? 0, y: memory?.viewport?.y ?? 0 });
  /** 拖拽状态 */
  const dragRef = useRef<{ x: number; y: number; ox: number; oy: number } | null>(null);
  const [dragging, setDragging] = useState(false);
  /** ★ 当前单击选中的节点 —— 整卡按自身层色高亮 */
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  /** ★ 当前单击选中的连线 —— 同步高亮两端关联节点 */
  const [selectedEdgeKey, setSelectedEdgeKey] = useState<string | null>(null);
  /** ★ 当前鼠标悬浮的连线 */
  useEffect(() => {
    if (moduleMethods) {
      setSelectedNodeId(null);
      setSelectedEdgeKey(null);
    }
  }, [moduleMethods]);
  const [hoveredEdgeKey, setHoveredEdgeKey] = useState<string | null>(null);
  /** ★ 画布 DOM 引用 —— 用于挂原生事件监听 */
  const canvasRef = useRef<HTMLDivElement | null>(null);
  const [expandedNodeIds, setExpandedNodeIds] = useState<Set<string>>(() => new Set());
  const [laneOffsets, setLaneOffsets] = useState<Record<string, number>>({});
  const [laneDrags, setLaneDrags] = useState<Record<string, { dx: number; dy: number }>>({});
  const [draggingLane, setDraggingLane] = useState<string | null>(null);
  const laneDragRef = useRef<{
    layer: string;
    startX: number;
    startY: number;
    origDx: number;
    origDy: number;
  } | null>(null);
  const [draggingLaneScroll, setDraggingLaneScroll] = useState<string | null>(null);
  const laneScrollDragRef = useRef<{
    layer: string;
    startY: number;
    startOffset: number;
    maxOffset: number;
    trackTravelPx: number;
  } | null>(null);
  const [expandedModuleIds, setExpandedModuleIds] = useState<Set<string>>(
    () => new Set(unifiedModules?.initialExpandedIds ?? []),
  );
  const [customPositions, setCustomPositions] = useState<Record<string, { x: number; y: number }>>({});
  const moduleDragRef = useRef<{
    id: string;
    startX: number;
    startY: number;
    origX: number;
    origY: number;
  } | null>(null);

  useEffect(() => {
    setExpandedNodeIds(new Set());
  }, [nodeMode, focusId]);

  useEffect(() => {
    setLaneOffsets({});
    setLaneDrags({});
  }, [focusId, direction]);

  useEffect(() => {
    if (!draggingLane) return;
    const onMove = (e: PointerEvent) => {
      const d = laneDragRef.current;
      if (!d) return;
      const dx = Math.round(d.origDx + (e.clientX - d.startX) / scale);
      const dy = Math.round(d.origDy + (e.clientY - d.startY) / scale);
      setLaneDrags((prev) => ({
        ...prev,
        [d.layer]: { dx, dy },
      }));
    };
    const onUp = () => {
      laneDragRef.current = null;
      setDraggingLane(null);
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
    return () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
    };
  }, [draggingLane, scale]);

  const onLaneHeadPointerDown = useCallback(
    (layer: string, e: React.PointerEvent<HTMLDivElement>) => {
      if (direction !== 'horizontal') return;
      e.stopPropagation();
      e.preventDefault();
      const orig = laneDrags[layer] ?? { dx: 0, dy: 0 };
      laneDragRef.current = {
        layer,
        startX: e.clientX,
        startY: e.clientY,
        origDx: orig.dx,
        origDy: orig.dy,
      };
      setDraggingLane(layer);
    },
    [direction, laneDrags],
  );

  const setLaneOffsetClamped = useCallback((layer: string, nextStart: number, maxStart: number) => {
    const clamped = Math.max(0, Math.min(Math.round(nextStart), Math.max(0, maxStart)));
    setLaneOffsets((prev) => {
      if ((prev[layer] ?? 0) === clamped) return prev;
      return { ...prev, [layer]: clamped };
    });
  }, []);

  useEffect(() => {
    if (!draggingLaneScroll) return;
    const onMove = (e: PointerEvent) => {
      const drag = laneScrollDragRef.current;
      if (!drag || drag.trackTravelPx <= 0) return;
      const dy = (e.clientY - drag.startY) / scale;
      const deltaOffset = (dy / drag.trackTravelPx) * drag.maxOffset;
      setLaneOffsetClamped(drag.layer, drag.startOffset + deltaOffset, drag.maxOffset);
    };
    const onUp = () => {
      laneScrollDragRef.current = null;
      setDraggingLaneScroll(null);
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
    return () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
    };
  }, [draggingLaneScroll, scale, setLaneOffsetClamped]);

  const onLaneTrackPointerDown = useCallback(
    (layer: string, meta: TrunkLaneWindowMeta, e: React.PointerEvent<HTMLDivElement>) => {
      e.stopPropagation();
      e.preventDefault();
      if (e.target !== e.currentTarget) return;
      const rect = e.currentTarget.getBoundingClientRect();
      if (rect.height <= 0) return;
      const cap = meta.windowSize ?? TRUNK_LANE_WINDOW_SIZE;
      const maxOffset = Math.max(0, meta.filteredTotal - cap);
      const ratio = Math.max(0, Math.min(1, (e.clientY - rect.top) / rect.height));
      setLaneOffsetClamped(layer, ratio * maxOffset, maxOffset);
    },
    [setLaneOffsetClamped],
  );

  const onLaneThumbPointerDown = useCallback(
    (
      layer: string,
      meta: TrunkLaneWindowMeta,
      thumbRatio: number,
      e: React.PointerEvent<HTMLDivElement>,
    ) => {
      e.stopPropagation();
      e.preventDefault();
      const track = e.currentTarget.parentElement;
      if (!track) return;
      const trackScreenH = track.getBoundingClientRect().height;
      const trackWorldH = trackScreenH / scale;
      const thumbWorldH = Math.max(24, trackWorldH * thumbRatio);
      const trackTravelPx = Math.max(1, trackWorldH - thumbWorldH);
      const cap = meta.windowSize ?? TRUNK_LANE_WINDOW_SIZE;
      const maxOffset = Math.max(0, meta.filteredTotal - cap);
      laneScrollDragRef.current = {
        layer,
        startY: e.clientY,
        startOffset: meta.start,
        maxOffset,
        trackTravelPx,
      };
      setDraggingLaneScroll(layer);
    },
    [scale],
  );

  useEffect(() => {
    if (!unifiedModules) return;
    setExpandedModuleIds(new Set(unifiedModules.initialExpandedIds ?? []));
    setCustomPositions({});
  }, [unifiedModules?.initialExpandedIds?.join('|'), unifiedModules?.modules.length]);

  const toggleModuleExpand = useCallback((id: string, e: React.MouseEvent) => {
    e.stopPropagation();
    e.preventDefault();
    setExpandedModuleIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  const toggleNodeExpand = useCallback((id: string, e: React.MouseEvent) => {
    e.stopPropagation();
    e.preventDefault();
    setExpandedNodeIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  // ══════════════════════════════════════════════════════════
  // ★★★ v31：**框内箭头** —— 量方法行的坐标
  // ══════════════════════════════════════════════════════════
  //
  // ★ 目标：在类框**内部**画「主线 + 折返箭头」，
  //   从「list」那一行指到「loadRatioMap」那一行。
  //
  // ★ 为什么要量坐标：
  //   方法行是 flex 纵向排列，**渲染前不知道每行在哪**。
  //   唯一可靠的办法是渲染后读 `offsetTop`。
  //
  // ★ key 的设计：
  //   `${nodeId}::${methodName}` —— 因为 selfRefs 里记的是**方法名**，
  //   不是方法 id，所以要用方法名去对上号。
  //
  // ★ 用 `useState` 而不是 `useRef`：
  //   量完之后必须**触发重渲染**才能把箭头画出来。
  //   （`useRef` 改了不会重渲染，箭头就永远不出现。）
  const [rowTops, setRowTops] = useState<Record<string, number>>({});

  // ══════════════════════════════════════════════════════════
  // ★★★ 选区清理 —— 防止拖拽/双击留下文字高亮
  // ══════════════════════════════════════════════════════════
  //
  // CSS 的 `user-select: none` 只能防住「**新**产生的选中」，
  // 防不住**已经存在**的选区 ——
  // 用户在别处（正文/表格）选了字，再拖到画布上，
  // 会看到那一片蓝色高亮块跟着鼠标跑（选区跨到了画布里）。
  //
  // 所以在每次按下 / 拖拽 / 双击时主动清掉选区。
  const clearSelection = useCallback(() => {
    const sel = window.getSelection();
    if (!sel) return;
    // ★ removeAllRanges 只清「范围」，还要把 type 复位，
    //   否则某些浏览器里选区还处于「活动」状态。
    if (sel.rangeCount > 0) sel.removeAllRanges();
    sel.empty?.();
  }, []);

  // ── 布局（同中心同方向同模式下锁定主干跨度基准，避免滚动虚拟泳道时三层主干上下漂移）──
  const trunkSpanRef = useRef<{
    focusId?: string | null;
    direction: CanvasDirection;
    nodeMode?: CanvasNodeMode;
    span: number;
  }>({
    focusId,
    direction,
    nodeMode,
    span: 0,
  });
  const unifiedLayout = useMemo(() => {
    if (!unifiedModules) return null;
    const laid = layoutUnifiedModules(
      unifiedModules.modules,
      unifiedModules.edges,
      expandedModuleIds,
      customPositions,
    );
    const visEdges = resolveVisibleUnifiedEdges(
      unifiedModules.modules,
      unifiedModules.edges,
      expandedModuleIds,
      laid.boxesById,
    );
    return { ...laid, visibleEdges: visEdges };
  }, [unifiedModules, expandedModuleIds, customPositions]);

  const contractLayers = useMemo(() => {
    const attached = new Set(edges.filter(e => e.kind === 'implements').map(e => e.to));
    return new Set(nodes.filter(n => attached.has(n.id) && n.unitKind === 'contract').map(n => n.layer));
  }, [nodes, edges]);

  const swimlaneView = useMemo(() => {
    if (unifiedModules) return null;
    return sliceTrunkSwimlanes({
      nodes: nodes.map((n) => ({ ...n, focus: n.id === focusId })),
      edges,
      mounts: mounts ?? [],
      focusId: focusId ?? undefined,
      laneOffsets,
    });
  }, [unifiedModules, nodes, edges, mounts, focusId, laneOffsets]);

  const laneMetaMap = swimlaneView?.laneMeta ?? {};

  const data = useMemo(() => {
    if (unifiedLayout) {
      const routableNodes: CanvasNode[] = [];
      for (const m of unifiedLayout.modules) {
        if (!m.expanded) {
          routableNodes.push({
            id: m.id,
            label: m.module.title,
            layer: 'function',
            kind: 'unit',
            x: m.x,
            y: m.y,
            w: m.w,
            h: m.h,
          });
        } else {
          for (const ch of m.children) {
            routableNodes.push({
              id: ch.id,
              label: ch.item.label,
              layer: 'entry',
              kind: 'unit',
              x: ch.x,
              y: ch.y,
              w: ch.w,
              h: ch.h,
            });
          }
        }
      }
      const mappedEdges: CanvasEdge[] = unifiedLayout.visibleEdges.map((e) => ({
        from: e.fromId,
        to: e.toId,
        kind: e.kind === 'shared-table' ? 'data' : 'code',
        label: e.label,
      }));
      return { nodes: routableNodes, edges: mappedEdges, lanes: [] };
    }
    if (
      trunkSpanRef.current.focusId !== focusId ||
      trunkSpanRef.current.direction !== direction ||
      trunkSpanRef.current.nodeMode !== nodeMode
    ) {
      trunkSpanRef.current = { focusId, direction, nodeMode, span: 0 };
    }
    const sliced = swimlaneView ?? {
      nodes: nodes.map((n) => ({ ...n, focus: n.id === focusId })),
      edges,
      mounts: mounts ?? [],
      laneMeta: {} as Record<string, TrunkLaneWindowMeta>,
    };
    const virtualizedLayers = new Set<string>(
      Object.values(sliced.laneMeta)
        .filter((m) => m.virtualized)
        .map((m) => m.layer),
    );
    const laid = layoutCanvas(
      sliced.nodes,
      sliced.edges,
      direction,
      sliced.mounts,
      {
        minTrunkSpan: trunkSpanRef.current.span,
        nodeMode,
        expandedNodeIds,
        virtualizedLayers,
        contractLayers,
        laneDrags,
        activeDragLayer: draggingLane,
      },
    );
    let maxTrunkBottom = 0;
    let minTrunkTop = Infinity;
    for (const n of laid.nodes) {
      if (n.layer === 'entry' || n.layer === 'function' || n.layer === 'foundation') {
        const dragDy = direction === 'horizontal' ? (laneDrags[n.layer]?.dy ?? 0) : 0;
        const pos = (direction === 'horizontal' ? n.y - dragDy : n.x);
        minTrunkTop = Math.min(minTrunkTop, pos);
        maxTrunkBottom = Math.max(
          maxTrunkBottom,
          pos + (direction === 'horizontal' ? n.h : n.w),
        );
      }
    }
    if (Number.isFinite(minTrunkTop) && maxTrunkBottom > minTrunkTop) {
      trunkSpanRef.current.span = Math.max(
        trunkSpanRef.current.span,
        maxTrunkBottom - minTrunkTop,
      );
    }
    return laid;
  }, [unifiedLayout, swimlaneView, nodes, edges, direction, focusId, mounts, nodeMode, expandedNodeIds, laneDrags, draggingLane, contractLayers]);

  const nodeDisplayLabels = useMemo(() => resolveCanvasNodeLabels(data.nodes), [data.nodes]);

  // ══════════════════════════════════════════════════════════
  // ★★★ 三级作用域正交路由（L1 泳道内 + L2 聚合总线 + libavoid + Stage 4 防重叠）★★★
  // ══════════════════════════════════════════════════════════
  const { skipHeavyRouting, selectedEdge, highlightedNodeIds, renderEdges, umlKinds } = useCanvasEdgeRouting({
    data,
    direction,
    rowTops,
    draggingLane,
    selectedNodeId,
    selectedEdgeKey,
    hoveredEdgeKey,
    externalHighlightIds, externalEdges,
  });

  // ══════════════════════════════════════════════════════════
  // ★★★ v31：**框内箭头** —— 量方法行坐标 ★★★
  // ══════════════════════════════════════════════════════════
  //
  // ★ 为什么要单独量：
  //   方法行是 flex 纵向排列，渲染前不知道每行 y 在哪。
  //   唯一可靠的办法是渲染后读 `offsetTop`。
  //
  // ★ 为什么用 `useEffect` + DOM 查询，而不是 ref 回调：
  //   ref 回调在**每次渲染**都会跑（解绑+绑定），
  //   在里面 setState 会造成「渲染→量→setState→渲染」的循环。
  //   useEffect 只在依赖变化后跑一次，稳。
  //
  // ★ `rowSig` 是「有哪些节点、每个几个方法」的指纹 ——
  //   指纹变了 = 布局变了 = 要重量。
  const rowSig = useMemo(
    () => data.nodes.map((n) => `${n.id}:${n.methods?.length ?? 0}`).join('|'),
    [data.nodes],
  );

  const measureRowTops = useCallback(() => {
    const stage = canvasRef.current?.querySelector('.rc-stage');
    if (!stage) return;
    const next: Record<string, number> = {};
    for (const nodeEl of Array.from(stage.querySelectorAll('.rc-node'))) {
      const nodeId = nodeEl.getAttribute('data-node-id');
      if (!nodeId) continue;
      for (const rowEl of Array.from(nodeEl.querySelectorAll('.rc-method[data-method-name]'))) {
        const name = rowEl.getAttribute('data-method-name');
        if (!name) continue;
        const el = rowEl as HTMLElement;
        const containerEl = el.closest('.rc-node-methods') as HTMLElement | null;
        if (containerEl && containerEl.clientHeight > 0) {
          const containerTop = containerEl.offsetTop;
          const containerH = containerEl.clientHeight;
          const scrollTop = containerEl.scrollTop;
          const rawTop = containerTop + (el.offsetTop - scrollTop);
          const minTop = containerTop;
          const maxTop = Math.max(containerTop, containerTop + containerH - el.offsetHeight);
          next[`${nodeId}::${name}`] = Math.min(Math.max(rawTop, minTop), maxTop);
        } else {
          next[`${nodeId}::${name}`] = el.offsetTop;
        }
      }
    }
    setRowTops(next);
  }, []);

  const scrollMeasureRafRef = useRef<number | null>(null);
  const scheduleMeasureRowTops = useCallback(() => {
    if (scrollMeasureRafRef.current !== null) return;
    scrollMeasureRafRef.current = requestAnimationFrame(() => {
      scrollMeasureRafRef.current = null;
      measureRowTops();
    });
  }, [measureRowTops]);

  useEffect(() => {
    if (skipHeavyRouting) return;
    const raf = requestAnimationFrame(measureRowTops);
    return () => cancelAnimationFrame(raf);
  }, [rowSig, data, measureRowTops, skipHeavyRouting]);

  /** 内容尺寸 —— 用来算缩放范围和空白区 */
  const bounds = useMemo(() => {
    let maxX = 0;
    let maxY = 0;
    // ★ v28：数据体挂到主干**上方**，y 可能是负的 ——
    //   所以这里也要跟踪**最小值**，否则画布会把它裁掉。
    let minX = 0;
    let minY = 0;
    for (const n of data.nodes) {
      maxX = Math.max(maxX, n.x + n.w);
      maxY = Math.max(maxY, n.y + n.h);
      minX = Math.min(minX, n.x);
      minY = Math.min(minY, n.y);
    }
    for (const lane of data.lanes ?? []) {
      maxX = Math.max(maxX, lane.x + lane.w);
      maxY = Math.max(maxY, lane.y + lane.h);
      minX = Math.min(minX, lane.x);
      minY = Math.min(minY, lane.y);
    }
    return {
      w: maxX - minX + 60,
      h: maxY - minY + 60,
      // ★ 内容左上角相对原点的偏移 —— 渲染时要把负坐标平移进来
      minX,
      minY,
    };
  }, [data]);

  // ── 缩放（以光标为锚点）──
  const zoomAt = useCallback((factor: number, clientX?: number, clientY?: number) => {
    setScale((prev) => {
      const next = Math.min(2.5, Math.max(0.25, prev * factor));
      if (next === prev) return prev;
      // ★ 以光标为锚点 —— 内容在光标下保持不动
      if (clientX !== undefined && clientY !== undefined) {
        // ★ 用 ref 而不是 document.querySelector ——
        //   页面上可能有多个画布时，querySelector 会拿到**第一个**，
        //   缩放锚点就算到别的画布上去了。
        const rect = canvasRef.current?.getBoundingClientRect();
        if (rect) {
          const px = clientX - rect.left;
          const py = clientY - rect.top;
          setOffset((o) => ({
            x: px - ((px - o.x) * next) / prev,
            y: py - ((py - o.y) * next) / prev,
          }));
        }
      }
      return next;
    });
  }, []);

  // ══════════════════════════════════════════════════════════
  // ★★★ 滚轮缩放 —— **必须用非被动（non-passive）原生监听**
  // ══════════════════════════════════════════════════════════
  //
  // ★★★ 踩过的坑 ★★★
  //
  //   React 的 `onWheel` 是**被动监听**（passive: true）——
  //   浏览器在 wheel 事件上默认 passive，因为「等事件跑完再滚动」
  //   能保证滚动流畅（touch 场景需要）。
  //
  //   后果：在 `onWheel` 里调 `e.preventDefault()` **不生效**，
  //   浏览器照样滚页面 —— 于是「滚轮缩放画布」变成了
  //   「缩放画布 + 整个页面上/下滚」★★★
  //
  //   ★ 唯一可靠的做法：`addEventListener(..., { passive: false })`
  //     明确声明「我要自己处理滚动」，preventDefault 才有效。
  //
  //   ★ 顺带解决：**滚轮在画布上一律缩放**，不再要求按 Ctrl ——
  //     否则用户滚一下，画布缩放没反应、页面却滚走了，非常困惑。
  //     （Ctrl+滚轮 依然是缩放，行为一致。）
  const wheelRef = useRef<{
    zoom: (factor: number, x: number, y: number) => void;
    handleLaneWheel: (clientX: number, clientY: number, deltaY: number) => boolean;
    selectedNodeId: string | null;
  } | null>(null);

  useEffect(() => {
    const el = canvasRef.current;
    if (!el) return;

    const onWheelNative = (e: WheelEvent): void => {
      const handler = wheelRef.current;
      if (!handler) return;

      // 1. 仅当已点击选中该节点且鼠标位于其可滚动方法/字段容器内时，才放行滚动节点内部列表
      const methodsBox = (e.target as HTMLElement | null)?.closest('.rc-node-methods') as HTMLElement | null;
      if (methodsBox && methodsBox.scrollHeight > methodsBox.clientHeight + 1) {
        const nodeEl = methodsBox.closest('.rc-node') as HTMLElement | null;
        const nodeId = nodeEl?.getAttribute('data-node-id');
        if (nodeId && handler.selectedNodeId === nodeId) {
          return;
        }
      }

      // ★ deltaMode 归一化 —— Firefox 的 deltaMode=1（行）要换算成像素
      const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? 100 : 1;
      const delta = e.deltaY * unit;
      if (delta === 0) return;

      // 2. 在泳道图内，固定为上下滚动泳道图（拦截缩放，不误缩放画布）
      if (handler.handleLaneWheel(e.clientX, e.clientY, delta)) {
        e.preventDefault();
        return;
      }

      // 3. 在泳道图外，固定为缩放画布
      e.preventDefault();
      handler.zoom(delta < 0 ? 1.12 : 0.89, e.clientX, e.clientY);
    };

    el.addEventListener('wheel', onWheelNative, { passive: false });
    return () => el.removeEventListener('wheel', onWheelNative);
  }, []);

  // ★ 把 zoomAt、selectedNodeId 与泳道滚轮处理器挂到 ref 上 —— 让原生监听能拿到最新闭包
  useEffect(() => {
    wheelRef.current = {
      zoom: zoomAt,
      selectedNodeId,
      handleLaneWheel: (clientX: number, clientY: number, deltaY: number): boolean => {
        const el = canvasRef.current;
        if (!el) return false;
        // 直接使用渲染后 DOM 的视觉边界（与 clientX/clientY 同坐标系，免疫 body zoom:0.8 与 stage 缩放偏移误差）
        const laneEls = el.querySelectorAll<HTMLElement>('.rc-lane-slot[data-lane-layer]');
        for (const laneEl of Array.from(laneEls)) {
          const lr = laneEl.getBoundingClientRect();
          if (
            clientX >= lr.left &&
            clientX <= lr.right &&
            clientY >= lr.top &&
            clientY <= lr.bottom
          ) {
            const layer = laneEl.getAttribute('data-lane-layer');
            const meta = layer ? laneMetaMap[layer] : undefined;
            if (layer && meta?.virtualized) {
              const step = deltaY > 0 ? 1 : -1;
              const cap = meta.windowSize ?? TRUNK_LANE_WINDOW_SIZE;
              const maxStart = Math.max(0, meta.filteredTotal - cap);
              setLaneOffsets((prev) => {
                const cur = prev[layer] ?? 0;
                const nextVal = Math.max(0, Math.min(cur + step, maxStart));
                if (nextVal === cur) return prev;
                return { ...prev, [layer]: nextVal };
              });
            }
            // ★ 只要光标在泳道图视觉框内，一律拦截滚轮（固定为泳道滚动域，绝不意外缩放画布）
            return true;
          }
        }
        return false;
      },
    };
  }, [zoomAt, selectedNodeId, laneMetaMap]);

  // ── 拖拽平移 / 模块位置拖拽 ──
  const onPointerMove = useCallback(
    (e: React.PointerEvent) => {
      if (moduleDragRef.current) {
        const m = moduleDragRef.current;
        const dx = (e.clientX - m.startX) / scale;
        const dy = (e.clientY - m.startY) / scale;
        setCustomPositions((prev) => ({
          ...prev,
          [m.id]: {
            x: Math.max(12, Math.round(m.origX + dx)),
            y: Math.max(12, Math.round(m.origY + dy)),
          },
        }));
        return;
      }
      const d = dragRef.current;
      if (!d) return;
      setOffset({ x: d.ox + (e.clientX - d.x), y: d.oy + (e.clientY - d.y) });
    },
    [scale],
  );

  const onPointerUp = useCallback(
    (e: React.PointerEvent) => {
      if (moduleDragRef.current) {
        moduleDragRef.current = null;
        setDragging(false);
        try {
          (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
        } catch {
          /* ignore */
        }
        return;
      }
      const d = dragRef.current;
      dragRef.current = null;
      setDragging(false);
      try {
        (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
      } catch {
        /* ignore */
      }
      // ★ 仅在原地单击空白（位移 < 4px）时清除高亮，拖动画布松手时不误消
      if (d && Math.hypot(e.clientX - d.x, e.clientY - d.y) < 4) {
        setSelectedNodeId(null);
        setSelectedEdgeKey(null);
        onHighlight?.(null);
      }
    },
    [onHighlight],
  );

  const anchoredFocusRef = useRef<string | null | undefined>(memory?.viewport ? focusId : undefined);
  useEffect(() => {
    if (memory && data.nodes.length) memory.viewport = { scale, ...offset };
  }, [memory, scale, offset, data.nodes.length]);
  useEffect(() => {
    if (!data.nodes.length) return;
    if (anchoredFocusRef.current === focusId) return;
    anchoredFocusRef.current = focusId;
    // 切换画布中心时复原缩放为 100%，并回到左上初始视角
    setScale(1);
    setOffset({
      x: -bounds.minX + 16,
      y: -bounds.minY + 16,
    });
  }, [focusId, data.nodes.length, bounds.minX, bounds.minY]);

  // ── 适配窗口 ──
  const fit = useCallback(() => {
    const el = canvasRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const sx = (rect.width - 40) / bounds.w;
    const sy = (rect.height - 40) / bounds.h;
    const s = Math.min(sx, sy);
    const nextScale = Math.min(2.5, Math.max(0.25, s));
    setScale(nextScale);
    setOffset({
      x: (rect.width - bounds.w * nextScale) / 2 - bounds.minX * nextScale,
      y: (rect.height - bounds.h * nextScale) / 2 - bounds.minY * nextScale,
    });
  }, [bounds]);

  // ── 单击 / 双击 ──
  //
  // ★★ 这里有个坑：`dblclick` 触发**之后**，`click` 还会再触发一次。
  //   如果单击立即执行，双击就变成「高亮 + 展开」两次动作。
  //
  //   所以：单击**延迟**一个短窗口，等一下看有没有等到双击。
  //   窗口取 220ms —— 略短于系统默认的双击间隔（500ms），
  //   手感上察觉不到延迟，但能可靠地区分单击和双击。
  const clickTimer = useRef<number | null>(null);

  const clearClickTimer = useCallback(() => {
    if (clickTimer.current !== null) {
      window.clearTimeout(clickTimer.current);
      clickTimer.current = null;
    }
  }, []);

  /** 单击节点 —— 高亮该节点 */
  const onNodeClick = useCallback(
    (id: string) => {
      clearClickTimer();
      clickTimer.current = window.setTimeout(() => {
        clickTimer.current = null;
        setSelectedEdgeKey(null);
        const next = selectedNodeId === id ? null : id;
        setSelectedNodeId(next);
        onHighlight?.(next);
      }, 220);
    },
    [clearClickTimer, onHighlight, selectedNodeId],
  );

  const scrollNodeMethodIntoView = useCallback(
    (nodeId: string, methodNames: string[]) => {
      if (!methodNames.length) return;
      const stage = canvasRef.current?.querySelector('.rc-stage');
      if (!stage) return;
      const nodeEl = Array.from(stage.querySelectorAll('.rc-node')).find(
        (el) => el.getAttribute('data-node-id') === nodeId,
      );
      if (!nodeEl) return;
      for (const name of methodNames) {
        const clean = name.replace(/\(\)$/, '').trim();
        const rowEl = Array.from(nodeEl.querySelectorAll('.rc-method[data-method-name]')).find(
          (el) => el.getAttribute('data-method-name') === clean,
        ) as HTMLElement | undefined;
        if (!rowEl) continue;
        const containerEl = rowEl.closest('.rc-node-methods') as HTMLElement | null;
        if (!containerEl || containerEl.scrollHeight <= containerEl.clientHeight + 1) break;
        const rowTop = rowEl.offsetTop;
        const rowBottom = rowTop + rowEl.offsetHeight;
        const viewTop = containerEl.scrollTop;
        const viewBottom = viewTop + containerEl.clientHeight;
        if (rowTop < viewTop || rowBottom > viewBottom) {
          containerEl.scrollTop = Math.max(0, rowTop - containerEl.clientHeight / 2 + rowEl.offsetHeight / 2);
          scheduleMeasureRowTops();
        }
        break;
      }
    },
    [scheduleMeasureRowTops],
  );

  /** 单击连线 —— 高亮该线及其连接的两个节点，并自动滚动不可见方法入视野 */
  const onEdgeClick = useCallback(
    (key: string, edge?: CanvasEdge) => {
      clearSelection();
      clearClickTimer();
      setSelectedNodeId(null);
      setSelectedEdgeKey((prev) => (prev === key ? null : key));
      onHighlight?.(null);
      if (edge) {
        const names = [edge.label, ...(edge.labels ?? [])].filter((v): v is string => Boolean(v));
        if (names.length) {
          scrollNodeMethodIntoView(edge.from, names);
          scrollNodeMethodIntoView(edge.to, names);
        }
      }
    },
    [clearSelection, clearClickTimer, onHighlight, scrollNodeMethodIntoView],
  );

  /** 双击 —— 让左边的树展开定位 */
  const onNodeDoubleClick = useCallback(
    (id: string, e?: React.MouseEvent) => {
      // ★ 双击前清选区 —— 浏览器默认会选中被双击的那个词
      clearSelection();
      e?.preventDefault();
      clearClickTimer();
      // ★ 双击时把高亮也落到这个节点上 —— 用户已经明确「我在看这个」
      setSelectedEdgeKey(null);
      setSelectedNodeId(id);
      onHighlight?.(id);
      onRevealInTree?.(id);
    },
    [clearClickTimer, onHighlight, onRevealInTree, clearSelection],
  );

  /** ★★★ v11：双击**方法行** —— 定位到树里的那一个方法 */
  const onMethodDoubleClick = useCallback(
    (nodeId: string, methodId: string, e: React.MouseEvent) => {
      // ★ 关键：`stopPropagation` —— 否则会冒泡到节点的双击处理，
      //   结果「定位到方法」和「定位到文件」同时触发，
      //   树会跳到文件那一行（方法定位被覆盖）❌
      e.stopPropagation();
      e.preventDefault();
      clearSelection();
      clearClickTimer();
      setSelectedEdgeKey(null);
      setSelectedNodeId(nodeId);
      onHighlight?.(nodeId);
      // ★ 方法 id 形如 `<unitId>#<methodName>` —— 树里也是这个 id
      onRevealInTree?.(methodId);
    },
    [clearClickTimer, onHighlight, onRevealInTree, clearSelection],
  );

  // ★ 卸载时清掉定时器 —— 否则会对已卸载的组件 setState
  useEffect(() => clearClickTimer, [clearClickTimer]);

  /** 点空白处 —— 取消高亮 */
  const onCanvasPointerDown = useCallback(
    (e: React.PointerEvent) => {
      // ★ 拖拽/点击前先清掉可能存在的选区
      clearSelection();
      // ★ 点节点、连线热区、泳道标题栏或泳道滚动条时不触发画布拖拽平移
      if ((e.target as HTMLElement).closest('.rc-node, .rc-edge-hit, .rc-lane-head, .rc-lane-scrollbar, .umc-mod, .umc-chain')) return;
      dragRef.current = { x: e.clientX, y: e.clientY, ox: offset.x, oy: offset.y };
      setDragging(true);
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    },
    [offset, clearSelection],
  );

  // ══════════════════════════════════════════════════════════
  // ★★★ 原生事件拦截 —— 彻底断掉「选中文字 → 触发搜索」
  // ══════════════════════════════════════════════════════════
  //
  // 为什么要单独拦这些：
  //
  //   1. `dblclick` —— 浏览器**先选中单词**，再派发 dblclick 事件。
  //      所以只在 onDoubleClick 里 preventDefault 是**拦不住**选词的，
  //      必须在更早的 `mousedown` 阶段就拦。
  //
  //   2. `dragstart` —— 拖拽节点文字会触发 HTML5 拖放，
  //      浏览器会显示「拖拽幽灵图」，并且某些环境会把它当搜索/分享操作。
  //
  //   3. `selectstart` —— 兜底：即便 CSS 没生效（比如浏览器差异），
  //      也在选区开始的瞬间掐断。
  //
  //   4. `contextmenu` —— 右键时不弹系统菜单，避免打断操作。
  const onNativeMouseDown = useCallback(
    (e: React.MouseEvent) => {
      // ★ 只拦画布内的，工具栏的按钮照常工作
      clearSelection();
      // ★ 阻止默认的文本选择 / 拖放启动
      e.preventDefault();
    },
    [clearSelection],
  );

  const onNativeDragStart = useCallback((e: React.DragEvent) => {
    e.preventDefault();
  }, []);

  const onNativeDoubleClick = useCallback((e: React.MouseEvent) => {
    // ★ 双击时再次清选区 —— 兜住某些浏览器的延迟选词
    clearSelection();
    e.preventDefault();
  }, [clearSelection]);

  // ══════════════════════════════════════════════════════════
  // ★ 原生 `selectstart` 监听 —— CSS 之外的兜底
  // ══════════════════════════════════════════════════════════
  //
  // React 的类型定义里**没有** `onSelectStart`（它是非标准 DOM 事件），
  // 所以只能用 `addEventListener` 挂原生监听。
  //
  // 作用：在选区**刚开始**的那一瞬就掐断 ——
  // 这是最后一道保险，万一某个浏览器没认 `user-select: none`，
  // 也不会出现「选中文字 → 触发搜索」。
  useEffect(() => {
    const el = canvasRef.current;
    if (!el) return;
    const onSelectStart = (e: Event) => {
      e.preventDefault();
    };
    el.addEventListener('selectstart', onSelectStart);
    return () => el.removeEventListener('selectstart', onSelectStart);
  }, []);

  return (
    <div className="rc-wrap">
      {/* ══════════════════════════════════════════════════════════
          工具栏 —— 缩放 + 方向 + （深度）
          ══════════════════════════════════════════════════════════ */}
      <CanvasToolbar
        scale={scale}
        direction={direction}
        onZoomAt={(factor) => zoomAt(factor)}
        onFit={fit}
        onDirectionChange={onDirectionChange}
        hasLaneDrags={Object.keys(laneDrags).length > 0}
        onResetLaneDrags={() => setLaneDrags({})}
        unifiedModules={unifiedModules}
        expandedModuleIds={expandedModuleIds}
        onExpandAllModules={() =>
          unifiedModules && setExpandedModuleIds(new Set(unifiedModules.modules.map((m) => m.id)))
        }
        onCollapseAllModules={() => {
          setExpandedModuleIds(new Set());
          setCustomPositions({});
        }}
        toolbarExtra={toolbarExtra}
      />

      <CanvasMarkerDefs />

      {/* ══════════════════════════════════════════════════════════
          画布
          ══════════════════════════════════════════════════════════ */}
      <div
        ref={canvasRef}
        className={`rc-canvas ${dragging ? 'dragging' : ''}`}
        onPointerDown={onCanvasPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        // ★ 拦截原生行为 —— 防止选中文字 / 触发浏览器搜索
        onMouseDown={onNativeMouseDown}
        onDragStart={onNativeDragStart}
        onDoubleClick={onNativeDoubleClick}
      >
        <div
          className="rc-stage"
          style={{
            // ★ 主干世界坐标锚定：不再减去动态 bounds.minX/minY，切换显示范围时主干不位移
            transform: `translate(${offset.x}px, ${offset.y}px) scale(${scale})`,
          }}
        >
          <CanvasLaneLayer
            lanes={data.lanes ?? []}
            laneMetaMap={laneMetaMap}
            direction={direction}
            draggingLane={draggingLane}
            draggingLaneScroll={draggingLaneScroll}
            onLaneHeadPointerDown={onLaneHeadPointerDown}
            onLaneTrackPointerDown={onLaneTrackPointerDown}
            onLaneThumbPointerDown={onLaneThumbPointerDown}
          />
          <CanvasEdgeLayer
            bounds={bounds}
            renderEdges={renderEdges}
            onClearSelection={clearSelection}
            onHoverEdge={setHoveredEdgeKey}
            onEdgeClick={onEdgeClick}
          />

          {/* ── 节点 ──
              ★ 单击节点高亮自身，单击连线高亮两端关联节点；双击让左树展开定位或下钻 —— 都不换中心 */}
          {unifiedLayout
            ? unifiedLayout.modules.map((m) => {
                const isSel = highlightedNodeIds.has(m.id);
                const isDim = Boolean(
                  (selectedEdge ||
                    selectedNodeId ||
                    (!selectedNodeId && externalHighlightIds?.length)) &&
                    !isSel &&
                    !m.children.some((ch) => highlightedNodeIds.has(ch.id)),
                );
                return (
                  <div
                    key={m.id}
                    className={`umc-mod ${m.expanded ? 'is-expanded' : 'is-collapsed'} ${
                      isSel ? 'is-selected' : ''
                    } ${isDim ? 'is-dimmed' : ''}`}
                    style={{ left: m.x, top: m.y, width: m.w, height: m.h }}
                    onClick={(ev) => {
                      ev.stopPropagation();
                      onNodeClick(m.id);
                    }}
                    onDoubleClick={(ev) => {
                      ev.stopPropagation();
                      clearSelection();
                      unifiedModules?.onOpenModule?.(m.id);
                    }}
                    title="单击聚焦并查看模块详情 · 双击进入模块功能链路"
                  >
                    <div
                      className="umc-mod-head"
                      onPointerDown={(ev) => {
                        if (ev.button !== 0 || (ev.target as HTMLElement).closest('button')) return;
                        ev.stopPropagation();
                        clearSelection();
                        moduleDragRef.current = {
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
                        onClick={(ev) => toggleModuleExpand(m.id, ev)}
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
                          const cHi = highlightedNodeIds.has(ch.id);
                          const cDim = Boolean(
                            (selectedEdge ||
                              selectedNodeId ||
                              (!selectedNodeId && externalHighlightIds?.length)) &&
                              !cHi &&
                              !isSel,
                          );
                          const fc = ch.item;
                          return (
                            <div
                              key={fc.id}
                              className={`umc-chain ${cHi ? 'is-selected' : ''} ${
                                cDim ? 'is-dimmed' : ''
                              }`}
                              style={{
                                left: ch.x - m.x,
                                top: ch.y - m.y,
                                width: ch.w,
                                height: ch.h,
                              }}
                              onClick={(ev) => {
                                ev.stopPropagation();
                                onNodeClick(fc.id);
                              }}
                              onDoubleClick={(ev) => {
                                ev.stopPropagation();
                                clearSelection();
                                unifiedModules?.onOpenChain(fc.chain);
                              }}
                              title="单击高亮关联 · 双击进入完整功能链路视图"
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
                                    <span className="umc-layer-tag func">核心</span>
                                    <span className="umc-row-val">{fc.functionText}</span>
                                  </div>
                                )}
                                {fc.foundationText && (
                                  <div className="umc-chain-row">
                                    <span className="umc-layer-tag found">出口</span>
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
              })
            : data.nodes.map((n) => {
            const isHi = highlightedNodeIds.has(n.id);
            const isDim = Boolean(
              (selectedEdge || (!selectedNodeId && externalHighlightIds?.length)) && !isHi,
            );
            const baseMode = nodeMode === 'compact' ? 'standard' : nodeMode;
            const effectiveMode = resolveEffectiveNodeMode(nodeMode, n.id, expandedNodeIds);
            const isNodeFull = effectiveMode === 'full';
            const isDataNode = n.layer === 'data';
            const methodPart = partitionNodeMethods(n, isNodeFull);
            const shownFunctional =
              effectiveMode === 'minimal' || isDataNode ? [] : methodPart.shownFunctional;
            const shownHelpers =
              effectiveMode === 'minimal' || isDataNode ? [] : methodPart.shownHelpers;
            const { allHelpers, hiddenCount, canExpand } = methodPart;
            const totalMethodCount = methodPart.allFunctional.length + allHelpers.length;

            const rawFields = isDataNode ? (n.fields ?? []) : [];
            const allFields = effectiveMode === 'minimal' ? [] : rawFields;

            const showExpandBtn = isDataNode
              ? baseMode === 'minimal' && rawFields.length > 0
              : baseMode === 'minimal'
                ? totalMethodCount > 0
                : canExpand;
            const expandBtnCount = isDataNode
              ? isNodeFull
                ? `${rawFields.length}`
                : `+${rawFields.length}`
              : isNodeFull
                ? `${totalMethodCount}`
                : baseMode === 'minimal'
                  ? `+${totalMethodCount}`
                  : `+${hiddenCount || allHelpers.length}`;
            const expandBtnTitle = isDataNode
              ? isNodeFull
                ? '收起字段列表'
                : `展开全部 ${rawFields.length} 个字段`
              : isNodeFull
                ? baseMode === 'minimal'
                  ? '收起为仅类名'
                  : '收起辅助方法与非链路方法'
                : allHelpers.length > 0
                  ? `展开全部方法（含 ${allHelpers.length} 个辅助方法）`
                  : `展开全部 ${totalMethodCount} 个方法`;

            const allSelfRefs = effectiveMode === 'minimal' ? [] : (n.selfRefs ?? []);
            const shownSelfRefs = allSelfRefs.slice(0, MAX_SELFREFS);
            const hiddenSelfRefs = allSelfRefs.length - shownSelfRefs.length;

            const displayLabel = nodeDisplayLabels.get(n.id) ?? n.label;
            const kindBadge = n.unitKind === 'contract' ? undefined : unitKindLabel(n.unitKind);
            const tooltipLines = [
              kindBadge
                ? `${n.label !== displayLabel ? n.label : displayLabel} [${kindBadge}]`
                : (n.label !== displayLabel ? n.label : displayLabel),
              ...(n.sub ? [n.sub] : []),
              '（单击高亮，双击在左侧树中定位）',
            ];

            return (
              <div
                key={n.id}
                data-node-id={n.id}
                className={`rc-node${n.unitKind === 'contract' ? ' rc-contract' : ''} rc-layer-${n.layer} ${n.kind} ${n.focus ? 'focus' : ''} ${
                  isNodeFull ? 'is-full' : 'is-compact'
                } ${isHi ? 'highlight' : ''}${isDim ? ' is-dimmed' : ''}`}
                style={{ left: n.x, top: n.y, width: n.w, height: n.h }}
                onClick={() => onNodeClick(n.id)}
                onDoubleClick={(e) => onNodeDoubleClick(n.id, e)}
                title={tooltipLines.join('\n')}
              >
                {shownSelfRefs.length > 0 && (
                  <svg className="rc-selfref-svg" width="100%" height="100%">
                    {shownSelfRefs.map((r, i) => {
                      const geo = selfRefGeometry(r, rowTops, n.id);
                      if (!geo) return null;
                      return (
                        <g key={i} className="rc-selfref">
                          <path d={geo.d} className="rc-selfref-path" />
                          <circle cx={geo.tipX} cy={geo.tipY} r={2} className="rc-selfref-tip" />
                        </g>
                      );
                    })}
                  </svg>
                )}

                {n.unitKind === 'contract' && <div className="rc-interface-stereotype">«interface»</div>}
                <div className="rc-node-head">
                  <span className="rc-node-role-dot" aria-hidden="true" />
                  <span className="rc-node-label">{displayLabel}</span>
                  {kindBadge && (
                    <span className={`rc-node-kind-badge kind-${n.unitKind}`}>
                      {kindBadge}
                    </span>
                  )}
                  {showExpandBtn && (
                    <button
                      type="button"
                      className="rc-node-expand-btn"
                      onClick={(e) => toggleNodeExpand(n.id, e)}
                      onDoubleClick={(e) => e.stopPropagation()}
                      title={expandBtnTitle}
                      aria-label={isNodeFull ? '收起节点内容' : '展开节点内容'}
                    >
                      <span className="rc-node-method-count">{expandBtnCount}</span>
                      <span>{isNodeFull ? '▴' : '▾'}</span>
                    </button>
                  )}
                </div>

                {shownFunctional.length > 0 && (
                  <div
                    className="rc-node-methods is-scrollable"
                    style={{ maxHeight: METHOD_CONTAINER_MAX_H }}
                    onScroll={scheduleMeasureRowTops}
                  >
                    {shownFunctional.map((m) => (
                      <div
                        key={m.id}
                        data-method-name={m.name}
                        className={`rc-method ${m.active ? 'rc-method-active' : 'rc-method-sibling'}${
                          m.helper ? ' rc-method-helper' : ''
                        }${methodHighlight(n.id, m.name, m.onChain)}${
                          m.selfRefTarget ? ' rc-method-selfref-target' : ''
                        }${m.parentCore ? ' rc-method-child' : ''}`}
                        onDoubleClick={(e) => onMethodDoubleClick(n.id, m.id, e)}
                        title={`${m.signature ?? `${m.name}()`}（双击在左侧树中定位）`}
                      >
                        {m.parentCore ? (
                          <span className="rc-method-branch" aria-hidden="true">
                            {m.isLastChild ? '└' : '├'}
                          </span>
                        ) : (
                          <span className="rc-method-dot" />
                        )}
                        <span className="rc-method-name">{m.name}()</span>
                        {m.params && (
                          <span className="rc-method-params">{m.params}</span>
                        )}
                      </div>
                    ))}
                    {hiddenSelfRefs > 0 && (
                      <div className="rc-method rc-method-more rc-selfref-more">
                        还有 {hiddenSelfRefs} 条类内调用…
                      </div>
                    )}
                  </div>
                )}

                {shownHelpers.length > 0 && (
                  <div className="rc-node-helper-section">
                    <div className="rc-node-section-title">辅助方法 ({shownHelpers.length})</div>
                    <div
                      className="rc-node-methods rc-node-helpers is-scrollable"
                      style={{ maxHeight: HELPER_CONTAINER_MAX_H }}
                      onScroll={scheduleMeasureRowTops}
                    >
                      {shownHelpers.map((m) => (
                        <div
                          key={m.id}
                          data-method-name={m.name}
                          className={`rc-method rc-method-sibling rc-method-helper${
                            m.active ? ' rc-method-active' : ''
                          }${methodHighlight(n.id, m.name, m.onChain)}${
                            m.selfRefTarget ? ' rc-method-selfref-target' : ''
                          }`}
                          onDoubleClick={(e) => onMethodDoubleClick(n.id, m.id, e)}
                          title={`${m.signature ?? `${m.name}()`}（辅助方法，双击在左侧树中定位）`}
                        >
                          <span className="rc-method-dot" />
                          <span className="rc-method-name">{m.name}()</span>
                          {m.params && (
                            <span className="rc-method-params">{m.params}</span>
                          )}
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                {/* 数据体字段容器：未达上限按实际条数自适应，超出滚轮滚动查看 */}
                {allFields.length > 0 && (
                  <div
                    className="rc-node-methods rc-node-fields is-scrollable"
                    style={{ maxHeight: FIELD_CONTAINER_MAX_H }}
                  >
                    {allFields.map((f) => (
                      <div
                        key={f.name}
                        className="rc-method rc-field"
                        title={f.comment ? `${f.name}: ${f.type} —— ${f.comment}` : `${f.name}: ${f.type}`}
                      >
                        <span className="rc-field-dot" />
                        <span className="rc-field-name">{f.name}</span>
                        <span className="rc-field-type">{f.type}</span>
                        {f.required && <span className="rc-field-req">✓</span>}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>

      <CanvasLegend umlKinds={umlKinds} />
    </div>
  );
}
