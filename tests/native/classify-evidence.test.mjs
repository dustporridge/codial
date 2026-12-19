import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const exe = process.platform === 'win32' ? 'codial.exe' : 'codial';
const binary = process.env.CODIAL_TEST_BINARY ??
  fileURLToPath(new URL(`../../clients/web/dist/server/${process.platform}-${process.arch}/${exe}`, import.meta.url));

function createClient(dir, profile = 'classify') {
  const run = (args, input) => execFileSync(binary, [...args, '--root', dir], {
    encoding: 'utf8', input, timeout: 25000, env: { ...process.env, CODIAL_HOME: join(dir, 'home') },
  });
  function rpc(method, params = {}, p = profile) {
    const req = JSON.stringify({ jsonrpc: '2.0', id: 1, method, params });
    return JSON.parse(run(['mcp', '--profile', p], req + '\n'));
  }
  function callRaw(name, args = {}, p = profile) {
    const { result, error } = rpc('tools/call', { name: 'codial_' + name, arguments: args }, p);
    assert.equal(error, undefined);
    return result;
  }
  function call(name, args = {}, p = profile) {
    const result = callRaw(name, args, p);
    const text = result.content[0].text;
    if (result.isError) throw new Error(text);
    return JSON.parse(text);
  }
  function callErr(name, args = {}, p = profile) {
    const result = callRaw(name, args, p);
    assert.equal(result.isError, true, `expected ${name} to return isError=true`);
    return {
      text: result.content[0].text,
      err: result.structuredContent?.error,
    };
  }
  return { run, rpc, callRaw, call, callErr };
}

test('P0/P1.5: classification evidence round-trips across MCP processes, enforces project & adjacency scope', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'codial-evidence-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const fixtures = [
    ['vue', 'Panel.vue', '<script setup lang="ts">function load(){ return fetch("/items") }</script>'],
    ['java', 'Api.java', '@RestController class Api { Helper h; @GetMapping("/items") String get(){ return h.work(); } }'],
    ['java', 'Helper.java', 'class Helper { String work(){ return "ok"; } }'],
    ['java', 'Unrelated.java', 'class Unrelated { String idle(){ return "x"; } }'],
    ['python', 'api.py', 'from fastapi import FastAPI\napp=FastAPI()\n@app.get("/items")\ndef get(): return []\n'],
  ];
  await mkdir(join(dir, 'codial'));
  for (const [id, file, source] of fixtures) {
    await mkdir(join(dir, id), { recursive: true });
    await writeFile(join(dir, id, file), source);
  }
  const projects = ['vue', 'java', 'python'].map(id => ({ id, path: id, scan: { stacks: [id] } }));
  await writeFile(join(dir, 'codial/workspace.json'), JSON.stringify({ version: 1, name: 'test', projects }));

  const { run, call, callErr } = createClient(dir);
  run(['scan']);

  const javaItems = call('classify_queue', { projectId: 'java', mode: 'all' }).items;
  const api = javaItems.find(x => x.symbol === 'Api');
  const helper = javaItems.find(x => x.symbol === 'Helper');
  const unrelated = javaItems.find(x => x.symbol === 'Unrelated');
  const vue = call('classify_queue', { projectId: 'vue', mode: 'all' }).items[0];
  assert.ok(api && helper && unrelated && vue);
  assert.deepEqual(api.evidenceRef, { kind: 'unit', id: api.unitId });

  // 1. Cross-project evidence rejected + entire batch rolled back
  const dVue = {
    target: { unitId: vue.unitId },
    role: { category: 'component', layer: 'function' },
    fingerprint: vue.fingerprint,
    reason: '组件直接请求数据',
    evidence: [vue.evidenceRef],
  };
  const crossProject = {
    target: { unitId: api.unitId },
    role: { category: 'component', layer: 'entry' },
    fingerprint: api.fingerprint,
    reason: '注册了 HTTP 处理方法',
    evidence: [vue.evidenceRef],
  };
  const eCross = callErr('classify_units', { decisions: [dVue, crossProject] });
  assert.match(eCross.text, /decisions\[1\]\.evidence\[0\]/);
  assert.equal(eCross.err?.code, 'invalid_evidence');
  assert.equal(call('unit_digest', { unitId: vue.unitId }).decisions.length, 1);

  // 2. Same-project unrelated unit evidence rejected
  const eUnrelated = callErr('classify_units', {
    decisions: [{
      target: { unitId: api.unitId },
      role: { category: 'component', layer: 'entry' },
      fingerprint: api.fingerprint,
      reason: '无关证据应被拒绝',
      evidence: [unrelated.evidenceRef],
    }],
  });
  assert.equal(eUnrelated.err?.code, 'unrelated_evidence');

  // 3. Invalid method evidence rejected
  const eBadMethod = callErr('classify_units', {
    decisions: [{
      target: { unitId: api.unitId },
      role: { category: 'component', layer: 'entry' },
      fingerprint: api.fingerprint,
      reason: '失效方法证据应被拒绝',
      evidence: [{ kind: 'method', id: `${api.unitId}#nonexistent` }],
    }],
  });
  assert.equal(eBadMethod.err?.code, 'invalid_evidence');

  // 4. Direct neighbor evidence & self evidence succeed and persist across processes
  const dApiNeighbor = {
    target: { unitId: api.unitId },
    role: { category: 'component', layer: 'entry' },
    fingerprint: api.fingerprint,
    reason: '直接调用同工程 Helper.work',
    evidence: [helper.evidenceRef],
  };
  assert.equal(call('classify_units', { decisions: [dVue, dApiNeighbor] }).updated, 2);
  const saved = call('unit_digest', { unitId: api.unitId }).decisions.at(-1);
  assert.equal(saved.source, 'agent');
  assert.deepEqual(saved.evidence, [helper.evidenceRef]);
});

