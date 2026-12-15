import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type React from 'react';

import {
  allocateChannels,
  routeOrthogonal,
  type EdgeRoute,
  type Obstacle,
} from './edgeRouting.js';
import {
  edgeKey,
  routeWithLibavoid,
  spreadEdgeLabels,
  type RoutedEdgeResult,
} from './libavoidRouting.js';
import type { FunctionalChain } from '../api/types.js';
import {
  layoutUnifiedModules,
  resolveVisibleUnifiedEdges,
  type UnifiedModuleNode,
  type UnifiedRawEdge,
} from './unifiedCanvasLayout.js';
import '../styles/unifiedCanvas.css';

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

/** 布局方向。 */
export type CanvasDirection = 'horizontal' | 'vertical';

/** 主干泳道（入口 / 功能 / 基础）虚拟列表单窗口最多显示的 Node 数量。 */
export const TRUNK_LANE_WINDOW_SIZE = 8;

const VIRTUAL_TRUNK_LAYERS = new Set(['entry', 'function', 'foundation']);

/** 挂载节点（数据体 / 支撑层 / 未分类）在横向走廊布局中的语义槽位。 */
export type MountSlotKey =
  | 'left-entry'
  | 'mid-ef'
  | 'mid-fb'
  | 'right-foundation'
  | 'below-function'
  | 'top-global';

const MOUNT_LAYER_ORDER: Record<string, number> = {
  data: 0,
  support: 1,
  unclassified: 2,
};

function isMountNodeLayer(layer: string): boolean {
  return layer === 'data' || layer === 'support' || layer === 'unclassified';
}

function normalizeTrunkLayer(layer: string | undefined): 'entry' | 'function' | 'foundation' | undefined {
  if (layer === 'entry' || layer === 'function' || layer === 'foundation') return layer;
  if (layer === 'table') return 'foundation';
  return undefined;
}

/**
 * 按关联的主干层范围将挂载节点（数据体 / 支撑层 / 未分类）分流到 6 个语义槽位：
 * - 仅入口层 -> left-entry（入口层左侧）
 * - 入口 + 功能 -> mid-ef（入口层与功能层中间）
 * - 功能 + 基础 -> mid-fb（功能层与基础层中间）
 * - 仅基础层 -> right-foundation（基础层右侧）
 * - 仅功能层 -> below-function（功能层正下方）
 * - 三层都关联 / 跨入口+基础 / 无主干关联 -> top-global（泳道上方全局区）
 */
export function classifyMountSlots<T extends Pick<CanvasNode, 'id' | 'layer'>>(
  nodes: ReadonlyArray<T>,
  edges: ReadonlyArray<Pick<CanvasEdge, 'from' | 'to'>>,
  mounts: ReadonlyArray<CanvasMount> = [],
): Map<string, MountSlotKey> {
  const nodeById = new Map(nodes.map((n) => [n.id, n]));
  const resolveNode = (rawId: string | undefined): T | undefined => {
    if (!rawId) return undefined;
    const direct = nodeById.get(rawId);
    if (direct) return direct;
    const hashIdx = rawId.indexOf('#');
    if (hashIdx > 0) return nodeById.get(rawId.slice(0, hashIdx));
    return undefined;
  };

  const touched = new Map<string, Set<'entry' | 'function' | 'foundation'>>();
  const ensure = (id: string) => {
    let s = touched.get(id);
    if (!s) {
      s = new Set();
      touched.set(id, s);
    }
    return s;
  };

  for (const n of nodes) {
    if (isMountNodeLayer(n.layer)) ensure(n.id);
  }

  for (const e of edges) {
    const a = resolveNode(e.from);
    const b = resolveNode(e.to);
    if (!a || !b) continue;
    if (isMountNodeLayer(a.layer)) {
      const tl = normalizeTrunkLayer(b.layer);
      if (tl) ensure(a.id).add(tl);
    }
    if (isMountNodeLayer(b.layer)) {
      const tl = normalizeTrunkLayer(a.layer);
      if (tl) ensure(b.id).add(tl);
    }
  }

  for (const m of mounts) {
    const unit = resolveNode(m.unitId);
    if (!unit || !isMountNodeLayer(unit.layer)) continue;
    const set = ensure(unit.id);
    for (const refId of [m.from, m.to, m.host]) {
      const target = resolveNode(refId);
      const tl = normalizeTrunkLayer(target?.layer);
      if (tl) set.add(tl);
    }
  }

  // ★ 挂载节点内部连通链（如 DTO - Converter - BO - Convert2）：
  //   通过内部边连通的挂载子图，其主干归属取整个连通分量的联合主干接触集合，
  //   从而保证整条转换链（DTO / Converter / BO）一起落在对应的层间走廊（如 mid-ef / mid-fb）。
  const mountAdj = new Map<string, Set<string>>();
  for (const id of touched.keys()) mountAdj.set(id, new Set());
  for (const e of edges) {
    const a = resolveNode(e.from);
    const b = resolveNode(e.to);
    if (!a || !b || a.id === b.id || !isMountNodeLayer(a.layer) || !isMountNodeLayer(b.layer)) continue;
    mountAdj.get(a.id)?.add(b.id);
    mountAdj.get(b.id)?.add(a.id);
  }
  for (const m of mounts) {
    const u = resolveNode(m.unitId);
    if (!u || !isMountNodeLayer(u.layer)) continue;
    for (const refId of [m.from, m.to, m.host]) {
      const v = resolveNode(refId);
      if (!v || v.id === u.id || !isMountNodeLayer(v.layer)) continue;
      mountAdj.get(u.id)?.add(v.id);
      mountAdj.get(v.id)?.add(u.id);
    }
  }
  const visitedComp = new Set<string>();
  for (const startId of touched.keys()) {
    if (visitedComp.has(startId)) continue;
    const comp: string[] = [];
    const union = new Set<'entry' | 'function' | 'foundation'>();
    const queue = [startId];
    visitedComp.add(startId);
    let qHead = 0;
    while (qHead < queue.length) {
      const cur = queue[qHead++]!;
      comp.push(cur);
      for (const tl of touched.get(cur) ?? []) union.add(tl);
      for (const next of mountAdj.get(cur) ?? []) {
        if (visitedComp.has(next)) continue;
        visitedComp.add(next);
        queue.push(next);
      }
    }
    if (comp.length > 1 && union.size > 0) {
      for (const id of comp) {
        const s = ensure(id);
        for (const tl of union) s.add(tl);
      }
    }
  }

  const out = new Map<string, MountSlotKey>();
  for (const [id, set] of touched.entries()) {
    const hasE = set.has('entry');
    const hasF = set.has('function');
    const hasB = set.has('foundation');
    if (hasE && !hasF && !hasB) out.set(id, 'left-entry');
    else if (hasE && hasF && !hasB) out.set(id, 'mid-ef');
    else if (!hasE && hasF && hasB) out.set(id, 'mid-fb');
    else if (!hasE && !hasF && hasB) out.set(id, 'right-foundation');
    else if (!hasE && hasF && !hasB) out.set(id, 'below-function');
    else out.set(id, 'top-global');
  }
  return out;
}

/**
 * 将层间走廊（如 入口↔功能 或 功能↔基础）内的挂载节点按实际转换链路深度拆分为多列（不设列数上限）：
 * - 若节点彼此无内部连线（平行 DTO 等），收敛为 1 列；
 * - 若存在内部链路（如 DTO - Converter - BO - Convert2），从靠近左侧主干的节点出发按 BFS 逐跳向右展开为 N 列；
 * - 使用 visited 集合防环，免疫循环依赖。
 */
export function groupCorridorColumns<T extends Pick<CanvasNode, 'id' | 'layer'>>(
  ids: ReadonlyArray<string>,
  leftTrunkLayer: 'entry' | 'function',
  rightTrunkLayer: 'function' | 'foundation',
  nodes: ReadonlyArray<T>,
  edges: ReadonlyArray<Pick<CanvasEdge, 'from' | 'to'>>,
  mounts: ReadonlyArray<CanvasMount> = [],
): string[][] {
  if (ids.length === 0) return [];
  const idSet = new Set(ids);
  const nodeById = new Map(nodes.map((n) => [n.id, n]));
  const resolveId = (raw: string | undefined): string | undefined => {
    if (!raw) return undefined;
    if (nodeById.has(raw)) return raw;
    const hashIdx = raw.indexOf('#');
    if (hashIdx > 0) {
      const base = raw.slice(0, hashIdx);
      if (nodeById.has(base)) return base;
    }
    return undefined;
  };

  const internalAdj = new Map<string, Set<string>>();
  for (const id of ids) internalAdj.set(id, new Set());
  const touchesLeft = new Set<string>();
  const touchesRight = new Set<string>();
  let hasInternalEdge = false;

  const linkTrunk = (mountId: string, otherLayer: string | undefined) => {
    const tl = normalizeTrunkLayer(otherLayer);
    if (tl === leftTrunkLayer) touchesLeft.add(mountId);
    if (tl === rightTrunkLayer) touchesRight.add(mountId);
  };

  for (const e of edges) {
    const u = resolveId(e.from);
    const v = resolveId(e.to);
    if (!u || !v || u === v) continue;
    const uIn = idSet.has(u);
    const vIn = idSet.has(v);
    if (uIn && vIn) {
      internalAdj.get(u)!.add(v);
      internalAdj.get(v)!.add(u);
      hasInternalEdge = true;
    } else if (uIn) {
      linkTrunk(u, nodeById.get(v)?.layer);
    } else if (vIn) {
      linkTrunk(v, nodeById.get(u)?.layer);
    }
  }

  for (const m of mounts) {
    const u = resolveId(m.unitId);
    if (!u || !idSet.has(u)) continue;
    for (const ref of [m.from, m.to, m.host]) {
      const v = resolveId(ref);
      if (!v || v === u) continue;
      if (idSet.has(v)) {
        internalAdj.get(u)!.add(v);
        internalAdj.get(v)!.add(u);
        hasInternalEdge = true;
      } else {
        linkTrunk(u, nodeById.get(v)?.layer);
      }
    }
  }

  if (!hasInternalEdge) {
    return [[...ids]];
  }

  // ★ 确定第 0 列起点：优先只接触左侧主干的节点（如入口层直接引用的 Request/DTO）
  let seeds = ids.filter((id) => touchesLeft.has(id) && !touchesRight.has(id));
  if (seeds.length === 0) {
    seeds = ids.filter((id) => touchesLeft.has(id) && (internalAdj.get(id)?.size ?? 0) > 0);
  }
  if (seeds.length === 0) {
    const connected = ids.filter((id) => (internalAdj.get(id)?.size ?? 0) > 0);
    seeds = connected.length > 0 ? [connected[0]!] : [ids[0]!];
  }

  const colOf = new Map<string, number>();
  const queue: string[] = [];
  for (const s of seeds) {
    colOf.set(s, 0);
    queue.push(s);
  }

  let head = 0;
  let maxCol = 0;
  while (head < queue.length) {
    const cur = queue[head++]!;
    const curCol = colOf.get(cur)!;
    for (const next of internalAdj.get(cur) ?? []) {
      if (colOf.has(next)) continue;
      const nextCol = curCol + 1;
      colOf.set(next, nextCol);
      if (nextCol > maxCol) maxCol = nextCol;
      queue.push(next);
    }
  }

  // ★ 未被主 BFS 触达的节点（如独立平行节点）按左右倾向归入首列或末列
  for (const id of ids) {
    if (colOf.has(id)) continue;
    if (touchesRight.has(id) && !touchesLeft.has(id)) {
      colOf.set(id, maxCol);
    } else {
      colOf.set(id, 0);
    }
  }

  const cols: string[][] = Array.from({ length: maxCol + 1 }, () => []);
  for (const id of ids) {
    cols[colOf.get(id) ?? 0]!.push(id);
  }
  return cols.filter((c) => c.length > 0);
}

export interface TrunkLaneWindowMeta {
  layer: string;
  total: number;
  filteredTotal: number;
  start: number;
  end: number;
  hiddenAbove: number;
  hiddenBelow: number;
  virtualized: boolean;
  windowSize?: number;
}

export interface SlicedSwimlaneResult<T extends Omit<CanvasNode, 'x' | 'y' | 'w' | 'h'>> {
  nodes: T[];
  edges: CanvasEdge[];
  mounts: CanvasMount[];
  laneMeta: Record<string, TrunkLaneWindowMeta>;
}

/**
 * 对主干三层泳道（entry / function / foundation，默认上限 8）执行虚拟窗口切片：
 * - 数据体 / 支撑层 / 未分类等非主干节点不截断，保留自由自然排布；
 * - 任一主干泳道超过上限时，仅渲染当前窗口内的 Node 及关联边，避免 DOM 与布线计算爆炸；
 * - 焦点节点（`focusId`）在未输入筛选词时始终置顶，不会被滚出视野。
 */
export function sliceTrunkSwimlanes<T extends Omit<CanvasNode, 'x' | 'y' | 'w' | 'h'>>(args: {
  nodes: T[];
  edges: CanvasEdge[];
  mounts: CanvasMount[];
  focusId?: string;
  laneOffsets?: Record<string, number>;
  laneQueries?: Record<string, string>;
  windowSize?: number;
}): SlicedSwimlaneResult<T> {
  const {
    nodes,
    edges,
    mounts,
    focusId,
    laneOffsets = {},
    laneQueries = {},
    windowSize = TRUNK_LANE_WINDOW_SIZE,
  } = args;

  const byTrunk = new Map<string, T[]>();
  const otherNodes: T[] = [];

  for (const n of nodes) {
    if (VIRTUAL_TRUNK_LAYERS.has(n.layer)) {
      const arr = byTrunk.get(n.layer) ?? [];
      arr.push(n);
      byTrunk.set(n.layer, arr);
    } else {
      otherNodes.push(n);
    }
  }

  const laneMeta: Record<string, TrunkLaneWindowMeta> = {};
  const visibleNodes: T[] = [];

  for (const [layer, list] of byTrunk.entries()) {
    const ordered =
      focusId && list.some((n) => n.id === focusId)
        ? [
            ...list.filter((n) => n.id === focusId),
            ...list.filter((n) => n.id !== focusId),
          ]
        : list;

    if (ordered.length <= windowSize) {
      visibleNodes.push(...ordered);
      laneMeta[layer] = {
        layer,
        total: ordered.length,
        filteredTotal: ordered.length,
        start: 0,
        end: ordered.length,
        hiddenAbove: 0,
        hiddenBelow: 0,
        virtualized: false,
        windowSize,
      };
      continue;
    }

    const rawQuery = (laneQueries[layer] ?? '').trim().toLowerCase();
    const filtered = rawQuery
      ? ordered.filter((n) => {
          const short = shortUnitDisplayName(n.label).toLowerCase();
          return short.includes(rawQuery) || n.label.toLowerCase().includes(rawQuery);
        })
      : ordered;

    const maxStart = Math.max(0, filtered.length - windowSize);
    const start = Math.max(0, Math.min(laneOffsets[layer] ?? 0, maxStart));
    const slice = filtered.slice(start, start + windowSize);
    visibleNodes.push(...slice);

    laneMeta[layer] = {
      layer,
      total: ordered.length,
      filteredTotal: filtered.length,
      start,
      end: start + slice.length,
      hiddenAbove: start,
      hiddenBelow: Math.max(0, filtered.length - (start + slice.length)),
      virtualized: true,
      windowSize,
    };
  }
  visibleNodes.push(...otherNodes);

  const visibleIds = new Set(visibleNodes.map((n) => n.id));
  const visibleEdges = edges.filter((e) => visibleIds.has(e.from) && visibleIds.has(e.to));
  const visibleMounts = mounts.filter((m) => {
    if (!visibleIds.has(m.unitId)) return false;
    const anchors = [m.host, m.from, m.to].filter((v): v is string => Boolean(v));
    if (anchors.length === 0) return true;
    return anchors.some((a) => visibleIds.has(a));
  });

  return {
    nodes: visibleNodes,
    edges: visibleEdges,
    mounts: visibleMounts,
    laneMeta,
  };
}

/** 画布链路显示模式：精简链路 / 标准链路 / 完整链路（compact 为 standard 的兼容别名）。 */
export type CanvasNodeMode = 'minimal' | 'standard' | 'full' | 'compact';

export function resolveEffectiveNodeMode(
  nodeMode: CanvasNodeMode | undefined,
  nodeId: string,
  toggledNodeIds?: ReadonlySet<string>,
): 'minimal' | 'standard' | 'full' {
  const base = nodeMode === 'compact' ? 'standard' : (nodeMode ?? 'standard');
  const toggled = toggledNodeIds?.has(nodeId) ?? false;
  if (base === 'minimal') return toggled ? 'full' : 'minimal';
  if (base === 'full') return toggled ? 'standard' : 'full';
  return toggled ? 'full' : 'standard';
}

