import { describe, expect, it } from 'vitest';
import {
  applyCanvasDisplayPreset,
  DEFAULT_CANVAS_DISPLAY_CONFIG,
} from '../src/components/canvasDisplay';
import {
  layoutCanvas,
  partitionNodeMethods,
  resolveCanvasNodeLabels,
  resolveEffectiveNodeMode,
  routeTrunkToMountBus,
  shortUnitDisplayName,
  sliceTrunkSwimlanes,
  TRUNK_LANE_WINDOW_SIZE,
} from '../src/components/RelationCanvas';

describe('shortUnitDisplayName & resolveCanvasNodeLabels', () => {
  it('strips Java package paths to short class names', () => {
    expect(shortUnitDisplayName('com.attribution.common.OrderController')).toBe('OrderController');
    expect(shortUnitDisplayName('OrderService')).toBe('OrderService');
    expect(shortUnitDisplayName('com.a.OrderService#cancelOrder@1')).toBe('OrderService#cancelOrder');
  });

  it('preserves frontend/script filenames with extensions', () => {
    expect(shortUnitDisplayName('src/views/OrderList.vue')).toBe('OrderList.vue');
    expect(shortUnitDisplayName('api/orderApi.ts')).toBe('orderApi.ts');
  });

  it('keeps entry and table labels untouched while shortening unit nodes', () => {
    const labels = resolveCanvasNodeLabels([
      { id: 'entry:1', kind: 'entry', label: 'GET /api/v1/orders' },
      { id: 'backend:java:com.attribution.common.OrderController', kind: 'unit', label: 'com.attribution.common.OrderController' },
      { id: 'table:orders', kind: 'table', label: 'public.orders' },
    ]);

    expect(labels.get('entry:1')).toBe('GET /api/v1/orders');
    expect(labels.get('backend:java:com.attribution.common.OrderController')).toBe('OrderController');
    expect(labels.get('table:orders')).toBe('public.orders');
  });

  it('disambiguates duplicate class names on the same canvas using parent package', () => {
    const labels = resolveCanvasNodeLabels([
      {
        id: 'backend:java:com.attribution.api.OrderService',
        kind: 'unit',
        label: 'OrderService',
        sub: 'src/main/java/com/attribution/api/OrderService.java',
      },
      {
        id: 'backend:java:com.attribution.impl.OrderService',
        kind: 'unit',
        label: 'OrderService',
        sub: 'src/main/java/com/attribution/impl/OrderService.java',
      },
      {
        id: 'backend:java:com.attribution.mapper.OrderMapper',
        kind: 'unit',
        label: 'com.attribution.mapper.OrderMapper',
      },
    ]);

    expect(labels.get('backend:java:com.attribution.api.OrderService')).toBe('api.OrderService');
    expect(labels.get('backend:java:com.attribution.impl.OrderService')).toBe('impl.OrderService');
    expect(labels.get('backend:java:com.attribution.mapper.OrderMapper')).toBe('OrderMapper');
  });
});

