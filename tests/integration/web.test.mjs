import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, mkdir, writeFile, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';

test('bundled Web, SDK and application share one workspace', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'codial-web-test-'));
  process.env.CODIAL_HOME = join(dir, 'home');
  let server;
  try {
    await mkdir(join(dir, 'codial'));
    await mkdir(join(dir, 'app'));
    await writeFile(join(dir, 'codial/workspace.json'), JSON.stringify({
      version: 1, name: 'smoke', projects: [{ id: 'app', name: 'app', path: 'app', scan: { stacks: ['java'] } }],
      modules: [], databases: [], standards: [], staleDays: 14,
    }));
    await writeFile(join(dir, 'app/Order.java'), 'public class Order { public int id; }');
    const { startServer, createCodial } = await import('../../clients/web/dist/core/index.js');
    const { CodialClient } = await import('../../clients/web/dist/http/client.js');
    await createCodial(dir).scan();
    server = await startServer({
      root: dir, host: '127.0.0.1', port: 0, allowedRoots: [dir],
      staticDir: fileURLToPath(new URL('../../clients/web/dist/web/', import.meta.url)),
    });
    const url = 'http://127.0.0.1:' + server.address().port;
    const response = await fetch(url);
    assert.equal(response.status, 200);
    assert.match(await response.text(), /<script/);
    const client = new CodialClient({url});
    assert.ok((await client.units()).some(u => u.file === 'Order.java'));
  } finally {
    if (server) await new Promise(resolve => server.close(resolve));
    await rm(dir, { recursive: true, force: true });
  }
});
