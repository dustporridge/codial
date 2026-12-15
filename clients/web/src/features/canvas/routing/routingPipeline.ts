import type { EdgeRoute } from '@/features/canvas/routing/edgeRouting';
import type { CanvasEdge, CanvasLaneSlot, CanvasNode } from '@/features/canvas/layout/canvasMeta';
import type { CanvasDirection } from '@/features/canvas/layout/swimlaneWindow';

export interface RoutePoint {
  x: number;
  y: number;
}

export interface RoutedEdgeResult extends EdgeRoute {
  /** 中点所在主线段信息 —— 给标签避让 pass 沿线滑动使用 */
  midSeg?: {
    horizontal: boolean;
    length: number;
  };
}

export interface RectObstacle {
  id?: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

const ARROW_GAP = 2;
const BAND_GAP = 220;
const VIRTUAL_TRUNK_LAYERS = new Set(['entry', 'function', 'foundation']);
const TRACK_DECONFLICT_STEP = 12;
const TRACK_OVERLAP_TOL = 5;
const MIN_STUB_AFTER_SHIFT = 12;

export function round1(v: number): number {
  return Math.round(v * 10) / 10;
}

/** 生成稳定边键 —— 路由计算与渲染查表共用同一映射规则 */
export function edgeKey(
  edge: { from: string; to: string; kind: string },
  index: number,
): string {
  return `${index}:${edge.from}->${edge.to}:${edge.kind}`;
}

export function parseRoutePoints(d: string): RoutePoint[] {
  const pts: RoutePoint[] = [];
  const re = /([ML])\s*(-?[\d.]+)\s+(-?[\d.]+)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(d))) {
    pts.push({ x: Number(m[2]), y: Number(m[3]) });
  }
  return pts;
}

export function simplifyOrthogonalPolyline(raw: ReadonlyArray<RoutePoint>): RoutePoint[] {
  const deduped: RoutePoint[] = [];
  for (const pt of raw) {
    const prev = deduped[deduped.length - 1];
    if (!prev || Math.hypot(pt.x - prev.x, pt.y - prev.y) >= 0.05) {
      deduped.push({ x: pt.x, y: pt.y });
    }
  }
  if (deduped.length <= 2) return deduped;

  let changed = true;
  let pts = deduped;
  while (changed && pts.length > 2) {
    changed = false;
    const next: RoutePoint[] = [pts[0]!];
    for (let i = 1; i < pts.length - 1; i++) {
      const a = next[next.length - 1]!;
      const b = pts[i]!;
      const c = pts[i + 1]!;
      const collinearX = Math.abs(a.x - b.x) < 0.05 && Math.abs(b.x - c.x) < 0.05;
      const collinearY = Math.abs(a.y - b.y) < 0.05 && Math.abs(b.y - c.y) < 0.05;
      if (collinearX || collinearY) {
        changed = true;
        continue;
      }
      next.push(b);
    }
    next.push(pts[pts.length - 1]!);
    pts = next;
  }
  return pts;
}

