import { afterEach, expect, it } from 'vitest';
import { mkdtemp, readFile, writeFile, mkdir, cp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createCodial } from '../src/kernel/codial.js';
import { moduleChainLinks } from '../src/analysis/graph/functionalChains.js';
import { analyzeModules } from '../src/analysis/planning/projectModules.js';
import { qualityReport } from '../src/analysis/planning/moduleQuality.js';
import type { FunctionalChain } from '../src/analysis/graph/functionalChains.js';
import type { CodeUnit } from '../src/kernel/ir/index.js';

const dirs: string[] = [];
afterEach(async () => { for (const dir of dirs.splice(0)) await rm(dir, { recursive: true, force: true }); });

async function workspace() {
  const root = await mkdtemp(join(tmpdir(), 'codial-workbench-'));
  dirs.push(root);
  await mkdir(join(root, 'codial'));
  await cp(fileURLToPath(new URL('./fixtures/spring-l2/api/', import.meta.url)), join(root, 'api'), { recursive: true });
  await mkdir(join(root, 'ui/views'), { recursive: true });
  await writeFile(join(root, 'ui/router.ts'), `
    import OrderList from './views/OrderList.vue'
    import OrderDetail from './views/OrderDetail.vue'
    import Stock from './views/InventoryPage.vue'
    const routes = [
      {path:'/orders',component:OrderList},
      {path:'/orders/:id',component:OrderDetail},
      {path:'/inventory',component:Stock,meta:{title:'库存概览'}}
    ]`);
  await writeFile(join(root, 'ui/views/OrderList.vue'), `<template><button @click="cancel"/></template>
    <script setup>function cancel() { save() }
    function save() { return fetch('/api/orders/:id/cancel', {method:'POST'}) }</script>`);
  await writeFile(join(root, 'ui/views/OrderDetail.vue'), '<template>Order</template>');
  await writeFile(join(root, 'ui/views/InventoryPage.vue'), '<template>Stock</template>');
  await writeFile(join(root, 'codial/workspace.json'), JSON.stringify({
    version: 1, name: 'shop', modules: [], databases: [], standards: [], staleDays: 14,
    projects: ['api', 'ui'].map(id => ({ id, name: id, path: id, scan: { stacks: [id === 'api' ? 'java' : 'vue'] } })),
  }));
  const app = createCodial(root);
  await app.scan();
  return { app, root };
}

const cancel = 'api:java:OrderService#cancelOrder';
const draft = { id: 'after-sale', name: '售后', projectId: 'api', members: [],
  chainIds: [{ chainId: cancel, belong: 'primary' as const }] };

it('保留 Spring 接口说明，提案中的功能名称和分组在确认后生效且重扫不丢失', async () => {
  const { app, root } = await workspace();
  const file = join(root, 'api/OrderController.java');
  await writeFile(file, (await readFile(file, 'utf8'))
    .replace('@PostMapping', '@Operation(summary = "取消订单")\n  @PostMapping')
    .replace('@GetMapping', '@ApiOperation("获取订单")\n  @GetMapping'));
  const facts = await app.scan();
  expect(facts.entries?.map(e => e.meta?.summary)).toEqual(expect.arrayContaining(['取消订单', '获取订单']));
  const chainIds = [{ ...draft.chainIds[0]!, group: '退订', name: '撤销未发货订单' }];
  await app.proposePlan([{ ...draft, chainIds }]);
  const before = await app.domainIndex();
  expect(before.proposals?.[0]?.chainIds).toEqual(chainIds);
  expect(before.domains.some(d => d.id === draft.id)).toBe(false);
  await app.applyPlan();
  await app.scan();
  expect((await app.domainIndex()).domains.find(d => d.id === draft.id)?.chainIds).toEqual(chainIds);
});

it('按项目对比主归属，区分新增、移除和标注回退，次归属不重复计数', async () => {
  const { app } = await workspace();
  const chains = await app.functionalChains();
  const initial = await app.domainIndex();
  const baseline = qualityReport(chains, initial, { projectId: 'api' });
  expect(initial.quality?.find(p => p.projectId === 'api')).toMatchObject({
    total: 3, automatic: 3, confirmed: 0, moduleCount: 2, unassigned: 0,
  });
  await app.proposePlan([draft, { ...draft, id: 'copy', chainIds: [{ chainId: cancel, belong: 'secondary' }] }]);
  expect((await app.domainIndex()).quality).toEqual(initial.quality);
  await app.applyPlan();
  const current = await app.domainIndex();
  const report = qualityReport(chains, current, {
    baseline, projectId: 'api', labels: { [cancel]: 'auto:api:order', removed: null },
  });
  expect(report.projects[0]).toMatchObject({ total: 3, automatic: 2, confirmed: 1, moduleCount: 3 });
  expect(report.changes).toEqual({ added: [], removed: [], folded: [], moved: [
    { chainId: cancel, from: 'auto:api:order', to: draft.id },
  ] });
  expect(report.checks).toMatchObject({ matched: 0, total: 2, regressions: [cancel] });
  expect(report.checks?.mismatches.find(m => m.chainId === 'removed')?.missing).toBe(true);
  const changed = qualityReport(chains.filter(c => c.id !== cancel), initial, { projectId: 'api', baseline });
  expect(changed.changes?.removed).toEqual([cancel]);
  expect(() => qualityReport(chains, current, { projectId: 'ui', baseline })).toThrow(/范围/);
  expect(() => qualityReport(chains, current, { labels: { [cancel]: 1 } })).toThrow(/标注/);
});