describe('partitionNodeMethods & dual-container standard node height', () => {
  it('separates functional and helper methods across compact and expanded modes', () => {
    const node = {
      methods: [
        { id: 's#cancel', name: 'cancel', active: true },
        { id: 's#create', name: 'create' },
      ],
      helperMethods: [
        { id: 's#checkStatus', name: 'checkStatus', helper: true },
        { id: 's#validate', name: 'validate', helper: true },
      ],
    };

    const compact = partitionNodeMethods(node, false);
    expect(compact.shownFunctional.map((m) => m.name)).toEqual(['cancel']);
    expect(compact.shownHelpers).toEqual([]);
    expect(compact.hiddenCount).toBe(3);
    expect(compact.canExpand).toBe(true);

    const expanded = partitionNodeMethods(node, true);
    expect(expanded.shownFunctional.map((m) => m.name)).toEqual(['cancel', 'create']);
    expect(expanded.shownHelpers.map((m) => m.name)).toEqual(['checkStatus', 'validate']);
  });

  it('supports minimal, standard, and full link modes with adaptive capped container heights', () => {
    const smallService = {
      id: 'SmallService',
      label: 'SmallService',
      layer: 'function',
      kind: 'unit' as const,
      methods: [{ id: 's1#cancel', name: 'cancel', active: true }],
    };
    const bigService = {
      id: 'BigService',
      label: 'BigService',
      layer: 'function',
      kind: 'unit' as const,
      methods: Array.from({ length: 12 }, (_, i) => ({
        id: `s2#m${i}`,
        name: `m${i}`,
        active: i === 0,
      })),
    };
    const helperService = {
      id: 'HelperService',
      label: 'HelperService',
      layer: 'function',
      kind: 'unit' as const,
      methods: [{ id: 's3#cancel', name: 'cancel', active: true }],
      helperMethods: [
        { id: 's3#checkStatus', name: 'checkStatus', helper: true },
        { id: 's3#validate', name: 'validate', helper: true },
      ],
    };
    const smallDto = {
      id: 'SmallDTO',
      label: 'SmallDTO',
      layer: 'data',
      kind: 'unit' as const,
      fields: [{ name: 'id', type: 'Long' }],
    };
    const bigDto = {
      id: 'BigDTO',
      label: 'BigDTO',
      layer: 'data',
      kind: 'unit' as const,
      fields: Array.from({ length: 20 }, (_, i) => ({
        name: `field${i}`,
        type: 'String',
      })),
    };

    const minimalLayout = layoutCanvas(
      [smallService, bigService, helperService, smallDto, bigDto],
      [],
      'horizontal',
      [],
      { nodeMode: 'minimal' },
    );
    const minimalWithExpanded = layoutCanvas(
      [smallService, bigService, helperService, smallDto, bigDto],
      [],
      'horizontal',
      [],
      { nodeMode: 'minimal', expandedNodeIds: new Set(['HelperService', 'SmallDTO']) },
    );
    const standardLayout = layoutCanvas(
      [smallService, bigService, helperService, smallDto, bigDto],
      [],
      'horizontal',
      [],
      { nodeMode: 'standard' },
    );
    const fullLayout = layoutCanvas(
      [smallService, bigService, helperService, smallDto, bigDto],
      [],
      'horizontal',
      [],
      { nodeMode: 'full' },
    );

    // 精简链路：全部节点收敛为仅类名高度
    expect(minimalLayout.nodes.find((n) => n.id === 'BigService')!.h).toBe(44);
    expect(minimalLayout.nodes.find((n) => n.id === 'BigDTO')!.h).toBe(40);
    // 精简链路下按需展开单节点：支持单独展开方法节点与数据体
    expect(minimalWithExpanded.nodes.find((n) => n.id === 'HelperService')!.h).toBeGreaterThan(44);
    expect(minimalWithExpanded.nodes.find((n) => n.id === 'SmallDTO')!.h).toBeGreaterThan(40);

    // 自适应高度 + 最大高度封顶：少字段数据体按实际高度显示，多字段数据体封顶滚动
    const smallDtoH = standardLayout.nodes.find((n) => n.id === 'SmallDTO')!.h;
    const bigDtoH = standardLayout.nodes.find((n) => n.id === 'BigDTO')!.h;
    expect(smallDtoH).toBeLessThan(bigDtoH);
    expect(bigDtoH).toBeLessThanOrEqual(240);

    // 完整链路：少方法类按实际高度显示，多方法类封顶滚动；带辅助方法类高度大于无辅助方法类
    const smallFullH = fullLayout.nodes.find((n) => n.id === 'SmallService')!.h;
    const bigFullH = fullLayout.nodes.find((n) => n.id === 'BigService')!.h;
    const helperFullH = fullLayout.nodes.find((n) => n.id === 'HelperService')!.h;
    expect(smallFullH).toBeLessThan(bigFullH);
    expect(bigFullH).toBeLessThanOrEqual(230);
    expect(helperFullH).toBeGreaterThan(smallFullH);

    // 单节点切换状态解析
    expect(resolveEffectiveNodeMode('minimal', 'a', new Set(['a']))).toBe('full');
    expect(resolveEffectiveNodeMode('standard', 'a', new Set(['a']))).toBe('full');
    expect(resolveEffectiveNodeMode('full', 'a', new Set(['a']))).toBe('standard');

    // 全部展开预设不应在入口/功能/基础/支撑层开启字段
    const fullPreset = applyCanvasDisplayPreset(DEFAULT_CANVAS_DISPLAY_CONFIG, 'full');
    expect(fullPreset.entry.fields).toBe(false);
    expect(fullPreset.function.fields).toBe(false);
    expect(fullPreset.foundation.fields).toBe(false);
    expect(fullPreset.support.fields).toBe(false);
    expect(fullPreset.data.fields).toBe(true);
    expect(fullPreset.data.methods).toBe(false);
  });
});