export function buildEdgeRouteFromPoints(
  rawPts: ReadonlyArray<RoutePoint>,
  tipOverride?: RoutePoint,
): RoutedEdgeResult {
  const pts = simplifyOrthogonalPolyline(rawPts);
  if (pts.length < 2) {
    const p = pts[0] ?? { x: 0, y: 0 };
    return {
      d: `M ${round1(p.x)} ${round1(p.y)}`,
      mid: { x: p.x, y: p.y },
      tip: { x: p.x, y: p.y },
      angle: 0,
    };
  }

  const tip = tipOverride ? { ...tipOverride } : { ...pts[pts.length - 1]! };
  const prev = pts[pts.length - 2]!;
  const lastDx = tip.x - prev.x;
  const lastDy = tip.y - prev.y;
  const lastLen = Math.hypot(lastDx, lastDy);
  const angle = lastLen > 1e-6 ? Math.atan2(lastDy, lastDx) : 0;

  // ★ 终点回退 ARROW_GAP（2px），保留 >= 0.5px 末段切线以保证 markerEnd 箭头朝向精确
  if (!tipOverride && lastLen > 0.5) {
    const pull = Math.min(ARROW_GAP, lastLen - 0.5);
    const ratio = pull / lastLen;
    pts[pts.length - 1] = {
      x: tip.x - lastDx * ratio,
      y: tip.y - lastDy * ratio,
    };
  }

  let totalLen = 0;
  const segLens: number[] = [];
  for (let i = 0; i < pts.length - 1; i++) {
    const len = Math.hypot(pts[i + 1]!.x - pts[i]!.x, pts[i + 1]!.y - pts[i]!.y);
    segLens.push(len);
    totalLen += len;
  }

  let mid = {
    x: (pts[0]!.x + pts[pts.length - 1]!.x) / 2,
    y: (pts[0]!.y + pts[pts.length - 1]!.y) / 2,
  };
  let midSeg: RoutedEdgeResult['midSeg'];

  if (totalLen > 1e-6) {
    let target = totalLen / 2;
    for (let i = 0; i < segLens.length; i++) {
      const len = segLens[i]!;
      if (target <= len || i === segLens.length - 1) {
        const t = len > 1e-6 ? Math.max(0, Math.min(1, target / len)) : 0.5;
        const a = pts[i]!;
        const b = pts[i + 1]!;
        mid = {
          x: a.x + (b.x - a.x) * t,
          y: a.y + (b.y - a.y) * t,
        };
        midSeg = {
          horizontal: Math.abs(b.x - a.x) >= Math.abs(b.y - a.y),
          length: len,
        };
        break;
      }
      target -= len;
    }
  }

  const d = pts
    .map((p, idx) => `${idx === 0 ? 'M' : 'L'} ${round1(p.x)} ${round1(p.y)}`)
    .join(' ');

  return { d, mid, tip, angle, midSeg };
}

export function segmentCutsAnyNode(
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  nodes: ReadonlyArray<RectObstacle>,
  ignoreA?: string,
  ignoreB?: string,
): boolean {
  const minX = Math.min(x1, x2);
  const maxX = Math.max(x1, x2);
  const minY = Math.min(y1, y2);
  const maxY = Math.max(y1, y2);
  for (const n of nodes) {
    if (n.id && (n.id === ignoreA || n.id === ignoreB)) continue;
    if (maxX > n.x - 1 && minX < n.x + n.w + 1 && maxY > n.y - 1 && minY < n.y + n.h + 1) {
      return true;
    }
  }
  return false;
}

/**
 * L1 泳道内通道路由（Intra-Lane Routing）：
 * 同泳道内部边严格约束在该泳道左内侧通道内，保留 >= 22px 箭头延伸段，不穿兄弟节点。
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

  const INTRA_MIN_STUB = 22;
  for (const list of byLayer.values()) {
    list.sort((lhs, rhs) => lhs.spanY - rhs.spanY);
    const count = list.length;
    list.forEach((item, idx) => {
      const { a, b, lane } = item;
      const rightBound = Math.max(lane.x + 10, a.x - INTRA_MIN_STUB);
      const leftBound = Math.min(rightBound, lane.x + 8);
      const slotRatio = count === 1 ? 0.5 : idx / (count - 1);
      const channelX = rightBound - slotRatio * (rightBound - leftBound);
      const y1 = a.y + a.h / 2;
      const y2 = b.y + b.h / 2;
      const route = buildEdgeRouteFromPoints([
        { x: a.x, y: y1 },
        { x: channelX, y: y1 },
        { x: channelX, y: y2 },
        { x: b.x, y: y2 },
      ]);
      out.set(item.key, route);
    });
  }

  return out;
}

/**
 * L2 主干泳道外侧多对一单线聚合总线（Bus Routing）：
 * 同一主干泳道多个节点通过同类型边连向同一个挂载节点时，紧贴源泳道外侧聚合为 1 根单线直达单一箭头。
 */
