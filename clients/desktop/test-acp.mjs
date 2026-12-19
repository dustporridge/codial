// Run from clients/desktop after building the debug server. No real providers involved.
import { execFileSync, spawn } from 'node:child_process';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { once } from 'node:events';
const root = await mkdtemp(join(tmpdir(), 'codial-desktop-acp-'));
const binary = process.env.CODIAL_TEST_BINARY || resolve('../../server/target/debug', process.platform === 'win32' ? 'codial.exe' : 'codial');
const env = { ...process.env, CODIAL_HOME: join(root, 'home') };
const auth = join(root, 'authorized');

execFileSync(binary, ['init', '--root', root], {env});
const server = spawn(binary, ['serve', '--no-static', '--root', root, '--port', '0'], {env, stdio:['ignore','ignore','pipe']});
try {
    const url = await new Promise((ok, fail) => {
        let log = '';
        const timer = setTimeout(() => fail(new Error(log || 'server timeout')), 12000);
        server.stderr.on('data', b => {
            log += b;
            const m = log.match(/http:\/\/127\.0\.0\.1:\d+(?=\s)/);
            if (m) {clearTimeout(timer); ok(m[0]);}
        });
        server.once('error', fail);
    });
    const res = await fetch(url + '/api/acp/agents/desktop-fixture', {
        method: 'PUT', headers: {'Content-Type':'application/json'},
        body: JSON.stringify({id:'desktop-fixture', name:'Desktop fixture', command:process.execPath,
            args:[resolve('../../tests/native/fixtures/acp-agent.mjs'), auth], permissionPolicy:'ask-all'})
    });
    if (!res.ok) throw new Error(await res.text());
    const test = spawn('cargo', ['test','--locked','--offline','mock_acp_round_trip','--','--ignored','--nocapture'],
        {stdio:'inherit', env:{...env,CODIAL_FIXTURE_URL:url},timeout:120000});
    process.exitCode=(await once(test,'exit'))[0] ?? 1;
    if (process.exitCode === 0) {
        const prompt = await readFile(auth + '.prompt', 'utf8');
        if (!prompt.includes('codial_work_domain_plan_context')) throw Error('Missing work domain ACP instructions');
        const servers = JSON.parse(await readFile(auth + '.servers', 'utf8'));
        const builtin = servers.find(s => s.name === 'codial');
        if (!builtin || resolve(builtin.command) !== resolve(binary)) throw Error('Unexpected built-in MCP executable');
        const input = JSON.stringify({jsonrpc:'2.0', id:1, method:'tools/list'}) + '\n';
        const {result} = JSON.parse(execFileSync(binary, builtin.args, {env, input, encoding:'utf8'}));
        for (const name of ['work_domains','work_domain_context','work_domain_plan_context','work_domain_plan_propose','work_domain_plan_apply']) {
            if (!result.tools.some(t => t.name === 'codial_' + name)) throw Error('Missing MCP tool ' + name);
        }
    }
} finally {
    if (server.exitCode === null && server.signalCode === null) {
        const closed = once(server, 'close');
        server.kill();
        await closed;
    }
    await rm(root, {recursive:true, force:true, maxRetries:3});
}
