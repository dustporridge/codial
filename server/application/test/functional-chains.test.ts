import { describe, expect, it } from 'vitest';
import {
  buildFunctionalChains,
  buildModuleOverview,
  type Chain,
  type CodeUnit,
  type Entry,
  type MethodEdge,
} from '../src/index.js';
import type { Link } from '../src/kernel/ir/link.js';
import type { PlanModule } from '../src/analysis/planning/plan.js';

function makeUnit(partial: Partial<CodeUnit> & Pick<CodeUnit, 'id' | 'fqn' | 'file' | 'kind' | 'role'>): CodeUnit {
  return {
    projectId: 'backend',
    stack: 'java',
    methods: [],
    fields: [],
    deps: [],
    refs: [],
    ...partial,
  };
}

describe('FunctionalChain & ModuleOverview（以功能层方法为核心的链路归纳）', () => {
  it('多个入口调用同一 Service 方法时合并为一条功能链路，并汇聚入口、基础、数据体、支撑与表', () => {
    const units: CodeUnit[] = [
      makeUnit({
        id: 'backend:java:KlineController',
        fqn: 'com.app.KlineController',
        file: 'controller/KlineController.java',
        kind: 'controller',
        role: { category: 'component', layer: 'entry', roleSource: 'fact' },
      }),
      makeUnit({
        id: 'backend:java:AgentToolController',
        fqn: 'com.app.AgentToolController',
        file: 'controller/AgentToolController.java',
        kind: 'controller',
        role: { category: 'component', layer: 'entry', roleSource: 'fact' },
      }),
      makeUnit({
        id: 'backend:java:KlineService',
        fqn: 'com.app.KlineService',
        file: 'service/KlineService.java',
        kind: 'service',
        role: { category: 'component', layer: 'function', roleSource: 'fact' },
      }),
      makeUnit({
        id: 'backend:java:TechKlineMapper',
        fqn: 'com.app.TechKlineMapper',
        file: 'mapper/TechKlineMapper.java',
        kind: 'repository',
        role: { category: 'component', layer: 'foundation', foundationKind: 'storage', roleSource: 'fact' },
      }),
      makeUnit({
        id: 'backend:java:KlineVO',
        fqn: 'com.app.KlineVO',
        file: 'vo/KlineVO.java',
        kind: 'dto',
        role: { category: 'data', roleSource: 'structure' },
      }),
      makeUnit({
        id: 'backend:java:AdjMode',
        fqn: 'com.app.AdjMode',
        file: 'enums/AdjMode.java',
        kind: 'support',
        role: { category: 'support', supportKind: 'utility', roleSource: 'agent' },
      }),
      makeUnit({
        id: 'collector:python:kline_router',
        fqn: 'kline_router',
        file: 'router/kline.py',
        projectId: 'collector',
        stack: 'python',
        kind: 'router',
        role: { category: 'component', layer: 'entry', roleSource: 'fact' },
      }),
    ];

    const entries: Entry[] = [
      {
        id: 'backend:http:GET /api/klines/{symbol}',
        projectId: 'backend',
        stack: 'java',
        kind: 'http',
        label: 'GET /api/klines/{symbol}',
        path: '/api/klines/{symbol}',
        method: 'GET',
        ownerUnitId: 'backend:java:KlineController',
        handler: 'list',
      },
      {
        id: 'backend:http:GET /api/agent/tools/klines/{symbol}',
        projectId: 'backend',
        stack: 'java',
        kind: 'http',
        label: 'GET /api/agent/tools/klines/{symbol}',
        path: '/api/agent/tools/klines/{symbol}',
        method: 'GET',
        ownerUnitId: 'backend:java:AgentToolController',
        handler: 'getKlines',
      },
      {
        id: 'collector:http:GET /collect/kline',
        projectId: 'collector',
        stack: 'python',
        kind: 'http',
        label: 'GET /collect/kline',
        path: '/collect/kline',
        method: 'GET',
        ownerUnitId: 'collector:python:kline_router',
        handler: 'collect_kline',
      },
    ];

    const methodEdges: MethodEdge[] = [
      {
        from: 'backend:java:KlineController#list',
        to: 'backend:java:KlineService#list',
        via: 'resolved',
        confidence: 0.9,
      },
      {
        from: 'backend:java:AgentToolController#getKlines',
        to: 'backend:java:KlineService#list',
        via: 'resolved',
        confidence: 0.9,
      },
    ];

    const chains: Chain[] = [
      {
        id: entries[0]!.id,
        projectId: 'backend',
        stack: 'java',
        entryId: entries[0]!.id,
        label: entries[0]!.label,
        layers: [
          { unitId: 'backend:java:KlineController', label: 'KlineController', file: 'controller/KlineController.java', layer: 'entry' },
          { unitId: 'backend:java:KlineService', label: 'KlineService', file: 'service/KlineService.java', layer: 'function' },
          { unitId: 'backend:java:TechKlineMapper', label: 'TechKlineMapper', file: 'mapper/TechKlineMapper.java', layer: 'foundation' },
        ],
        entryMethod: { unitId: 'backend:java:KlineController', name: 'list', signature: 'list()' },
        methodEdges: [methodEdges[0]!],
        data: [
          { unitId: 'backend:java:KlineVO', label: 'KlineVO', file: 'vo/KlineVO.java', layer: 'function' },
        ],
        mounts: [
          { unitId: 'backend:java:AdjMode', domain: 'support', kind: 'utility', host: 'backend:java:KlineService' },
        ],
        satellites: [],
      },
      {
        id: entries[1]!.id,
        projectId: 'backend',
        stack: 'java',
        entryId: entries[1]!.id,
        label: entries[1]!.label,
        layers: [
          { unitId: 'backend:java:AgentToolController', label: 'AgentToolController', file: 'controller/AgentToolController.java', layer: 'entry' },
          { unitId: 'backend:java:KlineService', label: 'KlineService', file: 'service/KlineService.java', layer: 'function' },
          { unitId: 'backend:java:TechKlineMapper', label: 'TechKlineMapper', file: 'mapper/TechKlineMapper.java', layer: 'foundation' },
        ],
        entryMethod: { unitId: 'backend:java:AgentToolController', name: 'getKlines', signature: 'getKlines()' },
        methodEdges: [methodEdges[1]!],
        satellites: [],
      },
      {
        id: entries[2]!.id,
        projectId: 'collector',
        stack: 'python',
        entryId: entries[2]!.id,
        label: entries[2]!.label,
        layers: [
          { unitId: 'collector:python:kline_router', label: 'kline_router', file: 'router/kline.py', layer: 'entry' },
        ],
        entryMethod: { unitId: 'collector:python:kline_router', name: 'collect_kline', signature: 'collect_kline()' },
        satellites: [],
      },
    ];

    const links: Link[] = [
      { kind: 'table', from: 'backend:java:TechKlineMapper', to: 'db:tech_daily', tableKey: 'tech_daily', confidence: 0.9 },
      { kind: 'http', from: 'backend:java:KlineService', to: 'collector:python:kline_router', via: 'GET /collect/kline', confidence: 0.9 },
    ];

    const fcs = buildFunctionalChains({ units, entries, chains, methodEdges, links });
    const klineFC = fcs.find((f) => f.id === 'backend:java:KlineService#list');
    expect(klineFC).toBeDefined();
    expect(klineFC!.anchorKind).toBe('function');
    expect(klineFC!.entries.map((e) => e.id)).toEqual([
      'backend:http:GET /api/klines/{symbol}',
      'backend:http:GET /api/agent/tools/klines/{symbol}',
    ]);
    expect(klineFC!.foundations.map((f) => f.unitId)).toEqual(['backend:java:TechKlineMapper']);
    expect(klineFC!.dataUnits.map((d) => d.unitId)).toEqual(['backend:java:KlineVO']);
    expect(klineFC!.supportUnits.map((s) => s.unitId)).toEqual(['backend:java:AdjMode']);
    expect(klineFC!.tables).toEqual(['tech_daily']);

    // 无功能层的路由兜底为 entry 锚点
    const collectorFC = fcs.find((f) => f.id === 'collector:python:kline_router#collect_kline');
    expect(collectorFC).toBeDefined();
    expect(collectorFC!.anchorKind).toBe('entry');

    const mod: PlanModule = {
      id: 'stock-data',
      name: '股票行情',
      members: [
        { unitId: 'backend:java:KlineService', file: 'service/KlineService.java', belong: 'primary' },
        { unitId: 'collector:python:kline_router', file: 'router/kline.py', belong: 'primary' },
      ],
      tables: ['tech_daily'],
    };
    const overview = buildModuleOverview(mod, { units, entries, chains, methodEdges, links });
    expect(overview.functionalChains).toHaveLength(2);
    expect(overview.lanes.map((l) => l.projectId).sort()).toEqual(['backend', 'collector']);
    expect(overview.crossProjectLinks).toHaveLength(1);
    expect(overview.tables).toEqual(['tech_daily']);
  });
});