export function routeTrunkToMountBus(
  nodes: ReadonlyArray<CanvasNode>,
  edges: ReadonlyArray<CanvasEdge>,
  lanes: ReadonlyArray<CanvasLaneSlot>,
  direction: CanvasDirection,
  groupOut?: Map<string, string>,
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
        out.set(item.key, buildEdgeRouteFromPoints(pts));
        groupOut?.set(item.key, `trunk-bus:${gKey}`);
      }
      continue;
    }

    const isBelow = placement === 'below';
    const laneBottom = lane.y + lane.h;
    const peerSep = peers.length > 1 ? Math.min(24, Math.max(12, (mount.w - 32) / (peers.length - 1))) : 0;
    const targetOffset = (peerIdx - (peers.length - 1) / 2) * peerSep;
    const targetX = Math.max(mount.x + 16, Math.min(mount.x + mount.w - 16, mount.x + mount.w / 2 + targetOffset));
    const targetY = isBelow ? mount.y : mount.y + mount.h;

    const baseTurnY = isBelow
      ? Math.min(mount.y - MIN_IN_STUB, Math.max(laneBottom + 18, (laneBottom + mount.y) / 2))
      : Math.max(
          mount.y + mount.h + MIN_IN_STUB,
          Math.min(lane.y - 18, (lane.y + mount.y + mount.h) / 2),
        );
    let turnY = isBelow ? baseTurnY - peerIdx * 14 : baseTurnY + peerIdx * 14;
    // ★ 若水平汇合段跨越其他主干泳道，自动避开其上下边界，绝不穿过其他泳道框
    const minHX = Math.min(busX, targetX);
    const maxHX = Math.max(busX, targetX);
    for (const l of lanes) {
      if (l.layer === lane.layer) continue;
      if (l.x < maxHX - 2 && l.x + l.w > minHX + 2 && turnY >= l.y - 6 && turnY <= l.y + l.h + 6) {
        turnY = isBelow
          ? Math.max(turnY, l.y + l.h + 22 + peerIdx * 14)
          : Math.min(turnY, l.y - 22 - peerIdx * 14);
      }
    }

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
      out.set(item.key, buildEdgeRouteFromPoints(pts));
      groupOut?.set(item.key, `trunk-bus:${gKey}`);
    }
  }

  return out;
}

/**
 * L2 非主干节点（未分类 / 支撑层 / 数据体）多对一单线聚合总线。
 */
