import { describe, expect, it } from 'vitest';
import {
  applyCanvasDisplayPreset,
  DEFAULT_CANVAS_DISPLAY_CONFIG,
} from '../src/components/canvasDisplay';
import {
  classifyMountSlots,
  groupCorridorColumns,
  layoutCanvas,
  partitionNodeMethods,
  resolveCanvasNodeLabels,
  resolveEffectiveNodeMode,
  routeIntraLaneEdges,
  routeMountGroupBus,
  routeTrunkToMountBus,
  shortUnitDisplayName,
  sliceTrunkSwimlanes,
  TRUNK_LANE_WINDOW_SIZE,
} from '../src/components/RelationCanvas';
import { choosePortSides } from '../src/components/libavoidRouting';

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

    // 2. 多个功能层节点连向 BusinessException 时走功能层右侧汇合总线，且不触碰基础层泳道、出入均保留最小延伸段
    const bus = routeTrunkToMountBus(laid.nodes, laid.edges, laid.lanes ?? [], 'horizontal');
    expect(bus.size).toBe(8);
    const excLaid = laid.nodes.find((n) => n.id === excNode.id)!;
    for (const route of bus.values()) {
      const pts = [...route.d.matchAll(/[ML]\s*(-?\d+(?:\.\d+)?)\s+(-?\d+(?:\.\d+)?)/g)].map((m) => ({
        x: Number(m[1]),
        y: Number(m[2]),
      }));
      // 干道 x 坐标（第二个点）必须位于功能层右侧与基础层左侧之间，且出线延伸段 >= 18px
      const busX = pts[1]!.x;
      expect(busX).toBeGreaterThan(fnLane!.x + fnLane!.w);
      expect(busX).toBeLessThan(foundLane!.x);
      expect(Math.abs(pts[1]!.x - pts[0]!.x)).toBeGreaterThanOrEqual(18);
      // 汇合水平线距离 BusinessException 边框至少保留 24px 垂直引入延伸段，不贴边重合
      const turnY = pts[pts.length - 2]!.y;
      expect(Math.abs(excLaid.y - turnY)).toBeGreaterThanOrEqual(24);
    }
  });

  it('routes mount nodes into 6 semantic positions without extra aux lane frames and reflows when trunk lanes are dragged', () => {
    const nodes = [
      { id: 'e1', label: 'OrderController', layer: 'entry', kind: 'unit' as const },
      { id: 'f1', label: 'OrderService', layer: 'function', kind: 'unit' as const },
      { id: 'b1', label: 'OrderMapper', layer: 'foundation', kind: 'unit' as const },
      { id: 'mLeft', label: 'AuthHeaderDTO', layer: 'data', kind: 'unit' as const },
      { id: 'mMidEf', label: 'CreateOrderReq', layer: 'data', kind: 'unit' as const },
      { id: 'mMidFb', label: 'OrderPO', layer: 'data', kind: 'unit' as const },
      { id: 'mRight', label: 'RedisConfig', layer: 'support', kind: 'unit' as const },
      { id: 'mBelow', label: 'OrderValidator', layer: 'support', kind: 'unit' as const },
      { id: 'mTop', label: 'BusinessException', layer: 'support', kind: 'unit' as const },
    ];
    const edges = [
      { from: 'e1', to: 'mLeft', kind: 'code' as const },
      { from: 'e1', to: 'mMidEf', kind: 'code' as const },
      { from: 'f1', to: 'mMidEf', kind: 'code' as const },
      { from: 'f1', to: 'mMidFb', kind: 'code' as const },
      { from: 'b1', to: 'mMidFb', kind: 'code' as const },
      { from: 'b1', to: 'mRight', kind: 'code' as const },
      { from: 'f1', to: 'mBelow', kind: 'code' as const },
      { from: 'e1', to: 'mTop', kind: 'code' as const },
      { from: 'f1', to: 'mTop', kind: 'code' as const },
      { from: 'b1', to: 'mTop', kind: 'code' as const },
    ];

    const slotMap = classifyMountSlots(nodes, edges, []);
    expect(slotMap.get('mLeft')).toBe('left-entry');
    expect(slotMap.get('mMidEf')).toBe('mid-ef');
    expect(slotMap.get('mMidFb')).toBe('mid-fb');
    expect(slotMap.get('mRight')).toBe('right-foundation');
    expect(slotMap.get('mBelow')).toBe('below-function');
    expect(slotMap.get('mTop')).toBe('top-global');

    const laid = layoutCanvas(nodes, edges, 'horizontal', []);
    // 只保留入口 / 功能 / 基础三条主干泳道，不额外生成附属泳道框
    expect(laid.lanes?.map((l) => l.layer)).toEqual(['entry', 'function', 'foundation']);
    const byId = new Map(laid.nodes.map((n) => [n.id, n]));
    const e1 = byId.get('e1')!;
    const f1 = byId.get('f1')!;
    const b1 = byId.get('b1')!;
    expect(byId.get('mLeft')!.x + byId.get('mLeft')!.w).toBeLessThan(e1.x);
    expect(byId.get('mMidEf')!.x).toBeGreaterThan(e1.x + e1.w);
    expect(byId.get('mMidEf')!.x + byId.get('mMidEf')!.w).toBeLessThan(f1.x);
    expect(byId.get('mMidFb')!.x).toBeGreaterThan(f1.x + f1.w);
    expect(byId.get('mMidFb')!.x + byId.get('mMidFb')!.w).toBeLessThan(b1.x);
    expect(byId.get('mRight')!.x).toBeGreaterThan(b1.x + b1.w);
    expect(byId.get('mBelow')!.y).toBeGreaterThan(f1.y + f1.h);
    expect(byId.get('mTop')!.y + byId.get('mTop')!.h).toBeLessThan(f1.y);

    // 拖动功能层泳道向右下方移动：功能附属节点、入口↔功能与功能↔基础中间节点同步重排
    const dragged = layoutCanvas(nodes, edges, 'horizontal', [], {
      laneDrags: { function: { dx: 120, dy: 80 } },
    });
    const dById = new Map(dragged.nodes.map((n) => [n.id, n]));
    expect(dById.get('f1')!.x).toBe(f1.x + 120);
    expect(dById.get('f1')!.y).toBe(f1.y + 80);
    expect(dById.get('mBelow')!.x).toBeGreaterThan(byId.get('mBelow')!.x);
    expect(dById.get('mBelow')!.y).toBeGreaterThan(byId.get('mBelow')!.y);
    expect(dById.get('mMidEf')!.x).toBeGreaterThan(byId.get('mMidEf')!.x);

    // 若把功能层往入口层方向猛拉，受最小宽度硬约束顶住，mMidEf 稳稳留在两泳道之间不被挤飞
    const squeezed = layoutCanvas(nodes, edges, 'horizontal', [], {
      laneDrags: { function: { dx: -500, dy: 0 } },
      activeDragLayer: 'function',
    });
    const sById = new Map(squeezed.nodes.map((n) => [n.id, n]));
    const sEntryLane = squeezed.lanes!.find((l) => l.layer === 'entry')!;
    const sFnLane = squeezed.lanes!.find((l) => l.layer === 'function')!;
    expect(sFnLane.x - (sEntryLane.x + sEntryLane.w)).toBeGreaterThanOrEqual(236 + 96);
    expect(sById.get('mMidEf')!.x).toBeGreaterThan(sEntryLane.x + sEntryLane.w);
    expect(sById.get('mMidEf')!.x + sById.get('mMidEf')!.w).toBeLessThan(sFnLane.x);
  });

  it('expands multi-hop corridor chains (3-col DTO-Converter-BO and 4-col DTO-Converter-BO-Convert2) with no column cap and enforces min gap', () => {
    const nodes = [
      { id: 'e1', label: 'OrderController', layer: 'entry', kind: 'unit' as const },
      { id: 'f1', label: 'OrderService', layer: 'function', kind: 'unit' as const },
      { id: 'b1', label: 'OrderMapper', layer: 'foundation', kind: 'unit' as const },
      { id: 'dto', label: 'OrderDTO', layer: 'data', kind: 'unit' as const },
      { id: 'conv1', label: 'OrderConverter', layer: 'support', kind: 'unit' as const },
      { id: 'bo', label: 'OrderBO', layer: 'data', kind: 'unit' as const },
      { id: 'conv2', label: 'OrderBoConverter', layer: 'support', kind: 'unit' as const },
    ];
    // 模拟真实 Java 静态分析方向：Converter 主动引用 DTO 与 BO
    const edges = [
      { from: 'e1', to: 'dto', kind: 'code' as const },
      { from: 'conv1', to: 'dto', kind: 'code' as const },
      { from: 'conv1', to: 'bo', kind: 'code' as const },
      { from: 'conv2', to: 'bo', kind: 'code' as const },
      { from: 'f1', to: 'conv2', kind: 'code' as const },
    ];

    const cols = groupCorridorColumns(['dto', 'conv1', 'bo', 'conv2'], 'entry', 'function', nodes, edges, []);
    expect(cols).toEqual([['dto'], ['conv1'], ['bo'], ['conv2']]);

    const laid = layoutCanvas(nodes, edges, 'horizontal', []);
    const byId = new Map(laid.nodes.map((n) => [n.id, n]));
    const e1 = byId.get('e1')!;
    const dto = byId.get('dto')!;
    const conv1 = byId.get('conv1')!;
    const bo = byId.get('bo')!;
    const conv2 = byId.get('conv2')!;
    const f1 = byId.get('f1')!;

    // 4 层转换链从左到右完整展开，不截断
    expect(e1.x + e1.w).toBeLessThan(dto.x);
    expect(dto.x + dto.w).toBeLessThan(conv1.x);
    expect(conv1.x + conv1.w).toBeLessThan(bo.x);
    expect(bo.x + bo.w).toBeLessThan(conv2.x);
    expect(conv2.x + conv2.w).toBeLessThan(f1.x);

    // 拖动功能层向左极限靠近入口层时，受 4 列最小宽度硬约束保护，4 个节点全部不重叠且留在中间
    const clamped = layoutCanvas(nodes, edges, 'horizontal', [], {
      laneDrags: { function: { dx: -2000, dy: 0 } },
      activeDragLayer: 'function',
    });
    const cById = new Map(clamped.nodes.map((n) => [n.id, n]));
    const cEntryLane = clamped.lanes!.find((l) => l.layer === 'entry')!;
    const cFnLane = clamped.lanes!.find((l) => l.layer === 'function')!;
    expect(cFnLane.x - (cEntryLane.x + cEntryLane.w)).toBeGreaterThanOrEqual(4 * 236 + 3 * 36 + 2 * 48);
    expect(cById.get('dto')!.x).toBeGreaterThan(cEntryLane.x + cEntryLane.w);
    expect(cById.get('conv2')!.x + cById.get('conv2')!.w).toBeLessThan(cFnLane.x);
  });

  it('enforces 3-tier scoped routing: intra-lane edges stay inside lane inner channel, horizontal neighbors direct-link, and blocked vertical exits flank', () => {
    const nodes = [
      { id: 'f1', label: 'OrderService', layer: 'function', kind: 'unit' as const },
      { id: 'f2', label: 'MiddleService', layer: 'function', kind: 'unit' as const },
      { id: 'f3', label: 'AuditService', layer: 'function', kind: 'unit' as const },
    ];
    const edges = [{ from: 'f1', to: 'f3', kind: 'code' as const }];
    const laid = layoutCanvas(nodes, edges, 'horizontal', []);
    const fnLane = laid.lanes!.find((l) => l.layer === 'function')!;
    const f1 = laid.nodes.find((n) => n.id === 'f1')!;

    // L1: 同泳道内部边严格落在泳道左内侧通道（lane.x < channelX < node.x），既不出泳道也不穿过 f2
    const intra = routeIntraLaneEdges(laid.nodes, laid.edges, laid.lanes ?? [], 'horizontal');
    expect(intra.size).toBe(1);
    const route = [...intra.values()][0]!;
    const xs = [...route.d.matchAll(/[ML]\s*(-?\d+(?:\.\d+)?)\s+(-?\d+(?:\.\d+)?)/g)].map((m) =>
      Number(m[1]),
    );
    const channelX = xs[1]!;
    expect(channelX).toBeGreaterThan(fnLane.x);
    expect(channelX).toBeLessThan(f1.x);
    // 泳道内部连线的伸出与接收箭头延伸段均 >= 22px
    expect(f1.x - channelX).toBeGreaterThanOrEqual(22);

    // 水平分离 + 垂直错位 20px 的跨列节点应直接走 EAST -> WEST，不再被拐去 SOUTH -> NORTH
    const ctrl = { id: 'c', x: 40, y: 100, w: 276, h: 44, layer: 'entry' };
    const dto = { id: 'd', x: 388, y: 164, w: 236, h: 40, layer: 'data' };
    expect(choosePortSides(ctrl, dto, [ctrl, dto], 'horizontal')).toEqual({
      aSide: 'EAST',
      bSide: 'WEST',
    });

    // 同列上方节点连向正下方挂载节点，中间有兄弟节点阻挡时自动从侧翼出线（不竖穿兄弟节点）
    const topFn = { id: 'tf1', x: 400, y: 40, w: 276, h: 44, layer: 'function' };
    const midFn = { id: 'tf2', x: 400, y: 120, w: 276, h: 44, layer: 'function' };
    const supBelow = { id: 'sup', x: 420, y: 260, w: 236, h: 40, layer: 'support' };
    const sides = choosePortSides(topFn, supBelow, [topFn, midFn, supBelow], 'horizontal');
    expect(['EAST', 'WEST']).toContain(sides.aSide);
    expect(sides.bSide).toBe('NORTH');

    // 右侧挂载目标（如 BusinessException 位于功能层右侧走廊）：多个功能层节点在功能层旁聚合为 1 根单线直达目标
    const rightBusNodes = [
      { id: 'fnA', label: 'OrderService', layer: 'function', kind: 'unit' as const },
      { id: 'fnB', label: 'PayService', layer: 'function', kind: 'unit' as const },
      { id: 'fnC', label: 'StockService', layer: 'function', kind: 'unit' as const },
      { id: 'b1', label: 'OrderMapper', layer: 'foundation', kind: 'unit' as const },
      { id: 'exc', label: 'BusinessException', layer: 'support', kind: 'unit' as const },
    ];
    const rightBusEdges = [
      { from: 'fnA', to: 'exc', kind: 'code' as const },
      { from: 'fnB', to: 'exc', kind: 'code' as const },
      { from: 'fnC', to: 'exc', kind: 'code' as const },
      { from: 'b1', to: 'exc', kind: 'code' as const },
    ];
    const rightLaid = layoutCanvas(rightBusNodes, rightBusEdges, 'horizontal', []);
    const rBus = routeTrunkToMountBus(rightLaid.nodes, rightLaid.edges, rightLaid.lanes ?? [], 'horizontal');
    expect(rBus.size).toBe(3);
    const busXs = new Set<number>();
    const tipYs = new Set<number>();
    for (const r of rBus.values()) {
      const pts = [...r.d.matchAll(/[ML]\s*(-?\d+(?:\.\d+)?)\s+(-?\d+(?:\.\d+)?)/g)].map((m) => ({
        x: Number(m[1]),
        y: Number(m[2]),
      }));
      busXs.add(pts[1]!.x);
      tipYs.add(Math.round(r.tip.y));
    }
    // 三条线共享同一条功能层旁垂直聚合线 busX，并以同一根单线汇入同一个箭头
    expect(busXs.size).toBe(1);
    expect(tipYs.size).toBe(1);

    // 多个未分类（unclassified）节点横排在上方连向 BusinessException：在紧贴未分类行处先聚合为 1 根单线再进入单一箭头
    const uncNodes = [
      { id: 'u1', label: 'UncA', layer: 'unclassified', kind: 'unit' as const, x: 40, y: 40, w: 236, h: 40 },
      { id: 'u2', label: 'UncB', layer: 'unclassified', kind: 'unit' as const, x: 324, y: 40, w: 236, h: 40 },
      { id: 'u3', label: 'UncC', layer: 'unclassified', kind: 'unit' as const, x: 608, y: 40, w: 236, h: 40 },
      { id: 'exc', label: 'BusinessException', layer: 'support', kind: 'unit' as const, x: 324, y: 200, w: 236, h: 40 },
    ];
    const uncEdges = [
      { from: 'u1', to: 'exc', kind: 'code' as const },
      { from: 'u2', to: 'exc', kind: 'code' as const },
      { from: 'u3', to: 'exc', kind: 'code' as const },
    ];
    const mBus = routeMountGroupBus(uncNodes, uncEdges, 'horizontal', new Set());
    expect(mBus.size).toBe(3);
    const trunkYs = new Set<number>();
    const tipXs = new Set<number>();
    for (const r of mBus.values()) {
      const pts = [...r.d.matchAll(/[ML]\s*(-?\d+(?:\.\d+)?)\s+(-?\d+(?:\.\d+)?)/g)].map((m) => ({
        x: Number(m[1]),
        y: Number(m[2]),
      }));
      // 折线在 trunkY 处汇合（正对目标的直连线简化为 2 点直线）
      if (pts.length >= 3) trunkYs.add(pts[1]!.y);
      tipXs.add(Math.round(r.tip.x));
    }
    expect(trunkYs.size).toBe(1);
    expect(tipXs.size).toBe(1);
  });
});