/** 画布上的一个节点。 */
export interface CanvasNode {
  id: string;
  label: string;
  /** 所属层 —— 决定颜色 */
  layer: string;
  /** 节点种类 */
  kind: 'entry' | 'unit' | 'table' | 'method';
  /** 是否是当前焦点 */
  focus?: boolean;
  /** 副标题 */
  sub?: string;
  /**
   * ★★★ 方法维度 —— 「文件框里列方法」。
   *
   *   ★ active  = 链路上那个方法（高亮）
   *   ★ siblings = 同文件的其它方法（灰显占位）
   *
   *   ★ 这就是 UML 类图的说法：
   *     文件 = 类框，方法 = 类框里的槽位。
   */
  methods?: CanvasMethod[];
  /** 折叠待按需展开的辅助方法（点击右上角展开后在独立辅助容器内展示） */
  helperMethods?: CanvasMethod[];
  /**
   * ★★★ v21：**字段列表** —— 数据体框里显示的字段。
   *
   *   ★ 数据体是**纯被动的** —— 它没有行为，只有形状。
   *     所以选它的时候，画布上那个框显示的是**字段**
   *     （`conversationId: String` / `message: String ✓`），
   *     而不是「谁用了它」那一大堆别的层。
   */
  fields?: CanvasField[];
  /**
   * ★★★ v30：**类内关联** —— 「这个类内部的方法互相调用」。
   *
   *   ★ 用户原话：
   *     「一个类多个方法关联时，使用类内关联的形式显示」
   *
   *   ★ 为什么需要它：
   *     合并成类框后，`PoolService#list → PoolService#memberCounts`
   *     这条边聚合后变成「PoolService 连 PoolService」——
     *     **自己连自己**，视觉上等于消失 ❌
     *     所以内核把这类自引用单独记在这里。
   *
   * ★★★ v31：**结构化** —— 前端在类框**内部**画箭头：
   *   一条主线从「list」行引出，
   *   每到一个目标方法行就折返指向它。
   *
   *   ★ 语义：这是「类内部的协作」，不是「跨类的链路」。
   */
  selfRefs?: CanvasSelfRef[];
  /** ★ 落点坐标（由布局算法算出） */
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * ★★★ v31：**类内关联**（结构化） —— 「谁调了谁」。
 *
 * ★ 只有方法名 —— 它要跟类框里的**方法行**对得上。
 */
export interface CanvasSelfRef {
  from: string;
  to: string;
}

/** ★★★ v21：画布节点里的一个字段。 */
export interface CanvasField {
  name: string;
  /** 字段类型 */
  type: string;
  /** 是否必填 */
  required?: boolean;
  /** 注释 */
  comment?: string;
}

/** 画布节点里的一个方法。 */
export interface CanvasMethod {
  id: string;
  name: string;
  /** ★ 是否是「选中的那个方法」 */
  active?: boolean;
  /** 签名摘要 */
  signature?: string;
  /**
   * ★★★ v12：参数列表摘要 —— `AgentChatRequest, String`。
   *
   *   ★ 为什么单独抽出来：
   *     签名是 `chat(AgentChatRequest): void` 这种整串，
   *     但画布上 `name` 已经单独渲染了，
   *     再显示整串就重复了 —— 只补上「参数」这一段。
   *
   *   ★ 这一段就是用户要的关键信息：
   *     「入口层的方法 create(DTO) 里的 DTO 到底是哪个类」。
   */
  params?: string;
  /**
   * ★★★ v8：源文件里的位置（0 起）。
   *
   *   ★ 用途：把高亮方法**放回原位** ——
   *     切换同一个 Controller 的不同接口时，
   *     方法列表的顺序保持不变，只有「哪个被点亮」变了。
   *     否则高亮的每次都跳到第一位，用户的眼睛要重新找位置。
   */
  order?: number;
  /**
   * ★★★ v26：**这是辅助方法吗** —— 「它是内部细节，不是对外契约」。
   *
   *   ★ 用户原话：
   *     「工程目录和画布中对应类中的方法**显示效果也不同**」
   *
   *   ★ 画布里用它把辅助方法**淡显**（斜体），
   *     和核心方法在视觉上分开。
   */
  helper?: boolean;
  /**
   * ★★★ v30：**它在这条链路上出现过吗** —— 「类内关联」的次级高亮。
   *
   *   ★ 用户原话：
   *     「一个类多个方法关联时，使用类内关联的形式显示」
   *
   *   ★ 三个层次（UML 类图的「槽位」区分）：
   *     · `active`  = 中心方法      → 实心高亮（当前焦点）
   *     · `onChain` = 链路上出现过的 → 次级高亮（蓝框）
   *     · 无标记    = 同文件其它方法 → 灰显
   *
   *   ★ `onChain` 是**内核合并类框时**打的标记 ——
   *     合并前它是「方法节点」，合并后它是「类框里的一个槽位」。
   */
  onChain?: boolean;
  /**
   * ★★★ v31：**它被框内箭头指向吗** —— 「中心方法直接调了它」。
   *
   *   ★ 这是**另一个维度**，跟 `onChain` 独立：
   *     · `onChain` = 「它在这条链路上出现过」
   *     · `selfRefTarget` = 「中心方法**直接调了**它」
   *
   *   ★ 一个方法可以两者都是（`loadRatioMap` 既是链路上的、
   *     又是被 `list` 直接调的），也可以都不是。
   */
  selfRefTarget?: boolean;
  /** 所属核心方法名（用于辅助方法树形缩进） */
  parentCore?: string;
  /** 是否是该核心方法下最后一个辅助方法 */
  isLastChild?: boolean;
}

/**
 * ★★★ v32：**边的种类** —— UML 六关系 + 两种非类关系。
 *
 * | kind          | UML 关系 | 线型 | 箭头       |
 * |---------------|----------|------|------------|
 * | `extends`     | 继承     | 实线 | 空心三角   |
 * | `implements`  | 实现     | 虚线 | 空心三角   |
 * | `composition` | 组合     | 实线 | 实心菱形   |
 * | `aggregation` | 聚合     | 实线 | 空心菱形   |
 * | `association` | 关联     | 实线 | 普通箭头   |
 * | `code`        | 依赖     | 虚线 | 普通箭头   |
 * | `table`       | （数据流）| 虚线 | 无箭头     |
 * | `http`        | （调用） | 实线 | 普通箭头   |
 * | `data`        | （数据体）| 虚线 | 无箭头     |
 * | `mount`       | （挂载） | 点线 | 无箭头     |
 */
export type CanvasEdgeKind =
  | 'code'
  | 'table'
  | 'http'
  | 'data'
  | 'mount'
  | 'extends'
  | 'implements'
  | 'composition'
  | 'aggregation'
  | 'association';

// ══════════════════════════════════════════════════════════
// ★★★ v32：**UML 箭头符号**
// ══════════════════════════════════════════════════════════

/** ★ 一个 marker 的定义。 */
interface UmlMarker {
  id: string;
  shape: 'triangle' | 'diamond' | 'arrow';
  /** 填充色 —— 空心符号用 'none' */
  fill: string;
  /** 描边色 */
  stroke: string;
}

/**
 * ★ 各种 UML 关系对应的箭头符号。
 *
 * ★ 照 uml.md 的关系表：
 *   · 继承（泛化）→ **空心三角** + 实线
 *   · 实现         → **空心三角** + 虚线
 *   · 组合         → **实心菱形** + 实线
 *   · 聚合         → **空心菱形** + 实线
 *   · 关联 / 依赖  → **普通箭头**
 */
export const UML_MARKERS: UmlMarker[] = [
  // ★ 空心三角 —— 继承 / 实现
  { id: 'rc-arrow-hollow', shape: 'triangle', fill: 'none', stroke: 'var(--layer-plain, #64748b)' },
  // ★ 实心菱形 —— 组合
  { id: 'rc-arrow-composition', shape: 'diamond', fill: 'var(--layer-plain, #64748b)', stroke: 'var(--layer-plain, #64748b)' },
  // ★ 空心菱形 —— 聚合
  { id: 'rc-arrow-aggregation', shape: 'diamond', fill: 'none', stroke: 'var(--layer-plain, #64748b)' },
  // ★ 普通箭头 —— 关联 / 依赖
  { id: 'rc-arrow-solid', shape: 'arrow', fill: 'var(--layer-plain, #64748b)', stroke: 'var(--layer-plain, #64748b)' },
];

/**
 * ★ 边类型 → marker id。
 *
 * ★ 注意 `table` / `data` / `mount` **没有箭头** ——
 *   它们是「数据流」不是「控制流」，
 *   UML 里数据流用的是**开放箭头**（不是实心三角），
 *   画成实心三角会误导成「调用」。
 */
export const UML_MARKER_OF: Partial<Record<CanvasEdgeKind, string>> = {
  extends: 'rc-arrow-hollow',
  implements: 'rc-arrow-hollow',
  composition: 'rc-arrow-composition',
  aggregation: 'rc-arrow-aggregation',
  association: 'rc-arrow-solid',
  code: 'rc-arrow-solid',
  http: 'rc-arrow-solid',
};

/** 边层色与 SVG 箭头颜色变量映射（直接引用 CSS 变量，日/夜切换零重绘同步） */
const EDGE_TONE_VAR: Record<EdgeSemantics, string> = {
  entry: 'var(--layer-entry, #2563eb)',
  function: 'var(--layer-function, #e11d48)',
  foundation: 'var(--layer-foundation, #d97706)',
  support: 'var(--layer-support, #7c3aed)',
  data: 'var(--layer-data, #059669)',
  table: 'var(--layer-table, #d97706)',
  ui: 'var(--layer-ui, #ea580c)',
  request: 'var(--layer-request, #7c3aed)',
  uml: 'var(--layer-support, #7c3aed)',
  plain: 'var(--layer-plain, #64748b)',
};

const TONED_UML_MARKERS: UmlMarker[] = [
  ...UML_MARKERS,
  ...(Object.entries(EDGE_TONE_VAR) as Array<[EdgeSemantics, string]>).flatMap(([tone, color]) =>
    tone === 'plain'
      ? []
      : UML_MARKERS.map((m) => ({
          id: `${m.id}-${tone}`,
          shape: m.shape,
          fill: m.fill === 'none' ? 'none' : color,
          stroke: color,
        })),
  ),
];

export function edgeMarkerId(
  kind: CanvasEdgeKind,
  semantics: EdgeSemantics,
): string | undefined {
  const base = UML_MARKER_OF[kind];
  if (!base) return undefined;
  return semantics === 'plain' ? base : `${base}-${semantics}`;
}

/**
 * 根据当前选中节点与选中连线，计算需要整体高亮的节点 id 集合：
 * - 单击节点：高亮该节点
 * - 单击连线：同时高亮该连线连接的起点与终点两个节点
 */
export function resolveHighlightedNodeIds(
  selectedNodeId: string | null,
  selectedEdge: Pick<CanvasEdge, 'from' | 'to'> | null,
): Set<string> {
  const ids = new Set<string>();
  if (selectedNodeId) ids.add(selectedNodeId);
  if (selectedEdge) {
    ids.add(selectedEdge.from);
    ids.add(selectedEdge.to);
  }
  return ids;
}

/**
 * ★ UML 关系的中文名 —— 图例上显示。
 *
 * ★ 照 uml.md 的关系表。
 */
export const UML_RELATION_LABEL: Partial<Record<CanvasEdgeKind, string>> = {
  extends: '继承',
  implements: '实现',
  composition: '组合',
  aggregation: '聚合',
  association: '关联',
  code: '依赖',
};

/** ★ 图例里小图标的线长。 */
const UML_LEGEND_LEN = 22;

/**
 * ★ 画布上**实际出现**的 UML 关系类型（按固定顺序）。
 *
 * ★ 只显示真的有的 —— 图例不能是一张「可能有用」的清单。
 */
function umlKindsOf(edges: CanvasEdge[]): CanvasEdgeKind[] {
  const ORDER: CanvasEdgeKind[] = [
    'extends',
    'implements',
    'composition',
    'aggregation',
    'association',
    'code',
  ];
  const present = new Set(edges.map((e) => e.kind));
  return ORDER.filter((k) => present.has(k));
}

const SOURCE_FILE_EXT_RE = /\.(vue|ts|tsx|js|jsx|mjs|cjs|py|java|kt|rs|go|css|scss|less|html|json|yaml|yml|xml|sql)$/i;

/** 将可能包含包路径/文件路径的节点名称精简为短类名（保留前端/脚本文件后缀）。 */
export function shortUnitDisplayName(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return trimmed;
  const withoutArity = trimmed.replace(/@\d+$/, '');
  const hashIdx = withoutArity.indexOf('#');
  if (hashIdx >= 0) {
    const unitPart = shortUnitDisplayName(withoutArity.slice(0, hashIdx));
    const methodPart = withoutArity.slice(hashIdx + 1);
    return methodPart ? `${unitPart}#${methodPart}` : unitPart;
  }
  const seg = withoutArity.split(/[/\\:]/).pop() || withoutArity;
  if (SOURCE_FILE_EXT_RE.test(seg)) return seg;
  return seg.split('.').pop() || seg;
}

/** 提取节点的上一级包名/目录名，仅在同画布出现重名类时用于消歧。 */
function extractParentPackage(node: Pick<CanvasNode, 'id' | 'label' | 'sub'>): string | undefined {
  const fromQualified = (value: string | undefined): string | undefined => {
    if (!value) return undefined;
    const withoutMethod = value.split('#')[0] ?? value;
    const seg = withoutMethod.split(/[/\\:]/).pop() ?? withoutMethod;
    if (!SOURCE_FILE_EXT_RE.test(seg) && seg.includes('.')) {
      const parts = seg.split('.').filter(Boolean);
      if (parts.length >= 2) return parts[parts.length - 2];
    }
    const pathParts = withoutMethod.split(/[/\\]/).filter(Boolean);
    if (pathParts.length >= 2) return pathParts[pathParts.length - 2];
    return undefined;
  };

  return (
    fromQualified(node.label) ??
    fromQualified(node.id.split(':').slice(2).join(':')) ??
    fromQualified(node.sub)
  );
}

/**
 * 为画布节点生成展示名称：
 * - `entry` / `table` 保持原样；
 * - `unit` / `method` 默认只显示短类名；
 * - 若当前画布内存在同名类，则仅对冲突节点附带上一级包名（如 `api.OrderService` / `impl.OrderService`）。
 */
export function resolveCanvasNodeLabels(
  nodes: ReadonlyArray<Pick<CanvasNode, 'id' | 'label' | 'kind' | 'sub'>>,
): Map<string, string> {
  const baseLabels = new Map<string, string>();
  const counts = new Map<string, number>();

  for (const n of nodes) {
    const base = n.kind === 'unit' || n.kind === 'method' ? shortUnitDisplayName(n.label) : n.label;
    baseLabels.set(n.id, base);
    if (n.kind === 'unit' || n.kind === 'method') {
      counts.set(base, (counts.get(base) ?? 0) + 1);
    }
  }

  const resolved = new Map<string, string>();
  for (const n of nodes) {
    const base = baseLabels.get(n.id) ?? n.label;
    if ((n.kind === 'unit' || n.kind === 'method') && (counts.get(base) ?? 0) > 1) {
      const parent = extractParentPackage(n);
      resolved.set(n.id, parent ? `${parent}.${base}` : base);
    } else {
      resolved.set(n.id, base);
    }
  }
  return resolved;
}

/** 画布上的一条边。 */
function methodLabelOf(value: string): string {
  const withoutParams = value.replace(/\([^)]*\)$/, '');
  const methodPart = withoutParams.split('#').pop() ?? withoutParams;
  return `${methodPart.split(':').pop() ?? methodPart}()`;
}

export function edgeDisplayLabel(edge: CanvasEdge): string | undefined {
  if (edge.labels?.length) {
    const uniq = [...new Set(edge.labels.map(methodLabelOf))];
    return uniq.join(' / ');
  }
  if (edge.label) return methodLabelOf(edge.label);
  if (edge.method) return methodLabelOf(edge.method.to);
  return undefined;
}

export interface CanvasEdge {
  from: string;
  to: string;
  kind: CanvasEdgeKind;
  /**
   * ★★★ v9：**方法级**的边 —— 「A.foo() 调了 B.bar()」。
   *
   *   ★ 有这个字段的边才画方法名标签 ——
   *     功能层 → 基础层的连线上标出「调了哪个方法」。
   */
  method?: {
    from: string;
    to: string;
  };
  /**
   * ★★★ v12：边上的方法标签 —— 「哪个方法走的这条线」。
   *
   *   ★ 用于数据体边：
   *     `AgentChatController --chat(AgentChatRequest)--> AgentChatRequest`
   *     用户一眼就知道「这个 DTO 是 chat() 带进来的」。
   */
  label?: string;
  /** 同对节点↔数据体多条挂载合并后的原始方法标签列表 */
  labels?: string[];
  /** 边的依据（如「链路」） */
  via?: string;
}

/**
 * ★★★ 边的颜色语义 —— 以「主动依赖方 / 发起者」所在层为主体。
 *
 * - 数据体 / 表属于被动载体，当 `from` 是被动层且 `to` 是代码单元时，
 *   主动依赖方实际是 `to` 端（如 `DTO -> Service` 仍取 `Service` 的层色）。
 */
export type EdgeSemantics =
  | 'entry'
  | 'function'
  | 'foundation'
  | 'support'
  | 'data'
  | 'table'
  | 'ui'
  | 'request'
  | 'uml'
  | 'plain';

const PASSIVE_EDGE_LAYERS = new Set(['data', 'table']);

/**
 * 算边的颜色语义 —— 优先看主动依赖方所在层；未传 `sourceLayer` 时兼容按 `targetLayer` 回退。
 */
export function edgeSemantics(
  _kind: CanvasEdgeKind,
  targetLayer: string | undefined,
  sourceLayer?: string,
): EdgeSemantics {
  const activeLayer =
    sourceLayer !== undefined
      ? PASSIVE_EDGE_LAYERS.has(sourceLayer) &&
        targetLayer &&
        !PASSIVE_EDGE_LAYERS.has(targetLayer)
        ? targetLayer
        : sourceLayer
      : targetLayer;

  switch (activeLayer) {
    case 'entry':
    case 'function':
    case 'foundation':
    case 'support':
    case 'data':
    case 'table':
    case 'ui':
    case 'request':
      return activeLayer;
    default:
      return 'plain';
  }
}

/** 画布的一条挂载 —— 「数据体 / 工具挂在链路的哪一段」。 */
export interface CanvasMount {
  /** 被挂载的节点 id */
  unitId: string;
  /** 挂载的域 */
  domain: 'data' | 'support';
  /** 支撑层：挂在谁身上 */
  host?: string;
  /** 数据体：从谁流向谁 */
  from?: string;
  /** 数据体：流向谁 */
  to?: string;
  kind?: string;
  via?: string;
  /** ★★★ v12：上游哪个方法用到了这个数据体 */
  fromMethod?: string;
  /** ★★★ v12：下游哪个方法消费了这个数据体 */
  toMethod?: string;
  /** ★★★ v12：宿主里哪个方法用到了这个支撑对象 */
  hostMethod?: string;
}

/** 固定主干泳道槽位（及横向走廊附属槽位）。 */
export interface CanvasLaneSlot {
  layer: string;
  label: string;
  x: number;
  y: number;
  w: number;
  h: number;
  empty: boolean;
  /** 是否为数据体/支撑层/未分类的附属槽位 */
  aux?: boolean;
}

/** 画布的完整数据。 */
export interface CanvasData {
  nodes: CanvasNode[];
  edges: CanvasEdge[];
  lanes?: CanvasLaneSlot[];
}

// ══════════════════════════════════════════════════════════
// 布局
// ══════════════════════════════════════════════════════════

/** 节点尺寸（P18 统一规格：宽度 260~300px、标题 36~40px、方法行高 28px、容器高 200~240px）。 */
const NODE_W = 276;
const NODE_H = 44;

const METHOD_ROW_H = 28;
const METHOD_CONTAINER_MAX_H = 168;
const HELPER_CONTAINER_MAX_H = 140;
const HELPER_SECTION_HEAD_H = 22;

const FIELD_ROW_H = 22;
const FIELD_CONTAINER_MAX_H = 180;

/**
 * ★★★ v31：**类内关联（框内箭头）最多画几条**。
 *
 * ★ 类内部调用通常就 1~2 条（`list()` 调 `memberCounts()`），
 *   很少超过 4 条 —— 超了就折叠，避免类框变成一堵墙。
 *
 * ★ 与 `MAX_SIBLING_METHODS` 配合：
 *   目标方法被折叠掉时，箭头指向「还有 N 个方法…」那一行。
 */
const MAX_SELFREFS = 4;

/**
 * ★★★ v31：**框内箭头的主干 x 偏移** —— 距离类框左边缘多少像素。
 *
 * ★ 主干走**左侧**（框内左边框内侧）——
 *   这样箭头从左边指入方法名，**不会挤掉方法签名**。
 */
const SELFREF_TRUNK_X = 12;

/**
 * ★★★ v31：**框内箭头指入方法名的水平距离** —— 从主干到箭头尖。
 *
 * ★ 够短才不会横穿方法名，太长会盖住后面的文字。
 */
const SELFREF_ARROW_LEN = 7;

export interface PartitionedNodeMethods {
  allFunctional: CanvasMethod[];
  allHelpers: CanvasMethod[];
  shownFunctional: CanvasMethod[];
  shownHelpers: CanvasMethod[];
  hiddenCount: number;
  canExpand: boolean;
}

/**
 * 将节点的方法统一拆分为「功能方法容器」与「辅助方法容器」：
 * - 收起态（标准链路）：功能容器仅展示当前链路用到的方法（active/onChain），辅助容器收起；
 * - 展开态（单节点展开或全局全部展开）：功能容器展示全部功能方法，辅助容器展示全部辅助方法。
 */
export function partitionNodeMethods(
  node: Pick<CanvasNode, 'methods' | 'helperMethods'>,
  isExpanded: boolean,
): PartitionedNodeMethods {
  const seen = new Set<string>();
  const allFunctional: CanvasMethod[] = [];
  const allHelpers: CanvasMethod[] = [];

  for (const m of [...(node.methods ?? []), ...(node.helperMethods ?? [])]) {
    if (seen.has(m.id)) continue;
    seen.add(m.id);
    if (m.helper) {
      allHelpers.push(m);
    } else {
      allFunctional.push(m);
    }
  }

  const compactFunctional = allFunctional.filter((m) => m.active || m.onChain);
  const compactActiveHelpers = allHelpers.filter((m) => m.active || m.onChain);
  const shownFunctional = isExpanded
    ? allFunctional
    : [...compactFunctional, ...compactActiveHelpers];
  const shownHelpers = isExpanded ? allHelpers : [];
  const hiddenCount = Math.max(
    0,
    allFunctional.length + allHelpers.length - (compactFunctional.length + compactActiveHelpers.length),
  );
  const canExpand = hiddenCount > 0 || allHelpers.length > 0;

  return {
    allFunctional,
    allHelpers,
    shownFunctional,
    shownHelpers,
    hiddenCount,
    canExpand,
  };
}

/**
 * ★ 主干（trunk）的推进顺序 —— 入口层 → 功能层 → 基础层 → 表。
 *
 * ★★★ v10：主干和挂载**彻底分开** ★★★
 *
 *   主干 = 「脊柱」—— 入口 → 功能 → 基础，一路向下。
 *   挂载 = 数据体（在主干两段之间流动）/ 支撑层（挂在主干节点旁边）。
 *
 *   旧的 LAYER_ORDER 把 data / support 也当成一层排在最后，
 *   视觉上就成了「第五层」，读不出「它们是横切的」这层意思。
 */
const TRUNK_ORDER = ['entry', 'function', 'foundation', 'table'];

/** 挂载节点（数据体 / 支撑层）的尺寸 —— 比主干节点小。 */
const MOUNT_W = 236;
const MOUNT_H = 40;

/**
 * ★★★★ v35：主干带之间的间距 —— **三层统一**。
 *
 * ★ 用户原话：
 *   「入口层、功能层、基础层要有相同间距，且间距大小要合适」
 *
 * ★ v27 及之前的实现：
 *   `offset += NODE_W + laneWidth + BAND_GAP`
 *   —— `laneWidth` 是「这条带有几个支撑挂载」的宽度。
 *   于是**有支撑挂载的带**和**没有的带**间距不同 ——
 *   画布上就变成「有的层挨得近、有的层离得远」，读不出层级的平行关系。
 *
 * ★ v28 的做法：
 *   支撑挂载**不再占用主干推进方向的宽度** ——
 *   它们改成**横切**（上下摆开），所以主干带可以等距排布。
 *
 * ★★★★ v35：**带宽到 180px** —— 为了让带间空隙**装得下一列挂载框** ✅
 *
 *   ★ 为什么：
 *     v35 用「跨带网格」把数据体**横向铺开**，
 *     而横向铺开需要**足够的列**。
 *     带间空隙 = `BAND_GAP`（96px），
 *     而挂载框 `MOUNT_W`（156px）+ 列间距（28px）= 184px
 *     → 96px 的空隙**装不下**一列 → 每条带只有 1 列
 *     → 数量多时还是竖着叠 ❌
 *
 *   ★ 180px ≥ 184 - 28 = 156 → 刚好装得下一列 ✅
 *     ⇒ 三条带 × 2 列 = **6 列** → 数据体/支撑层能铺成好几排 ✅
 *
 *   ★ 代价：画布变宽（要横向滚动）——
 *     但换来了「数量多时不再是一根柱」，
 *     这是用户明确要的 ✅
 */
const BAND_GAP = 220;

/**
 * ★★★ v28：主干节点之间的间距（带内节点竖排 / 横排的间隔）。
 */
const NODE_GAP = 28;

/**
 * ★★★ v28：**挂载行**的偏移 —— 主干带上方 / 下方留出的空间。
 *
 * ★ 横向模式：
 *   · 数据体 → 落在主干**上方**（横切摆开）
 *   · 支撑层 → 落在主干**下方**（横切摆开）
 *
 * ★ 纵向模式：
 *   · 数据体 → 落在主干**左侧**
 *   · 支撑层 → 落在主干**右侧**
 *
 * ★ 为什么是「上方 / 下方」而不是「后面」：
 *   用户原话「支撑层、数据体在画布中显示是在对应链路位置横切摆开，
 *   不是在基础层后面，而是在链路的两边，比如数据体在上边，支撑层在下方」。
 *
 * ★ 这也符合语义：
 *   数据体是**层间流动的载体**（横切在链路中间），
 *   支撑层是**挂在这段上的工具**（横切在这段旁边）——
 *   它们本来就不该占一条「主干带」。
 */
const MOUNT_ROW_OFFSET = 84;

/** 挂载行内部的行距（同一条挂载行上多个框的间隔）。 */
const MOUNT_ROW_GAP = 22;

/**
 * ★★★★ v35：**挂载网格的列间距** —— 横向排开的相邻挂载框之间的间隔。
 *
 * ★ 为什么需要独立于 `MOUNT_ROW_GAP`：
 *   · `MOUNT_ROW_GAP`（8px）= **同列内**上下两框的间距（很紧）
 *   · `MOUNT_GRID_GAP`（28px）= **相邻列**之间的间距（要能看清归属）
 *
 * ★ v35 用「跨带网格」把数据体**横向铺开**，
 *   列间距太紧会让人分不清哪个框属于哪一段 → 给足留白 ✅
 */
const MOUNT_GRID_GAP = 48;

/**
 * ★★★ v29：**六区分段** —— 「左上/左下、中上/中下、右上/右下」。
 *
 * ══════════════════════════════════════════════════════════════
 * ★ 用户原话
 * ══════════════════════════════════════════════════════════════
 *
 *   「围绕链条，有左上/下，中上/下，右上/下，
 *     尽量将数据体和支撑层靠近对应的入口、功能、基础层，
 *     不要串在一起」
 *
 * ══════════════════════════════════════════════════════════════
 * ★ 怎么落地
 * ══════════════════════════════════════════════════════════════
 *
 *   主干带本身已经分成了 **entry / function / foundation** 三段。
 *   我们把主干带在**推进方向**上的 x 区间切成三段：
 *
 *     ┌──────────┬──────────┬──────────┐
 *     │  入口段   │  功能段   │  基础段   │  ← 主干带
 *     ├──────────┼──────────┼──────────┤
 *     │ 左上     │  中上     │  右上     │  ← 数据体行
 *     │ 左下     │  中下     │  右下     │  ← 支撑层行
 *     └──────────┴──────────┴──────────┘
 *
 *   每个挂载框**优先落在它自己那一段**里，
 *   段里塞不下才往**相邻段**借位。
 *
 * ★ 关键取舍：
 *   段的边界**跟着主干带走**（不是平均三等分）——
 *   入口段通常只有 1 个节点、基础段可能有 3 个，
 *   平均三等分会算出一堆「空段」。
 *
 * ★ `SEGMENT_GAP` 是段与段之间的**最小留白** ——
 *   避免「入口段的数据体」和「功能段的支撑层」贴在一起糊成一团。
 */