export function routeMountGroupBus(
  nodes: ReadonlyArray<CanvasNode>,
  edges: ReadonlyArray<CanvasEdge>,
  direction: CanvasDirection,
  alreadyRouted: ReadonlySet<string>,
  groupOut?: Map<string, string>,
): Map<string, RoutedEdgeResult> {
  const out = new Map<string, RoutedEdgeResult>();
  if (direction !== 'horizontal' || edges.length < 2) return out;

  const nodeById = new Map(nodes.map((n) => [n.id, n]));

  interface MountBusItem {
    key: string;
    src: CanvasNode;
    dst: CanvasNode;
  }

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

  for (const [gKey, g] of groups.entries()) {
    if (g.items.length < 2) continue;
    const { dst, items } = g;

    const byCol = new Map<number, MountBusItem[]>();
    for (const it of items) {
      const colKey = Math.round(it.src.x / 16) * 16;
      const arr = byCol.get(colKey) ?? [];
      arr.push(it);
      byCol.set(colKey, arr);
    }

    const handled = new Set<string>();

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
        Math.min(
          dst.y + dst.h - 8,
          dst.y + dst.h / 2 + (rank === 0 ? 0 : (rank % 2 === 1 ? -14 : 14) * Math.ceil(rank / 2)),
        ),
      );

      for (const it of colItems) {
        const startX = targetOnRight ? it.src.x + it.src.w : it.src.x;
        const startY = it.src.y + it.src.h / 2;
        out.set(
          it.key,
          buildEdgeRouteFromPoints([
            { x: startX, y: startY },
            { x: busX, y: startY },
            { x: busX, y: targetY },
            { x: targetX, y: targetY },
          ]),
        );
        groupOut?.set(it.key, `mount-bus:${gKey}`);
        handled.add(it.key);
      }
    }

    const remaining = items.filter((it) => !handled.has(it.key));
    if (remaining.length < 2) continue;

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

      const nearEdgeY = isSourceAbove
        ? Math.max(...bundle.map((it) => it.src.y + it.src.h))
        : Math.min(...bundle.map((it) => it.src.y));
      const trunkY = isSourceAbove
        ? Math.min(dst.y - 24 - rank * 14, Math.max(nearEdgeY + 12, (nearEdgeY + dst.y) / 2))
        : Math.max(
            dst.y + dst.h + 24 + rank * 14,
            Math.min(nearEdgeY - 12, (nearEdgeY + dst.y + dst.h) / 2),
          );

      const byRow = new Map<number, MountBusItem[]>();
      for (const it of bundle) {
        const rowKey = Math.round(it.src.y / 24) * 24;
        const arr = byRow.get(rowKey) ?? [];
        arr.push(it);
        byRow.set(rowKey, arr);
      }

      if (byRow.size === 1) {
        for (const it of bundle) {
          const startX = it.src.x + it.src.w / 2;
          const startY = isSourceAbove ? it.src.y + it.src.h : it.src.y;
          out.set(
            it.key,
            buildEdgeRouteFromPoints([
              { x: startX, y: startY },
              { x: startX, y: trunkY },
              { x: targetX, y: trunkY },
              { x: targetX, y: targetY },
            ]),
          );
          groupOut?.set(it.key, `mount-bus:${gKey}`);
        }
        return;
      }

      const colGroups = new Map<number, MountBusItem[]>();
      for (const it of bundle) {
        const ck = Math.round(it.src.x / 24) * 24;
        const arr = colGroups.get(ck) ?? [];
        arr.push(it);
        colGroups.set(ck, arr);
      }
      for (const [ck, colItems] of colGroups.entries()) {
        const colLeft = Math.min(...colItems.map((it) => it.src.x));
        const colRight = Math.max(...colItems.map((it) => it.src.x + it.src.w));
        const colCenter = (colLeft + colRight) / 2;
        const exitRight = targetX >= colCenter;
        const colBusX = exitRight ? colRight + 18 : colLeft - 18;
        for (const it of colItems) {
          const startX = exitRight ? it.src.x + it.src.w : it.src.x;
          const startY = it.src.y + it.src.h / 2;
          out.set(
            it.key,
            buildEdgeRouteFromPoints([
              { x: startX, y: startY },
              { x: colBusX, y: startY },
              { x: colBusX, y: trunkY },
              { x: targetX, y: trunkY },
              { x: targetX, y: targetY },
            ]),
          );
          groupOut?.set(it.key, `mount-bus:${gKey}:col:${ck}`);
        }
      }
    };

    routeRowBundle(aboveItems, true);
    routeRowBundle(belowItems, false);
  }

  return out;
}

/**
 * Stage 1+3 聚合总入口：统一计算 L1 泳道内通道与 L2 主干/非主干聚合总线，返回路由结果与归属组标识。
 */
export function computeScopedBusRoutes(
  nodes: ReadonlyArray<CanvasNode>,
  edges: ReadonlyArray<CanvasEdge>,
  lanes: ReadonlyArray<CanvasLaneSlot>,
  direction: CanvasDirection,
): { routes: Map<string, RoutedEdgeResult>; groupOfEdge: Map<string, string> } {
  const groupOfEdge = new Map<string, string>();
  const routes = routeIntraLaneEdges(nodes, edges, lanes, direction);
  for (const k of routes.keys()) groupOfEdge.set(k, `intra:${k}`);

  const trunkBus = routeTrunkToMountBus(nodes, edges, lanes, direction, groupOfEdge);
  for (const [k, v] of trunkBus.entries()) routes.set(k, v);

  const mountBus = routeMountGroupBus(
    nodes,
    edges,
    direction,
    new Set(routes.keys()),
    groupOfEdge,
  );
  for (const [k, v] of mountBus.entries()) routes.set(k, v);

  return { routes, groupOfEdge };
}

/**
 * 为主干泳道生成细粒度避障矩形：
 * - 空泳道：整框作为障碍，彻底禁止任何连线穿过空泳道；
 * - 非空泳道（横向模式）：将节点之间的间隙、以及不走 NORTH/SOUTH 端口的上下留白拆分为独立障碍块，
 *   既不困住泳道内的节点出线，又禁止外部跨层连线从泳道空白处穿切而过。
 */