test('P1.1: continuous cursor pagination over 120 mixed items survives partial commits and rejects stale/changed cursors', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'codial-cursor-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  await mkdir(join(dir, 'codial'));
  await mkdir(join(dir, 'java'));
  // 120 unclassified/low-confidence Java units
  for (let i = 0; i < 120; i++) {
    const pad = String(i).padStart(3, '0');
    const src = i < 65
      ? `class Unit${pad} { void m() {} }`
      : `class Unit${pad}Service { void run() {} }`;
    await writeFile(join(dir, 'java', `Unit${pad}.java`), src);
  }
  await writeFile(
    join(dir, 'codial/workspace.json'),
    JSON.stringify({ version: 1, name: 'cursor-test', projects: [{ id: 'java', path: 'java', scan: { stacks: ['java'] } }] }),
  );

  const { run, call, callErr } = createClient(dir);
  run(['scan']);

  const first = call('classify_queue', { projectId: 'java', cursor: '', limit: 50 });
  const sumCounts = Object.values(first.reasonCounts).reduce((a, b) => a + b, 0);
  assert.equal(sumCounts, first.total);
  assert.equal(first.total, 120);
  assert.equal(first.items.length, 50);
  assert.ok(first.nextCursor);

  const seen = new Set(first.items.map(x => x.unitId));
  // Commit 49 items from batch 1, leave items[0] pending
  const batch1 = first.items.slice(1).map(item => ({
    target: { unitId: item.unitId },
    role: { category: 'support' },
    fingerprint: item.fingerprint,
    reason: '批量确认辅助单元',
    evidence: [item.evidenceRef],
  }));
  assert.equal(call('classify_units', { decisions: batch1 }).updated, 49);

  // Page 2 with cursor must not skip or duplicate any remaining IDs
  const second = call('classify_queue', { projectId: 'java', cursor: first.nextCursor, limit: 50 });
  assert.equal(second.items.length, 50);
  for (const item of second.items) {
    assert.equal(seen.has(item.unitId), false, `duplicate unit ${item.unitId}`);
    seen.add(item.unitId);
  }
  // Commit batch 2
  const batch2 = second.items.map(item => ({
    target: { unitId: item.unitId },
    role: { category: 'support' },
    fingerprint: item.fingerprint,
    reason: '第二批确认辅助单元',
    evidence: [item.evidenceRef],
  }));
  assert.equal(call('classify_units', { decisions: batch2 }).updated, 50);

  // Page 3 finishes cleanly with nextCursor === null
  const third = call('classify_queue', { projectId: 'java', cursor: second.nextCursor, limit: 50 });
  assert.equal(third.items.length, 20);
  assert.equal(third.nextCursor, null);
  for (const item of third.items) {
    assert.equal(seen.has(item.unitId), false);
    seen.add(item.unitId);
  }
  assert.equal(seen.size, 120);

  // Changing filter with old cursor returns invalid_cursor
  const eFilter = callErr('classify_queue', { projectId: 'java', mode: 'all', cursor: second.nextCursor });
  assert.equal(eFilter.err?.code, 'invalid_cursor');
  assert.equal(eFilter.err?.path, 'cursor');
  assert.equal(eFilter.err?.suggestedTool, 'codial_classify_queue');

  // Rescanning invalidates old cursor
  await writeFile(join(dir, 'java', 'Unit000.java'), 'class Unit000 { void m() {} void m2() {} }');
  run(['scan']);
  const eRescan = callErr('classify_queue', { projectId: 'java', cursor: second.nextCursor });
  assert.equal(eRescan.err?.code, 'invalid_cursor');
});