it('嵌套路由忽略外壳路径，模板插槽后的子组件归入页面，共享组件不产生跨页面请求', async () => {
  const { app, root } = await workspace();
  await mkdir(join(root, 'ui/features/report/export'), { recursive: true });
  await writeFile(join(root, 'ui/router.ts'), `
    import Report from './features/report/export/ReportExportView.vue'
    import OrderList from './views/OrderList.vue'
    const routes = [{path:'/home/report/export',component:Report},{path:'/home/orders',component:OrderList}]`);
  await writeFile(join(root, 'ui/features/report/export/ReportExportView.vue'), `
    <template><template v-if="ready"><div/></template><form-panel/><SharedDialog/></template>
    <script setup>
      import FormPanel from '../../FormPanel.vue'
      import SharedDialog from '../../SharedDialog.vue'
    </script>`);
  await writeFile(join(root, 'ui/views/OrderList.vue'), `
    <template><SharedDialog/></template><script setup>import SharedDialog from '../features/SharedDialog.vue'</script>`);
  await writeFile(join(root, 'ui/features/FormPanel.vue'), `
    <template><button @click="download"/></template>
    <script setup>function download(){ return fetch('/reports/export') }</script>`);
  await writeFile(join(root, 'ui/features/SharedDialog.vue'), `
    <template><button @click="open"/></template>
    <script setup>function open(){ return fetch('/shared/dialog') }</script>`);
  await app.scan();
  const pages = await app.functionalChains('ui');
  const report = pages.find(c => c.anchorFile.endsWith('ReportExportView.vue'))!;
  expect(pages).toHaveLength(2);
  expect(report.supportUnits.map(u => u.label)).toEqual(expect.arrayContaining([
    expect.stringMatching(/FormPanel$/), expect.stringMatching(/SharedDialog$/),
  ]));
  expect(report.helperMethodIds).toContainEqual(expect.stringMatching(/FormPanel#download$/));
  expect(report.requests).toEqual([{ method: 'GET', path: '/reports/export' }]);
  expect(pages.every(c => !c.requests?.some(r => r.path === '/shared/dialog'))).toBe(true);
  const index = await app.domainIndex();
  expect(index.decisions?.[report.id]?.moduleId).toBe('auto:ui:report');
  const child = report.supportUnits.find(u => u.label.endsWith('FormPanel'))!;
  const refs = report.sourceChainIds.filter(id => id.includes('FormPanel'));
  const baseline = { version: 1, assignments: [
    { projectId: 'ui', label: 'download', moduleId: null, chainId: child.unitId, anchorUnitId: child.unitId, sourceChainIds: refs },
  ] };
  expect(qualityReport(pages, index, { baseline }).changes?.folded).toEqual([{ chainId: child.unitId, pages: [report.id] }]);
});

it('业务包、直接接口和权限同时支持父域时，关联表可细化到子对象，不能仅按字符串前缀合并', async () => {
  const { app } = await workspace();
  const facts = await app.facts();
  const example = (await app.functionalChains()).find(c => c.id === cancel)!;
  const service = facts.units!.find(u => u.id === example.anchorUnitId)!;
  const endpoint = facts.entries!.find(e => e.path?.endsWith('/cancel'))!;
  function infer(scope: string, type: string, table: string, permission?: string) {
    const entry = { ...endpoint, path: '/api/' + scope + '/items', permission };
    const u = { ...service, fqn: 'demo.' + scope + '.service.' + type + 'Service' };
    const fc = { ...example, entries: [entry], tables: [table] };
    return analyzeModules([fc], [u], [entry], { version: 1, modules: [] }).decisions[cancel]!;
  }
  expect(infer('schedule', 'ScheduleTask', 'schedule_tasks', 'schedule:read').moduleId).toBe('auto:api:schedule');
  expect(infer('schedule', 'ScheduleTask', 'schedule_tasks').reason).toContain('冲突');
  expect(infer('stock', 'Stockholder', 'stockholders', 'stock:read').reason).toContain('冲突');
  expect(infer('auth', 'Auth', 'tokens').moduleId).toBe('auto:api:auth');
  expect(infer('news', 'News', 'articles').moduleId).toBe('auto:api:news');
});

it('空工作区首扫生成工程内模块、调用依赖和可导航的跨端契约', async () => {
  const { app } = await workspace();
  const index = await app.domainIndex();
  const modules = index.domains;
  expect(modules.map(m => m.id).sort()).toEqual([
    'auto:api:inventory', 'auto:api:order', 'auto:ui:inventory', 'auto:ui:order',
  ]);
  expect(modules.every(m => m.status === 'automatic')).toBe(true);
  expect(modules.find(m => m.id === 'auto:ui:inventory')?.name).toBe('库存概览');
  expect((await app.listModules()).map(m => m.id).sort()).toEqual(modules.map(m => m.id).sort());
  expect((await app.status()).totals).toMatchObject({ modules: 4, routes: 5 });
  expect((await app.search('auto:api:order')).some(m => m.kind === 'module')).toBe(true);
  expect((await app.listUnits({ moduleId: 'auto:api:order' })).map(u => u.id)).toContain('api:java:OrderService');
  expect(modules.find(m => m.id === 'auto:api:order')?.dependsOn).toEqual(['auto:api:inventory']);
  expect(index.decisions?.[cancel]?.evidence.length).toBeGreaterThanOrEqual(2);
  expect((await app.getPlan()).modules).toEqual([]);
  const ui = modules.find(m => m.id === 'auto:ui:order')!;
  expect(ui.chainIds).toHaveLength(3);
  expect((await app.moduleFchains(ui.id))?.links).toEqual([{
    fromChainId: expect.stringMatching(/OrderList$/), toChainId: expect.stringMatching(/OrderList#cancel$/),
    kind: 'interaction', label: '页面交互',
  }]);
  expect(index.contracts).toEqual([{ fromChainId: expect.stringMatching(/OrderList#cancel$/),
    toChainId: cancel, method: 'POST', path: '/api/orders/{param}/cancel', ambiguous: false }]);
  for (const m of modules) {
    const canvas = await app.moduleFchains(m.id);
    const ids = m.chainIds!.map(r => r.chainId).sort();
    expect(canvas!.chains.map(c => c.id).sort()).toEqual(ids);
    expect((await app.moduleOverview(m.id))?.functionalChains.map(fc => fc.id).sort()).toEqual(ids);
  }
  await app.scan();
  expect((await app.domainIndex()).changes).toEqual([]);
});

it('库存既被订单调用又有自己的路由时只匹配直接入口', async () => {
  const { app, root } = await workspace();
  await writeFile(join(root, 'api/InventoryController.java'), `
    package shop.inventory;
    @RestController
    @RequestMapping("/inventory")
    public class InventoryController {
      @Autowired
      private InventoryService service;
      @PostMapping("/{id}/release")
      public void release(@PathVariable long id) { service.releaseStock(id); }
    }`);
  await writeFile(join(root, 'ui/views/InventoryPage.vue'), `<template><button @click="release"/></template>
    <script setup>function release() { return fetch('/api/inventory/:id/release', {method:'POST'}) }</script>`);
  await app.scan();
  const links = (await app.domainIndex()).contracts!;
  expect(links).toHaveLength(2);
  expect(links).toContainEqual(expect.objectContaining({
    toChainId: 'api:java:InventoryService#releaseStock', path: '/api/inventory/{param}/release', ambiguous: false,
  }));
  expect(links).toContainEqual(expect.objectContaining({ toChainId: cancel, ambiguous: false }));
});

it('旧入口链与功能 ID 不能重复认领同一主归属，次归属可以共存', async () => {
  const { app } = await workspace();
  const fc = (await app.functionalChains()).find(c => c.id === cancel)!;
  const legacy = { ...draft, id: 'legacy', chainIds: [{ chainId: fc.sourceChainIds[0]!, belong: 'primary' as const }] };
  await app.proposePlan([draft, legacy]);
  await expect(app.applyPlan()).rejects.toThrow(/主归属冲突/);
  await app.proposePlan([draft, { ...legacy, chainIds: [{ ...legacy.chainIds[0]!, belong: 'secondary' }] }]);
  await app.applyPlan();
  expect((await app.domainIndex()).decisions?.[cancel]?.moduleId).toBe(draft.id);
});

it('草稿隔离，确认后保留主归属，失效引用在重扫后可复核', async () => {
  const { app, root } = await workspace();
  await app.proposePlan([draft]);
  expect((await app.domainIndex()).decisions?.[cancel]?.moduleId).toBe('auto:api:order');
  expect(await app.moduleFchains(draft.id)).toBeNull();
  await app.applyPlan('human');
  expect((await app.domainIndex()).decisions?.[cancel]?.moduleId).toBe(draft.id);
  expect((await app.moduleFchains('auto:api:order'))?.chains.map(c => c.id)).not.toContain(cancel);
  await app.scan();
  expect((await app.domainIndex()).decisions?.[cancel]?.moduleId).toBe(draft.id);
  await app.proposePlan([{ ...draft, id: 'duplicate' }]);
  await expect(app.applyPlan()).rejects.toThrow(/主归属冲突/);
  await rm(join(root, 'api/OrderController.java'));
  await rm(join(root, 'api/ExpiryJob.java'));
  await app.scan();
  const index = await app.domainIndex();
  expect(index.changes?.some(c => c.chainId === cancel && c.detail.includes('引用失效'))).toBe(true);
  expect(index.domains.find(m => m.id === draft.id)?.chainIds).toEqual(draft.chainIds);
  expect(index.proposals?.[0]?.id).toEqual('duplicate');
});

it('可单独修正基础职责、屏蔽调用或确认模块，撤销后恢复静态视图', async () => {
  const { app } = await workspace();
  const unitId = 'api:java:InventoryService';
  const inventory = () => app.listDomains().then(domains => domains.some(m => m.id === 'auto:api:inventory'));
  expect(await inventory()).toBe(true);
  const target = { unitId, method: 'releaseStock' };
  await app.applyClassificationDecisions([{
    target, role: { category: 'support', supportKind: 'util' }, source: 'agent',
    reason: '复核辅助步骤', evidence: [], confidence: 0.95, step: 'agent:classify',
  }]);
  expect(await inventory()).toBe(false);
  await app.revertClassificationDecisions([target]);
  expect(await inventory()).toBe(true);
  await app.proposeChainPatches([{ id: 'mute', op: 'mute_edge', source: 'agent',
    from: 'api:java:OrderService', to: unitId, kind: 'code' }], 'review');
  expect(await inventory()).toBe(true);
  await app.applyChainPatches('review');
  expect(await inventory()).toBe(false);
  await app.revertChainPatches({ batchId: 'review' });
  expect(await inventory()).toBe(true);
  await app.proposePlan([draft]);
  await app.applyPlan('human');
  const applied = (await app.listActivity({ limit: 10 })).items.find(a => a.action === 'plan.apply')!;
  await app.proposePlan([{ ...draft, id: 'warehouse', chainIds: [
    { chainId: 'api:java:InventoryService#releaseStock', belong: 'primary' },
  ] }]);
  await app.applyPlan('human');
  expect((await app.listUnits({ moduleId: 'warehouse' })).map(u => u.id)).toContain(unitId);
  await app.revertActivity(applied.id);
  expect((await app.domainIndex()).decisions?.[cancel]?.moduleId).toBe('auto:api:order');
  const visible = (await app.listModules()).map(m => m.id);
  expect(visible).not.toContain(draft.id);
  expect(visible).toContain('warehouse');
});

it('相同表前缀、共享依赖和跨工程同名功能不能触发合并，输入顺序不影响结果', () => {
  const units: CodeUnit[] = [], chains: FunctionalChain[] = [];
  for (const projectId of ['a','b']) for (const type of ['Order','Inventory','Shared']) {
    const id = projectId + ':java:' + type + 'Service';
    const file = type + 'Service.java';
    units.push({ id, projectId, stack: 'java', fqn: 'shop.' + type.toLowerCase() + '.' + type + 'Service',
      file, kind: 'service', role: { category: 'component', layer: 'function' }, belong: 'primary' });
    chains.push({ id: id + '#run', anchorUnitId: id, anchorFile: file, anchorKind: 'function', projectId,
      stack: 'java', label: type, entries: [], tables: ['shared_' + type], sourceChainIds: [],
      dataUnits: [], supportUnits: [], foundations: [{ unitId: 'redis', label: 'Redis', file: 'Cache.java' }] });
  }
  const result = analyzeModules(chains, units, [], { version: 1, modules: [] });
  expect(result.modules).toHaveLength(4);
  const large = Array.from({ length: 2000 }, (_, i) => ({
    ...chains[0]!, id: 'fc' + i, tables: ['audit_log'], calledChainIds: i ? ['fc0'] : [],
  }));
  const links = moduleChainLinks(large);
  expect(links).toHaveLength(1999);
  expect(links.every(l => l.kind === 'call')).toBe(true);
  expect(Object.values(result.decisions).filter(d => d.reason)).toHaveLength(2);
  expect(analyzeModules(chains.reverse(), units.reverse(), [], { version: 1, modules: [] })).toEqual(result);
});
