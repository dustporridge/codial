import { buildMethodEdges } from '../src/kernel/taxonomy/methodEdges.js';
import { describe, expect, it } from 'vitest';
import { vueAdapter } from '../src/kernel/scan/adapters/frontend/vue.js';
import { reactAdapter } from '../src/kernel/scan/adapters/frontend/react.js';
import { frontendMethods } from '../src/kernel/scan/adapters/frontend/methods.js';
import { buildEntries } from '../src/kernel/taxonomy/entries.js';
import { classifyMethods } from '../src/kernel/taxonomy/methodRoles.js';
import { createProfileContext } from '../src/kernel/taxonomy/profiles/index.js';

const actions = `
  const save = async (dto: Order) => http.post('/orders', dto);
  function submit() { return save(validate()); }
  const validate = () => ({ price: 1 });
  const handleSubmit = () => submit();
`;

describe('frontend method facts', () => {
  for (const [adapter, file, source] of [
    [vueAdapter, 'src/views/Order.vue', `<template><button @click.stop="handleSubmit"/></template>
      <script setup lang="ts">${actions}</script>`],
    [reactAdapter, 'src/pages/Order.tsx', `function Order() { ${actions}
      return <button onClick={handleSubmit}/>; }`],
  ] as const) {
    it(file + ' separates event, business logic and HTTP', () => {
      const [unit] = adapter.scan(file, source, { projectId: 'p', file, root: '.', modulePaths: [] });
      const entries = buildEntries([unit!]);
      expect(entries.map(e => e.handler)).toEqual(adapter.stack === 'vue' ? [] : ['handleSubmit']);
      const ctx = createProfileContext([adapter.stack], undefined, [unit!]);
      const roles = classifyMethods({ units: [unit!], entries, ctx }).get(unit!.id)!;
      if (adapter.stack === 'vue') expect(roles.handleSubmit?.layer).not.toBe('entry');
      else expect(roles.handleSubmit?.layer).toBe('entry');
      expect(roles.submit?.layer).toBe('function');
      expect(roles.save?.foundationKind).toBe('remote');
      expect(roles.validate?.layer).not.toBe('foundation');
      expect(unit!.methods?.find(m => m.name === 'Order')?.calls).toBeUndefined();
      expect(unit!.methods?.find(m => m.name === 'submit')?.calls?.map(c => c.target))
        .toEqual(['save', 'validate']);
    });
  }

  it('resolves aliased imports within the project and keeps the method path', () => {
    const scan = (file: string, source: string) => reactAdapter.scan(file, source,
      { projectId: 'shop', file, root: '.', modulePaths: [] })[0]!;
    const page = scan('src/pages/New.tsx', `
      import { save as post } from '../api/orders';
      function New() {
        const submit = () => post();
        const click = () => submit();
        return <button onClick={click}/>;
      }`);
    const api = scan('src/api/orders.ts', 'export const save = () => fetch("/orders")');
    const units = [page, api];
    const { edges } = buildMethodEdges({ units });
    expect(edges).toEqual(expect.arrayContaining([
      expect.objectContaining({ from: page.id + '#click', to: page.id + '#submit' }),
      expect.objectContaining({ from: page.id + '#submit', to: api.id + '#save' }),
    ]));
    const ctx = createProfileContext(['react'], undefined, units);
    expect(classifyMethods({ units, ctx }).get(page.id)?.submit?.layer).toBe('function');
  });

  it('parses signatures, object methods and skips strings and comments', () => {
    const [m] = frontendMethods('helpers.ts', `export const helpers = {
      async read(cb: (x: string) => void, n = 3): Promise<void> {
        // fake.get()
        cb("fake.post()"); await client?.get<string>('/x');
      }
    }`);
    expect(m).toMatchObject({ name: 'read', async: true, returns: 'Promise<void>',
      params: [{ type: '(x: string) => void' }, { name: 'n', default: '3' }] });
    expect(m?.calls?.map(c => c.target)).toEqual(['cb', 'get']);
  });

  it('respects disabled UI rules and keeps plain JS declarations', () => {
    const file = 'src/api/orders.js';
    for (const adapter of [vueAdapter, reactAdapter]) {
      expect(adapter.matches(file)).toBe(true);
      expect(adapter.scan(file, 'export const save = x => api.post("/orders", x)',
        { projectId: 'p', root: '.', file, modulePaths: [] })[0]?.methods?.[0]?.name).toBe('save');
    }
    expect(frontendMethods('a.jsx', 'const f = () => 1; <X onClick={f}/>',
      { genericOnly: true })[0]?.signals?.uiEvent).toBeUndefined();
  });
});
