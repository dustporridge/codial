// Run after building the debug server. No real providers involved.
import { execFileSync, spawn } from 'node:child_process';
import { mkdtemp, readFile, rm, mkdir, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { once } from 'node:events';
// Compile before starting the fixture. A cold GPUI build can take several minutes.
const desktop = resolve(import.meta.dirname, '../../clients/desktop');
const runner = process.env.CODIAL_DESKTOP_TEST_BINARY || buildRunner();
function buildRunner() {
    const artifacts = execFileSync('cargo', ['test', '--locked', '--no-run', '--message-format=json-render-diagnostics'], {
        cwd: desktop, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 16 * 1024 * 1024
    });
    return artifacts.trim().split('\n').map(line => JSON.parse(line))
        .find(a => a.target?.name === 'codial-desktop' && a.profile?.test && a.executable)?.executable;
}
if (!runner) throw Error('Missing desktop test executable');
const tests = execFileSync(runner, ['--list'], {cwd: desktop, encoding: 'utf8'}).split(/\r?\n/);
const root = await mkdtemp(join(tmpdir(), 'codial-desktop-acp-'));
const binary = process.env.CODIAL_TEST_BINARY || resolve(import.meta.dirname, '../../server/target/debug', process.platform === 'win32' ? 'codial.exe' : 'codial');
const env = { ...process.env, CODIAL_HOME: join(root, 'home') };
const auth = join(root, 'authorized');
delete env.CODIAL_WORKSPACE;

const project = join(root, 'sample');
await mkdir(project);
await writeFile(join(project, 'app.py'), 'from fastapi import FastAPI\napp = FastAPI()\n@app.get("/ping")\ndef ping():\n    return "ok"\n');
execFileSync(binary, ['init', '--root', root, '--project', project], {env});
execFileSync(binary, ['scan', '--root', root], {env});
const server = spawn(binary, ['serve', '--no-static', '--port', '0'], {cwd:project, env, stdio:['ignore','ignore','pipe']});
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
    const closed = await (await fetch(url + '/api/workspace')).json();
    if (closed.root || closed.workspace !== null) throw Error('Expected first launch without a default workspace');
    const opened = await fetch(url + '/api/workspace', {
        method: 'POST', headers: {'Content-Type':'application/json'}, body: JSON.stringify({root, initialize:true})
    });
    if (!opened.ok) throw Error(await opened.text());
    const res = await fetch(url + '/api/acp/agents/desktop-fixture', {
        method: 'PUT', headers: {'Content-Type':'application/json'},
        body: JSON.stringify({id:'desktop-fixture', name:'Desktop fixture', command:process.execPath,
            args:[resolve(import.meta.dirname, '../native/fixtures/acp-agent.mjs'), auth], permissionPolicy:'ask-all'})
    });
    if (!res.ok) throw new Error(await res.text());
    async function run(name) {
        const matches = tests.filter(line => line.endsWith('::' + name + ': test'));
        if (matches.length !== 1) throw Error('Expected one test for ' + name);
        const test = spawn(runner, [matches[0].replace(/: test$/, ''), '--exact', '--ignored', '--nocapture'],
            {cwd:desktop, stdio:'inherit', env:{...env,CODIAL_FIXTURE_URL:url,CODIAL_SERVER_URL:url},timeout:120000});
        if ((await once(test,'exit'))[0] !== 0) throw new Error(name + ' failed');
    }
    async function builtinTools() {
        const servers = JSON.parse(await readFile(auth + '.servers', 'utf8'));
        const builtin = servers.find(s => s.name === 'codial');
        if (!builtin || resolve(builtin.command) !== resolve(binary)) throw Error('Unexpected built-in MCP executable');
        const input = JSON.stringify({jsonrpc:'2.0', id:1, method:'tools/list'}) + '\n';
        const {result} = JSON.parse(execFileSync(binary, builtin.args, {env, input, encoding:'utf8'}));
        return new Set(result.tools.map(t => t.name));
    }
    async function verifyKnowledgeAndCatalog() {
        const request = async (path, body) => {
            const response = await fetch(url + path, body && {
                method: 'POST', headers: {'Content-Type':'application/json'}, body: JSON.stringify(body)
            });
            if (!response.ok) throw Error(await response.text());
            return response.json();
        };
        const {workspace, targets, documentTypes} = await request('/api/specs');
        if (documentTypes.filter(t => t.required).length !== 2 || documentTypes.length !== 7)
            throw Error('Unexpected document catalog');
        const {scope} = targets.find(t => t.scope.kind === 'project');
        const endpoint = '/api/knowledge';
        const query = endpoint + '?' + new URLSearchParams({workspace, scope:JSON.stringify(scope)});
        const {base, stamp, facts} = await request(query);
        if (!Object.keys(facts.analysis.unitCountByStack).length) throw Error('Missing project facts');
        const note = {workspace, scope, base, stamp};
        const draft = await request(endpoint, {...note, action:'generate', agentId:'desktop-fixture'});
        if (draft.content || draft.proposal.content !== '# Draft') throw Error('Expected a pending draft');
        const {proposal} = await request(query);
        await request(endpoint, {...note, action:'adopt', proposalId:proposal.id});
        if ((await request(query)).content !== '# Draft') throw Error('Lost knowledge document');
    }
    // Use real HTTP and a scanned project, without touching the user's workspace.
    async function verifyWorkspaceWorkbench() {
        const get = async path => {
            const res = await fetch(url + path);
            if (!res.ok) throw Error(await res.text());
            return res.json();
        };
        const board = await get('/api/workbench');
        if (board.projects.length !== 1 || !board.modules.length || 'businessDomains' in board)
            throw Error('Expected automatic module projection without business domains');
        const sync = await get('/api/sync-state');
        if (sync.revision !== board.revision) throw Error('Mismatch between sync state and workbench');
        const {targets} = await get('/api/specs');
        if (targets.filter(t => t.scope.kind === 'workspace').length !== 1 || targets.some(t => t.scope.kind === 'workbench'))
            throw Error('Unexpected project document targets');
    }
    await verifyWorkspaceWorkbench();
    await run('live_workbench');
    await run('mock_acp_round_trip');
    // Only the first turn carries the context unless the workspace context changes.
    const prompt = await readFile(auth + '.hello-prompt', 'utf8');
    if (!prompt.includes('[Codial Workspace Context]') || prompt.includes('codial_business_domain')) throw Error('Unexpected module planning instructions');
    const plan = await builtinTools();
    if ([...plan].some(name => name.startsWith('codial_business_domain'))) throw Error('Obsolete planning tools');
    for (const name of ['layer_status','classify_queue','module_plan_context','module_plan_propose']) {
        if (!plan.has('codial_' + name)) throw Error('Missing MCP tool ' + name);
    }
    await run('mock_spec_round_trip');
    const spec = await builtinTools();
    for (const name of ['codial_spec_get', 'codial_spec_context']) {
        if (!spec.has(name)) throw Error('Missing Spec tool ' + name);
    }
    const readOnly = new Set(['spec_get','spec_context','note_sync_state','project_profile','functional_chains','contract_matches','relations'].map(name => 'codial_' + name));
    for (const name of spec) {
        if (!readOnly.has(name)) throw Error('Unexpected Spec tool ' + name);
    }
    await verifyKnowledgeAndCatalog();
} finally {
    if (server.exitCode === null && server.signalCode === null) {
        const closed = once(server, 'close');
        server.kill();
        await closed;
    }
    await rm(root, {recursive:true, force:true, maxRetries:3});
}
