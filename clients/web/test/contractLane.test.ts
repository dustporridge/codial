import { it, expect } from 'vitest';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import type { CodeUnit } from '@/api/types';
import { buildProjectTree } from '@/domain/projectTree';
import { ProjectBranch } from '@/features/workbench/ProjectTreeSidebar';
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
it('widens only the core lane and keeps unrelated implementations on the right', () => {
  const plain = layoutCanvas([impl], [], 'horizontal');
  const graph = layoutCanvas([contract, impl, node('B'), node('repo', 'foundation')], edges, 'horizontal');
  const core = graph.lanes!.find(l => l.layer === 'function')!;
  const old = plain.lanes!.find(l => l.layer === 'function')!;
  expect(old.contractSplit).toBeUndefined();
  expect(core.w).toBeGreaterThan(old.w);
  const byId = (id: string) => graph.nodes.find(n => n.id === id)!;
  expect(byId('I').x + byId('I').w).toBeLessThan(byId('A').x);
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
