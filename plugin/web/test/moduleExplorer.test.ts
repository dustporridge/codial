import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { ModuleExplorer } from '../src/components/ModuleExplorer';
import { buildCatalog, matchGroups, newOptions, pageKey } from '../src/components/moduleCatalog';
import type { ProjectModule } from '../src/components/projectModules';
import { layoutFunctionalChains } from '../src/components/ModuleOverviewPanel';
import type { Entry, FunctionalChain, FchainPreviewRow } from '../src/api/types';

function chain(id: string, fields: Partial<FunctionalChain> = {}): FunctionalChain {
  return { id, label: id, anchorUnitId: id.split('#')[0], anchorMethod: id.split('#')[1],
    projectId: 'app', anchorFile: 'OrderServiceImpl.java', stack: 'java', anchorKind: 'function',
    entries: [], tables: [], sourceChainIds: [], foundations: [], dataUnits: [], supportUnits: [], ...fields };
}
function moduleOf(key: string, chains: FunctionalChain[]): ProjectModule {
  return { key, projectId: 'app', chains, domain: { id: key, name: key, members: [], status: 'automatic' } };
}
const order = chain('Order#cancel', { calledChainIds: ['Stock#release'], tables: ['orders'],
  entries: [{ id: 'endpoint', ownerUnitId: 'Controller', label: '取消', method: 'POST', path: '/orders/cancel' }],
  helperMethodIds: ['Order#check'], foundations: [{ unitId: 'dao', label: 'DAO', file: 'OrderDao.java' }] });
const stock = chain('Stock#release', { tables: ['orders'], anchorFile: 'StockService.java' });
const entries = new Map<string, Entry>([['endpoint', {
  id: 'endpoint', projectId: 'app', label: '取消', kind: 'http', stack: 'java',
  handler: 'cancel', directUnitIds: [], meta: { summary: '取消订单', businessTag: '订单操作' },
}]]);

it('强调用与共享表分开，入口、方法、辅助步骤、资源都能回到唯一主归属', () => {
  const ref = moduleOf('引用', [order]);
  ref.domain!.chainIds = [{ chainId: order.id, belong: 'secondary' }];
  const catalog = buildCatalog([ref, moduleOf('库存', [stock]), moduleOf('订单', [order]),
    { key: 'pending', projectId: 'app', chains: [chain('unknown')] }], entries, null);
  expect([catalog.total, catalog.pending]).toEqual([3, 1]);
  expect([...catalog.byKey.get('订单')!.dependencies]).toEqual(['库存']);
  expect(catalog.byKey.get('库存')!.dependencies.size).toBe(0);
  const calls = catalog.connections.filter(c => c.calls.length);
  expect(calls).toHaveLength(1);
  expect(calls[0].calls[0]).toMatchObject({ source: { name: '取消订单', group: '订单操作' },
    target: { chain: { id: stock.id }, group: 'Stock' } });
  expect(catalog.connections.find(c => c.tables.length)?.tables).toEqual(['orders']);
  for (const id of ['entry:endpoint', 'Controller#cancel', 'Order#check', order.id, 'Order', 'dao']) {
    expect(catalog.related.get(id)?.map(r => r.item.title)).toEqual(['订单']);
  }
  expect(catalog.related.get('table:orders')).toHaveLength(2);
});

it('Vue 路由标题归组，确认过的名称只影响展示，搜索保留原方法和请求', () => {
  const fc = chain('Page#handleSave', { stack: 'vue', anchorFile: 'views/Page.vue',
    requests: [{ method: 'POST', path: '/save' }], entries: [{ id: 'route', label: '/page' }] });
  const m = moduleOf('客户', [fc]);
  const route = new Map<string, Entry>([['route', { ...entries.get('endpoint')!, id: 'route',
    stack: 'vue', kind: 'frontend-route', meta: { title: '客户资料' } }]]);
  expect(buildCatalog([m], route, null).items[0].features[0]).toMatchObject({ name: '保存', group: '客户资料' });
  m.domain!.chainIds = [{ chainId: fc.id, belong: 'primary', name: '保存联系人', group: '联系人' }];
  const view = buildCatalog([m], route, null).items[0];
  for (const q of ['post /save', 'handlesave', '保存联系人']) {
    expect(matchGroups(view, q).get('联系人')?.[0].name).toBe('保存联系人');
  }
  expect(fc.label).toBe('Page#handleSave');
});

it('Vue 的页面与交互分布在不同列，交互不重叠，也不形成模块调用', () => {
  const rows: FchainPreviewRow[] = Array.from({ length: 14 }, (_, i) => ({
    id: 'page' + i, stack: 'vue', anchorUnit: 'Page', anchorMethod: i ? 'task' + i : null,
    label: 'task' + i, projectId: 'app', anchorKind: 'function', anchorFile: 'Page.vue',
    tableCount: 0, dataCount: 0, entryCount: 1, supportCount: 0, foundationCount: 0,
  }));
  const layout = layoutFunctionalChains(rows, rows.slice(1).map(row => ({
    fromChainId: 'page0', toChainId: row.id, kind: 'interaction',
  })));
  expect(layout.nodes.length).toBe(rows.length);
  expect(new Set(layout.nodes.map(n => n.x)).size).toBe(3);
  for (const a of layout.nodes) {
    expect(a.y + a.h).toBeLessThanOrEqual(layout.h);
    expect(layout.nodes.some(b => a !== b && Math.abs(a.x - b.x) < a.w && Math.abs(a.y - b.y) < a.h)).toBe(false);
  }
});

it('业务模块总览与详情统一渲染在同一画布，导航状态按工程和视图隔离', () => {
  const catalog = buildCatalog([moduleOf('订单', [order, ...Array.from({ length: 12 }, (_, i) =>
    chain('Order#task' + i, { entries: order.entries }))])], entries, null);
  const options = newOptions();
  const overviewHtml = renderToStaticMarkup(createElement(ModuleExplorer, {
    project: 'app', catalog, memory: { options }, go: () => {},
  }));
  expect(overviewHtml).toContain('rc-wrap');
  expect(overviewHtml).toContain('13 项功能');
  expect(overviewHtml).toContain('展开 ▾');

  const detailHtml = renderToStaticMarkup(createElement(ModuleExplorer, {
    project: 'app', catalog, current: catalog.items[0], memory: { options }, go: () => {},
  }));
  expect(detailHtml).toContain('umc-chain');
  expect(detailHtml).toContain('收起 ▴');

  expect(pageKey({ kind: 'overview', projectId: 'a' })).not.toBe(pageKey({ kind: 'overview', projectId: 'b' }));
  expect(pageKey({ kind: 'chain', projectId: 'a', center: 'unit' })).not.toBe(
    pageKey({ kind: 'code', projectId: 'a', center: 'unit' }));
});
