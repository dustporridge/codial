import { describe, expect, it } from 'vitest';
import type { FunctionalChain } from '../src/api/types';
import {
  condenseFunctionalChain,
  layoutUnifiedModules,
  resolveVisibleUnifiedEdges,
  type UnifiedModuleNode,
  type UnifiedRawEdge,
} from '@/features/canvas/layout/unifiedCanvasLayout';

function makeChain(id: string, overrides: Partial<FunctionalChain> = {}): FunctionalChain {
  return {
    id,
    label: id,
    projectId: 'backend',
    stack: 'java',
    anchorKind: 'function',
    anchorUnitId: 'backend:java:OrderService',
    anchorMethod: 'cancelOrder',
    anchorFile: 'OrderService.java',
    entries: [
      { id: 'e1', label: 'POST /orders/cancel', ownerUnitId: 'backend:java:OrderController', method: 'POST', path: '/orders/cancel' },
      { id: 'e2', label: 'Tool cancel', ownerUnitId: 'backend:java:AgentTool' },
    ],
    foundations: [
      { unitId: 'backend:java:OrderMapper', label: 'OrderMapper', file: 'OrderMapper.java' },
      { unitId: 'backend:java:StockMapper', label: 'StockMapper', file: 'StockMapper.java' },
    ],
    dataUnits: [{ unitId: 'backend:java:OrderDTO', label: 'OrderDTO', file: 'OrderDTO.java' }],
    supportUnits: [{ unitId: 'backend:java:OrderValidator', label: 'OrderValidator', file: 'OrderValidator.java' }],
    tables: ['orders'],
    sourceChainIds: [],
    ...overrides,
  };
}

describe('P21-P23 统一三层画布布局与连线转换', () => {
  it('L2 浓缩节点提取 Spring 与 Vue 3 三层摘要及 +N 计数', () => {
    const javaNode = condenseFunctionalChain(makeChain('c1'), 'orders');
    expect(javaNode.entryText).toBe('OrderController');
    expect(javaNode.entryExtra).toBe(1);
    expect(javaNode.functionText).toBe('OrderService.cancelOrder');
    expect(javaNode.foundationText).toBe('OrderMapper');
    expect(javaNode.foundationExtra).toBe(1);

    const vueNode = condenseFunctionalChain(
      makeChain('c2', {
        projectId: 'frontend',
        stack: 'vue',
        anchorUnitId: 'frontend:vue:OrderList.vue',
        anchorMethod: 'handleCancel',
        entries: [{ id: 'r1', label: '/orders', path: '/orders' }],
        foundations: [{ unitId: 'frontend:vue:orderApi.ts', label: 'orderApi.ts', file: 'orderApi.ts' }],
      }),
      'orders-web',
    );
    expect(vueNode.entryText).toBe('/orders');
    expect(vueNode.entryExtra).toBe(0);
    expect(vueNode.functionText).toBe('OrderList.vue.handleCancel');
    expect(vueNode.foundationText).toBe('orderApi.ts');
  });

  it('无依赖模块自动网格排列且互不重叠', () => {
    const mods: UnifiedModuleNode[] = ['m1', 'm2', 'm3', 'm4'].map((id) => ({
      id,
      key: id,
      title: id,
      projectId: 'backend',
      chains: [condenseFunctionalChain(makeChain(`${id}:c1`), id)],
    }));

    const laid = layoutUnifiedModules(mods, [], new Set());
    expect(laid.modules).toHaveLength(4);
    const xs = new Set(laid.modules.map((m) => m.x));
    const ys = new Set(laid.modules.map((m) => m.y));
    expect(xs.size).toBe(3);
    expect(ys.size).toBe(2);
  });

  it('P23 模块展开与收起动态转换连线端点（模块→模块 / 链路→模块 / 链路→链路）', () => {
    const cOrder = condenseFunctionalChain(makeChain('order:cancel'), 'order');
    const cStock = condenseFunctionalChain(makeChain('stock:release'), 'stock');
    const mods: UnifiedModuleNode[] = [
      { id: 'order', key: 'order', title: '订单管理', projectId: 'backend', chains: [cOrder] },
      { id: 'stock', key: 'stock', title: '库存管理', projectId: 'backend', chains: [cStock] },
    ];
    const rawEdges: UnifiedRawEdge[] = [
      {
        id: 'e1',
        fromModuleId: 'order',
        toModuleId: 'stock',
        fromChainId: 'order:cancel',
        toChainId: 'stock:release',
        kind: 'call',
        label: '取消订单 → 释放库存',
      },
    ];

    // 1. 两个模块均收起 → 模块 → 模块
    const bothCollapsed = new Set<string>();
    const l1 = layoutUnifiedModules(mods, rawEdges, bothCollapsed);
    const e1 = resolveVisibleUnifiedEdges(mods, rawEdges, bothCollapsed, l1.boxesById);
    expect(e1).toHaveLength(1);
    expect(e1[0]).toMatchObject({ fromId: 'order', toId: 'stock' });

    // 2. 订单模块展开 → 取消订单 → 库存模块
    const orderExpanded = new Set<string>(['order']);
    const l2 = layoutUnifiedModules(mods, rawEdges, orderExpanded);
    const e2 = resolveVisibleUnifiedEdges(mods, rawEdges, orderExpanded, l2.boxesById);
    expect(e2).toHaveLength(1);
    expect(e2[0]).toMatchObject({ fromId: 'order:cancel', toId: 'stock' });

    // 3. 两个模块均展开 → 取消订单 → 释放库存
    const bothExpanded = new Set<string>(['order', 'stock']);
    const l3 = layoutUnifiedModules(mods, rawEdges, bothExpanded);
    const e3 = resolveVisibleUnifiedEdges(mods, rawEdges, bothExpanded, l3.boxesById);
    expect(e3).toHaveLength(1);
    expect(e3[0]).toMatchObject({ fromId: 'order:cancel', toId: 'stock:release' });
  });
});