export function buildLaneObstacles(
  lanes: ReadonlyArray<CanvasLaneSlot>,
  nodes: ReadonlyArray<CanvasNode>,
  edges: ReadonlyArray<Pick<CanvasEdge, 'from' | 'to'>>,
  direction: CanvasDirection,
): RectObstacle[] {
  const obs: RectObstacle[] = [];
  if (!lanes.length) return obs;

  const nodeById = new Map(nodes.map((n) => [n.id, n]));
  const usesNorth = new Set<string>();
  const usesSouth = new Set<string>();
  for (const e of edges) {
    const a = nodeById.get(e.from);
    const b = nodeById.get(e.to);
    if (!a || !b) continue;
    const xOverlap = a.x < b.x + b.w - 4 && a.x + a.w > b.x + 4;
    if (!xOverlap) continue;
    if (b.y + b.h < a.y) {
      usesNorth.add(a.id);
      usesSouth.add(b.id);
    } else if (a.y + a.h < b.y) {
      usesSouth.add(a.id);
      usesNorth.add(b.id);
    }
  }

  for (const lane of lanes) {
    if (lane.empty || direction !== 'horizontal') {
      obs.push({ x: lane.x, y: lane.y, w: lane.w, h: lane.h });
      continue;
    }
    const inLane = nodes
      .filter((n) => n.layer === lane.layer)
      .sort((lhs, rhs) => lhs.y - rhs.y);
    if (inLane.length === 0) {
      obs.push({ x: lane.x, y: lane.y, w: lane.w, h: lane.h });
      continue;
    }

    const first = inLane[0]!;
    if (!usesNorth.has(first.id) && first.y - lane.y > 6) {
      obs.push({ x: lane.x, y: lane.y, w: lane.w, h: first.y - lane.y - 2 });
    }
    for (let i = 0; i < inLane.length - 1; i++) {
      const top = inLane[i]!;
      const bot = inLane[i + 1]!;
      const gapH = bot.y - (top.y + top.h);
      if (gapH > 6) {
        obs.push({ x: lane.x, y: top.y + top.h + 2, w: lane.w, h: gapH - 4 });
      }
    }
    const last = inLane[inLane.length - 1]!;
    const laneBottom = lane.y + lane.h;
    if (!usesSouth.has(last.id) && laneBottom - (last.y + last.h) > 6) {
      obs.push({
        x: lane.x,
        y: last.y + last.h + 2,
        w: lane.w,
        h: laneBottom - (last.y + last.h) - 2,
      });
    }
  }
  return obs;
}

/**
 * Stage 4 · 全局正交折线防重叠后处理（Post-Routing De-confliction Pass）：
 * 扫描所有边的中间折叠段（垂直段 / 水平段），当不同聚合组（或相邻节点各自折线）的折叠段
 * 落在同一条坐标且区间重叠时，自动按 `12px` 阶梯推开到走廊内的空闲平行轨道，
 * 同时校验不撞任何节点且两端延伸段仍保留 >= 12px 净空。
 */
