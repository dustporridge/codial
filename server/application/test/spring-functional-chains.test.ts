import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { beforeAll, describe, expect, it } from 'vitest';
import {
  buildFunctionalChains,
  buildModuleOverview,
  type BuildFunctionalChainsInput,
} from '../src/analysis/graph/functionalChains.js';
import { CodialDatabase } from '../src/kernel/db/database.js';
import type { CodeUnit, MethodEdge } from '../src/kernel/ir/index.js';
import { scanWorkspace } from '../src/kernel/scan/index.js';
import { buildLinks } from '../src/kernel/scan/core/links.js';

const cancel = 'api:java:OrderService#cancelOrder';
const find = 'api:java:OrderService#canCancel';
const release = 'api:java:InventoryService#releaseStock';
const mod = {
  id: 'shop', projectId: 'api', members: [],
  chainIds: [cancel, find, release].map(chainId => ({ chainId, belong: 'primary' as const })),
};
const call = { fromChainId: cancel, toChainId: release, kind: 'call', label: '调用' };

describe('Spring 功能链路', () => {
  let facts: Awaited<ReturnType<typeof scanWorkspace>>;
  let input: BuildFunctionalChainsInput;
  beforeAll(async () => {
    facts = await scanWorkspace(fileURLToPath(new URL('./fixtures/spring-l2/', import.meta.url)), {
      version: 1, name: 'shop', databases: [], standards: [], modules: [], staleDays: 14,
      projects: [{ id: 'api', name: 'API', path: 'api', scan: { stacks: ['java'] } }],
    });
    input = { units: facts.units!, entries: facts.entries!, chains: facts.chains!,
      methodEdges: facts.methodEdges, links: buildLinks(facts.units!) };
  });

  it('合并 HTTP 与定时入口，保留接口实现内的私有步骤及其下游功能', () => {
    const fcs = buildFunctionalChains(input);
    expect(fcs.map(f => f.id).sort()).toEqual([cancel, find, release].sort());
    const order = fcs.find(f => f.id === cancel)!;
    expect(order.entries.map(e => e.id).sort()).toEqual([
      'api:http:POST /orders/{id}/cancel', 'api:java:ExpiryJob#schedule:run',
    ]);
    expect([...order.sourceChainIds].sort()).toEqual(order.entries.map(e => e.id).sort());
    expect(order.helperMethodIds).toEqual([
      'api:java:OrderService#checkOrderStatus', 'api:java:OrderService#release',
    ]);
    expect(order.calledChainIds).toEqual([release]);
    expect(fcs.find(f => f.id === release)?.entries).toHaveLength(2);
    expect(fcs.find(f => f.id === find)?.entries).toHaveLength(1);
    // 只有入口链的局部方法边时，也必须能还原私有方法之后的调用。
    expect(buildFunctionalChains({ ...input, methodEdges: [] })).toEqual(fcs);
  });

  it('按实际方法路径归属 Mapper 与表，不把同类的查询方法连到库存', () => {
    const overview = buildModuleOverview(mod, input);
    for (const id of [cancel, find, release]) {
      const fc = overview.functionalChains.find(f => f.id === id)!;
      expect(fc.foundations.map(u => u.label)).toEqual([id === release ? 'StockMapper' : 'OrderMapper']);
      expect(fc.tables).toEqual([id === release ? 'inventory' : 'orders']);
    }
    expect(overview.chainLinks.filter(l => l.kind === 'call')).toEqual([call]);
    expect(overview.chainLinks.filter(l => l.kind === 'shared-table')).toEqual([
      expect.objectContaining({ fromChainId: cancel, toChainId: find, label: 'orders' }),
    ]);
  });

  it('只沿当前入口的可信方法边展开，忽略文件级猜测和其他工程的方法', () => {
    const chain = input.chains.find(c => c.entryMethod?.name === 'find')!;
    const other = { ...input.units.find(u => u.id.endsWith(':InventoryService'))!,
      projectId: 'other', id: 'other:java:InventoryService' };
    const root = chain.entryMethod!.id;
    const edges: MethodEdge[] = [
      { from: root, to: release, via: 'fallback', confidence: 0.3 },
      { from: root, to: other.id + '#releaseStock', via: 'resolved', confidence: 0.9 },
      { from: cancel, to: release, via: 'resolved', confidence: 0.9 },
    ];
    for (const methodEdges of [edges, []]) {
      const fcs = buildFunctionalChains({ ...input, units: [...input.units, other],
        chains: [{ ...chain, methodEdges }], methodEdges });
      expect(fcs).toMatchObject([{ id: root, anchorKind: 'entry', foundations: [], tables: [] }]);
    }
  });

  it('同一 Service 混合职责时，按方法识别功能，折叠辅助方法并终止递归', () => {
    const chain = input.chains.find(c => c.entryMethod?.name === 'find')!;
    const service = 'api:java:Mixed';
    const mixed: CodeUnit = {
      id: service, stack: 'java', projectId: 'api', kind: 'service', file: 'Mixed.java', fqn: 'Mixed', belong: 'primary',
      role: { category: 'component', layer: 'foundation', roleSource: 'graph' },
      methodRoles: {
        run: { layer: 'function', state: 'resolved' },
        step: { layer: 'function', state: 'resolved' },
        cache: { layer: 'foundation', foundationKind: 'cache', state: 'resolved' },
        convert: { supportKind: 'util', state: 'resolved' },
      },
      methods: [{ name: 'step', visibility: 'protected', params: [] }],
    };
    const edge = (from: string, to: string): MethodEdge => ({
      from, to: service + '#' + to, via: 'resolved', confidence: 0.9,
    });
    const methodEdges = [edge(chain.entryMethod!.id, 'run'), edge(service + '#run', 'step'),
      edge(service + '#step', 'run'), edge(service + '#step', 'cache'), edge(service + '#run', 'convert')];
    const fcs = buildFunctionalChains({
      ...input, units: [...input.units, mixed], chains: [{ ...chain, methodEdges }], methodEdges,
    });
    expect(fcs).toMatchObject([{
      id: service + '#run', calledChainIds: [], helperMethodIds: [service + '#step'],
      foundations: [{ unitId: service, foundationKind: 'cache' }], tables: [],
    }]);
  });

  it('共享缓存不产生业务调用，两个功能互相调用时保留方向且不串用资源', () => {
    const cache: CodeUnit = {
      id: 'api:java:Cache', stack: 'java', projectId: 'api', kind: 'service', file: 'Cache.java',
      fqn: 'Cache', belong: 'primary', role: { category: 'component', layer: 'foundation', foundationKind: 'cache' },
    };
    const methodEdges: MethodEdge[] = [
      ...input.methodEdges!,
      ...[cancel, release, find].map(from => ({
        from, to: cache.id + '#get', via: 'resolved' as const, confidence: 0.9,
      })),
      { from: release, to: cancel, via: 'resolved', confidence: 0.9 },
    ];
    const overview = buildModuleOverview(mod, { ...input, units: [...input.units, cache], methodEdges });
    expect(overview.functionalChains).toHaveLength(3);
    expect(overview.chainLinks.filter(l => l.kind === 'call')).toEqual(expect.arrayContaining([
      call, { ...call, fromChainId: release, toChainId: cancel },
    ]));
    for (const fc of overview.functionalChains) {
      expect(fc.foundations.map(f => f.label).sort()).toEqual([
        'Cache', fc.id === release ? 'StockMapper' : 'OrderMapper',
      ]);
      if (fc.id === find) expect(fc.calledChainIds).toEqual([]);
    }
  });

  it('首次扫描无规划也保存调用，模块查询只返回范围内的边，重复扫描结果一致', () => {
    const dir = mkdtempSync(join(tmpdir(), 'codial-spring-'));
    const db = new CodialDatabase(dir);
    try {
      db.materializeAll(facts, input.links!);
      const initial = db.queryFunctionalChains('api');
      expect(initial.find(f => f.id === cancel)?.calledChainIds).toEqual([release]);
      expect(db.db.prepare("SELECT from_fchain, to_fchain FROM fchain_links WHERE kind='call'").all())
        .toEqual([{ from_fchain: cancel, to_fchain: release }]);
      db.materializeAll(facts, input.links!, { version: 1, modules: [
        mod, { ...mod, id: 'only-orders', chainIds: mod.chainIds.slice(0, 2) },
      ] });
      expect(db.queryFunctionalChains('api')).toEqual(initial);
      expect(db.queryModuleFchains(mod.id).links.filter(l => l.kind === 'call')).toEqual([call]);
      expect(db.queryModuleFchains('only-orders').links.some(l => l.kind === 'call')).toBe(false);
      expect(db.queryFchainUnitPreviews(cancel).map(u => u.unitId)).not.toContain('api:java:StockMapper');
    } finally {
      db.close();
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