const SEGMENT_GAP = 64;

/**
 * ★★★ v29：**节点防重叠的最小间隙**。
 *
 * ★ 任何两个节点在**同一行**（横向模式：同一 y 带）上的最小间距。
 * ★ 保证「任何情况下都不会互相遮挡」。
 */
const MIN_NODE_GAP = 24;

/** 横截面（垂直于主干方向）的起点。 */
const CROSS_START = 40;

/**
 * ★★★ v10：布局算法 —— 「主干 + 挂载」。
 *
 * ══════════════════════════════════════════════════════════════
 * 布局分成两件事
 * ══════════════════════════════════════════════════════════════
 *
 *   ① **主干** —— 三个链路层各占一条「带」（band），
 *     带内节点竖排（横向模式）/ 横排（纵向模式），
 *     各带的横截面**居中对齐**。
 *
 *   ② **挂载** —— 数据体和支撑层**不占带**：
 *     · 数据体 → 落在「上游 → 下游」的**中点**，往外侧偏开
 *       （视觉：数据在这两段之间流动）
 *     · 支撑层 → 落在**宿主节点的旁边**
 *       （视觉：它是挂在这一段上的工具 / 配置）
 *
 * ══════════════════════════════════════════════════════════════
 * ★ 为什么支撑层要「加宽带」
 * ══════════════════════════════════════════════════════════════
 *
 *   支撑节点要放在宿主旁边，就得有地方放。
 *   带内节点是紧凑竖排的（间隔只有 12px），塞不进去 ——
 *   所以**有支撑挂载的带要加宽**，给它留出旁边那一列。
 */
