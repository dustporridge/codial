import { expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { createElement } from 'react';
import { ModuleBoard, ModuleReview } from '../src/components/ModuleBoard';
import { addPin, boardEdges, readPins } from '../src/components/boardLayout';
import type { ProjectModule } from '../src/components/projectModules';
import type { DomainIndex } from '../src/api/types';

function item(id: string): ProjectModule {
  return { projectId: id, key: id, domain: { id: 'orders', name: '订单', projectId: id,
    status: 'automatic', members: [] },
    chains: [{ id, projectId: id, stack: id === 'web' ? 'vue' : 'java', label: '取消',
      anchorKind: 'function', anchorFile: id, anchorUnitId: id, entries: [], foundations: [],
      supportUnits: [], tables: [], sourceChainIds: [], dataUnits: [] }] };
}
const web = item('web'), api = item('api');
const index: DomainIndex = { version: 1, domains: [web.domain!, api.domain!],
  contracts: [{ fromChainId: 'web', toChainId: 'api', method: 'POST', path: '/orders', ambiguous: false }],
  changes: [{ projectId: 'api', chainId: 'api', detail: '新增功能' }] };

it('跨工程同名模块分别保存，重复添加去重，错误的浏览器记录不影响打开', () => {
  const pins = addPin(addPin([], web), api);
  expect(addPin(pins, web)).toBe(pins);
  expect(readPins(JSON.stringify([...pins, ...pins, {}]))).toEqual(pins);
  expect(readPins('bad json')).toEqual([]);
  expect(pins).toHaveLength(2);
  expect(pins[0].x).not.toBe(pins[1].x);
});

it('只连接画布内两端，保留多目标歧义，未改变工程归属', () => {
  expect(boardEdges([web], index)).toEqual([]);
  expect(boardEdges([web, api], index)).toMatchObject([{ label: 'POST /orders', source: 'web', target: 'api' }]);
  expect(boardEdges([web, api], { ...index, contracts: [{ ...index.contracts![0], ambiguous: true }] })[0].ambiguous).toBe(true);
  expect(web.domain?.projectId).toBe('web');
});

it('工作台可显示加入的模块和重扫复核记录', () => {
  const props = { items: [web, api], index, open: () => {} };
  expect(renderToStaticMarkup(createElement(ModuleBoard, { ...props, workspace: 'shop', start: web }))).toContain('取消');
  expect(renderToStaticMarkup(createElement(ModuleReview, {
    ...props, apply: async () => {}, discard: async () => {},
  }))).toContain('新增功能');
});

it('复核按工程展示覆盖率和可筛选的未归类原因', () => {
  const quality = [{ projectId: 'api', total: 4, moduleCount: 2, automatic: 2, confirmed: 1,
    unassigned: 1, reasons: [{ reason: '多个业务候选冲突', count: 1 }] }];
  const html = renderToStaticMarkup(createElement(ModuleReview, {
    items: [web, api], index: { ...index, quality }, open: () => {},
    apply: async () => {}, discard: async () => {},
  }));
  expect(html).toContain('api 归属统计');
  expect(html).toContain('75.0%');
  expect(html).toContain('多个业务候选冲突 · 1');
});