describe('sliceTrunkSwimlanes virtual windowing', () => {
  it('caps high-fan-in trunk lanes to windowSize while keeping support/data nodes intact', () => {
    const fnNodes = Array.from({ length: 40 }, (_, i) => ({
      id: `fn:${i}`,
      label: `com.demo.service.Order${i}Service`,
      layer: 'function',
      kind: 'unit' as const,
    }));
    const excNode = {
      id: 'sup:BusinessException',
      label: 'com.demo.common.BusinessException',
      layer: 'support',
      kind: 'unit' as const,
    };
    const dtoNode = {
      id: 'data:OrderDTO',
      label: 'com.demo.dto.OrderDTO',
      layer: 'data',
      kind: 'unit' as const,
    };
    const edges = fnNodes.map((n) => ({
      from: n.id,
      to: excNode.id,
      kind: 'code' as const,
    }));

    const firstPage = sliceTrunkSwimlanes({
      nodes: [...fnNodes, excNode, dtoNode],
      edges,
      mounts: [],
      focusId: excNode.id,
    });

    const visibleFn = firstPage.nodes.filter((n) => n.layer === 'function');
    expect(visibleFn).toHaveLength(TRUNK_LANE_WINDOW_SIZE);
    expect(firstPage.edges).toHaveLength(TRUNK_LANE_WINDOW_SIZE);
    // 非主干节点（支撑层、数据体）不受泳道虚拟窗口截断
    expect(firstPage.nodes.some((n) => n.id === excNode.id)).toBe(true);
    expect(firstPage.nodes.some((n) => n.id === dtoNode.id)).toBe(true);
    expect(firstPage.laneMeta.function).toMatchObject({
      total: 40,
      filteredTotal: 40,
      start: 0,
      end: TRUNK_LANE_WINDOW_SIZE,
      hiddenAbove: 0,
      hiddenBelow: 40 - TRUNK_LANE_WINDOW_SIZE,
      virtualized: true,
    });

    // 滚动窗口后切换为下一批节点
    const scrolled = sliceTrunkSwimlanes({
      nodes: [...fnNodes, excNode, dtoNode],
      edges,
      mounts: [],
      focusId: excNode.id,
      laneOffsets: { function: 10 },
    });
    expect(scrolled.nodes.filter((n) => n.layer === 'function')[0]?.id).toBe('fn:10');
    expect(scrolled.laneMeta.function?.hiddenAbove).toBe(10);

    // 泳道内筛选快速定位
    const filtered = sliceTrunkSwimlanes({
      nodes: [...fnNodes, excNode, dtoNode],
      edges,
      mounts: [],
      focusId: excNode.id,
      laneQueries: { function: 'Order25' },
    });
    expect(filtered.nodes.filter((n) => n.layer === 'function').map((n) => n.id)).toEqual(['fn:25']);

    // 焦点节点在主干泳道中自动置顶
    const focused = sliceTrunkSwimlanes({
      nodes: [...fnNodes, excNode],
      edges,
      mounts: [],
      focusId: 'fn:35',
    });
    expect(focused.nodes.filter((n) => n.layer === 'function')[0]?.id).toBe('fn:35');
  });

  it('keeps virtualized swimlane nodes strictly inside lane bounds and converges bus edges beside function lane without overlapping foundation lane', () => {
    const fnNodes = Array.from({ length: 8 }, (_, i) => ({
      id: `fn:${i}`,
      label: `Order${i}Service`,
      layer: 'function',
      kind: 'unit' as const,
      methods: [{ id: `fn:${i}#run`, name: 'run', active: true }],
    }));
    const excNode = {
      id: 'sup:BusinessException',
      label: 'BusinessException',
      layer: 'support',
      kind: 'unit' as const,
    };
    const edges = fnNodes.map((n) => ({
      from: n.id,
      to: excNode.id,
      kind: 'code' as const,
    }));

    const laid = layoutCanvas(
      [...fnNodes, excNode],
      edges,
      'horizontal',
      [],
      {
        nodeMode: 'standard',
        virtualizedLayers: new Set(['function']),
      },
    );

    const fnLane = laid.lanes?.find((l) => l.layer === 'function');
    const foundLane = laid.lanes?.find((l) => l.layer === 'foundation');
    expect(fnLane).toBeDefined();
    expect(foundLane).toBeDefined();

    // 1. 虚拟泳道内所有节点必须严格落在泳道框内，顶部紧贴标题下方无多余空白，底部绝不溢出
    const laidFnNodes = laid.nodes.filter((n) => n.layer === 'function');
    const firstNode = laidFnNodes[0]!;
    const lastNode = laidFnNodes[laidFnNodes.length - 1]!;
    expect(firstNode.y - fnLane!.y).toBeLessThanOrEqual(32);
    expect(lastNode.y + lastNode.h).toBeLessThanOrEqual(fnLane!.y + fnLane!.h);

    // 2. 多个功能层节点连向 BusinessException 时走功能层右侧汇合总线，且不触碰基础层泳道
    const bus = routeTrunkToMountBus(laid.nodes, laid.edges, laid.lanes ?? [], 'horizontal');
    expect(bus.size).toBe(8);
    for (const route of bus.values()) {
      const xs = [...route.d.matchAll(/[ML]\s*(-?\d+(?:\.\d+)?)\s+(-?\d+(?:\.\d+)?)/g)].map((m) =>
        Number(m[1]),
      );
      // 干道 x 坐标（第二个点）必须位于功能层右侧与基础层左侧之间
      const busX = xs[1]!;
      expect(busX).toBeGreaterThan(fnLane!.x + fnLane!.w);
      expect(busX).toBeLessThan(foundLane!.x);
    }
  });
});
