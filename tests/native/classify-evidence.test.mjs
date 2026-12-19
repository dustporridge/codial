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

test('classification evidence round-trips across MCP processes and stays project scoped', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'codial-evidence-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const fixtures = [
    ['vue', 'Panel.vue', '<script setup lang="ts">function load(){ return fetch("/items") }</script>'],
    ['java', 'Api.java', '@RestController class Api { @GetMapping("/items") String get(){return "ok";} }'],
    ['python', 'api.py', 'from fastapi import FastAPI\napp=FastAPI()\n@app.get("/items")\ndef get(): return []\n'],
  ];
  await mkdir(join(dir, 'codial'));
  for (const [id, file, source] of fixtures) {
    await mkdir(join(dir, id));
    await writeFile(join(dir, id, file), source);
  }
  const projects = fixtures.map(([id]) => ({ id, path: id, scan: { stacks: [id] } }));
  await writeFile(join(dir, 'codial/workspace.json'), JSON.stringify({ version: 1, name: 'test', projects }));
  const run = (args, input) => execFileSync(binary, [...args, '--root', dir], {
    encoding: 'utf8', input, timeout: 15000, env: { ...process.env, CODIAL_HOME: join(dir, 'home') },
  });
  run(['scan']);
  function call(name, args) {
    const params = { name: 'codial_' + name, arguments: args };
    const req = JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params });
    const { result, error } = JSON.parse(run(['mcp', '--profile', 'classify'], req + '\n'));
    assert.equal(error, undefined);
    const text = result.content[0].text;
    if (result.isError) throw new Error(text);
    return JSON.parse(text);
  }
  const decisions = projects.map(({ id }) => {
    const { items } = call('classify_queue', { projectId: id, mode: 'all' });
    const { unitId, evidenceRef, fingerprint } = items[0];
    assert.deepEqual(evidenceRef, { kind: 'unit', id: unitId });
    return {
      target: { unitId }, role: { category: 'component', layer: id === 'vue' ? 'function' : 'entry' },
      fingerprint, reason: id === 'vue' ? '组件直接请求数据' : '注册了 HTTP 处理方法', evidence: [evidenceRef],
    };
  });
  const wrongProject = { ...decisions[1], evidence: decisions[0].evidence };
  assert.throws(() => call('classify_units', { decisions: [decisions[0], wrongProject] }), /decisions\[1\]\.evidence\[0\]/);
  assert.equal(call('unit_digest', decisions[0].target).decisions.length, 1);
  assert.equal(call('classify_units', { decisions }).updated, projects.length);
  for (const { target, evidence } of decisions) {
    const saved = call('unit_digest', target).decisions.at(-1);
    assert.equal(saved.source, 'agent');
    assert.deepEqual(saved.evidence, evidence);
  }
});
