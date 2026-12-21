// Run from clients/desktop after building the debug server. No real providers involved.
import { execFileSync, spawn } from 'node:child_process';
import { mkdtemp, readFile, rm, mkdir, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { once } from 'node:events';
const root = await mkdtemp(join(tmpdir(), 'codial-desktop-acp-'));
const binary = process.env.CODIAL_TEST_BINARY || resolve('../../server/target/debug', process.platform === 'win32' ? 'codial.exe' : 'codial');
const env = { ...process.env, CODIAL_HOME: join(root, 'home') };
const auth = join(root, 'authorized');

const project = join(root, 'sample');
await mkdir(project);
await writeFile(join(project, 'app.py'), 'from fastapi import FastAPI\napp = FastAPI()\n@app.get("/ping")\ndef ping():\n    return "ok"\n');
execFileSync(binary, ['init', '--root', root, '--project', project], {env});
execFileSync(binary, ['scan', '--root', root], {env});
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
    async function run(name) {
        const test = spawn('cargo', ['test','--locked','--offline',name,'--','--ignored','--nocapture'],
            {stdio:'inherit', env:{...env,CODIAL_FIXTURE_URL:url,CODIAL_SERVER_URL:url},timeout:120000});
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
    async function verifyProjectWorkbenches() {
        const post = async (path, data) => {
            const res = await fetch(url + path, {method: 'POST', headers: {'Content-Type':'application/json'}, body: JSON.stringify(data)});
            if (!res.ok) throw Error(await res.text());
            return res.json();
        };
        const get = async path => {
            const res = await fetch(url + path);
            if (!res.ok) throw Error(await res.text());
            return res.json();
        };
        const {root, workspace: {projects}} = await get('/api/workspace');
        const projectIds = projects.map(p => p.id);
        const a = await post('/api/workbenches', {root, name:'A', projectIds});
        const b = await post('/api/workbenches', {root, name:'B', projectIds:[]});
        const read = id => get('/api/workbench?workbenchId=' + id);
        const first = await read(a.id);
        if (first.projects.length !== 1 || !first.modules.length || (await read(b.id)).modules.length)
            throw Error('Unexpected workbench membership');
        const {workbenches} = await get('/api/workbench');
        const second = workbenches.find(w => w.id === b.id);
        await post('/api/workbenches', {root, id:b.id, version:second.version, name:'B renamed', projectIds});
        const domain = {id:'shared-a', name:'Ping', members:[{projectId:projectIds[0], moduleId:first.modules[0].id, scope:'all', role:'core'}]};
        await post('/api/business-domains/save', {root, workbenchId:a.id, revision:first.revision, domain});
        const other = await read(b.id);
        if ((await read(a.id)).businessDomains.length !== 1 || other.businessDomains.length || !other.modules.length)
            throw Error('Unexpected workbench domain scope');
        const sync = await get('/api/sync-state?workbenchId=' + b.id);
        if (sync.revision !== other.revision) throw Error('Mismatch between sync state and workbench');
        const {targets} = await get('/api/specs');
        if (targets.filter(t => t.scope.kind === 'workbench').length !== 2 || targets.some(t => t.scope.kind === 'workspace'))
            throw Error('Unexpected project document targets');
    }
    await verifyProjectWorkbenches();
    await run('live_workbench');
    await run('mock_acp_round_trip');
    const prompt = await readFile(auth + '.prompt', 'utf8');
    if (!prompt.includes('codial_business_domain_plan_context')) throw Error('Missing business domain ACP instructions');
    const plan = await builtinTools();
    for (const name of ['business_domains','business_domain_plan_context','business_domain_plan_propose','business_domain_plan_patch','business_domain_plan_apply']) {
        if (!plan.has('codial_' + name)) throw Error('Missing MCP tool ' + name);
    }
    await run('mock_spec_round_trip');
    const spec = await builtinTools();
    for (const name of ['codial_spec_get', 'codial_spec_context']) {
        if (!spec.has(name)) throw Error('Missing Spec tool ' + name);
    }
    const readOnly = new Set(['spec_get','spec_context','project_profile','functional_chains','business_domain_context','contract_matches','relations'].map(name => 'codial_' + name));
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
