import { useCallback, useEffect, useMemo, useState } from 'react';

import {
  allocateChannels,
  routeOrthogonal,
  type EdgeRoute,
  type Obstacle,
} from '@/features/canvas/routing/edgeRouting';
import {
  edgeKey,
  routeWithLibavoid,
  spreadEdgeLabels,
  type RoutedEdgeResult,
} from '@/features/canvas/routing/libavoidRouting';
import {
  buildLaneObstacles,
  computeScopedBusRoutes,
  deconflictCollinearSegments,
} from '@/features/canvas/routing/routingPipeline';
import type { CanvasDirection } from '@/features/canvas/layout/swimlaneWindow';
import {
  edgeDisplayLabel,
  edgeMarkerId,
  edgeSemantics,
  resolveHighlightedNodeIds,
  umlKindsOf,
  type CanvasData,
  type CanvasEdge,
  type CanvasLaneSlot,
  type CanvasNode,
  type EdgeSemantics,
} from '@/features/canvas/layout/canvasMeta';

export interface RenderEdgeItem {
  e: CanvasEdge;
  key: string;
  route: EdgeRoute;
  label: string | undefined;
  semantics: EdgeSemantics;
  marker: string | undefined;
  labelPos: { x: number; y: number } | undefined;
  isSelected: boolean;
  isHovered: boolean;
  isDimmed: boolean;
}

const LIBAVOID_MAX_NODES = 32;
const LIBAVOID_MAX_EDGES = 64;
const LIBAVOID_MAX_DEGREE = 24;

export interface UseCanvasEdgeRoutingArgs {
  data: CanvasData;
  direction: CanvasDirection;
  rowTops: Record<string, number>;
  draggingLane: string | null;
  selectedNodeId: string | null;
  selectedEdgeKey: string | null;
  hoveredEdgeKey: string | null;
  externalHighlightIds?: string[];
  externalEdges?: Set<string>;
}

export function useCanvasEdgeRouting({
  data,
  direction,
  rowTops,
  draggingLane,
  selectedNodeId,
  selectedEdgeKey,
  hoveredEdgeKey,
  externalHighlightIds, externalEdges,
}: UseCanvasEdgeRoutingArgs) {
  const scopedBus = useMemo(
    () => computeScopedBusRoutes(data.nodes, data.edges, data.lanes ?? [], direction),
    [data, direction],
  );
  const scopedRoutes = scopedBus.routes;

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

      map.set(key, routeOrthogonal(a, b, slots.get(key) ?? 0, direction, obstacles));
    });
    const laneObstacles = buildLaneObstacles(lanes, data.nodes, data.edges, direction);
    return deconflictCollinearSegments(
      map,
      [...data.nodes, ...laneObstacles],
      data.edges,
      scopedBus.groupOfEdge,
    );
  }, [data, direction, scopedRoutes, scopedBus.groupOfEdge]);

  const [libavoidState, setLibavoidState] = useState<{
    data: CanvasData;
    direction: CanvasDirection;
    routes: Map<string, RoutedEdgeResult>;
  } | null>(null);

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
    if (skipHeavyRouting || draggingLane) {
      setLibavoidState(null);
      return;
    }
    let cancelled = false;
    const laneObstacles = buildLaneObstacles(
      data.lanes ?? [],
      data.nodes,
      data.edges,
      direction,
    );
    routeWithLibavoid(data.nodes, data.edges, direction, {
      rowTops,
      extraObstacles: laneObstacles,
    })
      .then((nextRoutes) => {
        if (cancelled) return;
        const merged = new Map(nextRoutes);
        for (const [k, v] of scopedRoutes.entries()) {
          merged.set(k, v);
        }
        const deconflicted = deconflictCollinearSegments(
          merged,
          [...data.nodes, ...laneObstacles],
          data.edges,
          scopedBus.groupOfEdge,
        );
        setLibavoidState({ data, direction, routes: deconflicted });
      })
      .catch(() => {
        // WASM 未就绪或运行失败时保持 fallbackRoutes，不打断交互渲染
      });
    return () => {
      cancelled = true;
    };
  }, [data, direction, rowTops, skipHeavyRouting, scopedRoutes, scopedBus.groupOfEdge, draggingLane]);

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

  const routeFor = useCallback(
    (e: CanvasEdge, i: number, a: CanvasNode, b: CanvasNode): EdgeRoute => {
      const key = edgeKey(e, i);
      const r = routes.get(key);
      if (r) return r;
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

  const renderEdges = useMemo<RenderEdgeItem[]>(() => {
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
          hasExtHighlight && (externalEdges
            ? externalEdges.has(JSON.stringify([e.from, e.to]))
            : highlightedNodeIds.has(e.from) && highlightedNodeIds.has(e.to));
        const isSelected = selectedEdgeKey === key || isExtRelated;
        const isHovered = hoveredEdgeKey === key;
        const isDimmed = Boolean(
          (selectedEdge && !isSelected && !isHovered) ||
            (hasExtHighlight && !isExtRelated && !isHovered),
        );
        return { e, key, route, label, semantics, marker, labelPos, isSelected, isHovered, isDimmed };
      })
      .filter((item): item is NonNullable<typeof item> => item !== null);

    items.sort(
      (lhs, rhs) => Number(lhs.isHovered || lhs.isSelected) - Number(rhs.isHovered || rhs.isSelected),
    );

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
    externalHighlightIds, externalEdges,
    highlightedNodeIds,
  ]);

  const umlKinds = useMemo(() => umlKindsOf(data.edges), [data.edges]);

  return {
    routes,
    skipHeavyRouting,
    selectedEdge,
    highlightedNodeIds,
    renderEdges,
    umlKinds,
  };
}
