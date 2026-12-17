import { shortUnitDisplayName, type CanvasEdge, type CanvasMount, type CanvasNode } from './canvasMeta';

/** 布局方向。 */
export type CanvasDirection = 'horizontal' | 'vertical';

/** 主干泳道（入口 / 功能 / 基础）虚拟列表单窗口最多显示的 Node 数量。 */
export const TRUNK_LANE_WINDOW_SIZE = 8;

export const VIRTUAL_TRUNK_LAYERS = new Set(['entry', 'function', 'foundation']);

/** 挂载节点（数据体 / 支撑层 / 未分类）在横向走廊布局中的语义槽位。 */
export type MountSlotKey =
  | 'left-entry'
  | 'mid-ef'
  | 'mid-fb'
  | 'right-foundation'
  | 'below-function'
  | 'top-global';

export const MOUNT_LAYER_ORDER: Record<string, number> = {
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

  // Paginate concrete classes. Contracts follow the visible implementations.
  const bound = new Set(edges.filter(e => e.kind === 'implements').map(e => e.to));
  const pinned = nodes.filter(n => n.unitKind === 'contract' && bound.has(n.id));
  const byTrunk = new Map<string, T[]>();
  const otherNodes: T[] = [];

  for (const n of nodes) {
    if (n.unitKind === "contract" && bound.has(n.id)) continue;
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
  const attached = new Set(edges.filter(e => e.kind === 'implements' && visibleIds.has(e.from)).map(e => e.to));
  for (const contract of pinned) {
    if (attached.has(contract.id) || contract.id === focusId) {
      visibleNodes.push(contract);
      visibleIds.add(contract.id);
    }
  }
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