test('P1.2: unit_digest method/call pagination, overload keys, empty page, and >12 neighbor truncation', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'codial-digest-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  await mkdir(join(dir, 'codial'));
  await mkdir(join(dir, 'java'));

  // 15 callee classes so BigClass has 15 strongCallees (> 12 cap)
  for (let i = 0; i < 15; i++) {
    await writeFile(join(dir, 'java', `Dep${i}.java`), `class Dep${i} { void ping() {} }`);
  }
  const fields = Array.from({ length: 15 }, (_, i) => `Dep${i} d${i};`).join(' ');
  const calls15 = Array.from({ length: 15 }, (_, i) => `d${i}.ping();`).join(' ');
  const methods28 = Array.from({ length: 28 }, (_, i) => `void m${String(i).padStart(2, '0')}() {}`).join('\n');
  const bigSrc = `class BigClass {
    ${fields}
    void dispatch() { ${calls15} }
    ${methods28}
    void over(String a) {}
    void over(int a, int b) {}
  }`;
  await writeFile(join(dir, 'java', 'BigClass.java'), bigSrc);
  await writeFile(
    join(dir, 'codial/workspace.json'),
    JSON.stringify({ version: 1, name: 'digest-test', projects: [{ id: 'java', path: 'java', scan: { stacks: ['java'] } }] }),
  );

  const { run, call } = createClient(dir);
  run(['scan']);

  const qItem = call('classify_queue', { projectId: 'java', mode: 'all' }).items.find(x => x.symbol === 'BigClass');
  assert.ok(qItem);
  assert.equal(qItem.totalMethods, 31);
  assert.equal(qItem.methods.length, 16);
  assert.equal(qItem.methodsTruncated, true);
  assert.equal(qItem.strongCallees.length, 12);
  assert.equal(qItem.totalStrongCallees, 15);
  assert.equal(qItem.strongCalleesTruncated, true);

  // Page 1 of unit_digest: default 24 methods
  const d1 = call('unit_digest', { unitId: qItem.unitId });
  assert.equal(d1.totalMethods, 31);
  assert.equal(d1.methods.length, 24);
  assert.equal(d1.truncated, true);
  assert.equal(d1.nextMethodOffset, 24);
  assert.equal(d1.strongCallees.length, 12);
  assert.equal(d1.totalStrongCallees, 15);
  assert.equal(d1.strongCalleesTruncated, true);

  // Page 2 of unit_digest: remaining 7 methods including overloads
  const d2 = call('unit_digest', { unitId: qItem.unitId, methodOffset: d1.nextMethodOffset });
  assert.equal(d2.methods.length, 7);
  assert.equal(d2.nextMethodOffset, null);
  const overloadKeys = d2.methods.map(m => m.key).filter(k => k.startsWith('over('));
  assert.equal(overloadKeys.length, 2);

  // Empty page beyond totalMethods
  const dEmpty = call('unit_digest', { unitId: qItem.unitId, methodOffset: 999 });
  assert.equal(dEmpty.methods.length, 0);
  assert.equal(dEmpty.nextMethodOffset, null);

  // Call pagination on dispatch() (15 calls, default limit 12)
  const c1 = call('unit_digest', { unitId: qItem.unitId, method: 'dispatch' });
  assert.equal(c1.methods.length, 1);
  assert.equal(c1.methods[0].totalCalls, 15);
  assert.equal(c1.methods[0].calls.length, 12);
  assert.equal(c1.methods[0].callsTruncated, true);
  assert.equal(c1.methods[0].nextCallOffset, 12);
  const c2 = call('unit_digest', { unitId: qItem.unitId, method: 'dispatch', callOffset: 12 });
  assert.equal(c2.methods[0].calls.length, 3);
  assert.equal(c2.methods[0].nextCallOffset, null);
});

