import { fileURLToPath } from 'node:url';
import { scanWorkspace } from '../src/kernel/scan/index.js';
import { describe, expect, it } from 'vitest';
import { javaAdapter } from '../src/kernel/scan/adapters/java/index.js';
import { vueAdapter } from '../src/kernel/scan/adapters/frontend/vue.js';
import { matchHttpRoutes } from '../src/kernel/scan/index.js';
import { buildEntries } from '../src/kernel/taxonomy/entries.js';
import { classifyMethods } from '../src/kernel/taxonomy/methodRoles.js';
import { createProfileContext } from '../src/kernel/taxonomy/profiles/index.js';
import { classifyVuePages } from '../src/kernel/taxonomy/vuePages.js';
import { buildChains } from '../src/kernel/taxonomy/chains.js';

const context = (file: string) => ({ file, projectId: file.endsWith('.java') ? 'api' : 'ui',
  root: '.', modulePaths: [] });
const java = (source: string) => javaAdapter.scan('Orders.java', source, context('Orders.java'))[0]!;
const vue = (file: string, source: string) => vueAdapter.scan(file, source, context(file))[0]!;

describe('Spring registrations', () => {
  it('expands path and verb arrays without leaking annotations to adjacent methods', () => {
    const source = `@RestController
@RequestMapping(name="orders", path={"/v1","/v2"})
public class Orders {
  @RequestMapping(value={"/a","/b"}, method={RequestMethod.GET, RequestMethod.POST})
  public void sync() {}
  public void helper() {}
  @GetMapping(produces="application/json")
  public void root() {}
}`;
    const routes = java(source).routes!;
    expect(routes).toHaveLength(10);
    expect(routes.filter(r => r.handler === 'root').map(r => r.path)).toEqual(['/v1', '/v2']);
    expect(routes.some(r => r.handler === 'helper')).toBe(false);
    expect(routes).toContainEqual(expect.objectContaining({ method: 'POST', path: '/v2/b', handler: 'sync' }));
    const entries = javaAdapter.findEntries('Orders.java', source, context('Orders.java'));
    expect(entries.map(e => e.label)).toEqual(routes.map(r => r.method + ' ' + r.path));
  });

  it('distinguishes scheduler, consumer and outbound client from HTTP handlers', () => {
    const jobs = java(`@Component
public class Jobs {
  @Scheduled(fixedRate=1000)
  public void tick() {}
  @KafkaListener(topics="orders")
  public void consume(String order) {}
}`);
    const client = java(`@FeignClient(name="orders")
public interface Client {
  @GetMapping("/orders")
  String list();
}`);
    const units = [jobs, client];
    const entries = buildEntries(units);
    expect(entries.map(e => [e.kind, e.handler])).toEqual([['schedule', 'tick'], ['mq', 'consume']]);
    const ctx = createProfileContext(['java'], undefined, units);
    expect(classifyMethods({ units, entries, ctx }).get(client.id)?.list?.foundationKind).toBe('remote');
  });
});

describe('Vue 3 page and trigger separation', () => {
  it('resolves default and absolute children and preserves click chains outside navigation entries', () => {
    const file = 'src/navigation.ts';
    const source = `import Page from './screens/Orders.vue'
      const routes = [{path:'/shop', component: Layout, children: [
        {name:'list', path:'', component:Page},
        {path:'detail',component:()=>import('./Detail.vue')},
        {path:'/help',component:Help}
      ]}]`;
    const router = vue(file, source);
    const nav = vueAdapter.findEntries(file, source, context(file));
    expect(nav.map(e => e.path)).toEqual(['/shop', '/shop/detail', '/help']);
    router.routes = nav.map(e => ({ path: e.path, method:'GET', handler:e.label, component:e.component }));
    const page = vue('src/screens/Orders.vue', `<template><order-row @cancel="cancel"/></template>
<script setup>
import OrderRow from './OrderRow.vue'
import Unused from './Unused.vue'
function cancel() { save() }
function save() { return fetch('/orders') }
</script>`);
    const row = vue('src/screens/OrderRow.vue', '<template><button/></template>');
    const units = [router, page, row];
    classifyVuePages(units);
    expect(page.role.layer).toBe('function');
    expect(row.role.category).toBe('support');
    expect(page.refs?.filter(r => r.note?.includes('模板')).map(r => r.target)).toEqual(['./OrderRow.vue']);
    const entries = buildEntries(units);
    expect(entries.map(e => e.path)).toEqual(['/shop','/shop/detail','/help']);
    const chains = buildChains({ units, entries, links: [] });
    const action = chains.find(c => c.trigger?.handler === 'cancel');
    expect(action?.entryId).toBe(entries[0]?.id);
    expect(action?.methodEdges?.some(e => e.to.endsWith('#save'))).toBe(true);
    const api = java('@RestController public class Orders { @GetMapping("/orders") public void list() {} }');
    expect(matchHttpRoutes([...units, api]).map(e => e.feUnitId)).toEqual([page.id]);
  });
});


it('keeps state and action roles separate in Vue and Pinia', () => {
  const store = vue('src/stores/orders.ts', `
    import {defineStore} from 'pinia'
    export const useOrders = defineStore('orders', {
      state: () => ({loading:false, rows:[]}),
      actions: { persist() { localStorage.setItem('rows', JSON.stringify(this.rows)) } }
    })`);
  const page = vue('src/App.vue', `<script setup lang="ts">
    import {ref as state} from 'vue'
    const selected = state<number>(0)
  </script>`);
  const units = [store, page];
  classifyVuePages(units);
  expect(page.fields).toEqual([{name:'selected',type:'number'}]);
  expect(store.fields?.map(f => f.name)).toEqual(['loading','rows']);
  expect(store.role.category).toBe('data');
  const ctx = createProfileContext(['vue'], undefined, units);
  expect(classifyMethods({units,ctx}).get(store.id)?.persist?.foundationKind).toBe('storage');
});

it('generic mode retains methods without Spring and Vue registrations', () => {
  const ctx = { ...context('Orders.java'), profiles: { genericOnly: true } };
  const src = '@RestController public class Orders { @GetMapping("/orders") public void list() {} }';
  const unit = javaAdapter.scan(ctx.file, src, ctx)[0]!;
  expect(unit.methods?.map(m => m.name)).toContain('list');
  expect(unit.routes).toBeUndefined();
  expect(javaAdapter.findEntries(ctx.file, src, ctx)).toEqual([]);
  expect(vueAdapter.findEntries('src/router.ts', "const routes=[{path:'/x',component:Page}]", ctx)).toEqual([]);
});

it('workspace scan respects profile selection in both unit and entry passes', async () => {
  const root = fileURLToPath(new URL('./fixtures/golden-ws/', import.meta.url));
  const config = {
    version: 1 as const, name: 'shop', databases: [], standards: [], modules: [], staleDays: 14,
    projects: [
      { id: 'api', name: 'API', path: 'java-backend', scan: { stacks: ['java'] } },
      { id: 'ui', name: 'UI', path: 'vue-frontend', scan: { stacks: ['vue'] } },
    ],
  };
  const enhanced = await scanWorkspace(root, config);
  expect(enhanced.entries?.map(e => e.kind)).toEqual(expect.arrayContaining(['http', 'frontend-route']));
  expect(enhanced.units?.find(u => u.file.endsWith('OrderPage.vue'))?.role).toMatchObject({
    layer: 'function', roleSource: 'fact',
  });
  const generic = await scanWorkspace(root, config, {profiles:{genericOnly:true}});
  expect(generic.entries).toEqual([]);
});