export function deconflictCollinearSegments(
  routes: Map<string, RoutedEdgeResult>,
  nodes: ReadonlyArray<RectObstacle>,
  edges: ReadonlyArray<{ from: string; to: string; kind: string }>,
  groupOfEdge?: ReadonlyMap<string, string>,
): Map<string, RoutedEdgeResult> {
  interface ParsedEntry {
    key: string;
    edge: { from: string; to: string; kind: string };
    pts: RoutePoint[];
    tip: RoutePoint;
    groupId: string;
    modified: boolean;
  }

  const entries: ParsedEntry[] = [];
  edges.forEach((edge, i) => {
    const key = edgeKey(edge, i);
    const route = routes.get(key);
    if (!route) return;
    const pts = parseRoutePoints(route.d);
    if (pts.length < 4) return;
    entries.push({
      key,
      edge,
      pts,
      tip: route.tip,
      groupId: groupOfEdge?.get(key) ?? `single:${key}`,
      modified: false,
    });
  });

  if (entries.length < 2) return routes;

  const canShiftInteriorSegment = (
    entry: ParsedEntry,
    segIdx: number,
    isVert: boolean,
    nextCoord: number,
  ): boolean => {
    const pA = entry.pts[segIdx]!;
    const pB = entry.pts[segIdx + 1]!;
    const pPrev = entry.pts[segIdx - 1]!;
    const pNext = entry.pts[segIdx + 2]!;

    if (isVert) {
      // 必须保证前驱水平段与后继水平段长度仍 >= MIN_STUB_AFTER_SHIFT 且不反向
      const dirPrev = pA.x - pPrev.x;
      const nextDirPrev = nextCoord - pPrev.x;
      if (dirPrev * nextDirPrev <= 0 || Math.abs(nextDirPrev) < MIN_STUB_AFTER_SHIFT) return false;
      const dirNext = pNext.x - pB.x;
      const nextDirNext = pNext.x - nextCoord;
      if (dirNext * nextDirNext <= 0 || Math.abs(nextDirNext) < MIN_STUB_AFTER_SHIFT) return false;
      if (segmentCutsAnyNode(nextCoord, pA.y, nextCoord, pB.y, nodes, entry.edge.from, entry.edge.to)) {
        return false;
      }
    } else {
      const dirPrev = pA.y - pPrev.y;
      const nextDirPrev = nextCoord - pPrev.y;
      if (dirPrev * nextDirPrev <= 0 || Math.abs(nextDirPrev) < MIN_STUB_AFTER_SHIFT) return false;
      const dirNext = pNext.y - pB.y;
      const nextDirNext = pNext.y - nextCoord;
      if (dirNext * nextDirNext <= 0 || Math.abs(nextDirNext) < MIN_STUB_AFTER_SHIFT) return false;
      if (segmentCutsAnyNode(pA.x, nextCoord, pB.x, nextCoord, nodes, entry.edge.from, entry.edge.to)) {
        return false;
      }
    }
    return true;
  };

  interface ActiveSeg {
    entry: ParsedEntry;
    segIdx: number;
    isVert: boolean;
    coord: number;
    lo: number;
    hi: number;
  }

  const settled: ActiveSeg[] = [];
  for (const entry of entries) {
    for (let k = 1; k <= entry.pts.length - 3; k++) {
      const a = entry.pts[k]!;
      const b = entry.pts[k + 1]!;
      const isVert = Math.abs(a.x - b.x) < 0.5 && Math.abs(a.y - b.y) > 2;
      const isHoriz = Math.abs(a.y - b.y) < 0.5 && Math.abs(a.x - b.x) > 2;
      if (!isVert && !isHoriz) continue;

      const origCoord = isVert ? a.x : a.y;
      const lo = isVert ? Math.min(a.y, b.y) : Math.min(a.x, b.x);
      const hi = isVert ? Math.max(a.y, b.y) : Math.max(a.x, b.x);

      const conflictsAt = (candCoord: number): boolean =>
        settled.some(
          (s) =>
            s.isVert === isVert &&
            s.entry.groupId !== entry.groupId &&
            Math.abs(s.coord - candCoord) < TRACK_OVERLAP_TOL &&
            Math.min(hi, s.hi) - Math.max(lo, s.lo) > 2,
        );

      let chosen = origCoord;
      if (conflictsAt(origCoord)) {
        for (let step = 1; step <= 6; step++) {
          const delta = step * TRACK_DECONFLICT_STEP;
          const plus = origCoord + delta;
          if (!conflictsAt(plus) && canShiftInteriorSegment(entry, k, isVert, plus)) {
            chosen = plus;
            break;
          }
          const minus = origCoord - delta;
          if (!conflictsAt(minus) && canShiftInteriorSegment(entry, k, isVert, minus)) {
            chosen = minus;
            break;
          }
        }
        if (chosen !== origCoord) {
          if (isVert) {
            a.x = chosen;
            b.x = chosen;
          } else {
            a.y = chosen;
            b.y = chosen;
          }
          entry.modified = true;
        }
      }

      settled.push({ entry, segIdx: k, isVert, coord: chosen, lo, hi });
    }
  }

  const hasAnyModified = entries.some((e) => e.modified);
  if (!hasAnyModified) return routes;

  const out = new Map(routes);
  for (const entry of entries) {
    if (!entry.modified) continue;
    out.set(entry.key, buildEdgeRouteFromPoints(entry.pts, entry.tip));
  }
  return out;
}