export function layoutCanvas(
  nodes: {
    id: string;
    label: string;
    layer: string;
    kind: 'entry' | 'unit' | 'table' | 'method';
    sub?: string;
    focus?: boolean;
    methods?: CanvasMethod[];
  /** 折叠待按需展开的辅助方法（点击右上角展开后在独立辅助容器内展示） */
  helperMethods?: CanvasMethod[];
    /** ★★★ v21：字段 —— 数据体框里的字段（占高度） */
    fields?: CanvasField[];
    /** ★★★ v31：类内关联 —— 结构化，前端画框内箭头 */
    selfRefs?: CanvasSelfRef[];
  }[],
  edges: CanvasEdge[],
  direction: CanvasDirection,
  mounts: CanvasMount[] = [],
  options?: {
    minTrunkSpan?: number;
    nodeMode?: CanvasNodeMode;
    expandedNodeIds?: ReadonlySet<string>;
    virtualizedLayers?: ReadonlySet<string>;
    /** 用户拖拽移动主干泳道（entry / function / foundation）后的相对偏移 */
    laneDrags?: Readonly<Record<string, { dx: number; dy: number }>>;
    /** 当前正在拖拽的泳道层，用于在到达最小间距时只夹紧当前拖动泳道 */
    activeDragLayer?: string | null;
  },
): CanvasData {
  const metaById = new Map(nodes.map((n) => [n.id, n]));

  // ── 主干 vs 挂载 ──
  //
  // ★★★ v28：**未分类**也算挂载域 ★★★
  //
  //   未分类的单元**不属于链路上的任何一段** ——
  //   它既不是「层间流动的载体」，也不是「挂在某段上的工具」，
  //   而是「我们还不知道它在哪一层」。
  //
  //   ★ 如果把它当主干带，它会独占一条带（排到最后），
  //     看起来就像「第四个层」—— 那是在撒谎。
  //   ★ 所以它归到挂载域，横切排在支撑层下方，
  //     视觉上就传达「这些是待定的，不在主链路上」。
  const isMountLayer = (layer: string): boolean =>
    layer === 'data' || layer === 'support' || layer === 'unclassified';
  const trunkNodes = nodes.filter((n) => !isMountLayer(n.layer));
  const mountNodes = nodes.filter((n) => isMountLayer(n.layer));

  // ── 按层分桶（只分主干）──
  const buckets = new Map<string, string[]>();
  for (const n of trunkNodes) {
    const arr = buckets.get(n.layer) ?? [];
    arr.push(n.id);
    buckets.set(n.layer, arr);
  }

  // ── 主干层序 ──
  const layers = [...buckets.keys()].sort((a, b) => {
    const ia = TRUNK_ORDER.indexOf(a);
    const ib = TRUNK_ORDER.indexOf(b);
    return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
  });

  const positions = new Map<string, { x: number; y: number }>();

  // ★★★ v8：方法列表的**可见行数** —— 布局和渲染必须用同一个口径，
  //   否则框的高度和实际内容对不上（会溢出或留白）。
  //
  //   ★ 规则：最多 MAX_ROWS 行（高亮方法 + 最多 MAX_SIBLING_METHODS 个邻居）；
  //     高亮方法**永远占一行**。
  const effectiveModeOf = (id: string): 'minimal' | 'standard' | 'full' =>
    resolveEffectiveNodeMode(options?.nodeMode, id, options?.expandedNodeIds);

  const methodsContainerHeightOf = (n: (typeof nodes)[number]): number => {
    const mode = effectiveModeOf(n.id);
    if (mode === 'minimal' || n.layer === 'data') return 0;
    const part = partitionNodeMethods(n, mode === 'full');
    const functionalH =
      part.shownFunctional.length > 0
        ? Math.min(part.shownFunctional.length * METHOD_ROW_H, METHOD_CONTAINER_MAX_H) + 10
        : 0;
    const helperH =
      part.shownHelpers.length > 0
        ? HELPER_SECTION_HEAD_H +
          Math.min(part.shownHelpers.length * METHOD_ROW_H, HELPER_CONTAINER_MAX_H) +
          12
        : 0;
    return functionalH + helperH;
  };

  /** 五类节点中仅数据体（data）展示类内字段，其余四类（入口/功能/基础/支撑）统一只展示方法。 */
  const allowsNodeFields = (layer: string): boolean => layer === 'data';

  /** 字段滚动容器高度 —— 未达上限按实际条数自适应，超出 FIELD_CONTAINER_MAX_H 内部滚轮滚动。 */
  const fieldsContainerHeightOf = (n: (typeof nodes)[number]): number => {
    if (!allowsNodeFields(n.layer)) return 0;
    if (effectiveModeOf(n.id) === 'minimal') return 0;
    const all = n.fields ?? [];
    if (!all.length) return 0;
    return Math.min(all.length * FIELD_ROW_H, FIELD_CONTAINER_MAX_H) + 10;
  };

  const heightOf = (n: (typeof nodes)[number]): number => {
    const methodsH = methodsContainerHeightOf(n);
    const fieldsH = fieldsContainerHeightOf(n);
    if (!methodsH && !fieldsH) return NODE_H;
    const bothGap = methodsH > 0 && fieldsH > 0 ? 6 : 0;
    return NODE_H + methodsH + fieldsH + bothGap;
  };

  /**
   * ★★★ v12：挂载节点（数据体 / 支撑层）的高度。
   *
   *   ★ 为什么单独一个函数：
   *     挂载节点默认只有一行（MOUNT_H = 34px）——
   *     它们是「流动的载体」，不是「类框」，不该占大空间。
   *
   *   ★ 但**有方法时必须撑开**（用户反馈）：
   *     `AgentModelRuntime`（Lombok @Data 的 POJO）有 18 个 getter/setter，
   *     它挂在链路中间 —— 如果还按 34px 画，
   *     方法行要么被裁掉、要么糊成一团。
   *
   *   ★ 代价：数据体一多，画布会变高 ——
   *     但这正是「我要看到方法」的代价，值得。
   */
  const mountHeightOf = (n: (typeof nodes)[number]): number => {
    // ★★★ v29：**纵向模式用紧凑高度** ★★★
    //
    //   ★ 为什么：
    //     纵向模式下推进方向是 **y**，
    //     三层主干带的间距只有 `BAND_GAP`（96px）——
    //     一个带方法/字段的数据体框（可达 154px）**塞不进**，
    //     硬塞就会**压住相邻的带** ❌
    //
    //   ★ 纵向模式是「密集视图」——
    //     框是细长条，方法/字段不展开；
    //     想看方法/字段切回横向模式。
    if (direction === 'vertical') return MOUNT_H;

    const methodsH = methodsContainerHeightOf(n);
    const fieldsH = fieldsContainerHeightOf(n);
    if (!methodsH && !fieldsH) return MOUNT_H;
    const bothGap = methodsH > 0 && fieldsH > 0 ? 6 : 0;
    return MOUNT_H + methodsH + fieldsH + bothGap;
  };

  // ══════════════════════════════════════════════════════════
  // ★★★ v10：挂载点索引
  // ══════════════════════════════════════════════════════════
  //
  //   ★ 支撑挂载按**宿主**分组 —— 同宿主的多个支撑要占**不同的车道**，
  //     否则它们会叠在一起。
  //
  //   ★ 车道数 = 某条带里「单个宿主的最大支撑数」——
  //     带内节点在横截面上是错开的（竖排 / 横排），
  //     所以每个宿主可以各占一条车道。
  const supportByHost = new Map<string, CanvasMount[]>();
  for (const m of mounts) {
    if (m.domain !== 'support' || !m.host) continue;
    const arr = supportByHost.get(m.host) ?? [];
    arr.push(m);
    supportByHost.set(m.host, arr);
  }

  // ── 数据体挂载 —— 挂在两节点之间 ──
  // ★★★ v28：数据体挂载 —— **单边也要算** ★★★
  //
  //   ★ 旧实现要求 `m.from && m.to` 同时存在 ——
  //     但真实数据里**大量**数据体只有一边：
  //     `ApiResponse` 只挂在入口的返回值上（`to` 有、`from` 空），
  //     `PoolCreateRequest` 只挂在入参上（`from` 有、`to` 空）。
  //
  //   ★ 少了一边就整条挂载被丢掉 ——
  //     数据体既没有框、也没有连线 ❌
  //
  //   ★★★★ v28：**只有 host 的也要算** ★★★★
  //
  //   ★ 真实场景（方法级视图）：
  //     `AgentModelRuntime` 的挂载是
  //     `{ domain: 'data', host: 'X#method', from: '', to: '' }`
  //     —— 它是「这个方法体里用到的数据体」，
  //     没有明确的上下游，但**有宿主**。
  //
  //   ★ 旧实现 `m.from || m.to` 把它漏掉了 ——
  //     结果它成了孤儿，被甩到画布最尾巴 ❌
  const dataMounts = mounts.filter(
    (m) => m.domain === 'data' && (m.from || m.to || m.host),
  );

  // ── 每条带的「支撑车道数」──
  const lanesOf = new Map<string, number>();
  for (const layer of layers) {
    let maxLanes = 0;
    for (const id of buckets.get(layer) ?? []) {
      const n = supportByHost.get(id)?.length ?? 0;
      if (n > maxLanes) maxLanes = n;
    }
    lanesOf.set(layer, maxLanes);
  }

  // ══════════════════════════════════════════════════════════
  // ★★★ v10：主干带的位置
  // ══════════════════════════════════════════════════════════
  //
  //   横向：带从左到右排；纵向：从上到下排。
  //
  //   ★ 每条带的推进步长 = 本带宽度 + **支撑车道宽度** + 带间距。
  //     支撑车道必须**预留出来** ——
  //     否则支撑节点会压到下一条带的节点上。
  const methodNodeOf = (classId: string): string | undefined => {
    if (classId.includes('#')) return undefined;
    const prefix = `${classId}#`;
    const hits = nodes.filter((n) => n.id.startsWith(prefix));
    return hits.length === 1 ? hits[0]!.id : undefined;
  };

  const mountNodeIdOf = (unitId: string): string =>
    metaById.get(unitId) ? unitId : (methodNodeOf(unitId) ?? unitId);

  const lanes: CanvasLaneSlot[] = [];
  const CORE_TRUNK_SLOTS = ['entry', 'function', 'foundation'] as const;
  const LANE_LABELS: Record<string, string> = {
    entry: '入口层',
    function: '功能层',
    foundation: '基础层',
    table: '数据表',
  };

  if ((direction as CanvasDirection) === 'horizontal') {
    // ══════════════════════════════════════════════════════════
    // ★★★ 横向布局：
    //   - 仅保留入口 / 功能 / 基础三条核心主干泳道（支持用户拖拽移动位置）
    //   - 数据体 / 支撑层 / 未分类不套额外泳道框，按关联范围自由落位并随主干泳道实时自动重排
    // ══════════════════════════════════════════════════════════
    const mountSlotMap = classifyMountSlots(nodes, edges, mounts);
    const slotBuckets: Record<MountSlotKey, string[]> = {
      'left-entry': [],
      'mid-ef': [],
      'mid-fb': [],
      'right-foundation': [],
      'below-function': [],
      'top-global': [],
    };
    for (const n of mountNodes) {
      const slot = mountSlotMap.get(n.id) ?? 'top-global';
      slotBuckets[slot].push(n.id);
    }
    const sortMountIds = (ids: string[]) =>
      ids.sort((a, b) => {
        const ma = metaById.get(a);
        const mb = metaById.get(b);
        if (ma?.focus !== mb?.focus) return ma?.focus ? -1 : 1;
        return (MOUNT_LAYER_ORDER[ma?.layer ?? ''] ?? 9) - (MOUNT_LAYER_ORDER[mb?.layer ?? ''] ?? 9);
      });
    (Object.keys(slotBuckets) as MountSlotKey[]).forEach((k) => sortMountIds(slotBuckets[k]));

    const trunkSpans = new Map<string, number>();
    for (const layer of layers) {
      const ids = buckets.get(layer) ?? [];
      const span =
        ids.length > 0
          ? ids.reduce((sum, id) => sum + heightOf(metaById.get(id)!) + NODE_GAP, -NODE_GAP)
          : 0;
      trunkSpans.set(layer, span);
    }

    const maxTrunkSpan = Math.max(0, ...layers.map((l) => trunkSpans.get(l) ?? 0));
    const TRUNK_MIN_SPAN = 320;
    const trunkSpan = Math.max(maxTrunkSpan, TRUNK_MIN_SPAN, options?.minTrunkSpan ?? 0);

    const CORRIDOR_GAP = 72;
    const MID_COL_GAP = 64;
    const CORRIDOR_MIN_GAP = 48;
    const MID_COL_MIN_GAP = 36;

    const efCols = groupCorridorColumns(
      slotBuckets['mid-ef'],
      'entry',
      'function',
      nodes,
      edges,
      mounts,
    );
    const fbCols = groupCorridorColumns(
      slotBuckets['mid-fb'],
      'function',
      'foundation',
      nodes,
      edges,
      mounts,
    );

    const defaultGapFor = (colCount: number): number =>
      colCount > 0
        ? colCount * MOUNT_W + (colCount - 1) * MID_COL_GAP + CORRIDOR_GAP * 2
        : BAND_GAP;

    const minLaneGapFor = (colCount: number): number =>
      colCount > 0
        ? colCount * MOUNT_W + (colCount - 1) * MID_COL_MIN_GAP + CORRIDOR_MIN_GAP * 2
        : 100;

    const intraEdgeLayers = new Set<string>();
    for (const e of edges) {
      const a = metaById.get(e.from);
      const b = metaById.get(e.to);
      if (a && b && a.id !== b.id && a.layer === b.layer && VIRTUAL_TRUNK_LAYERS.has(a.layer)) {
        intraEdgeLayers.add(a.layer);
      }
    }

    const lanePadLeftOf = (layer: string): number => (intraEdgeLayers.has(layer) ? 42 : 10);
    const lanePadRightOf = (layer: string): number =>
      options?.virtualizedLayers?.has(layer) ? 18 : 10;
    const laneWidthOf = (layer: string): number =>
      NODE_W + lanePadLeftOf(layer) + lanePadRightOf(layer);

    const entryLaneW = laneWidthOf('entry');
    const fnLaneW = laneWidthOf('function');

    const efDefaultGap = defaultGapFor(efCols.length);
    const fbDefaultGap = defaultGapFor(fbCols.length);
    const efMinGap = minLaneGapFor(efCols.length);
    const fbMinGap = minLaneGapFor(fbCols.length);

    const baseEntryX =
      slotBuckets['left-entry'].length > 0
        ? CROSS_START + MOUNT_W + CORRIDOR_GAP
        : CROSS_START;
    const baseFnX = baseEntryX + NODE_W + efDefaultGap;
    const baseFoundX = baseFnX + NODE_W + fbDefaultGap;

    const dragOf = (layer: string) => options?.laneDrags?.[layer] ?? { dx: 0, dy: 0 };
    let entryLaneX = baseEntryX - lanePadLeftOf('entry') + dragOf('entry').dx;
    let fnLaneX = baseFnX - lanePadLeftOf('function') + dragOf('function').dx;
    let foundLaneX = baseFoundX - lanePadLeftOf('foundation') + dragOf('foundation').dx;

    // ★ 最小宽度硬约束：避免拖动靠近时把中间转换链挤压到上方或两边
    const activeDrag = options?.activeDragLayer;
    if (activeDrag === 'entry') {
      entryLaneX = Math.min(entryLaneX, fnLaneX - efMinGap - entryLaneW);
    } else if (activeDrag === 'function') {
      const minFn = entryLaneX + entryLaneW + efMinGap;
      const maxFn = foundLaneX - fbMinGap - fnLaneW;
      fnLaneX = Math.max(minFn, Math.min(fnLaneX, maxFn));
    } else if (activeDrag === 'foundation') {
      foundLaneX = Math.max(foundLaneX, fnLaneX + fnLaneW + fbMinGap);
    } else {
      // 静态布局兜底：从左到右确保最小间距永远满足
      if (fnLaneX < entryLaneX + entryLaneW + efMinGap) {
        fnLaneX = entryLaneX + entryLaneW + efMinGap;
      }
      if (foundLaneX < fnLaneX + fnLaneW + fbMinGap) {
        foundLaneX = fnLaneX + fnLaneW + fbMinGap;
      }
    }

    const actualEntryX = entryLaneX + lanePadLeftOf('entry');
    const actualFnX = fnLaneX + lanePadLeftOf('function');
    const actualFoundX = foundLaneX + lanePadLeftOf('foundation');

    interface LaneBox {
      x: number;
      y: number;
      w: number;
      h: number;
      right: number;
      bottom: number;
      cx: number;
      cy: number;
    }

    const placeTrunkColumn = (layer: string, colX: number, colDy: number): LaneBox => {
      const ids = buckets.get(layer) ?? [];
      const span = trunkSpans.get(layer) ?? 0;
      const isVirtual = Boolean(options?.virtualizedLayers?.has(layer));
      let y = (isVirtual ? CROSS_START : CROSS_START + (trunkSpan - span) / 2) + colDy;
      for (const id of ids) {
        const meta = metaById.get(id)!;
        const h = heightOf(meta);
        positions.set(id, { x: colX, y });
        y += h + NODE_GAP;
      }
      const padL = lanePadLeftOf(layer);
      const laneW = laneWidthOf(layer);
      const laneX = colX - padL;
      const laneY = CROSS_START - 28 + colDy;
      const laneH = trunkSpan + 38;
      if (
        trunkNodes.length > 0 &&
        CORE_TRUNK_SLOTS.includes(layer as (typeof CORE_TRUNK_SLOTS)[number])
      ) {
        lanes.push({
          layer,
          label: LANE_LABELS[layer] ?? layer,
          x: laneX,
          y: laneY,
          w: laneW,
          h: laneH,
          empty: ids.length === 0,
        });
      }
      return {
        x: laneX,
        y: laneY,
        w: laneW,
        h: laneH,
        right: laneX + laneW,
        bottom: laneY + laneH,
        cx: laneX + laneW / 2,
        cy: laneY + laneH / 2,
      };
    };

    const entryBox = placeTrunkColumn('entry', actualEntryX, dragOf('entry').dy);
    const fnBox = placeTrunkColumn('function', actualFnX, dragOf('function').dy);
    const foundBox = placeTrunkColumn('foundation', actualFoundX, dragOf('foundation').dy);

    // 额外主干层（如 table）紧接基础层右侧
    const extraTrunkLayers = layers.filter(
      (l) => !CORE_TRUNK_SLOTS.includes(l as (typeof CORE_TRUNK_SLOTS)[number]),
    );
    let extraX =
      foundBox.right +
      (slotBuckets['right-foundation'].length > 0
        ? CORRIDOR_GAP + MOUNT_W + BAND_GAP
        : BAND_GAP);
    for (const extraLayer of extraTrunkLayers) {
      placeTrunkColumn(extraLayer, extraX, 0);
      extraX += NODE_W + BAND_GAP;
    }

    // ── 通用竖排放置（无泳道框，卡片居中于目标垂直位置，返回实际上下包络）──
    let topBarrierY = Math.min(entryBox.y, fnBox.y, foundBox.y);
    let bottomBarrierY = Math.max(entryBox.bottom, fnBox.bottom, foundBox.bottom);
    const placeVerticalColumn = (ids: string[], colX: number, centerY: number) => {
      if (!ids.length) return;
      const totalH = ids.reduce(
        (sum, id) => sum + mountHeightOf(metaById.get(id)!) + MOUNT_ROW_GAP,
        -MOUNT_ROW_GAP,
      );
      let y = centerY - totalH / 2;
      topBarrierY = Math.min(topBarrierY, y);
      for (const id of ids) {
        const h = mountHeightOf(metaById.get(id)!);
        positions.set(id, { x: colX, y });
        y += h + MOUNT_ROW_GAP;
      }
      bottomBarrierY = Math.max(bottomBarrierY, y - MOUNT_ROW_GAP);
    };

    // ── 通用横向网格平铺（用于上方全局区与下方功能附属区）──
    const placeHorizontalShelf = (
      ids: string[],
      centerX: number,
      baseY: number,
      dirY: -1 | 1,
      maxPerRow: number,
    ): number => {
      if (!ids.length) return baseY;
      const rows: string[][] = [];
      for (let i = 0; i < ids.length; i += maxPerRow) {
        rows.push(ids.slice(i, i + maxPerRow));
      }
      let yCursor = baseY;
      for (const row of rows) {
        const rowH = Math.max(...row.map((id) => mountHeightOf(metaById.get(id)!)));
        const rowW = row.length * MOUNT_W + (row.length - 1) * MOUNT_GRID_GAP;
        let xCursor = centerX - rowW / 2;
        const rowY = dirY === -1 ? yCursor - rowH : yCursor;
        for (const id of row) {
          const h = mountHeightOf(metaById.get(id)!);
          const itemY = dirY === -1 ? rowY + (rowH - h) : rowY;
          positions.set(id, { x: xCursor, y: itemY });
          xCursor += MOUNT_W + MOUNT_GRID_GAP;
        }
        yCursor = dirY === -1 ? rowY - MOUNT_ROW_GAP : rowY + rowH + MOUNT_ROW_GAP;
      }
      return yCursor;
    };

    // 1. 仅入口 -> 紧贴入口泳道左侧
    placeVerticalColumn(
      slotBuckets['left-entry'],
      entryBox.x - CORRIDOR_GAP - MOUNT_W,
      entryBox.cy,
    );

    // 2. 仅基础 -> 紧贴基础泳道右侧
    placeVerticalColumn(
      slotBuckets['right-foundation'],
      foundBox.right + CORRIDOR_GAP,
      foundBox.cy,
    );

    // 3. 入口+功能 / 功能+基础 -> 按实际链路列数 N 在两泳道之间均匀居中展开（受最小宽度保护，绝不被挤飞）
    const placeCorridorColumns = (cols: string[][], boxA: LaneBox, boxB: LaneBox) => {
      if (cols.length === 0) return;
      const gapW = boxB.x - boxA.right;
      const colCount = cols.length;
      const availForGaps = Math.max(0, gapW - colCount * MOUNT_W);
      // 尽量按默认间距（走廊 72 / 列间 64）居中，拉窄时按比例平滑收紧至最小间距
      const defaultTotal =
        colCount * MOUNT_W + (colCount - 1) * MID_COL_GAP + CORRIDOR_GAP * 2;
      let colGap = MID_COL_GAP;
      let startX: number;
      if (gapW >= defaultTotal) {
        const blockW = colCount * MOUNT_W + (colCount - 1) * colGap;
        startX = boxA.right + (gapW - blockW) / 2;
      } else {
        const totalSlots = colCount + 1;
        const unitGap = availForGaps / totalSlots;
        colGap = Math.max(MID_COL_MIN_GAP, Math.min(MID_COL_GAP, unitGap));
        const blockW = colCount * MOUNT_W + (colCount - 1) * colGap;
        startX = boxA.right + (gapW - blockW) / 2;
      }
      const midY = (boxA.cy + boxB.cy) / 2;
      cols.forEach((colIds, idx) => {
        const colX = startX + idx * (MOUNT_W + colGap);
        placeVerticalColumn(colIds, colX, midY);
      });
    };

    placeCorridorColumns(efCols, entryBox, fnBox);
    placeCorridorColumns(fbCols, fnBox, foundBox);

    // 4. 仅功能 -> 紧跟功能泳道正下方（同时避开两侧/中间长竖列的底部包络）
    placeHorizontalShelf(
      slotBuckets['below-function'],
      fnBox.cx,
      Math.max(fnBox.bottom, bottomBarrierY) + MOUNT_ROW_OFFSET,
      1,
      3,
    );

    // 5. 三层/全局 -> 居中于当前三层泳道整体外包络正上方
    const allMinX = Math.min(entryBox.x, fnBox.x, foundBox.x);
    const allMaxX = Math.max(entryBox.right, fnBox.right, foundBox.right);
    placeHorizontalShelf(
      slotBuckets['top-global'],
      (allMinX + allMaxX) / 2,
      topBarrierY - MOUNT_ROW_OFFSET,
      -1,
      4,
    );
  } else {
  // ── 纵向模式（保留原有主干 + 左右挂载布局）──
  const bandSpan = new Map<string, number>();
  for (const layer of layers) {
    const ids = buckets.get(layer)!;
    const span = ids.length > 0 ? ids.length * (NODE_W + NODE_GAP) - NODE_GAP : 0;
    bandSpan.set(layer, span);
  }

  const maxSpan = Math.max(0, ...layers.map((l) => bandSpan.get(l)!));
  const TRUNK_MIN_SPAN = 320;
  const trunkSpan = Math.max(maxSpan, TRUNK_MIN_SPAN, options?.minTrunkSpan ?? 0);

  let offset = CROSS_START;
  const bandRange = new Map<string, { lo: number; hi: number }>();
  const slotLayers =
    trunkNodes.length > 0
      ? [
          ...CORE_TRUNK_SLOTS,
          ...layers.filter((l) => !CORE_TRUNK_SLOTS.includes(l as (typeof CORE_TRUNK_SLOTS)[number])),
        ]
      : [];

  for (const layer of slotLayers) {
    const ids = buckets.get(layer) ?? [];
    for (let i = 0; i < ids.length; i++) {
      const along = (trunkSpan / 2) * -1 + (i + 0.5) * (trunkSpan / ids.length);
      positions.set(ids[i]!, { x: CROSS_START + along, y: offset });
    }
    bandRange.set(layer, { lo: offset, hi: offset + NODE_H });
    if (CORE_TRUNK_SLOTS.includes(layer as (typeof CORE_TRUNK_SLOTS)[number])) {
      lanes.push({
        layer,
        label: LANE_LABELS[layer] ?? layer,
        x: CROSS_START - 12,
        y: offset - 22,
        w: trunkSpan + 24,
        h: NODE_H + 32,
        empty: ids.length === 0,
      });
    }
    offset += NODE_H + BAND_GAP;
  }

  // ══════════════════════════════════════════════════════════
  // ★★★★ v28：**主干的实际横截面范围**
  // ══════════════════════════════════════════════════════════
  //
  //   ★ 用途：支撑层挂载行要排在**主干下方**，
  //     数据体挂载行要排在**主干上方**。
  //
  //   ★ 为什么不能用 `CROSS_START + maxSpan`：
  //     `maxSpan` 是「所有带里最大的那条带的高度」，
  //     而每条带是在总跨度里**居中**的 ——
  //     实际的主干范围可能是 `[CROSS_START + (maxSpan - span)/2, ...]`。
  //     直接用 `CROSS_START + maxSpan` 会把支撑行排得**太靠上**，
  //     压在别的带的节点上 ❌
  //
  //   ★ 所以这里直接量**实际坐标** —— 主干节点的最上/最下边。
  const trunkExtent = (() => {
    let lo = Infinity;
    let hi = -Infinity;
    for (const [id, pos] of positions) {
      const meta = metaById.get(id);
      if (!meta || isMountLayer(meta.layer)) continue;
      const size = direction === 'horizontal' ? heightOf(meta) : NODE_W;
      const start = direction === 'horizontal' ? pos.y : pos.x;
      lo = Math.min(lo, start);
      hi = Math.max(hi, start + size);
    }
    if (!Number.isFinite(lo)) return { lo: CROSS_START, hi: CROSS_START };
    return { lo, hi };
  })();
  /** 主干最下边 —— 支撑层挂载行的基准。 */
  const trunkBottom = trunkExtent.hi;
  /** 主干最上边 —— 数据体挂载行的基准。 */
  const trunkTop = trunkExtent.lo;

  /**
   * ★ 主干在**横截轴**上的中心 —— 用来判断「往外」是哪边。
   *
   *   ★ 数据体行在主干**上方/左侧** → 往外 = 减小 cross
   *   ★ 支撑层行在主干**下方/右侧** → 往外 = 增大 cross
   */
  const trunkCrossCenter = (trunkTop + trunkBottom) / 2;

  /**
   * ★★★★ v35：**每一段自己的主干横截面范围**
   *
   * ★ key = 层（`entry` / `function` / `foundation`）
   * ★ value = `{ lo, hi }` —— 该段主干节点占据的**横截面**区间
   *
   * ★ v35 的关键修正：
   *   v29 这里量的是「该段**节点内容**的实际上下边界」，
   *   于是入口段（1 个节点）只有几十 px 高、
   *   功能段（20 个节点）有上千 px 高 ——
   *   两段的挂载行**基准线差了上千 px**，
   *   挂载框会被甩到画布两端 ❌
   *
   *   ★ v35：既然 v35 已经让三层**等高居中**，
   *     那每一段的 cross 范围就是**同一个** `[CROSS_START, CROSS_START + trunkSpan]`。
   *     ⇒ 三段共用一条基线 → 挂载框在同一高度带里排布 ✅
   *     ⇒ 同时「谁的段」由**推进方向**（x）区分 —— 语义不丢 ✅
   */
  const zoneExtent = new Map<string, { lo: number; hi: number }>();
  for (const layer of buckets.keys()) {
    // ★ 主干统一跨度 —— 三段共用
    zoneExtent.set(layer, {
      lo: CROSS_START,
      hi: CROSS_START + trunkSpan,
    });
  }

  // 鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲
  // 鈽呪槄鈽?v28锛氭寕杞借妭鐐圭殑浣嶇疆 鈥斺€?**妯垏鎽嗗紑**
  // 鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲鈺愨晲
  //
  // 鈽?鐢ㄦ埛鍘熻瘽锛?
  //   銆屾敮鎾戝眰銆佹暟鎹綋鍦ㄧ敾甯冧腑鏄剧ず鏄湪瀵瑰簲閾捐矾浣嶇疆妯垏鎽嗗紑锛?
  //     涓嶆槸鍦ㄥ熀纭€灞傚悗闈紝鑰屾槸鍦ㄩ摼璺殑涓よ竟锛?
  //     姣斿鏁版嵁浣撳湪涓婅竟锛屾敮鎾戝眰鍦ㄤ笅鏂广€?
  //
  // 鈽?v27 鍙婁箣鍓嶇殑瀹炵幇锛堜袱涓瘺鐥咃級锛?
  //   鈶?鏁版嵁浣撹惤鍦ㄣ€屼笂娓?鈫?涓嬫父銆嶈繛绾夸腑鐐癸紝鍐嶆部妯埅闈?*寰€涓?*鍋?鈥斺€?
  //      妯悜妯″紡涓嬪氨鏄€屽帇鍦ㄩ摼璺腑闂淬€嶏紝鐢氳嚦鎺夊埌涓嬩竴鏉″甫閲屻€?
  //   鈶?鏀拺灞傝惤鍦ㄥ涓荤殑**鍙宠竟**锛堟í鍚戞ā寮忥級鈥斺€?
  //      閭ｆ鏄€屼笅涓€鏉″甫銆嶇殑鏂瑰悜锛岀瓑浜庢妸鏀拺灞傛帓鍒颁簡鍩虹灞傚悗闈?鉂?
  //
  // 鈽?v28 鐨勫仛娉?鈥斺€?鎶婁袱涓煙鍒嗗埌涓诲共**涓や晶**锛?
  //
  //     妯悜妯″紡锛堟帹杩涙柟鍚?= x锛屾í鎴潰 = y锛?
  //       路 鏁版嵁浣?鈫?涓诲共**涓婃柟**涓€琛岋紙y 璐熸柟鍚戯級
  //       路 鏀拺灞?鈫?涓诲共**涓嬫柟**涓€琛岋紙y 姝ｆ柟鍚戯級
  //
  //     绾靛悜妯″紡锛堟帹杩涙柟鍚?= y锛屾í鎴潰 = x锛?
  //       路 鏁版嵁浣?鈫?涓诲共**宸︿晶**涓€鍒楋紙x 璐熸柟鍚戯級
  //       路 鏀拺灞?鈫?涓诲共**鍙充晶**涓€鍒楋紙x 姝ｆ柟鍚戯級
  //
  // 鈽?鎸傝浇鐨?*鎺ㄨ繘鏂瑰悜浣嶇疆**浠嶇劧瀵瑰簲銆岄摼璺殑鍝竴娈点€嶏細
  //   路 鏁版嵁浣?鈫?銆屼笂娓?鈫?涓嬫父銆嶈繖娈电殑涓偣
  //   路 鏀拺灞?鈫?瀹夸富鎵€鍦ㄧ殑浣嶇疆
  //   涔熷氨鏄锛?*妯悜浣嶇疆 = 鎸傚湪鍝竴娈?*锛?*鎺掑竷鏂瑰悜 = 妯垏鍦ㄥ摢涓€渚?*銆?

  /** 鎸傝浇椤?鈥斺€?璁板綍瀹冩寕鍦ㄥ摢锛堟帹杩涙柟鍚戝潗鏍囷級銆?*/
  interface MountItem {
    unitId: string;
    /** 沿推进方向的位置（锚点）。 */
    anchor: number;
  }

  const dataItems: MountItem[] = [];
  // ★★★ v33：支撑层分成两个去处（跟着数据体的 / 其余的）——
  //   变量在下面声明（要先算出「谁跟着谁」才知道去哪儿）

  /**
   * ★ 节点的宽度 —— 用来算挂载锚点（中心点）。
   *
   * ★ `positions` 只存 `{x, y}`（渲染时要的最小信息），
   *   所以宽度要另外查 —— 主干节点一律 `NODE_W`，挂载节点一律 `MOUNT_W`。
   */
  const widthOf = (id: string): number => {
    const meta = metaById.get(id);
    if (!meta) return NODE_W;
    return isMountLayer(meta.layer) ? MOUNT_W : NODE_W;
  };

  /**
   * ★★★★ v28：**类 id → 方法节点 id** 的解析。
   *
   * ★ 为什么需要：
   *   方法级视图里，**节点**是方法级的（`X#toVOList`），
   *   而**挂载点的 unitId** 是类级的（`X`）——
   *   两者对不上，挂载就找不到对应的框。
   *
   * ★ 真实场景：
   *   节点   `backend:java:AgentConversationConverter#toVOList`
   *   挂载   `{ unitId: 'backend:java:AgentConversationConverter', ... }`
   *
   * ★ 规则：按 `类 id + '#'` 前缀找**唯一**匹配的方法节点。
   *   找到多个就放弃（不猜）—— 宁可少一条线，也不能挂错。
   */
  // ★ `methodNodeOf` / `mountNodeIdOf` 已提前定义在函数顶部供横向与纵向共用

  /**
   * ★★★ v28：把挂载的锚点**解析到主干节点**上。
   *
   * ★ 为什么需要这一步：
   *   挂载的 `host` / `from` / `to` 有可能指向**另一个挂载节点**
   *   （比如「数据体 → 支撑层的方法」这种链式引用）——
   *   而挂载节点自己不在主干带里，它的 x 是**横切排出来的**，
   *   拿它当锚点会把挂载推到很偏的地方（v27 的老毛病）。
   *
   * ★ 规则（按优先级）：
   *   ① 指向的节点在主干带里 → 直接用它
   *   ② 指向的节点是挂载节点 → 顺着它的 host/from/to **再找一层**主干节点
   *   ③ 还是找不到 → 退到**边的另一端**：
   *      「谁调用了它」或「它调用了谁」——
   *      那个端点通常在主干上（真实工程里就是这样：
   *      `PoolService` 调 `PoolConverter.toVO()`，
   *      而 `PoolConverter` 自己的 host 就是它自己）。
   *   ④ 再找不到 → undefined（走孤儿兜底）
   */
  /**
   * ★★★★ v29：**锚点必须取「推进方向」上的坐标** ★★★★
   *
   *   ★ 旧实现永远返回 `pos.x + w/2` —— 那只对**横向**成立。
   *     纵向模式下推进方向是 **y**，
   *     返回 x 会让所有挂载的锚点都变成「横截面坐标」——
   *     于是六区分段完全失效（所有挂载都挤在同一段），
   *     纵向就会退化成「串成一长排」❌
   *
   *   ★ 现在按 direction 取对应轴。
   */
  const anchorOf = (id: string): number => {
    const pos = positions.get(id)!;
    return direction === 'horizontal'
      ? pos.x + widthOf(id) / 2
      : pos.y + NODE_H / 2;
  };

  const trunkAnchorOf = (
    id: string | undefined,
    seen: Set<string> = new Set(),
  ): number | undefined => {
    if (!id) return undefined;
    // ★ 防环 —— 挂载可能指向自己（`PoolConverter` 的 host 就是它自己）
    if (seen.has(id)) return undefined;
    seen.add(id);

    // ── 直接命中主干 ──
    const meta = metaById.get(id);
    const pos = positions.get(id);
    if (meta && pos && !isMountLayer(meta.layer)) {
      return anchorOf(id);
    }

    // ── ★ v28：类 id → 方法节点 id ──
    //
    //   方法级视图里，节点是方法级的（`X#toVOList`），
    //   而挂载的 host/from/to 有时是类级的（`X`）——
    //   直接查表查不到，得先换成方法节点 id。
    if (!id.includes('#')) {
      const methodNode = methodNodeOf(id);
      if (methodNode) {
        const m2 = metaById.get(methodNode);
        const p2 = positions.get(methodNode);
        if (m2 && p2 && !isMountLayer(m2.layer)) {
          return anchorOf(methodNode);
        }
      }
    }

    // ── 指向挂载节点 → 顺着它再找一层主干 ──
    const mount = mounts.find((m) => m.unitId === id);
    if (mount) {
      const viaHost = trunkAnchorOf(mount.host, seen);
      if (viaHost !== undefined) return viaHost;
      const viaFrom = trunkAnchorOf(mount.from, seen);
      if (viaFrom !== undefined) return viaFrom;
      const viaTo = trunkAnchorOf(mount.to, seen);
      if (viaTo !== undefined) return viaTo;
    }

    // ── ★ v28：退到**边的另一端** ──
    //
    //   「谁调用了它」或「它调用了谁」——
    //   那个端点通常在主干上。
    //
    //   ★ 真实场景：
    //     `PoolService` ──调用──> `PoolConverter#toVO`
    //     而 `PoolConverter` 的 mount host 恰恰是**它自己** ——
    //     顺着 host/from/to 找不到主干，只能从边找。
    for (const e of edges) {
      const other = e.from === id ? e.to : e.to === id ? e.from : undefined;
      if (!other) continue;
      const otherMeta = metaById.get(other);
      const otherPos = positions.get(other);
      if (otherMeta && otherPos && !isMountLayer(otherMeta.layer)) {
        return anchorOf(other);
      }
    }
    return undefined;
  };

  // 聚合所有关联，不再用「最上游的一条」替代多方使用关系。
  // Set 按节点去重，避免重复的方法挂载改变布局权重。
  const trunkRefs = new Map<string, Set<string>>();
  const supportData = new Map<string, Set<string>>();
  const addTrunkRef = (unitId: string, ref: string): void => {
    const refs = trunkRefs.get(unitId) ?? new Set<string>();
    refs.add(ref);
    trunkRefs.set(unitId, refs);
  };
  const relate = (rawId: string, rawRef: string): void => {
    const id = mountNodeIdOf(rawId);
    const ref = mountNodeIdOf(rawRef);
    const node = metaById.get(id);
    const other = metaById.get(ref);
    if (!node || !other || !isMountLayer(node.layer)) return;
    if (!isMountLayer(other.layer)) addTrunkRef(id, ref);
    if (node.layer === 'data' && other.layer === 'support') {
      const related = supportData.get(ref) ?? new Set<string>();
      related.add(id);
      supportData.set(ref, related);
    }
  };
  for (const m of mounts) {
    for (const ref of [m.host, m.from, m.to]) {
      if (!ref) continue;
      relate(m.unitId, ref);
      relate(ref, m.unitId);
    }
  }
  for (const e of edges) {
    relate(e.from, e.to);
    relate(e.to, e.from);
  }
  const mean = (values: number[]): number | undefined =>
    values.length ? values.reduce((sum, value) => sum + value, 0) / values.length : undefined;
  const directAnchorOf = (id: string): number | undefined =>
    mean([...(trunkRefs.get(id) ?? [])].sort().map(anchorOf));

  // 直接参与主干的数据优先留在上方；仅与支撑相关的数据随后随局部组定位。
  for (const m of dataMounts) {
    const aCenter = trunkAnchorOf(m.from);
    const bCenter = trunkAnchorOf(m.to);
    const hCenter = aCenter === undefined && bCenter === undefined ? trunkAnchorOf(m.host) : undefined;
    if (aCenter === undefined && bCenter === undefined && hCenter === undefined) continue;
    const anchor = aCenter !== undefined && bCenter !== undefined
      ? (aCenter + bCenter) / 2
      : (aCenter ?? bCenter ?? hCenter)!;
    dataItems.push({ unitId: mountNodeIdOf(m.unitId), anchor });
  }
  // 同一数据体仍只画一个框，但保留最早的直接链路作为视觉归属；
  // 其它关联由 trunkRefs/supportData 继续参与转换局部组定位。
  const firstDataAnchor = new Map<string, number>();
  for (const item of dataItems) {
    const current = firstDataAnchor.get(item.unitId);
    if (current === undefined || item.anchor < current) firstDataAnchor.set(item.unitId, item.anchor);
  }
  for (let index = dataItems.length - 1; index >= 0; index--) {
    const item = dataItems[index]!;
    item.anchor = firstDataAnchor.get(item.unitId)!;
    if (dataItems.findIndex((candidate) => candidate.unitId === item.unitId) !== index) {
      dataItems.splice(index, 1);
    }
  }

  // ★★★ v33：**支撑层的两个去处** ──
  //   · `supportBesideItems` —— 跟着某个数据体的（排到数据体那一侧）
  //   · `supportBelowItems`  —— 其余的（排在主干下方）
  let supportBesideItems: MountItem[] = [];
  let supportBelowItems: MountItem[] = [];

  // ── ② 支撑层 —— 锚在宿主上 ──
  //
  // ★★★ v33：**支撑层要跟着「它加工的数据体」走** ★★★
  // ══════════════════════════════════════════════════════════
  //
  // ★ 问题（用户反馈）：
  //   「有的绿色线条指向支撑层，是不是有的数据体是支撑层 convert 处理的」
  //   —— 用户自己也察觉到了：**支撑层和数据体是一伙的**，
  //   不该被分到两个大区（数据体在上、支撑层在下）❌
  //
  // ★ 旧实现：支撑层的锚点**只**来自 `host` ——
  //   于是 `convert` 和它加工的 `XxxVO` 落在**不同的区**，
  //   视觉上「不相关」，但语义上它们是**一对** ❌
  //
  // ★ 新做法（**纯数据驱动**，不认名字）：
  //   ① 建「数据体 → 锚点」索引
  //   ② 某个支撑层如果出现在某个数据体的
  //      `host` / `from` / `to` 里 → 它的锚点**跟那个数据体**走
  //   ③ 多个数据体都指向它 → 取**最靠上游**的那个（同一口径）
  //
  // ★ 这样 `convert` 和它加工的数据体落在**同一个区** ——
  //   「这俩是一伙的」一眼看得出来 ✅
  {
    const supportFollowsData = new Map<string, number>();
    for (const [supportId, related] of supportData) {
      const anchors = [...related].sort()
        .map(directAnchorOf)
        .filter((anchor): anchor is number => anchor !== undefined);
      const hostAnchor = directAnchorOf(supportId);
      // 调用方和直接使用的数据共同决定位置，不因某个上游 DTO 把转换器拉走。
      if (hostAnchor !== undefined) anchors.push(hostAnchor);
      const anchor = mean(anchors);
      if (anchor !== undefined) supportFollowsData.set(supportId, anchor);
    }

    // ★★★ v33：**跟着数据体的支撑层 → 排到数据体那一侧** ★★★
    //
    //   ★ 为什么：
    //     数据体在上、支撑层在下的**硬编码分区**，
    //     让「convert 加工 XxxVO」这对关系**跨了主干** ——
    //     要跨过整条主干才能看到它们是一对 ❌
    //
    //   ★ 新做法：
    //     凡是**跟着某个数据体**的支撑层，
    //     直接排到**数据体那一侧**（上方），
    //     并且**紧挨着**那个数据体 ——
    //     「这俩是一伙的」不用看线就知道 ✅
    //
    //   ★ 剩下的支撑层（纯工具 / 配置）→ 仍然排在**下方**，
    //     保持「挂在链路上」的原语义 ✅
    const supportBeside: MountItem[] = [];
    const supportBelow: MountItem[] = [];

    for (const node of mountNodes.filter((n) => n.layer === 'support')) {
      const follows = supportFollowsData.get(node.id);
      const anchor = follows ?? directAnchorOf(node.id) ?? trunkAnchorOf(node.id);
      if (anchor === undefined) continue;
      (follows === undefined ? supportBelow : supportBeside).push({ unitId: node.id, anchor });
    }

    // ★ 跟着数据体的支撑层 → 排到**数据体那一侧** ✅
    //   （横向模式 = 上方；纵向模式 = 左侧）
    // ★ 其余支撑层 → 主干**下方**
    //
    // ★ 注意：真正的 `placeMounts` 调用放在**后面** ——
    //   `placeMounts` 是个 `const` 箭头函数，
    //   在它定义之前调用会踩 TDZ ❌
    supportBesideItems = supportBeside;
    supportBelowItems = supportBelow;
  }

  /**
   * ★★★ v29：支撑层同样**去重** —— 同一个框只排一次 ★★★
   *
   * ★ 支撑层也可能有多条挂载记录
   *   （同一个 util 被多个方法用 —— 各有一条记录）。
   * ★ 取**最靠上游**的那条（和数据体一个口径）。
   *
   * ★★★ v33：**两个去处各自去重** ★★★
   *   （同一个框只会出现在其中一个去处里）
   */
  {
    const dedupe = (items: MountItem[]): void => {
      const firstAnchor = new Map<string, number>();
      for (const it of items) {
        const cur = firstAnchor.get(it.unitId);
        if (cur === undefined || it.anchor < cur) {
          firstAnchor.set(it.unitId, it.anchor);
        }
      }
      for (const it of items) {
        it.anchor = firstAnchor.get(it.unitId)!;
      }
      const seen = new Set<string>();
      for (let i = items.length - 1; i >= 0; i--) {
        const id = items[i]!.unitId;
        if (seen.has(id)) {
          items.splice(i, 1);
        } else {
          seen.add(id);
        }
      }
    };
    dedupe(supportBesideItems);
    dedupe(supportBelowItems);
  }

  // 只在支撑处理中出现的数据体，与关联支撑节点同侧、同组。
  // 若同一数据体关联多个支撑，取这些支撑的平均位置，仍只绘制一次。
  const lowerDataItems: MountItem[] = [];
  const placedData = new Set(dataItems.map((item) => item.unitId));
  for (const node of mountNodes.filter((n) => n.layer === 'data')) {
    if (placedData.has(node.id)) continue;
    const partners = [...supportBesideItems, ...supportBelowItems]
      .filter((item) => supportData.get(item.unitId)?.has(node.id));
    const anchor = mean(partners.map((item) => item.anchor)) ?? trunkAnchorOf(node.id);
    if (anchor === undefined) continue;
    const upper = partners.some((item) => supportBesideItems.includes(item));
    (upper || !partners.length ? dataItems : lowerDataItems).push({ unitId: node.id, anchor });
  }

  /**
   * ★★★ v29：**六区分段** —— 挂载框落在哪一段。
   *
   * ★ 判据：**离哪个主干带最近** —— 而不是「落在哪个区间里」。
   *
   *   ★ 为什么用「最近」：
   *     带与带之间有 `BAND_GAP`（96px）的空隙，
   *     空隙里的锚点**不属于任何一段** ——
   *     用区间判定会漏掉它们（v29 初版的 bug）。
   *     用「最近」判定，空隙里的锚点会归到**相邻的段** ✅
   *
   * ★ 返回值：该段的标识（层的 lo 值）。
   * ★ 找不到任何主干带 → undefined（走整行排布兜底）。
   */
  const segmentOf = (
    anchor: number,
  ): { lo: number; hi: number; layer: string } | undefined => {
    let best: { lo: number; hi: number; layer: string } | undefined;
    let bestDist = Infinity;
    for (const layer of ['entry', 'function', 'foundation']) {
      const r = bandRange.get(layer);
      if (!r) continue;
      // ★ 到该带**中心**的距离
      const center = (r.lo + r.hi) / 2;
      const dist = Math.abs(anchor - center);
      if (dist < bestDist) {
        bestDist = dist;
        best = { ...r, layer };
      }
    }
    return best;
  };

  /**
   * ★★★★ v35：**列池状态** —— 同一个「口袋」里的所有挂载**共享**。
   *
   * ★ 为什么必须共享：
   *   数据体和「跟着数据体的支撑层」都在**同一侧**（上/左）——
   *   若它们各自独立选列 → 会选到**同一个列** → 框重叠 ❌
   *   共享后 → 支撑层自动排到数据体**没占用的列**或**下一排** ✅
   */
  interface ColumnPool {
    /** 所有可用的列心（推进方向坐标）。 */
    columns: number[];
    /** 已占用的列。 */
    used: Set<number>;
    /** 列 → 已放框数（决定排号）。 */
    rows: Map<number, number>;
    /** 网格的推进方向尺寸（列宽）。 */
    alongSize: number;
    /**
     * ★ v35：这个口袋里**最高的框**（横截面尺寸）—— 决定「排」的步进。
     *
     * ★ 必须是**口袋级**而不是**调用级**：
     *   数据体和支撑层共享上口袋，若各算各的步进，
     *   同一列上「数据体第 2 排」和「支撑层第 1 排」会撞在一起 ❌
     */
    crossSize: number;
  }

  /**
   * ★ 构建列池 —— 三条带共享的网格槽位。
   *
   * ★ 用**带间空隙**扩列 —— 带的推进方向区间是 `[lo, hi]`，
   *   但相邻带之间有 `BAND_GAP`（96px）的空隙，
   *   那段空隙**正好可以放一列** → 每条带能放 2 列 ✅
   */
  const buildColumnPool = (items: MountItem[]): ColumnPool => {
    const alongGap = MOUNT_GRID_GAP;

    // ── 全局网格的「列宽」——
    //   横向模式：所有挂载框宽度固定 MOUNT_W → 列宽统一 ✅
    //   纵向模式：高度可变 → 取最大值（保守，保证不重叠）
    const alongSize = (() => {
      if (direction === 'horizontal') return MOUNT_W;
      let mx = MOUNT_H;
      for (const it of items) {
        const meta = metaById.get(it.unitId);
        mx = Math.max(mx, meta ? mountHeightOf(meta) : MOUNT_H);
      }
      return mx;
    })();

    const columns: number[] = [];
    const segs = [...bandRange.entries()]
      .map(([l, r]) => ({ layer: l, lo: r.lo, hi: r.hi }))
      .sort((a, b) => a.lo - b.lo);
    for (const s of segs) {
      const len = Math.abs(s.hi - s.lo);
      // ── 本段能放几列 ──
      const cols = Math.max(
        1,
        Math.floor((len + alongGap) / (alongSize + alongGap)),
      );
      for (let i = 0; i < cols; i++) {
        columns.push(s.lo + alongSize / 2 + i * (alongSize + alongGap));
      }
      // ★ 带**右边**的空隙 → 还能再放一列（借给邻段用）★★
      const gapCols = Math.max(
        0,
        Math.floor((BAND_GAP + alongGap) / (alongSize + alongGap)),
      );
      for (let i = 0; i < gapCols; i++) {
        columns.push(
          s.hi + alongSize / 2 + alongGap + i * (alongSize + alongGap),
        );
      }
    }
    // ★ 按位置排序 —— 列池是**有序**的，方便「就近借用」
    columns.sort((a, b) => a - b);

    // ★★★ v35：这个口袋里**最高的框**（横截面尺寸）—— 决定「排」的步进
    //
    //   ★ 为什么按**最大值**而不是各自高度累加：
    //     同一排里的框**高度可能不同**（有的数据体有字段、有的没有）。
    //     若按各自高度累加，下一排的起点就不统一 → 排与排之间会错位 ❌
    //     用最大值 → 每一排的基线**整齐对齐** → 视觉上是真正的「几排」✅
    //
    //   ★ 横向模式：横截面 = y → 取最大高度
    //   ★ 纵向模式：横截面 = x → 宽度固定 MOUNT_W → 用 MOUNT_W
    const crossSize = (() => {
      if (direction !== 'horizontal') return MOUNT_W;
      let mx = MOUNT_H;
      for (const it of items) {
        const meta = metaById.get(it.unitId);
        mx = Math.max(mx, meta ? mountHeightOf(meta) : MOUNT_H);
      }
      return mx;
    })();

    return {
      columns,
      used: new Set<number>(),
      rows: new Map<number, number>(),
      alongSize,
      crossSize,
    };
  };

  const placeMounts = (
    items: MountItem[],
    side: '-' | '+',
    base: number,
    pool: ColumnPool,
  ): void => {
    if (!items.length) return;

    // ══════════════════════════════════════════════════════════
    // ★★★ v29：**按段分组** —— 「靠近对应的入口 / 功能 / 基础层」
    // ══════════════════════════════════════════════════════════
    //
    //   ★ 用户原话：
    //     「围绕链条，有左上/下，中上/下，右上/下，
    //       尽量将数据体和支撑层靠近对应的入口、功能、基础层，
    //       不要串在一起」
    //
    //   ★ 做法：
    //     ① 按 `anchor` **最近的**主干带分组
    //     ② 段内按锚点排序 → 整簇**以簇心为基准**排开
    //     ③ 溢出由**防重叠 pass**兜底
    const segmentGroups = new Map<string, { layer: string; items: MountItem[] }>();
    const looseItems: MountItem[] = [];

    for (const it of items) {
      const seg = segmentOf(it.anchor);
      if (!seg) {
        looseItems.push(it);
        continue;
      }
      const key = `${seg.layer}@${Math.round(seg.lo)}`;
      const entry = segmentGroups.get(key) ?? { layer: seg.layer, items: [] };
      entry.items.push(it);
      segmentGroups.set(key, entry);
    }

    // ══════════════════════════════════════════════════════════
    // ★★★★ v35：**跨带网格** —— 三段共享的列位
    // ══════════════════════════════════════════════════════════
    //
    //   ★ 关键设计：
    //     每个「段」有自己的**首选列区间**（本段的推进方向范围）。
    //     但实际分配时，**优先填自己段的列**，
    //     填满了就**借用邻段的空列**（全局列池），
    //     这样数量多时能横向铺开，而不是竖着叠成一根柱 ✅
    //
    //   ★ 列池由 `buildColumnPool` 构建，**同一个口袋的所有调用共享** ——
    //     数据体 + 跟着数据体的支撑层都在上方 → 不能各自选列 ✅
    const crossGap = MOUNT_ROW_GAP;
    const { columns, used: usedColumns, rows: rowOfColumn } = pool;

    /**
     * ★ 段内排布 —— **跨带网格**：一格一格铺开。
     *
     * @param group  这一段的框
     */
    const placeInSegment = (
      group: MountItem[],
      seg: { lo: number; hi: number },
      layer: string,
    ): void => {
      // ★ 区自己的**横截面**范围 —— 挂载贴着**自己这一段**排
      const ze = zoneExtent.get(layer);
      // ★ 兜底：没有该段信息时用全局范围
      const zoneLo = ze?.lo ?? trunkTop;
      const zoneHi = ze?.hi ?? trunkBottom;

      // ★ 按锚点排序（锚点 = 挂载的「语义位置」，决定先放哪个）
      const sorted = [...group].sort((a, b) => a.anchor - b.anchor);

      // ══════════════════════════════════════════════════════════
      // ★ 分配：每个框 → (列, 排)
      // ══════════════════════════════════════════════════════════
      //
      //   ★ 策略（v35）：
      //     · **首选离锚点最近的空列** ——
      //       锚点 = 挂载的「语义位置」
      //       （数据体 = 上游→下游的中点；支撑层 = 宿主所在位置）
      //       ⇒ 选最近的列 → 位置语义**完整保留** ✅
      //     · 同段内已占用的列 → 顺延到该段的下一个空列
      //     · 全局列池用尽 → 复用**最靠近锚点**的列，往下加排
      //     · 同一列上，第 n 个框 → 第 n 排（cross 方向）
      //
      //   ★ 为什么「按锚点选列」而不是「按段选列」：
      //     一个数据体从「功能」流到「基础」，
      //     它的锚点在**两段之间** ——
      //     若强行钉到「基础段」的列，就丢掉了「它在中间」这个信息 ❌
      //     按锚点选最近的列 → 它就落在两段之间的**空隙列**上 ✅
      for (const it of sorted) {
        // ── 选列 ──
        //
        //   ★★★ v35：**按锚点选最近的空列**，但**不许越过宿主那一侧** ★★★
        //
        //   ★ 「不许越过」的准确含义：
        //     挂载只允许落在**自己这一段**以及**紧邻的空隙列**里 ——
        //     也就是「宿主所在段的区间」向两侧各扩一列。
        //     ⇒ 「功能段的支撑层」绝不会跑到「入口段的列」上去 ❌
        //     ⇒ 但「功能 → 基础」中点的数据体，
        //     其锚点落在**两段之间的空隙** → 允许落在那个空隙列 ✅
        //
        //   ★ 为什么用「区间 + 扩展」而不是「距离比较」：
        //     距离比较会出现「两边差不多近 → 随机落到更远的那侧」，
        //     而**区间**能确定性地表达「属于哪一段」 ✅
        const laneLo = seg.lo - pool.alongSize - MOUNT_GRID_GAP;
        const laneHi = seg.hi + pool.alongSize + MOUNT_GRID_GAP;

        let col: number | undefined;
        let bestDist = Infinity;
        // ① 区间内的空列 → 取离锚点最近的
        for (const c of columns) {
          if (usedColumns.has(c)) continue;
          if (c < laneLo - 1 || c > laneHi + 1) continue;
          const d = Math.abs(c - it.anchor);
          if (d < bestDist) {
            bestDist = d;
            col = c;
          }
        }
        // ② 区间内满了 → 全局最近的空列（跨段借位）
        if (col === undefined) {
          bestDist = Infinity;
          for (const c of columns) {
            if (usedColumns.has(c)) continue;
            const d = Math.abs(c - it.anchor);
            if (d < bestDist) {
              bestDist = d;
              col = c;
            }
          }
        }
        // ★ 全局列池都占满了 → 复用**离锚点最近**的列，往下加排
        if (col === undefined) {
          let nearest = Infinity;
          for (const c of columns) {
            const d = Math.abs(c - it.anchor);
            if (d < nearest) {
              nearest = d;
              col = c;
            }
          }
          col ??= (seg.lo + seg.hi) / 2;
        }

        usedColumns.add(col);
        const row = rowOfColumn.get(col) ?? 0;
        rowOfColumn.set(col, row + 1);

        // ── 落位 ──
        // ★ 推进方向：**列心**，但**保留锚点在列内的偏移** ★
        //
        //   ★ 为什么：
        //     一个数据体从「功能」流到「基础」，锚点落在两段**之间**。
        //     若硬钉在列心 → 它的位置会偏离「真正的中点」，
        //     甚至可能跑到离宿主更远的那一侧 ❌
        //     保留列内偏移 → 位置语义完整保留 ✅
        //
        //   ★ 但要**夹在列内**（不能让框越出自己那一列，
        //     否则会和相邻列的框重叠）❌
        const colHalf = pool.alongSize / 2;
        const alongPos = Math.max(
          col - colHalf,
          Math.min(it.anchor, col + colHalf),
        );

        // ★ 横截面：第 row 排 → 沿 cross 往外叠
        //
        //   ★ 排间距用**该口袋的最大框尺寸**做步进 → 绝不重叠 ✅
        //     横向模式：横截面 = y，步进 = 最高框高 + 间距
        //     纵向模式：横截面 = x，步进 = 框宽 + 间距
        const crossStride = pool.crossSize + crossGap;
        const cross = row * crossStride;

        setMountPosInZone(it.unitId, alongPos, cross, side, zoneLo, zoneHi);
      }
    };

    /**
     * ★ 落位 —— 把一个挂载框写到 `positions`（**贴着某一段**）。
     *
     * @param along  推进方向的**中心**（不是左边）
     * @param cross  离挂载行的距离（**正数**，往外叠用）
     * @param zoneLo 段的横截面**起点**（上边 / 左边）
     * @param zoneHi 段的横截面**终点**（下边 / 右边）
     */
    const setMountPosInZone = (
      unitId: string,
      along: number,
      cross: number,
      side: '-' | '+',
      zoneLo: number,
      zoneHi: number,
    ): void => {
      const meta = metaById.get(unitId);
      // ★ 横截面尺寸 —— 决定挂载行离主干多远
      const crossSize = meta
        ? direction === 'horizontal'
          ? mountHeightOf(meta)
          : MOUNT_W
        : MOUNT_H;

      if ((direction as CanvasDirection) === 'horizontal') {
        // ★ side '-' = 数据体行在段的**上方**（y 更小）
        const y =
          side === '-'
            ? zoneLo - MOUNT_ROW_OFFSET - crossSize - cross
            : zoneHi + MOUNT_ROW_OFFSET + cross;
        // ★ along 是**中心**，宽度固定 `MOUNT_W`
        positions.set(unitId, { x: along - MOUNT_W / 2, y });
      } else {
        // ★ side '-' = 数据体行在段的**左侧**（x 更小）
        const x =
          side === '-'
            ? zoneLo - MOUNT_ROW_OFFSET - MOUNT_W - cross
            : zoneHi + MOUNT_ROW_OFFSET + cross;
        // ★ 纵向模式：推进方向是 y，高度可变（数据体可达 154px）
        const h = meta ? mountHeightOf(meta) : MOUNT_H;
        positions.set(unitId, { x, y: along - h / 2 });
      }
    };

    /**
     * ★ 落位 —— 把一个挂载框写到 `positions`。
     *
     * @param along  推进方向的**中心**（不是左边）
     * @param cross  离挂载行的距离（**正数**，往外叠用）
     */
    const setMountPos = (
      unitId: string,
      along: number,
      cross: number,
      side: '-' | '+',
      base: number,
    ): void => {
      const meta = metaById.get(unitId);
      // ★ 横截面尺寸 —— 决定挂载行离主干多远
      const crossSize = meta
        ? direction === 'horizontal'
          ? mountHeightOf(meta)
          : MOUNT_W
        : MOUNT_H;

      if ((direction as CanvasDirection) === 'horizontal') {
        // ★ side '-' = 数据体行在主干**上方**（y 更小）
        const y =
          side === '-'
            ? base - MOUNT_ROW_OFFSET - crossSize - cross
            : base + MOUNT_ROW_OFFSET + cross;
        // ★ along 是**中心**，宽度固定 `MOUNT_W`
        positions.set(unitId, { x: along - MOUNT_W / 2, y });
      } else {
        // ★ side '-' = 数据体行在主干**左侧**（x 更小）
        const x =
          side === '-'
            ? base - MOUNT_ROW_OFFSET - MOUNT_W - cross
            : base + MOUNT_ROW_OFFSET + cross;
        // ★ 纵向模式：推进方向是 y，高度可变（数据体可达 154px）
        const h = meta ? mountHeightOf(meta) : MOUNT_H;
        positions.set(unitId, { x, y: along - h / 2 });
      }
    };

    // ── 逐段排布 ──
    for (const [, entry] of segmentGroups) {
      const seg = segmentOf(entry.items[0]!.anchor)!;
      placeInSegment(entry.items, seg, entry.layer);
    }

    // ── 找不到段的（游离挂载）→ 排在最后一段之后 ──
    if (looseItems.length) {
      // ★ 推进方向的**末尾** ——
      //   横向模式是 x 的最大值，纵向模式是 y 的最大值。
      const lastSeg =
        bandRange.get('foundation') ?? bandRange.get('function') ?? bandRange.get('entry');
      const endOfTrunk =
        direction === 'horizontal'
          ? (lastSeg?.hi ?? trunkBottom)
          : (lastSeg?.hi ?? trunkBottom);
      let cursor = endOfTrunk + SEGMENT_GAP;
      for (const it of looseItems) {
        const meta = metaById.get(it.unitId);
        const sz =
          direction === 'horizontal'
            ? MOUNT_W
            : meta
              ? mountHeightOf(meta)
              : MOUNT_H;
        setMountPos(it.unitId, cursor + sz / 2, 0, side, base);
        cursor += sz + MOUNT_ROW_GAP;
      }
    }
  };

  // ══════════════════════════════════════════════════════════
  // ★★★★ v35：**口袋与列池的分配**
  // ══════════════════════════════════════════════════════════
  //
  //   ★ 三个调用分属**两个口袋**：
  //     · 上/左口袋（side '-'）= 数据体 + 跟着数据体的支撑层
  //     · 下/右口袋（side '+'）= 其余支撑层
  //
  //   ★ **同一个口袋的调用必须共享列池** ——
  //     否则数据体和支持层会选到**同一个列** → 框重叠 ❌
  //
  //   ★ 跨口袋不共享 —— 它们在主干的**两侧**，物理上不冲突 ✅
  const upperItems = [...dataItems, ...supportBesideItems];
  const lowerItems = [...lowerDataItems, ...supportBelowItems];
  const upperPool = buildColumnPool(upperItems);
  const lowerPool = buildColumnPool(lowerItems);

  // 同侧节点一起分配槽位，避免先排完所有数据体再把转换器挤到最外排。
  placeMounts(upperItems, '-', trunkTop, upperPool);
  placeMounts(lowerItems, '+', trunkBottom + MOUNT_ROW_OFFSET, lowerPool);

  // ══════════════════════════════════════════════════════════
  // ★★★ v28：没有挂载点的「孤儿」挂载节点
  // ══════════════════════════════════════════════════════════
  //
  //   ★ 数据体 / 支撑层里，有一部分**不属于任何挂载点**
  //     （比如它只是「被引用」，但没有构成流动或挂载关系）。
  //   ★ 还有一部分是**链路上的参与者**（比如 `PoolConverter#toVO`
  //     —— 它被 `PoolService` 调用，但内核没有为它生成挂载记录）。
  //
  //   ★ v28 的处理：按**边**找它在主干上的位置 ——
  //     「谁调用了它」/「它调用了谁」，
  //     那一端通常在主干带里。
  //     找到就挂在那一段（横切在上/下方），
  //     找不到才排到末尾兜底。
  const orphans = mountNodes.filter((n) => !positions.has(n.id));
  if (orphans.length) {
    // ── 先按边找锚点 ──
    const anchored: MountItem[] = [];
    const unanchored: string[] = [];
    for (const n of orphans) {
      let anchor: number | undefined;
      for (const e of edges) {
        const other = e.from === n.id ? e.to : e.to === n.id ? e.from : undefined;
        if (!other) continue;
        const otherMeta = metaById.get(other);
        const otherPos = positions.get(other);
        if (otherMeta && otherPos && !isMountLayer(otherMeta.layer)) {
          anchor = anchorOf(other);
          break;
        }
      }
      if (anchor === undefined) unanchored.push(n.id);
      else anchored.push({ unitId: n.id, anchor });
    }

    // ── 有锚点的 → 挂到对应那一段（横向模式下「上方」是数据体，撑住层次）──
    //
    //   ★ 支撑层 / 未分类统一排在**下方** ——
    //     它们不是「层间流动的载体」，不该占用上方那条数据体行。
    //
    //   ★ v35：与「其余支撑层」**共享下口袋的列池** → 不会撞列 ✅
    placeMounts(anchored, '+', trunkBottom + MOUNT_ROW_OFFSET, lowerPool);

    // ── 真孤儿 → 排在末尾兜底 ──
    if (unanchored.length) {
      const tailOffset = offset;
      const orphanBase = trunkBottom + MOUNT_ROW_OFFSET * 2;
      // ★★★ v29：兜底行也要**保证不重叠** ★★★
      //
      //   旧实现按固定的 `MOUNT_H`（34px）步进 ——
      //   但数据体框会**撑高**（有字段时可达 154px），
      //   于是相邻的两个孤儿框**压在一起** ❌
      //
      //   现在按每个框的**实际高度**累加。
      let cursor = tailOffset;
      unanchored.forEach((id) => {
        const meta = metaById.get(id);
        if ((direction as CanvasDirection) === 'horizontal') {
          positions.set(id, { x: cursor, y: orphanBase });
          cursor += MOUNT_W + MOUNT_ROW_GAP;
        } else {
          // ★ 纵向模式：推进方向是 y ——
          //   步进必须按**实际高度**算（数据体框可达 154px），
          //   否则相邻的孤儿框会压在一起 ❌
          const h = meta ? mountHeightOf(meta) : MOUNT_H;
          positions.set(id, { x: orphanBase, y: cursor });
          cursor += h + MOUNT_ROW_GAP;
        }
      });
    }
  }

  // ══════════════════════════════════════════════════════════
  // ★★★ v29：**最终防重叠** —— 「任何情况下都不会互相遮挡」
  // ══════════════════════════════════════════════════════════
  //
  //   ★ 用户原话：
  //     「当前还是会有存在不同node间重复遮挡的问题，
  //       首先保障任何情况下都不会互相遮挡」
  //
  //   ★ 设计原则（v29 修正）：
  //     **只挪真正重叠的，不挪不重叠的**。
  //     之前的版本把所有节点都重算了一遍 ——
  //     于是「挂载对齐锚点」的语义被破坏了
  //     （挂载框不再正对它的宿主节点）。
  //
  //   ★ 做法：
  //     ① 只处理**挂载节点** —— 主干节点的位置是布局的**核心语义**
  //        （等距三层、层内竖排），绝不能动。
  //     ② 两两检查**真实重叠**（两个矩形有交集）。
  //     ③ 重叠了 → 沿推进方向推开（推到对方的外侧），
  //        推不开就沿横截方向让开（换一行）。
  //     ④ **不重叠 → 一点不动** ✅
  {
    /**
     * ★ 节点在两个轴上的尺寸。
     *
     * ★ `alongSize` = 推进方向的长度（x / y）
     * ★ `crossSize` = 横截方向的长度（y / x）
     */
    const sizeOf = (id: string): { alongSize: number; crossSize: number } => {
      const meta = metaById.get(id);
      if (!meta) return { alongSize: NODE_W, crossSize: NODE_H };
      if (isMountLayer(meta.layer)) {
        // ★ 挂载：推进方向长度 = 宽度（横向）/ 高度（纵向）
        //   横截方向长度 = 高度（横向）/ 宽度（纵向）
        return direction === 'horizontal'
          ? { alongSize: MOUNT_W, crossSize: mountHeightOf(meta) }
          : { alongSize: mountHeightOf(meta), crossSize: MOUNT_W };
      }
      // ★ 主干：推进方向 = NODE_W / NODE_H，横截方向反之
      return direction === 'horizontal'
        ? { alongSize: NODE_W, crossSize: heightOf(meta) }
        : { alongSize: heightOf(meta), crossSize: NODE_W };
    };

    /** ★ 挂载节点（可动）+ 主干节点（不可动，但参与冲突判定）。 */
    interface Box {
      id: string;
      /** 推进方向的**中心** */
      along: number;
      /** 横截方向的**起点** */
      cross: number;
      /** 推进方向的长度 */
      w: number;
      /** 横截方向的长度 */
      h: number;
      movable: boolean;
    }

    const boxes: Box[] = [];
    for (const [id, pos] of positions) {
      const meta = metaById.get(id);
      if (!meta) continue;
      const { alongSize, crossSize } = sizeOf(id);
      const isMount = isMountLayer(meta.layer);
      boxes.push({
        id,
        along: direction === 'horizontal' ? pos.x + alongSize / 2 : pos.y + alongSize / 2,
        cross: direction === 'horizontal' ? pos.y : pos.x,
        w: alongSize,
        h: crossSize,
        movable: isMount,
      });
    }

    /** ★ 真实重叠判定 —— 两个矩形有交集。 */
    const overlaps = (a: Box, b: Box): boolean =>
      Math.abs(a.along - b.along) < (a.w + b.w) / 2 &&
      a.cross < b.cross + b.h &&
      b.cross < a.cross + a.h;

    /** ★ 挂载节点按「沿推进方向」排序 —— 从左到右依次处理。 */
    const movableBoxes = boxes
      .filter((b) => b.movable)
      .sort((a, b) => a.along - b.along);

    /** ★ 已定稿的框（含所有主干节点）。 */
    const settled: Box[] = boxes.filter((b) => !b.movable);

    /**
     * ★★★ v29：**槽位搜索** —— 保证**任何情况下都不重叠** ★★★
     *
     * ══════════════════════════════════════════════════════════════
     * ★ 算法
     * ══════════════════════════════════════════════════════════════
     *
     *   对每个挂载框：
     *     ① 沿着**横截轴**从「贴近主干」的位置开始，
     *        一步步往外扫（步进 = 自身高度 + 间距）；
     *     ② 找到第一个**不与任何已定稿框重叠**的位置 → 落位 ✅
     *     ③ 扫完一圈还找不到 → 沿**推进轴**让开一点再试
     *
     * ══════════════════════════════════════════════════════════════
     * ★ 为什么这样一定能收敛
     * ══════════════════════════════════════════════════════════════
     *
     *   横截轴是**无界**的 —— 只要一直往外扫，
     *   总会找到一块空地（前面定稿的框是有限的）。
     *   所以**必然**能找到不重叠的位置 ✅
     *
     * ══════════════════════════════════════════════════════════════
     * ★ 为什么沿横截轴扫，而不是沿推进轴
     * ══════════════════════════════════════════════════════════════
     *
     *   六区布局里，**横截轴**才是「往外叠」的方向 ——
     *   同一区的框本来就该在横截方向上排开。
     *   沿推进轴推会破坏「归到哪一区」的语义 ❌
     *
     * ★ 但**跨区**冲突（不同区的框撞上了）怎么办？
     *   它们的横截区间**不相交**（一上一下 / 一左一右），
     *   所以横截扫描时不会撞到它们 ——
     *   只有推进区间相交才会撞上，那就沿推进轴让开。
     */
    /**
     * ★★★★ v35：**网格行高** —— 防重叠 pass 的横截面步进。
     *
     * ★ 为什么要统一：
     *   网格布局已经把绝大多数框排整齐了，
     *   这个 pass 只是**兜底**（万一有漏网之鱼）。
     *   兜底时必须**按整行跳**，否则会把排的整齐感打破 ❌
     *
     * ★ 横向模式：横截面 = y → 步进 = 最高框高 + 行间距
     * ★ 纵向模式：横截面 = x → 步进 = 框宽 + 行间距
     */
    const gridStride = (() => {
      if (direction !== 'horizontal') return MOUNT_W + MOUNT_ROW_GAP;
      let mx = MOUNT_H;
      for (const b of movableBoxes) mx = Math.max(mx, b.h);
      return mx + MOUNT_ROW_GAP;
    })();

    for (const b of movableBoxes) {
      let along = b.along;
      let cross = b.cross;

      // ★ 沿横截轴**逐步往外扫** ——
      //   起点就是当前 cross（贴着主干的理想位置）。
      let found = false;
      for (let step = 0; step < 200; step++) {
        const candidate: Box = { ...b, along, cross };
        const hit = settled.find((s) => overlaps(candidate, s));
        if (!hit) {
          found = true;
          break;
        }
        // ★ 撞上了 → **跳一整行**（v35：网格步进，不是自身高度）★★
        //   ★ 为什么要按整行跳：
        //     v29 按「自身高度 + 间距」挪 → 落点是**任意偏移**，
        //     排与排之间**错位** → 网格的整齐感被破坏 ❌
        //     按整行跳 → 落点永远是**网格行** → 排严格对齐 ✅
        //
        //   ★ 方向：**远离主干** ——
        //   数据体行在主干上方/左侧 → 往上/往左挪；
        //   支撑层行在主干下方/右侧 → 往下/往右挪。
        const outward = b.cross <= trunkCrossCenter ? -gridStride : gridStride;
        cross += outward;
      }

      // ★ 横截轴扫完还撞 → 沿**推进轴**让开一点，再扫一轮
      if (!found) {
        for (const s of settled) {
          if (!overlaps({ ...b, along, cross }, s)) continue;
          const pushRight = s.along + s.w / 2 + MIN_NODE_GAP + b.w / 2;
          const pushLeft = s.along - s.w / 2 - MIN_NODE_GAP - b.w / 2;
          along = pushRight - b.along <= b.along - pushLeft ? pushRight : pushLeft;
        }
        // ★ 再扫一轮横截轴（此时推进方向已经让开了）
        for (let step = 0; step < 200; step++) {
          const candidate: Box = { ...b, along, cross };
          if (!settled.some((s) => overlaps(candidate, s))) {
            found = true;
            break;
          }
          const outward = b.cross <= trunkCrossCenter ? -gridStride : gridStride;
          cross += outward;
        }
      }

      // ★ 写回（along 是**中心**，cross 是**起点**）
      if ((direction as CanvasDirection) === 'horizontal') {
        positions.set(b.id, { x: along - b.w / 2, y: cross });
      } else {
        positions.set(b.id, { x: cross, y: along - b.w / 2 });
      }

      // ★ 定稿 —— 后续的挂载要避开它
      settled.push({ ...b, along, cross });
    }
  }
  } // ── end of vertical mode ──

  // ══════════════════════════════════════════════════════════
  // ── 组装节点 ──
  // ══════════════════════════════════════════════════════════
  const out: CanvasNode[] = [];
  for (const n of nodes) {
    const pos = positions.get(n.id);
    if (!pos) continue;
    const isMount = isMountLayer(n.layer);
    out.push({
      id: n.id,
      label: n.label,
      layer: n.layer,
      kind: n.kind,
      focus: n.focus,
      sub: n.sub,
      methods: n.methods,
      helperMethods: n.helperMethods,
      // ★★★ v21：字段 —— 数据体框里显示的字段
      fields: n.fields,
      // ★★★ v30：类内关联 —— 类框底部那几行
      selfRefs: n.selfRefs,
      x: pos.x,
      y: pos.y,
      w: isMount ? MOUNT_W : NODE_W,
      // ★★★ v12：挂载节点（数据体 / 支撑层）**有方法时也要撑高** ——
      //   原来一律用 MOUNT_H（34px），
      //   于是 `AgentModelRuntime` 这种带方法的框被压扁，
      //   方法行挤不出来 / 溢出裁掉。
      h: isMount ? mountHeightOf(n) : heightOf(n),
    });
  }

  // ══════════════════════════════════════════════════════════
  // ── 组装边（同一节点 ↔ 同一数据体 / 支撑节点收敛为单边）──
  // ══════════════════════════════════════════════════════════
  const unorderedPairKey = (u: string, v: string): string =>
    u < v ? `${u}<->${v}` : `${v}<->${u}`;
  const layerOf = (id: string): string | undefined => metaById.get(id)?.layer;
  const isData = (id: string): boolean => layerOf(id) === 'data';
  const isSupport = (id: string): boolean => layerOf(id) === 'support';

  const appendEdgeMethodLabel = (
    target: CanvasEdge,
    nextLabel: string | undefined,
    nextMethod?: CanvasEdge['method'],
  ): void => {
    const existing = target.labels ?? (target.label ? [target.label] : []);
    const nextList = [...existing];
    if (nextLabel && !nextList.includes(nextLabel)) {
      nextList.push(nextLabel);
    }
    if (nextList.length > 0) target.labels = nextList;
    if (!target.label && nextLabel) target.label = nextLabel;
    if (!target.method && nextMethod) target.method = nextMethod;
  };

  const outEdges: CanvasEdge[] = [];
  const seen = new Set<string>();
  const dataPairEdges = new Map<string, CanvasEdge>();
  const supportPairEdges = new Map<string, CanvasEdge>();

  for (const e of edges) {
    if (!positions.has(e.from) || !positions.has(e.to)) continue;
    const touchesData = isData(e.from) !== isData(e.to);
    const touchesSupport = isSupport(e.from) !== isSupport(e.to);
    const pk = unorderedPairKey(e.from, e.to);

    if (touchesData) {
      const existing = dataPairEdges.get(pk);
      if (existing) {
        appendEdgeMethodLabel(existing, e.label ?? e.method?.to, e.method);
        continue;
      }
      const copy: CanvasEdge = {
        ...e,
        ...(e.label ? { labels: [e.label] } : {}),
      };
      outEdges.push(copy);
      dataPairEdges.set(pk, copy);
      continue;
    }

    if (touchesSupport && supportPairEdges.has(pk) && e.kind === 'code') {
      appendEdgeMethodLabel(supportPairEdges.get(pk)!, e.label ?? e.method?.to, e.method);
      continue;
    }

    const key = `${e.from}->${e.to}#${e.kind}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const copy: CanvasEdge = {
      ...e,
      ...(e.label ? { labels: [e.label] } : {}),
    };
    outEdges.push(copy);
    if (touchesSupport && !supportPairEdges.has(pk)) {
      supportPairEdges.set(pk, copy);
    }
  }

  const upsertDataMountEdge = (
    trunkId: string,
    dataId: string,
    preferredFrom: string,
    preferredTo: string,
    methodLabel: string | undefined,
    methodObj: CanvasEdge['method'],
    via: string | undefined,
  ): void => {
    const pk = unorderedPairKey(trunkId, dataId);
    const existing = dataPairEdges.get(pk);
    if (existing) {
      appendEdgeMethodLabel(existing, methodLabel, methodObj);
      // ★ 若此前是普通静态 code 边，原地升级为语义更准确的 data 边并保留原有标签
      if (existing.kind === 'code') {
        existing.kind = 'data';
        existing.from = preferredFrom;
        existing.to = preferredTo;
        if (methodObj) existing.method = methodObj;
        if (methodLabel) existing.label = methodLabel;
      } else if (existing.kind === 'data' && existing.from === dataId && preferredFrom === trunkId) {
        // ★ 同一节点既有入参又有返回指向同一数据体时，方向统一规范为主动依赖方 → 数据体
        existing.from = trunkId;
        existing.to = dataId;
        if (methodObj) existing.method = methodObj;
        if (methodLabel) existing.label = methodLabel;
      }
      return;
    }
    const edge: CanvasEdge = {
      from: preferredFrom,
      to: preferredTo,
      kind: 'data',
      via,
      method: methodObj,
      label: methodLabel,
      ...(methodLabel ? { labels: [methodLabel] } : {}),
    };
    outEdges.push(edge);
    dataPairEdges.set(pk, edge);
  };

  for (const m of mounts) {
    const unitId = mountNodeIdOf(m.unitId);
    const fromId = m.from ? mountNodeIdOf(m.from) : undefined;
    const toId = m.to ? mountNodeIdOf(m.to) : undefined;
    const hostId = m.host ? mountNodeIdOf(m.host) : undefined;

    if (m.domain === 'data' && (fromId || toId || hostId)) {
      if (!positions.has(unitId)) continue;

      if (fromId && positions.has(fromId)) {
        upsertDataMountEdge(
          fromId,
          unitId,
          fromId,
          unitId,
          m.fromMethod,
          m.fromMethod ? { from: m.fromMethod, to: unitId } : undefined,
          m.via,
        );
      }

      if (toId && positions.has(toId)) {
        upsertDataMountEdge(
          toId,
          unitId,
          unitId,
          toId,
          m.toMethod,
          m.toMethod ? { from: unitId, to: m.toMethod } : undefined,
          m.via,
        );
      }

      if (!fromId && !toId && hostId && positions.has(hostId)) {
        upsertDataMountEdge(hostId, unitId, hostId, unitId, m.hostMethod, undefined, m.via);
      }
    } else if (m.domain === 'support' && hostId) {
      if (!positions.has(hostId) || !positions.has(unitId)) continue;
      const pk = unorderedPairKey(hostId, unitId);
      const existing = supportPairEdges.get(pk);
      if (existing) {
        appendEdgeMethodLabel(existing, m.hostMethod);
        if (existing.kind === 'code') {
          existing.kind = 'mount';
          existing.from = hostId;
          existing.to = unitId;
        }
        continue;
      }
      const edge: CanvasEdge = {
        from: hostId,
        to: unitId,
        kind: 'mount',
        via: m.via,
        label: m.hostMethod,
        ...(m.hostMethod ? { labels: [m.hostMethod] } : {}),
      };
      outEdges.push(edge);
      supportPairEdges.set(pk, edge);
    }
  }

  return { nodes: out, edges: outEdges, lanes };
}

/**
 * L1 泳道内通道路由（Intra-Lane Routing）：
 * 当横向模式下同一主干泳道（如功能层）内部两个节点互相调用时，
 * 连线严格约束在该泳道内侧边缘通道（位于节点左边缘与泳道左边框之间），
 * 绝不自上而下穿过中间兄弟节点，也不越出泳道外侧与跨层连线混淆。
 */
export function routeIntraLaneEdges(
  nodes: ReadonlyArray<CanvasNode>,
  edges: ReadonlyArray<CanvasEdge>,
  lanes: ReadonlyArray<CanvasLaneSlot>,
  direction: CanvasDirection,
): Map<string, RoutedEdgeResult> {
  const out = new Map<string, RoutedEdgeResult>();
  if (direction !== 'horizontal' || lanes.length === 0 || edges.length === 0) return out;

  const nodeById = new Map(nodes.map((n) => [n.id, n]));
  const laneByLayer = new Map(lanes.map((l) => [l.layer, l]));

  interface IntraItem {
    key: string;
    a: CanvasNode;
    b: CanvasNode;
    lane: CanvasLaneSlot;
    spanY: number;
  }

  const byLayer = new Map<string, IntraItem[]>();
  edges.forEach((e, i) => {
    const a = nodeById.get(e.from);
    const b = nodeById.get(e.to);
    if (!a || !b || a.id === b.id) return;
    if (a.layer !== b.layer || !VIRTUAL_TRUNK_LAYERS.has(a.layer)) return;
    const lane = laneByLayer.get(a.layer);
    if (!lane) return;
    const arr = byLayer.get(a.layer) ?? [];
    arr.push({
      key: edgeKey(e, i),
      a,
      b,
      lane,
      spanY: Math.abs(a.y - b.y),
    });
    byLayer.set(a.layer, arr);
  });

  const ARROW_GAP = 2;
  const INTRA_MIN_STUB = 22;
  for (const list of byLayer.values()) {
    // 跨度短的贴近节点内侧，跨度长的略靠泳道内边框，减少交叉；且每条均严格保留 >= 22px 出入延伸段
    list.sort((lhs, rhs) => lhs.spanY - rhs.spanY);
    const count = list.length;
    list.forEach((item, idx) => {
      const { a, b, lane } = item;
      const rightBound = Math.max(lane.x + 10, a.x - INTRA_MIN_STUB);
      const leftBound = Math.min(rightBound, lane.x + 8);
      const slotRatio = count === 1 ? 0.5 : idx / (count - 1);
      // 跨度越大越靠近 lane.x（左），跨度越小越靠近 rightBound（仍距节点 >= 22px）
      const channelX = rightBound - slotRatio * (rightBound - leftBound);
      const y1 = a.y + a.h / 2;
      const y2 = b.y + b.h / 2;
      const tipX = b.x;
      const endX = Math.max(channelX + 0.5, tipX - ARROW_GAP);
      const pts = [
        { x: a.x, y: y1 },
        { x: channelX, y: y1 },
        { x: channelX, y: y2 },
        { x: endX, y: y2 },
      ];
      const d = pts
        .map((p, pIdx) => `${pIdx === 0 ? 'M' : 'L'} ${Math.round(p.x * 10) / 10} ${Math.round(p.y * 10) / 10}`)
        .join(' ');
      out.set(item.key, {
        d,
        mid: { x: channelX, y: (y1 + y2) / 2 },
        tip: { x: tipX, y: y2 },
        angle: 0,
        midSeg: { horizontal: false, length: Math.abs(y2 - y1) },
      });
    });
  }

  return out;
}

/**
 * L2 泳道外侧汇合总线路由（Bus Routing）：
 * 当横向模式下同一主干泳道（如功能层）有多个节点（>= 2）连向同一个上方/下方挂载节点（如 BusinessException）时，
 * 根据目标偏左/偏右自动选择源泳道左侧或右侧外走廊设立汇合干道（严格避开相邻泳道），
 * 各节点先水平穿出泳道边界汇合，走出泳道上下边界后再水平折入挂载节点。
 */
export function routeTrunkToMountBus(
  nodes: ReadonlyArray<CanvasNode>,
  edges: ReadonlyArray<CanvasEdge>,
  lanes: ReadonlyArray<CanvasLaneSlot>,
  direction: CanvasDirection,
): Map<string, RoutedEdgeResult> {
  const out = new Map<string, RoutedEdgeResult>();
  if (direction !== 'horizontal' || lanes.length === 0 || edges.length < 2) return out;

  const nodeById = new Map(nodes.map((n) => [n.id, n]));
  const laneByLayer = new Map(lanes.map((l) => [l.layer, l]));
  const sortedLanes = [...lanes].sort((a, b) => a.x - b.x);
  const isMount = (layer: string): boolean =>
    layer === 'data' || layer === 'support' || layer === 'unclassified';

  interface BusItem {
    key: string;
    trunk: CanvasNode;
    mount: CanvasNode;
    reversed: boolean;
  }

  type BusPlacement = 'below' | 'above' | 'right' | 'left';
  const groups = new Map<
    string,
    { lane: CanvasLaneSlot; mount: CanvasNode; placement: BusPlacement; items: BusItem[] }
  >();
  edges.forEach((e, i) => {
    const a = nodeById.get(e.from);
    const b = nodeById.get(e.to);
    if (!a || !b) return;
    const aTrunk = VIRTUAL_TRUNK_LAYERS.has(a.layer) && isMount(b.layer);
    const bTrunk = VIRTUAL_TRUNK_LAYERS.has(b.layer) && isMount(a.layer);
    if (!aTrunk && !bTrunk) return;
    const trunk = aTrunk ? a : b;
    const mount = aTrunk ? b : a;
    const lane = laneByLayer.get(trunk.layer);
    if (!lane) return;

    let placement: BusPlacement | null = null;
    if (mount.y >= lane.y + lane.h - 4) placement = 'below';
    else if (mount.y + mount.h <= lane.y + 4) placement = 'above';
    else if (mount.x >= lane.x + lane.w - 4) placement = 'right';
    else if (mount.x + mount.w <= lane.x + 4) placement = 'left';
    if (!placement) return;

    const gKey = `${trunk.layer}::${mount.id}::${e.kind}`;
    const g = groups.get(gKey) ?? { lane, mount, placement, items: [] };
    g.items.push({ key: edgeKey(e, i), trunk, mount, reversed: !aTrunk });
    groups.set(gKey, g);
  });

  // 统计同一挂载节点同侧接收了几组不同类型/不同层的总线，使不同组错开目标箭头位置
  const mountSideGroups = new Map<string, string[]>();
  const targetSideOf = (p: BusPlacement): 'N' | 'S' | 'W' | 'E' =>
    p === 'below' ? 'N' : p === 'above' ? 'S' : p === 'right' ? 'W' : 'E';
  for (const [gKey, g] of groups.entries()) {
    if (g.items.length < 2) continue;
    const msKey = `${g.mount.id}::${targetSideOf(g.placement)}`;
    const arr = mountSideGroups.get(msKey) ?? [];
    arr.push(gKey);
    mountSideGroups.set(msKey, arr);
  }

  const laneSideCounter = new Map<string, number>();
  const ARROW_GAP = 2;
  const MIN_OUT_STUB = 24;
  const MIN_IN_STUB = 28;

  const horizontalSegmentBlocked = (
    x1: number,
    x2: number,
    y: number,
    ignoreLaneLayer: string,
    ignoreMountId: string,
  ): boolean => {
    const lo = Math.min(x1, x2) + 2;
    const hi = Math.max(x1, x2) - 2;
    if (hi <= lo) return false;
    for (const l of lanes) {
      if (l.layer === ignoreLaneLayer) continue;
      if (l.x < hi && l.x + l.w > lo && y >= l.y - 4 && y <= l.y + l.h + 4) return true;
    }
    for (const n of nodes) {
      if (n.id === ignoreMountId || n.layer === ignoreLaneLayer) continue;
      if (n.x < hi && n.x + n.w > lo && y >= n.y - 4 && y <= n.y + n.h + 4) return true;
    }
    return false;
  };

  for (const [gKey, g] of groups.entries()) {
    if (g.items.length < 2) continue;
    const { lane, mount, placement, items } = g;
    const laneRight = lane.x + lane.w;
    const laneCenterX = lane.x + lane.w / 2;
    const mountCenterX = mount.x + mount.w / 2;

    const prevLane = [...sortedLanes].reverse().find((l) => l.x + l.w < lane.x - 4);
    const nextLane = sortedLanes.find((l) => l.x > laneRight + 4);
    const leftCorridorFree = !prevLane || lane.x - (prevLane.x + prevLane.w) >= 48;
    const useLeft =
      placement === 'left'
        ? true
        : placement === 'right'
          ? false
          : mountCenterX < laneCenterX - 20 && leftCorridorFree;

    const sideKey = `${lane.layer}:${useLeft ? 'L' : 'R'}`;
    const groupIdx = laneSideCounter.get(sideKey) ?? 0;
    laneSideCounter.set(sideKey, groupIdx + 1);

    let busX: number;
    if (useLeft) {
      const minBusX =
        placement === 'left'
          ? mount.x + mount.w + MIN_IN_STUB
          : prevLane
            ? prevLane.x + prevLane.w + 18
            : lane.x - BAND_GAP + 24;
      const desiredLeft = Math.min(lane.x - 24, items[0]!.trunk.x - MIN_OUT_STUB) - groupIdx * 14;
      busX = Math.max(minBusX, desiredLeft);
    } else {
      const maxBusX =
        placement === 'right'
          ? mount.x - MIN_IN_STUB
          : nextLane
            ? nextLane.x - 18
            : laneRight + BAND_GAP - 24;
      const trunkRight = items[0]!.trunk.x + items[0]!.trunk.w;
      const desiredRight = Math.max(laneRight + 24, trunkRight + MIN_OUT_STUB) + groupIdx * 14;
      busX = Math.min(maxBusX, desiredRight);
    }

    const msKey = `${mount.id}::${targetSideOf(placement)}`;
    const peers = mountSideGroups.get(msKey) ?? [gKey];
    const peerIdx = Math.max(0, peers.indexOf(gKey));

    if (placement === 'right' || placement === 'left') {
      // ★ 目标在源泳道左侧或右侧：多个节点在源泳道旁 busX 处聚合为 1 根单线，直达目标节点
      const peerSep = peers.length > 1 ? Math.min(18, Math.max(10, (mount.h - 16) / (peers.length - 1))) : 0;
      const targetOffsetY = (peerIdx - (peers.length - 1) / 2) * peerSep;
      const targetX = placement === 'right' ? mount.x : mount.x + mount.w;
      const targetY = Math.max(
        mount.y + 8,
        Math.min(mount.y + mount.h - 8, mount.y + mount.h / 2 + targetOffsetY),
      );
      const blockedDirect = horizontalSegmentBlocked(busX, targetX, targetY, lane.layer, mount.id);
      const detourY = Math.min(...lanes.map((l) => l.y)) - 26 - groupIdx * 14;
      const approachX =
        placement === 'right'
          ? targetX - MIN_IN_STUB - peerIdx * 14
          : targetX + MIN_IN_STUB + peerIdx * 14;

      for (const item of items) {
        const startX = useLeft ? item.trunk.x : item.trunk.x + item.trunk.w;
        const startY = item.trunk.y + item.trunk.h / 2;
        const rawPts = blockedDirect
          ? [
              { x: startX, y: startY },
              { x: busX, y: startY },
              { x: busX, y: detourY },
              { x: approachX, y: detourY },
              { x: approachX, y: targetY },
              { x: targetX, y: targetY },
            ]
          : [
              { x: startX, y: startY },
              { x: busX, y: startY },
              { x: busX, y: targetY },
              { x: targetX, y: targetY },
            ];
        const pts = item.reversed ? rawPts.reverse() : rawPts;
        const tip = { ...pts[pts.length - 1]! };
        const prev = pts[pts.length - 2]!;
        const dx = tip.x - prev.x;
        const dy = tip.y - prev.y;
        const lastLen = Math.hypot(dx, dy);
        const angle = lastLen > 1e-6 ? Math.atan2(dy, dx) : 0;
        if (lastLen > 0.5) {
          const pull = Math.min(ARROW_GAP, lastLen - 0.5);
          pts[pts.length - 1] = {
            x: tip.x - (dx * pull) / lastLen,
            y: tip.y - (dy * pull) / lastLen,
          };
        }
        const d = pts
          .map((p, idx) => `${idx === 0 ? 'M' : 'L'} ${Math.round(p.x * 10) / 10} ${Math.round(p.y * 10) / 10}`)
          .join(' ');
        out.set(item.key, {
          d,
          mid: { x: (busX + targetX) / 2, y: blockedDirect ? detourY : targetY },
          tip,
          angle,
          midSeg: { horizontal: true, length: Math.abs(targetX - busX) },
        });
      }
      continue;
    }

    const isBelow = placement === 'below';
    const laneBottom = lane.y + lane.h;
    const peerSep = peers.length > 1 ? Math.min(24, Math.max(12, (mount.w - 32) / (peers.length - 1))) : 0;
    const targetOffset = (peerIdx - (peers.length - 1) / 2) * peerSep;
    const targetX = Math.max(mount.x + 16, Math.min(mount.x + mount.w - 16, mount.x + mount.w / 2 + targetOffset));
    const targetY = isBelow ? mount.y : mount.y + mount.h;

    // ★ 严格保证目标节点箭头前至少保留 MIN_IN_STUB (28px) 垂直延伸段，且不同分组按 14px 阶梯错开水平汇合线
    const baseTurnY = isBelow
      ? Math.min(mount.y - MIN_IN_STUB, Math.max(laneBottom + 18, (laneBottom + mount.y) / 2))
      : Math.max(
          mount.y + mount.h + MIN_IN_STUB,
          Math.min(lane.y - 18, (lane.y + mount.y + mount.h) / 2),
        );
    const turnY = isBelow ? baseTurnY - peerIdx * 14 : baseTurnY + peerIdx * 14;

    for (const item of items) {
      const startX = useLeft ? item.trunk.x : item.trunk.x + item.trunk.w;
      const startY = item.trunk.y + item.trunk.h / 2;
      const rawPts = [
        { x: startX, y: startY },
        { x: busX, y: startY },
        { x: busX, y: turnY },
        { x: targetX, y: turnY },
        { x: targetX, y: targetY },
      ];
      const pts = item.reversed ? rawPts.reverse() : rawPts;
      const tip = { ...pts[pts.length - 1]! };
      const prev = pts[pts.length - 2]!;
      const dx = tip.x - prev.x;
      const dy = tip.y - prev.y;
      const lastLen = Math.hypot(dx, dy);
      const angle = lastLen > 1e-6 ? Math.atan2(dy, dx) : 0;
      if (lastLen > 0.5) {
        const pull = Math.min(ARROW_GAP, lastLen - 0.5);
        pts[pts.length - 1] = {
          x: tip.x - (dx * pull) / lastLen,
          y: tip.y - (dy * pull) / lastLen,
        };
      }
      const d = pts
        .map((p, idx) => `${idx === 0 ? 'M' : 'L'} ${Math.round(p.x * 10) / 10} ${Math.round(p.y * 10) / 10}`)
        .join(' ');

      out.set(item.key, {
        d,
        mid: { x: (startX + busX) / 2, y: startY },
        tip,
        angle,
        midSeg: { horizontal: true, length: Math.abs(busX - startX) },
      });
    }
  }

  return out;
}

/**
 * 非主干节点（未分类 / 支撑层 / 数据体）多对一单线聚合总线：
 * 当多个同层、同类型的非主干节点（例如多个未分类 node）共同连向同一个目标节点（如 BusinessException）时：
 * - 同列竖排：在源列靠近目标一侧的边缘（24px）先聚合成 1 根单线，再延伸到目标；
 * - 同行横排：在源行靠近目标一侧的行间走廊（11px~22px）先聚合成 1 根单线，再延伸到目标；
 * 彻底消除多个未分类节点层层拐弯的杂乱感。
 */
export function routeMountGroupBus(
  nodes: ReadonlyArray<CanvasNode>,
  edges: ReadonlyArray<CanvasEdge>,
  direction: CanvasDirection,
  alreadyRouted: ReadonlySet<string>,
): Map<string, RoutedEdgeResult> {
  const out = new Map<string, RoutedEdgeResult>();
  if (direction !== 'horizontal' || edges.length < 2) return out;

  const nodeById = new Map(nodes.map((n) => [n.id, n]));
  const ARROW_GAP = 2;

  interface MountBusItem {
    key: string;
    src: CanvasNode;
    dst: CanvasNode;
  }

  // 按「源层 + 目标节点 + 边类型」分组（仅处理非主干源节点）
  const groups = new Map<string, { dst: CanvasNode; items: MountBusItem[] }>();
  edges.forEach((e, i) => {
    const key = edgeKey(e, i);
    if (alreadyRouted.has(key)) return;
    const src = nodeById.get(e.from);
    const dst = nodeById.get(e.to);
    if (!src || !dst || src.id === dst.id) return;
    if (VIRTUAL_TRUNK_LAYERS.has(src.layer)) return;
    const gKey = `${src.layer}::${dst.id}::${e.kind}`;
    const g = groups.get(gKey) ?? { dst, items: [] };
    g.items.push({ key, src, dst });
    groups.set(gKey, g);
  });

  const dstSideCounter = new Map<string, number>();

  const emitPolyline = (key: string, rawPts: Array<{ x: number; y: number }>) => {
    const pts = rawPts.map((p) => ({ ...p }));
    const tip = { ...pts[pts.length - 1]! };
    const prev = pts[pts.length - 2]!;
    const dx = tip.x - prev.x;
    const dy = tip.y - prev.y;
    const lastLen = Math.hypot(dx, dy);
    const angle = lastLen > 1e-6 ? Math.atan2(dy, dx) : 0;
    if (lastLen > 0.5) {
      const pull = Math.min(ARROW_GAP, lastLen - 0.5);
      pts[pts.length - 1] = {
        x: tip.x - (dx * pull) / lastLen,
        y: tip.y - (dy * pull) / lastLen,
      };
    }
    const d = pts
      .map((p, idx) => `${idx === 0 ? 'M' : 'L'} ${Math.round(p.x * 10) / 10} ${Math.round(p.y * 10) / 10}`)
      .join(' ');
    const midIdx = Math.floor(pts.length / 2);
    const ma = pts[Math.max(0, midIdx - 1)]!;
    const mb = pts[Math.min(pts.length - 1, midIdx)]!;
    out.set(key, {
      d,
      mid: { x: (ma.x + mb.x) / 2, y: (ma.y + mb.y) / 2 },
      tip,
      angle,
      midSeg: {
        horizontal: Math.abs(mb.x - ma.x) >= Math.abs(mb.y - ma.y),
        length: Math.hypot(mb.x - ma.x, mb.y - ma.y),
      },
    });
  };

  for (const g of groups.values()) {
    if (g.items.length < 2) continue;
    const { dst, items } = g;

    // 1. 先按「同列（x 相同）」拆分竖排子组，再按「同行（y 相同）」拆分横排子组
    const byCol = new Map<number, MountBusItem[]>();
    for (const it of items) {
      const colKey = Math.round(it.src.x / 16) * 16;
      const arr = byCol.get(colKey) ?? [];
      arr.push(it);
      byCol.set(colKey, arr);
    }

    const handled = new Set<string>();

    // ★ 情况 A：同列竖排的多源节点（如走廊或侧边列）-> 在靠近目标一侧边缘聚合为 1 根单线
    for (const colItems of byCol.values()) {
      if (colItems.length < 2) continue;
      const colLeft = Math.min(...colItems.map((it) => it.src.x));
      const colRight = Math.max(...colItems.map((it) => it.src.x + it.src.w));
      const targetOnRight = dst.x >= colRight - 4;
      const targetOnLeft = dst.x + dst.w <= colLeft + 4;
      if (!targetOnRight && !targetOnLeft) continue;

      const sideKey = `${dst.id}::${targetOnRight ? 'W' : 'E'}`;
      const rank = dstSideCounter.get(sideKey) ?? 0;
      dstSideCounter.set(sideKey, rank + 1);

      const busX = targetOnRight
        ? Math.min(dst.x - 24, colRight + 22 + rank * 14)
        : Math.max(dst.x + dst.w + 24, colLeft - 22 - rank * 14);
      const targetX = targetOnRight ? dst.x : dst.x + dst.w;
      const targetY = Math.max(
        dst.y + 8,
        Math.min(dst.y + dst.h - 8, dst.y + dst.h / 2 + (rank === 0 ? 0 : (rank % 2 === 1 ? -14 : 14) * Math.ceil(rank / 2))),
      );

      for (const it of colItems) {
        const startX = targetOnRight ? it.src.x + it.src.w : it.src.x;
        const startY = it.src.y + it.src.h / 2;
        emitPolyline(it.key, [
          { x: startX, y: startY },
          { x: busX, y: startY },
          { x: busX, y: targetY },
          { x: targetX, y: targetY },
        ]);
        handled.add(it.key);
      }
    }

    // ★ 情况 B：剩余未处理节点按行/上下方向聚合（如 top-global / below-function 中横排的多个未分类节点）
    const remaining = items.filter((it) => !handled.has(it.key));
    if (remaining.length < 2) continue;

    // 按源节点相对目标在上方 / 下方分组，每组内部按行汇聚到紧贴源行的水平总线，再单线直达目标
    const aboveItems = remaining.filter((it) => it.src.y + it.src.h <= dst.y + 4);
    const belowItems = remaining.filter((it) => it.src.y >= dst.y + dst.h - 4);

    const routeRowBundle = (bundle: MountBusItem[], isSourceAbove: boolean) => {
      if (bundle.length < 2) return;
      const sideKey = `${dst.id}::${isSourceAbove ? 'N' : 'S'}`;
      const rank = dstSideCounter.get(sideKey) ?? 0;
      dstSideCounter.set(sideKey, rank + 1);

      const targetX = Math.max(
        dst.x + 16,
        Math.min(
          dst.x + dst.w - 16,
          dst.x + dst.w / 2 + (rank === 0 ? 0 : (rank % 2 === 1 ? -18 : 18) * Math.ceil(rank / 2)),
        ),
      );
      const targetY = isSourceAbove ? dst.y : dst.y + dst.h;

      // 在最靠近目标的那一行与目标之间设立统一汇合水平线（距目标至少 24px）
      const nearEdgeY = isSourceAbove
        ? Math.max(...bundle.map((it) => it.src.y + it.src.h))
        : Math.min(...bundle.map((it) => it.src.y));
      const trunkY = isSourceAbove
        ? Math.min(dst.y - 24 - rank * 14, Math.max(nearEdgeY + 12, (nearEdgeY + dst.y) / 2))
        : Math.max(dst.y + dst.h + 24 + rank * 14, Math.min(nearEdgeY - 12, (nearEdgeY + dst.y + dst.h) / 2));

      // 若源节点分布在多行（即同一列存在最上/中间/最下节点），严禁从被同列邻居占用的上/下方伸出，
      // 改为每列从左右侧翼伸出到列间走廊先聚合成竖支线，再统一汇入 trunkY 单线直达目标。
      const byRow = new Map<number, MountBusItem[]>();
      for (const it of bundle) {
        const rowKey = Math.round(it.src.y / 24) * 24;
        const arr = byRow.get(rowKey) ?? [];
        arr.push(it);
        byRow.set(rowKey, arr);
      }

      if (byRow.size === 1) {
        // 单行节点（每列唯一节点）：直接从面向目标的一侧伸出到 trunkY 聚合成单线
        for (const it of bundle) {
          const startX = it.src.x + it.src.w / 2;
          const startY = isSourceAbove ? it.src.y + it.src.h : it.src.y;
          emitPolyline(it.key, [
            { x: startX, y: startY },
            { x: startX, y: trunkY },
            { x: targetX, y: trunkY },
            { x: targetX, y: targetY },
          ]);
        }
        return;
      }

      // 多行网格：按列聚合，每列所有节点统一从右侧（或左侧）伸出到列旁走廊聚合成 1 根竖支线，再汇入 trunkY 单线
      const colGroups = new Map<number, MountBusItem[]>();
      for (const it of bundle) {
        const ck = Math.round(it.src.x / 24) * 24;
        const arr = colGroups.get(ck) ?? [];
        arr.push(it);
        colGroups.set(ck, arr);
      }
      for (const colItems of colGroups.values()) {
        const colLeft = Math.min(...colItems.map((it) => it.src.x));
        const colRight = Math.max(...colItems.map((it) => it.src.x + it.src.w));
        const colCenter = (colLeft + colRight) / 2;
        const exitRight = targetX >= colCenter;
        const colBusX = exitRight ? colRight + 18 : colLeft - 18;
        for (const it of colItems) {
          const startX = exitRight ? it.src.x + it.src.w : it.src.x;
          const startY = it.src.y + it.src.h / 2;
          emitPolyline(it.key, [
            { x: startX, y: startY },
            { x: colBusX, y: startY },
            { x: colBusX, y: trunkY },
            { x: targetX, y: trunkY },
            { x: targetX, y: targetY },
          ]);
        }
      }
    };

    routeRowBundle(aboveItems, true);
    routeRowBundle(belowItems, false);
  }

  return out;
}

// ══════════════════════════════════════════════════════════
// 组件
// ══════════════════════════════════════════════════════════

export interface RelationCanvasProps {
  memory?: import('./ModuleExplorer').BrowseState;
  nodes: {
    id: string;
    label: string;
    layer: string;
    kind: 'entry' | 'unit' | 'table' | 'method';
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
  externalHighlightIds,
  toolbarExtra,
  nodeMode = 'standard',
  unifiedModules,
}: RelationCanvasProps): React.ReactElement {
  // ── 视口状态 ──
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
  }, [unifiedLayout, swimlaneView, nodes, edges, direction, focusId, mounts, nodeMode, expandedNodeIds, laneDrags, draggingLane]);

  const nodeDisplayLabels = useMemo(() => resolveCanvasNodeLabels(data.nodes), [data.nodes]);

  // ══════════════════════════════════════════════════════════
  // ★★★ 三级作用域正交路由（L1 泳道内侧通道 + L2 泳道外侧汇合总线 + libavoid）★★★
  // ══════════════════════════════════════════════════════════
  const scopedRoutes = useMemo(() => {
    const merged = routeIntraLaneEdges(data.nodes, data.edges, data.lanes ?? [], direction);
    const bus = routeTrunkToMountBus(data.nodes, data.edges, data.lanes ?? [], direction);
    for (const [k, v] of bus.entries()) {
      merged.set(k, v);
    }
    const mountBus = routeMountGroupBus(
      data.nodes,
      data.edges,
      direction,
      new Set(merged.keys()),
    );
    for (const [k, v] of mountBus.entries()) {
      merged.set(k, v);
    }
    return merged;
  }, [data, direction]);

  const fallbackRoutes = useMemo(() => {
    const LAYER_BAND: Record<string, number> = {
      entry: 0,
      function: 1,
      foundation: 2,
      table: 3,
    };
    const bandOf = (id: string): number => {
      const n = data.nodes.find((x) => x.id === id);
      if (!n) return 9;
      if (n.layer === 'data' || n.layer === 'support') return 8;
      return LAYER_BAND[n.layer] ?? 4;
    };

    const keyed = data.edges.map((e, i) => ({
      from: e.from,
      to: e.to,
      key: edgeKey(e, i),
    }));
    const slots = allocateChannels(keyed, bandOf);

    const map = new Map<string, RoutedEdgeResult>();
    const lanes = data.lanes ?? [];
    data.edges.forEach((e, i) => {
      const key = edgeKey(e, i);
      const scoped = scopedRoutes.get(key);
      if (scoped) {
        map.set(key, scoped);
        return;
      }
      const a = data.nodes.find((n) => n.id === e.from);
      const b = data.nodes.find((n) => n.id === e.to);
      if (!a || !b) return;

      const obstacles: Obstacle[] = [];
      for (const n of data.nodes) {
        if (n.id === a.id || n.id === b.id) continue;
        obstacles.push({ x: n.x, y: n.y, w: n.w, h: n.h });
      }
      // ★ 非端点所在的泳道框（含空基础层泳道与非端点附属槽）作为障碍区域，避免连线穿过无关泳道
      const pointInLane = (cx: number, cy: number, l: CanvasLaneSlot) =>
        cx >= l.x && cx <= l.x + l.w && cy >= l.y && cy <= l.y + l.h;
      const acx = a.x + a.w / 2;
      const acy = a.y + a.h / 2;
      const bcx = b.x + b.w / 2;
      const bcy = b.y + b.h / 2;
      for (const lane of lanes) {
        if (lane.layer === a.layer || lane.layer === b.layer) continue;
        if (pointInLane(acx, acy, lane) || pointInLane(bcx, bcy, lane)) continue;
        obstacles.push({ x: lane.x, y: lane.y, w: lane.w, h: lane.h });
      }

      map.set(
        key,
        routeOrthogonal(a, b, slots.get(key) ?? 0, direction, obstacles),
      );
    });
    return map;
  }, [data, direction, scopedRoutes]);

  const [libavoidState, setLibavoidState] = useState<{
    data: typeof data;
    direction: CanvasDirection;
    routes: Map<string, RoutedEdgeResult>;
  } | null>(null);

  const LIBAVOID_MAX_NODES = 32;
  const LIBAVOID_MAX_EDGES = 64;
  const LIBAVOID_MAX_DEGREE = 24;
  const maxNodeDegree = useMemo(() => {
    const deg = new Map<string, number>();
    let best = 0;
    for (const e of data.edges) {
      const a = (deg.get(e.from) ?? 0) + 1;
      const b = (deg.get(e.to) ?? 0) + 1;
      deg.set(e.from, a);
      deg.set(e.to, b);
      if (a > best) best = a;
      if (b > best) best = b;
    }
    return best;
  }, [data.edges]);
  const skipHeavyRouting =
    data.nodes.length > LIBAVOID_MAX_NODES ||
    data.edges.length > LIBAVOID_MAX_EDGES ||
    maxNodeDegree > LIBAVOID_MAX_DEGREE;

  useEffect(() => {
    // ★ 泳道拖动期间跳过重型 WASM 路由，用同步正交/总线路由保持 60fps；松手后再精细避障
    if (skipHeavyRouting || draggingLane) {
      setLibavoidState(null);
      return;
    }
    let cancelled = false;
    const emptyLaneObstacles: Obstacle[] = (data.lanes ?? [])
      .filter((lane) => lane.empty)
      .map((lane) => ({ x: lane.x, y: lane.y, w: lane.w, h: lane.h }));
    routeWithLibavoid(data.nodes, data.edges, direction, {
      rowTops,
      extraObstacles: emptyLaneObstacles,
    })
      .then((nextRoutes) => {
        if (cancelled) return;
        const merged = new Map(nextRoutes);
        for (const [k, v] of scopedRoutes.entries()) {
          merged.set(k, v);
        }
        setLibavoidState({ data, direction, routes: merged });
      })
      .catch(() => {
        // ★ WASM 未就绪或运行失败时保持 fallbackRoutes，不打断交互渲染
      });
    return () => {
      cancelled = true;
    };
  }, [data, direction, rowTops, skipHeavyRouting, scopedRoutes, draggingLane]);

  const routes = useMemo(
    () =>
      libavoidState && libavoidState.data === data && libavoidState.direction === direction
        ? libavoidState.routes
        : fallbackRoutes,
    [libavoidState, data, direction, fallbackRoutes],
  );

  const labelPositions = useMemo(() => {
    const items: Array<{ key: string; label: string; route: RoutedEdgeResult }> = [];
    data.edges.forEach((e, i) => {
      const label = edgeDisplayLabel(e);
      if (!label) return;
      const key = edgeKey(e, i);
      const route = routes.get(key);
      if (!route) return;
      items.push({ key, label, route });
    });
    return spreadEdgeLabels(items, data.nodes);
  }, [data, routes]);

  /**
   * ★ 取一条边的路由结果 —— 渲染时用。
   */
  const routeFor = useCallback(
    (e: CanvasEdge, i: number, a: CanvasNode, b: CanvasNode): EdgeRoute => {
      const key = edgeKey(e, i);
      const r = routes.get(key);
      if (r) return r;
      // ★ 兜底 —— 理论上不该走到这
      return routeOrthogonal(a, b, 0, direction);
    },
    [routes, direction],
  );

  const selectedEdge = useMemo(() => {
    if (!selectedEdgeKey) return null;
    return data.edges.find((e, i) => edgeKey(e, i) === selectedEdgeKey) ?? null;
  }, [data.edges, selectedEdgeKey]);

  const highlightedNodeIds = useMemo(() => {
    const local = resolveHighlightedNodeIds(selectedNodeId, selectedEdge);
    if (local.size > 0) return local;
    return new Set(externalHighlightIds ?? []);
  }, [selectedNodeId, selectedEdge, externalHighlightIds]);

  const renderEdges = useMemo(() => {
    const nodeById = new Map(data.nodes.map((n) => [n.id, n]));
    const hasExtHighlight = Boolean(!selectedNodeId && !selectedEdge && externalHighlightIds?.length);
    const items = data.edges
      .map((e, i) => {
        const a = nodeById.get(e.from);
        const b = nodeById.get(e.to);
        if (!a || !b) return null;
        const key = edgeKey(e, i);
        const route = routeFor(e, i, a, b);
        const label = edgeDisplayLabel(e);
        const semantics = edgeSemantics(e.kind, b.layer, a.layer);
        const marker = edgeMarkerId(e.kind, semantics);
        const labelPos = label
          ? labelPositions.get(key) ?? { x: route.mid.x, y: route.mid.y - 6 }
          : undefined;
        const isExtRelated =
          hasExtHighlight && highlightedNodeIds.has(e.from) && highlightedNodeIds.has(e.to);
        const isSelected = selectedEdgeKey === key || isExtRelated;
        const isHovered = hoveredEdgeKey === key;
        const isDimmed = Boolean(
          (selectedEdge && !isSelected && !isHovered) ||
            (hasExtHighlight && !isExtRelated && !isHovered),
        );
        return { e, key, route, label, semantics, marker, labelPos, isSelected, isHovered, isDimmed };
      })
      .filter((item): item is NonNullable<typeof item> => item !== null);

    // ★ 悬浮 / 选中边放在最后绘制，确保压过周边未高亮平行线
    items.sort(
      (lhs, rhs) => Number(lhs.isHovered || lhs.isSelected) - Number(rhs.isHovered || rhs.isSelected),
    );

    // ★ 同类型入边汇合到同一个目标箭头坐标时，仅在每组最后绘制的那一条（高亮/置顶条）上渲染 markerEnd，避免多箭头叠加发粗
    const lastIdxByTip = new Map<string, number>();
    items.forEach((it, idx) => {
      if (!it.marker) return;
      const tipSig = `${Math.round(it.route.tip.x)}:${Math.round(it.route.tip.y)}:${it.marker}`;
      lastIdxByTip.set(tipSig, idx);
    });
    return items.map((it, idx) => {
      if (!it.marker) return it;
      const tipSig = `${Math.round(it.route.tip.x)}:${Math.round(it.route.tip.y)}:${it.marker}`;
      if (lastIdxByTip.get(tipSig) !== idx && !it.isHovered && !it.isSelected) {
        return { ...it, marker: undefined };
      }
      return it;
    });
  }, [
    data.nodes,
    data.edges,
    routeFor,
    labelPositions,
    selectedEdgeKey,
    hoveredEdgeKey,
    selectedEdge,
    selectedNodeId,
    externalHighlightIds,
    highlightedNodeIds,
  ]);

  // ══════════════════════════════════════════════════════════
  // ★★★ v32：**图例里要显示哪些 UML 关系** ★★★
  // ══════════════════════════════════════════════════════════
  //
  //   ★ 只显示画布上**真的有**的关系 ——
  //     图例不能是一张「可能有用」的清单。
  const umlKinds = useMemo(() => umlKindsOf(data.edges), [data.edges]);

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
      <div className="rc-toolbar">
        <button type="button" className="rc-tool" onClick={() => zoomAt(1.2)} title="放大">
          ＋
        </button>
        <button type="button" className="rc-tool" onClick={() => zoomAt(0.83)} title="缩小">
          －
        </button>
        <button type="button" className="rc-tool" onClick={fit} title="适配窗口">
          ⤢
        </button>
        <span className="rc-zoom">{Math.round(scale * 100)}%</span>

        {!unifiedModules ? (
          <>
            <span className="rc-sep" />
            <button
              type="button"
              className={`rc-tool rc-dir ${direction === 'horizontal' ? 'active' : ''}`}
              onClick={() => onDirectionChange('horizontal')}
              title="横向排列（自左而右）"
            >
              ←→
            </button>
            <button
              type="button"
              className={`rc-tool rc-dir ${direction === 'vertical' ? 'active' : ''}`}
              onClick={() => onDirectionChange('vertical')}
              title="纵向排列（自上而下）"
            >
              ↕
            </button>
            {Object.keys(laneDrags).length > 0 && (
              <button
                type="button"
                className="rc-tool rc-lane-reset"
                onClick={() => setLaneDrags({})}
                title="恢复入口、功能、基础层泳道的默认对齐位置"
              >
                复位泳道
              </button>
            )}
          </>
        ) : (
          <>
            <span className="rc-sep" />
            <div className="rp-mode" title="批量展开或收起画布中的所有业务模块">
              <button
                type="button"
                className={`rp-mode-btn ${
                  unifiedModules.modules.length > 0 &&
                  expandedModuleIds.size >= unifiedModules.modules.length
                    ? 'active'
                    : ''
                }`}
                onClick={() =>
                  setExpandedModuleIds(new Set(unifiedModules.modules.map((m) => m.id)))
                }
              >
                全部展开
              </button>
              <button
                type="button"
                className={`rp-mode-btn ${expandedModuleIds.size === 0 ? 'active' : ''}`}
                onClick={() => {
                  setExpandedModuleIds(new Set());
                  setCustomPositions({});
                }}
              >
                全部收起
              </button>
            </div>
          </>
        )}

        {/* ★★★ 深度（1/2/3 跳）—— 和缩放按钮同属「视图控制」，排同一行 */}
        {toolbarExtra && <span className="rc-sep" />}
        {toolbarExtra}
      </div>

      {/* ══════════════════════════════════════════════════════════
          ★★★ v32：**UML 箭头符号**（marker）—— **共享定义**
          ══════════════════════════════════════════════════════════
          ★ 为什么要单独一个 SVG：
            marker 的引用（`url(#id)`）是**按文档**解析的，
            但只有**定义了它的那棵 SVG** 内部才能用。
            图例在画布**外面** —— 所以定义必须放在公共祖先上。

          ★ 各种关系用不同的箭头形状：
            · 空心三角 → 继承 / 实现（泛化）
            · 实心菱形 → 组合
            · 空心菱形 → 聚合
            · 普通箭头 → 关联 / 依赖

          ★ marker 的 `fill` 要显式设 ——
            否则会继承 `path` 的 `fill: none`，箭头就变成空心了。 */}
      <svg className="rc-marker-defs" width="0" height="0" aria-hidden="true">
        <defs>
          {TONED_UML_MARKERS.map((m) => (
            <marker
              key={m.id}
              id={m.id}
              viewBox="0 0 10 10"
              refX="9"
              refY="5"
              markerWidth="7"
              markerHeight="7"
              orient="auto-start-reverse"
            >
              {m.shape === 'triangle' ? (
                <path d="M 0 0 L 10 5 L 0 10 z" fill={m.fill} stroke={m.stroke} strokeWidth="1" />
              ) : m.shape === 'diamond' ? (
                <path d="M 5 0 L 10 5 L 5 10 L 0 5 z" fill={m.fill} stroke={m.stroke} strokeWidth="1" />
              ) : (
                <path d="M 0 0 L 10 5 L 0 10 z" fill={m.fill} />
              )}
            </marker>
          ))}
        </defs>
      </svg>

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
          {/* ── 固定三层主干泳道（入口层 / 功能层 / 基础层，支持标题栏拖拽移动与右侧虚拟滚动条）── */}
          {(data.lanes ?? []).map((lane) => {
            const meta = laneMetaMap[lane.layer];
            const isVirtual = Boolean(meta?.virtualized);
            const cap = meta?.windowSize ?? TRUNK_LANE_WINDOW_SIZE;
            const maxOffset = meta ? Math.max(0, meta.filteredTotal - cap) : 0;
            const thumbRatio =
              meta && meta.filteredTotal > 0 ? Math.min(1, cap / meta.filteredTotal) : 1;
            const thumbHeightPct = Math.max(12, thumbRatio * 100);
            const thumbTopPct =
              maxOffset > 0 ? (meta!.start / maxOffset) * (100 - thumbHeightPct) : 0;
            const canDragLane = direction === 'horizontal';
            const isLaneDragging = draggingLane === lane.layer;
            return (
              <div
                key={lane.layer}
                data-lane-layer={lane.layer}
                className={`rc-lane-slot ${lane.empty ? 'is-empty' : ''} ${isVirtual ? 'is-virtualized' : ''} ${isLaneDragging ? 'is-dragging' : ''}`}
                style={{
                  left: lane.x,
                  top: lane.y,
                  width: lane.w,
                  height: lane.h,
                }}
              >
                <div
                  className={`rc-lane-head ${canDragLane ? 'is-draggable' : ''}`}
                  title={canDragLane ? '按住拖动可移动该泳道位置，周边节点将自动重排' : undefined}
                  onPointerDown={(e) => onLaneHeadPointerDown(lane.layer, e)}
                >
                  {canDragLane && <span className="rc-lane-grip" aria-hidden="true">⋮⋮</span>}
                  <span>
                    {lane.label}
                    {isVirtual && meta ? (
                      <em className="rc-lane-range">
                        {` ${meta.start + 1}-${meta.end}/${meta.filteredTotal}`}
                      </em>
                    ) : lane.empty ? (
                      ' · 无'
                    ) : null}
                  </span>
                </div>
                {isVirtual && meta && maxOffset > 0 && direction === 'horizontal' && (
                  <div
                    className={`rc-lane-scrollbar ${draggingLaneScroll === lane.layer ? 'is-dragging' : ''}`}
                    data-lane-scrollbar={lane.layer}
                    title="上下滑动查看泳道中更多节点"
                    onPointerDown={(e) => onLaneTrackPointerDown(lane.layer, meta, e)}
                  >
                    <div
                      className="rc-lane-scrollbar-thumb"
                      style={{
                        top: `${thumbTopPct}%`,
                        height: `${thumbHeightPct}%`,
                      }}
                      onPointerDown={(e) => onLaneThumbPointerDown(lane.layer, meta, thumbRatio, e)}
                    />
                  </div>
                )}
              </div>
            );
          })}
          {/* ── 边（先画，压在节点下面；悬浮/选中边排到最后置顶绘制）── */}
          <svg className="rc-edges" width={bounds.w} height={bounds.h}>
            {renderEdges.map(({ e, key, route, label, semantics, marker, labelPos, isSelected, isHovered, isDimmed }) => (
              <g
                key={key}
                className={`rc-edge-group rc-tone-${semantics}${isSelected ? ' is-selected' : ''}${
                  isHovered ? ' is-hovered' : ''
                }${isDimmed ? ' is-dimmed' : ''}`}
              >
                <path
                  d={route.d}
                  className="rc-edge-hit"
                  onPointerDown={(ev) => {
                    ev.stopPropagation();
                    clearSelection();
                  }}
                  onMouseEnter={() => setHoveredEdgeKey(key)}
                  onMouseLeave={() => setHoveredEdgeKey((prev) => (prev === key ? null : prev))}
                  onClick={(ev) => {
                    ev.stopPropagation();
                    onEdgeClick(key, e);
                  }}
                />
                <path
                  d={route.d}
                  className={`rc-edge rc-edge-${semantics} ${e.kind}`}
                  markerEnd={marker ? `url(#${marker})` : undefined}
                />
                {label && labelPos && (
                  <text
                    x={labelPos.x}
                    y={labelPos.y}
                    className="rc-edge-label"
                    textAnchor="middle"
                  >
                    {label}
                  </text>
                )}
              </g>
            ))}
          </svg>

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
            const tooltipLines = [
              n.label !== displayLabel ? n.label : displayLabel,
              ...(n.sub ? [n.sub] : []),
              '（单击高亮，双击在左侧树中定位）',
            ];

            return (
              <div
                key={n.id}
                data-node-id={n.id}
                className={`rc-node rc-layer-${n.layer} ${n.kind} ${n.focus ? 'focus' : ''} ${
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

                <div className="rc-node-head">
                  <span className="rc-node-role-dot" aria-hidden="true" />
                  <span className="rc-node-label">{displayLabel}</span>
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
                        }${m.onChain ? ' rc-method-onchain' : ''}${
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
                          }${m.onChain ? ' rc-method-onchain' : ''}${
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

      {/* ── 图例 ── */}
      <div className="rc-legend">
        <span className="rc-legend-item rc-layer-entry">入口层</span>
        <span className="rc-legend-item rc-layer-function">功能层</span>
        <span className="rc-legend-item rc-layer-foundation">基础层</span>
        <span className="rc-legend-item rc-layer-data">数据体</span>
        <span className="rc-legend-item rc-layer-support">支撑层</span>
        <span className="rc-legend-item rc-layer-table">表</span>
        {/* ★ v5：方法图例 —— 说明框里两种方法的区别 */}
        <span className="rc-legend-sep" />
        <span className="rc-legend-item rc-legend-method">
          <i className="rc-legend-dot rc-legend-dot-active" />
          链路上
        </span>
        <span className="rc-legend-item rc-legend-method">
          <i className="rc-legend-dot rc-legend-dot-sibling" />
          同文件其它方法
        </span>

        {/* ★★★ v32：**UML 关系图例** ★★★
            ★ 只在画布上**真的有** UML 关系边时才显示 ——
              否则图例一片空白，占地方又没信息。 */}
        {umlKinds.length > 0 && (
          <>
            <span className="rc-legend-sep" />
            {umlKinds.map((k) => (
              <span
                key={k}
                className="rc-legend-item rc-legend-relation"
                title={UML_RELATION_LABEL[k] ?? k}
              >
                <svg width="22" height="10" className="rc-legend-svg">
                  <path
                    d={`M 1 5 L ${UML_LEGEND_LEN - 8} 5`}
                    className={`rc-edge ${k}`}
                    markerEnd={`url(#${UML_MARKER_OF[k]})`}
                  />
                </svg>
                {UML_RELATION_LABEL[k]}
              </span>
            ))}
          </>
        )}
      </div>
    </div>
  );
}