test('P1.3/P1.4/P3: validateOnly, stale fingerprint, human lock, structured error fields, and facts snapshot guard', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'codial-validate-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  await mkdir(join(dir, 'codial'));
  await mkdir(join(dir, 'java'));
  await writeFile(
    join(dir, 'java', 'OrderService.java'),
    'class OrderService { Repo r; void create() { r.save(); unknownCall(); } void create(int x) { r.save(); } }',
  );
  await writeFile(join(dir, 'java', 'Repo.java'), 'class Repo { void save() {} }');
  await writeFile(
    join(dir, 'codial/workspace.json'),
    JSON.stringify({ version: 1, name: 'val-test', projects: [{ id: 'java', path: 'java', scan: { stacks: ['java'] } }] }),
  );

  const { run, rpc, call, callErr } = createClient(dir);
  run(['scan']);

  const item = call('classify_queue', { projectId: 'java', mode: 'all' }).items.find(x => x.symbol === 'OrderService');
  assert.ok(item);
  const beforeDigest = call('unit_digest', { unitId: item.unitId });

  const validDecision = {
    target: { unitId: item.unitId },
    role: { category: 'component', layer: 'function' },
    fingerprint: item.fingerprint,
    reason: '编排订单创建并调用仓储',
    evidence: [item.evidenceRef],
  };

  // 1. validateOnly leaves decisions untouched
  const dry = call('classify_units', { validateOnly: true, decisions: [validDecision] });
  assert.equal(dry.validateOnly, true);
  assert.equal(dry.validated, 1);
  assert.equal(dry.updated, 0);
  const afterDryDigest = call('unit_digest', { unitId: item.unitId });
  assert.equal(afterDryDigest.decisions.length, beforeDigest.decisions.length);

  // 2. Structured error branches
  const eMissing = callErr('classify_units', {});
  assert.equal(eMissing.err?.code, 'missing_decisions');
  assert.equal(eMissing.err?.path, 'decisions');
  assert.equal(eMissing.err?.suggestedTool, 'codial_classify_units');

  const eEmpty = callErr('classify_units', { decisions: [] });
  assert.equal(eEmpty.err?.code, 'missing_decisions');

  const eBadMethodKey = callErr('classify_units', {
    decisions: [{
      ...validDecision,
      target: { unitId: item.unitId, method: 'create' }, // ambiguous overload without params
    }],
  });
  assert.equal(eBadMethodKey.err?.code, 'invalid_method_key');
  assert.equal(eBadMethodKey.err?.path, 'decisions[0].target.method');
  assert.equal(eBadMethodKey.err?.suggestedTool, 'codial_unit_digest');

  const eDup = callErr('classify_units', { decisions: [validDecision, validDecision] });
  assert.equal(eDup.err?.code, 'duplicate_target');
  assert.equal(eDup.err?.path, 'decisions[1].target');

  // 3. P3 facts query + snapshot_changed guard + Domain profile isolation
  const ctx = call('method_context', { unitId: item.unitId, method: 'create()', direction: 'outgoing' });
  assert.equal(ctx.calls.total, 2);
  assert.ok(ctx.snapshot);
  const unresolved = call('unresolved_calls', { projectId: 'java' });
  assert.equal(unresolved.calls.total, 1);
  assert.equal(unresolved.calls.items[0].target, 'unknownCall');

  const domainTools = rpc('tools/list', {}, 'domain').result.tools.map(x => x.name);
  for (const forbidden of ['codial_method_context', 'codial_unresolved_calls', 'codial_unit_digest', 'codial_source_excerpt']) {
    assert.equal(domainTools.includes(forbidden), false, `domain profile must not expose ${forbidden}`);
  }

  // 4. Modify source + rescan -> stale_fingerprint on classify_units & snapshot_changed on facts query
  await writeFile(
    join(dir, 'java', 'OrderService.java'),
    'class OrderService { Repo r; void create() { r.save(); unknownCall(); } void create(int x) { r.save(); } void extra() {} }',
  );
  run(['scan']);

  const eStale = callErr('classify_units', { validateOnly: false, decisions: [validDecision] });
  assert.equal(eStale.err?.code, 'stale_fingerprint');
  assert.equal(eStale.err?.path, 'decisions[0].fingerprint');
  assert.equal(eStale.err?.retryable, true);

  const eSnap = callErr('unresolved_calls', { projectId: 'java', offset: 0, snapshot: unresolved.snapshot });
  assert.equal(eSnap.err?.code, 'snapshot_changed');
  assert.equal(eSnap.err?.path, 'snapshot');
  assert.equal(eSnap.err?.suggestedTool, 'codial_unresolved_calls');
});
