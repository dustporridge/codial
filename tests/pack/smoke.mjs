import { DatabaseSync } from 'node:sqlite';
import { execFileSync, fork } from 'node:child_process';
import { once } from 'node:events';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { mkdirSync, mkdtempSync, rmSync, readFileSync, writeFileSync, existsSync } from 'node:fs';
import { strict as assert } from 'node:assert';
import { sha256, host, binaryName, inputs, verify } from '../../tooling/client-kit/artifacts.mjs';

const tmp = mkdtempSync(join(tmpdir(), 'codial-npm-'));
const env = { ...process.env, CODIAL_HOME: join(tmp, 'home') };
delete env.CODIAL_WORKSPACE;
const npm = (cwd, args) => execFileSync(process.execPath, [process.env.npm_execpath, ...args],
  { cwd, env, encoding: 'utf8', maxBuffer: 4 * 1024 * 1024 });

async function withServer(bin, cwd, check) {
  const child = fork(bin, ['serve', '--port', '0'], { cwd, env, silent: true, windowsHide: true });
  let timer;
  try {
    const url = await new Promise((resolve, reject) => {
      let log = '';
      timer = setTimeout(() => reject(new Error(log || 'No listening address')), 10000);
      child.once('error', reject);
      child.once('exit', () => reject(new Error(log || 'Server exited')));
      child.stderr.on('data', chunk => {
        log += chunk;
        const match = log.match(/http:\/\/127\.0\.0\.1:\d+(?=\s)/);
        if (match) resolve(match[0]);
      });
    });
    await check(url);
  } finally {
    clearTimeout(timer);
    if (child.connected) child.disconnect();
    if (child.exitCode === null && child.signalCode === null) await once(child, 'exit');
  }
}

try {
  const packed = process.argv[2] ? resolve(process.argv[2]) :
    join(tmp, npm(fileURLToPath(new URL('../../clients/web/',import.meta.url)), ['pack', '--silent', '--pack-destination', tmp]).trim().split(/\r?\n/).at(-1));
  writeFileSync(join(tmp, 'package.json'), '{"private":true}');
  npm(tmp, ['install', '--no-audit', '--no-fund', '--offline', '--ignore-scripts', packed]);
  const base = join(tmp, 'node_modules', '@dustporridge', 'codial');
  const meta = JSON.parse(readFileSync(join(base, 'package.json'), 'utf8'));
  assert.deepEqual(meta.dependencies || {}, {});
  for (const f of ['dist/core', 'src', 'node_modules']) assert.ok(!existsSync(join(base, f)));
  const exe = join(base, 'dist/server', host, binaryName(host));
  const expected = verify(inputs(), 'release', host);
  assert.equal(sha256(exe), expected.meta.sha256);
  const bundled = join(base,'dist/server',host);
  assert.deepEqual(JSON.parse(readFileSync(join(bundled,'manifest.json'),'utf8')),expected.meta);
  assert.equal(sha256(join(bundled,'openapi.json')),expected.meta.openapiSha256);
  const bin = join(base, 'bin/codial.js');
  const cli = (cwd, args, input) => execFileSync(process.execPath, [bin, ...args],
    { cwd, env, input, encoding: 'utf8', stdio: ['pipe', 'pipe', 'pipe'], timeout: 10000 });
  cli(tmp, ['init']);
  assert.equal(JSON.parse(cli(tmp, ['status'])).totals.units, 0);
  execFileSync(process.execPath, ['--input-type=module', '-e',
    "import {CodialClient} from '@dustporridge/codial'; if(!CodialClient)process.exit(1)"], { cwd: tmp, env });

  const { CodialClient } = await import(pathToFileURL(join(base, 'dist/http/client.js')).href);
  const launch = join(tmp, 'launch');
  const app = join(tmp, 'orders');
  const broken = join(tmp, 'broken');
  for (const path of [launch, app, broken]) mkdirSync(path);
  writeFileSync(join(app, 'OrderController.java'),
    '@RestController class OrderController { OrderService s; @GetMapping("/orders") public String list() {return s.list();} }');
  writeFileSync(join(app, 'OrderService.java'), '@Service class OrderService {public String list(){return "ok";}}');
  writeFileSync(join(broken, 'Broken.java'), 'public class Broken {}');
  let workspace;
  await withServer(bin, launch, async url => {
    const api = new CodialClient({ url });
    assert.match(await fetch(url).then(r => r.text()), /<script/);
    assert.equal((await api.workspace()).root, '');
    workspace = await api.createDefaultWorkspace({ baseDir:tmp, name: '订单工作区' });
    await api.switchWorkspace(workspace.root);
    const [project] = await api.addProject({ path: app, scan: true });
    assert.equal((await api.entries())[0].path, '/orders');
    const [chain] = await api.functionalChains(project.id);
    assert.equal(chain.anchorMethod, 'list');
    assert.equal((await api.relations(chain.id)).nodes.length, 2);
    assert.equal((await api.domains()).domains[0].chainIds[0].chainId, chain.id);
    // Force a write failure inside the registration + snapshot transaction.
    const db = new DatabaseSync(join(workspace.root,'.codial','state.sqlite3'));
    try {
      db.exec("CREATE TRIGGER refuse_insert BEFORE INSERT ON analysis_rows BEGIN SELECT RAISE(ABORT,'snapshot rejected'); END");
      await assert.rejects(api.addProject({ path: broken, scan: true }), /snapshot rejected/);
      assert.equal(db.prepare("SELECT json_array_length(body,'$.projects') AS n FROM workspace_config").get().n,1);
    } finally { db.close(); }
    assert.deepEqual(await api.projects(), [project]);
    assert.equal(JSON.parse(cli(launch, ['status'])).totals.units, 2);
    assert.throws(() => cli(launch, ['project', 'remove', project.id]), /--root/);
    const request = { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'codial_status', arguments: {} } };
    const mcp = JSON.parse(cli(launch, ['mcp'], JSON.stringify(request) + '\n'));
    assert.equal(JSON.parse(mcp.result.content[0].text).totals.units, 2);
  });
  await withServer(bin, launch, async url => {
    const api = new CodialClient({ url });
    assert.equal((await api.workspace()).root, workspace.root);
    assert.equal((await api.projects()).length, 1);
    assert.equal((await api.units()).length, 2);
  });
  console.log('npm 离线安装、CLI、HTTP SDK、Web 启动、首次扫描与回滚、MCP 和工作区恢复通过', packed);
} finally {
  rmSync(tmp, { recursive: true, force: true, maxRetries: 3 });
}