/**
 * ══════════════════════════════════════════════════════════
 * ★★★ v31：**框内箭头**的几何计算
 * ══════════════════════════════════════════════════════════
 *
 * ★ 画出来长这样（`list` 调三个私有辅助方法）：
 *
 *     ┌────────────────────────────────┐
 *     │ KlineService                    │
 *     ├────────────────────────────────┤
 *     │ ● list() ┐                      │  ← 从 list 行引出
 *     │          │                      │
 *     │   loadRatioMap() ◄┐             │  ← 折返指入
 *     │          │       │              │
 *     │   applyQfq() ◄────┤             │
 *     │          │       │              │
 *     │   queryStockName() ◄┤           │
 *     └────────────────────────────────┘
 *
 * ★ 走**左侧**的原因：
 *   方法名右边是**签名**（`loadRatioMap(String, AdjMode): Map`）——
 *   箭头从右边来会把签名盖掉。
 *   左边是空白，主干贴左边框走，
 *   每个目标行从左边被箭头**指入**，签名完整保留。
 *
 * ★ 坐标全是**框内局部坐标**（`offsetTop` 相对类框）——
 *   因为 SVG 就画在类框内部。
 */
export function selfRefGeometry(
  ref: CanvasSelfRef,
  rowTops: Record<string, number>,
  nodeId: string,
): { d: string; tipX: number; tipY: number } | undefined {
  const fromTop = rowTops[`${nodeId}::${ref.from}`];
  const toTop = rowTops[`${nodeId}::${ref.to}`];
  // ★ 量不到 = 目标方法被折叠了（不在 DOM 里）→ 这条箭头画不了
  if (fromTop === undefined || toTop === undefined) return undefined;

  // ★ 行高 —— 行的**中线**才是箭头的落点
  const fromY = fromTop + METHOD_ROW_H / 2;
  const toY = toTop + METHOD_ROW_H / 2;

  // ★ 起点行和终点行一样高 —— 说明是自调用，画不了箭头
  if (Math.abs(fromY - toY) < 0.5) return undefined;

  const trunkX = SELFREF_TRUNK_X;
  // ★ 箭头尖 —— 从主干水平指入，落在方法名前面一点
  const tipX = trunkX + SELFREF_ARROW_LEN;

  // ★ 路径：起点 → 水平到主干 → 垂直走到目标行 → 水平折返指入
  const d = [
    `M ${trunkX + SELFREF_ARROW_LEN} ${fromY}`,
    `L ${trunkX} ${fromY}`,
    `L ${trunkX} ${toY}`,
    `L ${tipX} ${toY}`,
  ].join(' ');

  return { d, tipX, tipY: toY };
}
