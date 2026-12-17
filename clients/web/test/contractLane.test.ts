import { it, expect } from 'vitest';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import type { CodeUnit } from '@/api/types';
import { buildProjectTree } from '@/domain/projectTree';
import { ProjectBranch } from '@/features/workbench/ProjectTreeSidebar';
import { RelationCanvas } from '@/features/canvas/RelationCanvas';
import { layoutCanvas } from '@/features/canvas/layout/relationLayout';
import { sliceTrunkSwimlanes } from '@/features/canvas/layout/swimlaneWindow';

function tree(impls: string[]) {
  const units = ['KlineService', ...impls, 'Standalone'].map(id => ({
    id, symbol: id, projectId: 'app', stack: 'java', kind: 'service',
    fqn: 'test.' + id, file: id + '.java', belong: 'primary',
    role: { category: 'component', layer: 'function', roleSource: 'fact' },
    methods: [{ name: 'list', params: [] }],
    signals: id === 'KlineService' ? { interface: true }
      : impls.includes(id) ? { serviceContracts: [{ unitId: 'KlineService', methods: { list: 'list' } }] } : {},
  })) as CodeUnit[];
  const tree = buildProjectTree({ projectId: 'app', units, entries: [] });
  const groups = tree.categories.find(c => c.category === 'function')!.groups;
  expect(groups.map(g => g.label)).toEqual(['KlineService', 'Standalone']);
  expect(groups[0]!.children.map(g => g.label)).toEqual(impls);
  return renderToStaticMarkup(createElement(ProjectBranch, {
    project: { id: 'app', name: 'app', stacks: ['java'], unitCount: units.length, tree },
    modules: [], open: new Set(['app', 'app:base', 'app:cat:function', 'unit:KlineService']),
    activeModuleKey: null, selected: null, revealed: null, overviewActive: false,
    toggle() {}, onModule() {}, onOverview() {}, onSelect() {},
  }));
}

it('compresses one implementation and keeps its method identity', () => {
  const html = tree(['KlineServiceImpl']);
  expect(html).toContain('data-node-id="KlineServiceImpl#list"');
  expect(html).not.toContain('data-node-id="KlineService#list"');
  expect(html).toContain('cb-contract-link');
  expect(html).toContain('«interface»');
});
it('keeps multiple implementations as separate collapsible groups', () => {
  const html = tree(['FastImpl', 'SlowImpl']);
  expect(html).toContain('FastImpl');
  expect(html).toContain('SlowImpl');
  expect(html).not.toContain('data-node-id="FastImpl#list"');
});

const node = (id: string, layer = 'function', unitKind = 'service') =>
  ({ id, layer, label: id, kind: 'unit' as const, unitKind });
const contract = node('I', 'function', 'contract');
const impl = node('A');
const edges = [{ from: 'A', to: 'I', kind: 'implements' as const }];
it('puts an interface outside the core lane and keeps the original lane width', () => {
  const plain = layoutCanvas([impl], [], 'horizontal');
  const graph = layoutCanvas([contract, impl, node('B'), node('repo', 'foundation')], edges, 'horizontal');
  const core = graph.lanes!.find(l => l.layer === 'function')!;
  const old = plain.lanes!.find(l => l.layer === 'function')!;
  expect(core.w).toBe(old.w);
  const byId = (id: string) => graph.nodes.find(n => n.id === id)!;
  expect(byId('I').x + byId('I').w).toBeLessThan(core.x);
  expect(byId('B').x).toBe(byId('A').x);
  expect(byId('repo').x).toBeGreaterThan(core.x + core.w);
  expect(graph.edges).toContainEqual(edges[0]);
});
it('shows the matching contract when scrolling an implementation window', () => {
  const sliced = sliceTrunkSwimlanes({
    nodes: [contract, node('B'), impl], edges, mounts: [], windowSize: 1, laneOffsets: { function: 1 },
  });
  expect(sliced.nodes.map(n => n.id).sort()).toEqual(['A', 'I']);
  expect(sliced.edges).toEqual(edges);
});

it.each(['entry', 'function', 'foundation'])('places local contracts before the %s lane only', layer => {
  const graph = layoutCanvas([node('I', layer, 'contract'), node('A', layer),
    node('proxy', 'foundation', 'contract')], edges, 'horizontal');
  const lane = graph.lanes!.find(l => l.layer === layer)!;
  const proxyLane = graph.lanes!.find(l => l.layer === 'foundation')!;
  const iface = graph.nodes.find(n => n.id === 'I')!;
  const proxy = graph.nodes.find(n => n.id === 'proxy')!;
  expect(iface.x + iface.w).toBeLessThan(lane.x);
  expect(proxy.x).toBeGreaterThanOrEqual(proxyLane.x);
  expect(proxy.x + proxy.w).toBeLessThanOrEqual(proxyLane.x + proxyLane.w);
  expect(graph.lanes!.every(l => l.x + l.w <= iface.x || l.x >= iface.x + iface.w)).toBe(true);
});
it('does not put two interfaces on top of a shared implementation or DTO', () => {
  const graph = layoutCanvas([node('entry', 'entry'), node('dto', 'data'), contract,
    node('J', 'function', 'contract'), impl], [...edges,
    { from: 'A', to: 'J', kind: 'implements' },
    { from: 'entry', to: 'dto', kind: 'data' }, { from: 'dto', to: 'A', kind: 'data' },
  ], 'horizontal');
  for (const a of graph.nodes) for (const b of graph.nodes) {
    if (a.id === b.id) continue;
    expect(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y).toBe(true);
  }
});
it('places interfaces above their owners in vertical layout', () => {
  const graph = layoutCanvas([contract, impl], edges, 'vertical');
  const card = graph.nodes.find(n => n.id === 'I')!;
  expect(card.y + card.h).toBeLessThan(graph.lanes!.find(l => l.layer === 'function')!.y);
});

it('renders UML stereotypes on both a local contract and a standalone mapper', () => {
  const html = renderToStaticMarkup(createElement(RelationCanvas, {
    nodes: [contract, impl, node('StockMapper', 'foundation', 'contract')],
    edges, direction: 'horizontal', onDirectionChange() {},
  }));
  expect(html.match(/«interface»/g)).toHaveLength(2);
  expect(html).not.toContain('rc-contract-divider');
});

it('groups a shared declaration under each implementation role', () => {
  const units = ['Port', 'Store', 'Service'].map((id, i) => ({
    id, symbol: id, projectId: 'app', stack: 'java', kind: 'service',
    fqn: 'test.' + id, file: id + '.java', belong: 'primary',
    role: { category: 'component', layer: i === 1 ? 'foundation' : 'function', roleSource: 'fact' },
    methods: [{ name: 'save', params: [] }],
    signals: i === 0 ? { interface: true } : { serviceContracts: [{ unitId: 'Port', methods: { save: 'save' } }] },
  })) as CodeUnit[];
  const tree = buildProjectTree({ projectId: 'app', units, entries: [] });
  for (const [layer, name] of [['function', 'Service'], ['foundation', 'Store']]) {
    const groups = tree.categories.find(c => c.category === layer)!.groups;
    expect(groups.map(g => g.label)).toEqual(['Port']);
    expect(groups[0]!.children.map(g => g.label)).toEqual([name]);
  }
});
