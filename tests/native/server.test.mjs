import { DatabaseSync as Database } from 'node:sqlite';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, mkdir, writeFile, rm, readFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import {createRequire} from 'node:module';
import {host,inputs,verify} from '../../tooling/client-kit/artifacts.mjs';

const requireClient = createRequire(new URL('../../clients/package.json',import.meta.url));
const sdk = new URL('../../clients/sdk/',import.meta.url);
requireClient('esbuild').buildSync({
  entryPoints:[fileURLToPath(new URL('src/sdk/index.ts',sdk))],
  outfile:fileURLToPath(new URL('dist/native-test.mjs',sdk)),
  bundle:true,format:'esm',platform:'node',
});
const {CodialClient}=await import(new URL('dist/native-test.mjs',sdk));
const binary=process.env.CODIAL_TEST_BINARY ?? verify(inputs(),'release',host,requireClient('./sdk/src/generated/compat.json')).binary;

function start(dir,...args) {
    return startWithEnv(dir,{...process.env,CODIAL_HOME:join(dir,'home')}, ...args);
}

function startWithEnv(dir,env,...args) {
    const child = spawn(binary,['serve','--root',dir,'--port','0','--no-static',...args],{stdio:['ignore','ignore','pipe'],env});
    const ready = new Promise((resolve,reject) => {
      let log = '';
      const timeout = setTimeout(() => reject(new Error(log || 'no listening address')),10000);
      child.once('error',reject);
      child.once('exit',() => {clearTimeout(timeout); reject(new Error(log));});
      child.stderr.on('data',chunk => {
        log += chunk;
        const match = log.match(/http:\/\/127\.0\.0\.1:\d+(?=\s)/);
        if (match) { clearTimeout(timeout); resolve(match[0]); }
      });
    });
    return {child,ready};
}

async function stop(child) {
  if (child?.pid && child.exitCode === null && child.signalCode === null) {
    const stopped = once(child,'exit');
    child.kill();
    await stopped;
  }
}

test('ACP managed setup saves only verified agents and reuses installations', {timeout:30000}, async () => {
  const dir = await mkdtemp(join(tmpdir(), 'codial acp setup '));
  const fixture = fileURLToPath(new URL('./fixtures/acp-agent.mjs',import.meta.url));
  const win = process.platform === 'win32';
  const fakeBin = join(dir,'executables');
  await mkdir(fakeBin);
  const env = {CODIAL_HOME:join(dir,'home'), PATH:fakeBin, HOME:dir, USERPROFILE:dir,
    APPDATA:dir, TEMP:dir, TMP:dir, SystemRoot:process.env.SystemRoot, ComSpec:process.env.ComSpec};
  // Only a local npm stand-in is on PATH. It emits the platform's usual bin shim.
  const shim = win ? '@echo off\r\n"'+process.execPath+'" "'+fixture+'" "'+join(dir,'auth')+'"\r\n'
    : '#!/bin/sh\nexec "'+process.execPath+'" "'+fixture+'" "'+join(dir,'auth')+'"\n';
  await writeFile(join(dir,'install.cjs'), `
    const fs = require('node:fs');
    if (!process.argv.includes('--global=false') || process.argv[process.argv.indexOf('--prefix')+1]!=='.') process.exit(3);
    if (!process.argv.at(-1).startsWith('@agentclientprotocol/codex-acp@')) process.exit(2);
    fs.mkdirSync('node_modules/.bin',{recursive:true});
    fs.writeFileSync('node_modules/.bin/codex-acp${win?'.cmd':''}',${JSON.stringify(shim)},{mode:0o755});
  `);
  await writeFile(join(fakeBin,win?'npm.cmd':'npm'),
    win ? '@echo off\r\n"'+process.execPath+'" "'+join(dir,'install.cjs')+'" %*\r\n'
        : '#!/bin/sh\nexec "'+process.execPath+'" "'+join(dir,'install.cjs')+'" "$@"\n',{mode:0o755});
  let child;
  try {
    execFileSync(binary,['init','--root',dir],{env});
    const server=startWithEnv(dir,env);
    child=server.child;
    const base=(await server.ready)+'/api/acp/';
    const setup=async body=>{
      const res=await fetch(base+'agents/codex/setup',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
      const data=await res.json();
      assert.ok(res.ok,JSON.stringify(data));
      return data;
    };
    const agents=async()=> (await fetch(base+'agents')).json();
    const runSetupTask=async body=>{
      const res=await fetch(base+'agents/codex/tasks',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
      assert.ok(res.ok);
      const {id}=await res.json();
      for(let i=0;i<150;i++){
        const t=(await (await fetch(base+'tasks')).json()).codex;
        if(t.id===id && !['running','saving'].includes(t.status)) return t;
        await new Promise(resolve=>setTimeout(resolve,50));
      }
      assert.fail('setup timeout');
    };
    const installed=await runSetupTask({install:true});
    assert.equal(installed.stage,'installed');
    assert.equal(installed.status,'completed');
    assert.equal(installed.result,null);
    assert.equal((await agents()).agents.length,0);
    assert.equal((await setup({install:true})).installed,true);
    assert.equal((await setup({})).authRequired,true);
    assert.equal((await agents()).agents.length,0);
    assert.equal((await setup({methodId:'browser'})).ok,true);
    assert.equal((await agents()).defaultAgentId,'codex');
    const methods=await runSetupTask({methodsOnly:true});
    assert.equal(methods.status,'waiting');
    assert.ok(methods.result.authMethods.some(m=>m.id==='browser'));
    assert.equal((await runSetupTask({})).result.ok,true);
    assert.equal((await setup({})).ok,true);
    const initial=(await agents()).agents[0];
    const legacy={...initial,name:'My Codex',command:'npx',args:['-y','@zed-industries/codex-acp']};
    const saved=await fetch(base+'agents/codex',{method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify(legacy)});
    assert.ok(saved.ok);
    const discover=async()=> (await (await fetch(base+'discover')).json()).discovered.find(d=>d.id==='codex');
    assert.equal((await discover()).upgradeAvailable,true);
    const task=await fetch(base+'agents/codex/tasks',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({install:true})});
    assert.ok(task.ok);
    for(let i=0;i<100;i++){
      const t=(await (await fetch(base+'tasks')).json()).codex;
      if(t.status==='completed')break;
      assert.ok(['running','saving'].includes(t.status),t.message);
      await new Promise(resolve=>setTimeout(resolve,50));
    }
    assert.equal((await discover()).upgradeAvailable,false);
    const {lastVerified:_a,...actualAgent}=(await agents()).agents[0];
    const {lastVerified:_b,...expectedAgent}={...initial,name:'My Codex'};
    assert.deepEqual(actualAgent,expectedAgent);
    const original=(await discover()).activeVersion;
    assert.ok(original);
    await writeFile(join(env.CODIAL_HOME,'acp-registry-v1.json'),JSON.stringify({
      agents:[{version:'99.0.1',distribution:{npx:{package:'@agentclientprotocol/codex-acp@99.0.1'}}}]
    }));
    const updates=await fetch(base+'updates',{method:'POST',headers:{'Content-Type':'application/json'},body:'{"force":false}'});
    assert.equal((await updates.json()).discovered.find(d=>d.id==='codex').latestVersion,'99.0.1');
    const managed = join(env.CODIAL_HOME,'agents','codex');
    const missing = path => assert.rejects(readFile(path), {code:'ENOENT'});
    const marker = v => join(managed,v,'.codial-install');
    const external=join(fakeBin,win?'codex-acp.cmd':'codex-acp');
    await writeFile(external,shim,{mode:0o755});
    const credential=await readFile(join(dir,'auth'),'utf8');
    assert.equal((await discover()).upgradeAvailable,true);
    // A failed npm process must leave the working command and credentials alone.
    const installer=join(dir,'install.cjs');
    const installScript=await readFile(installer,'utf8');
    await writeFile(installer,'process.exit(17)');
    assert.equal((await runSetupTask({action:'update'})).status,'failed');
    assert.equal((await discover()).activeVersion,original);
    assert.equal((await agents()).agents[0].command,expectedAgent.command);
    await missing(marker('99.0.1'));
    // A package may install successfully but fail to speak ACP.
    await writeFile(installer, installScript.replace(JSON.stringify(shim),JSON.stringify(win?'@exit /b 1':'#!/bin/sh\nexit 1')));
    assert.equal((await runSetupTask({action:'update'})).status,'failed');
    assert.equal((await discover()).activeVersion,original);
    await missing(marker('99.0.1'));
    await writeFile(installer,installScript);
    // Simulate a legacy installation. Only verified, owned versions may be pruned.
    const legacyBin=join(managed,'0.0.1','node_modules','.bin');
    await mkdir(legacyBin,{recursive:true});
    await writeFile(join(legacyBin,win?'codex-acp.cmd':'codex-acp'),shim,{mode:0o755});
    await writeFile(marker('0.0.1'),'codex@0.0.1');
    const updated=await runSetupTask({action:'update'});
    assert.equal(updated.status,'completed',updated.message);
    assert.equal((await discover()).activeVersion,'99.0.1');
    await missing(marker(original));
    await missing(marker('0.0.1'));
    assert.equal((await runSetupTask({action:'update'})).status,'failed');
    const auth=join(env.CODIAL_HOME,'auth','codex');
    await mkdir(auth,{recursive:true});
    await writeFile(join(auth,'session'),'test');
    const other=join(env.CODIAL_HOME,'auth','other');
    await mkdir(other,{recursive:true});
    await writeFile(join(other,'session'),'other');
    const post=async (route,body)=>{
      const res=await fetch(base+route,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
      assert.ok(res.ok,await res.clone().text());
      return res.json();
    };
    const {sessionId}=await post('sessions',{agentId:'codex',scope:'workspace'});
    const route='sessions/'+sessionId;
    assert.equal((await runSetupTask({action:'uninstall',clearData:true})).status,'failed');
    assert.equal(await readFile(join(auth,'session'),'utf8'),'test');
    const response=await fetch(base+route+'/events',{signal:AbortSignal.timeout(8000)});
    const reader=response.body.pipeThrough(new TextDecoderStream()).getReader();
    await post(route+'/prompt',{content:'say-hello'});
    let output='';
    while(!output.includes('"done"')) {
      const message=await reader.read();
      assert.ok(!message.done);
      output+=message.value;
    }
    await reader.cancel();
    assert.ok((await fetch(base+route,{method:'DELETE'})).ok);
    const chatIds=()=>{
      const db=new Database(join(dir,'.codial','state.sqlite3'),{readOnly:true});
      try {return db.prepare('SELECT chat_id FROM agent_chats WHERE agent_id=?').all('codex').map(row=>row.chat_id);}
      finally {db.close();}
    };
    const before=chatIds();
    assert.equal(before.length,1);
    const uninstall=await runSetupTask({action:'uninstall'});
    assert.equal(uninstall.status,'completed',uninstall.message);
    await missing(marker('99.0.1'));
    assert.deepEqual(chatIds(),before);
    assert.equal((await agents()).agents.length,0);
    assert.equal(await readFile(join(auth,'session'),'utf8'),'test');
    const reinstall=await runSetupTask({action:'install'});
    assert.equal(reinstall.status,'completed',reinstall.message);
    assert.equal((await agents()).agents[0].id,'codex');
    assert.equal((await agents()).agents[0].name,'My Codex');
    assert.equal((await discover()).activeVersion,'99.0.1');
    const purge=await runSetupTask({action:'uninstall',clearData:true});
    assert.equal(purge.status,'completed',purge.message);
    await missing(marker('99.0.1'));
    assert.deepEqual(chatIds(),before);
    await missing(join(auth,'session'));
    await missing(join(env.CODIAL_HOME,'retained','codex.json'));
    assert.equal(await readFile(join(other,'session'),'utf8'),'other');
    assert.equal((await agents()).agents.length,0);
    assert.equal((await discover()).status,'missing');
    assert.equal(await readFile(external,'utf8'),shim);
    assert.equal(await readFile(join(dir,'auth'),'utf8'),credential);
    const native=join(fakeBin,win?'gemini.cmd':'gemini');
    await writeFile(native,shim,{mode:0o755});
    const gemini=async()=> (await (await fetch(base+'discover')).json()).discovered.find(d=>d.id==='gemini');
    assert.equal((await gemini()).source,'system');
    assert.equal((await gemini()).localCli,true);
    const managedBin=join(env.CODIAL_HOME,'agents','gemini',(await gemini()).version,'node_modules','.bin');
    await mkdir(managedBin,{recursive:true});
    await writeFile(join(managedBin,win?'gemini.cmd':'gemini'),shim,{mode:0o755});
    assert.equal((await gemini()).managed,true);
    assert.equal(await readFile(native,'utf8'),shim);
  } finally {
    await stop(child);
    await rm(dir,{recursive:true,force:true,maxRetries:5});
  }
});

test('ACP restart keeps interrupted external dispatch uncertain and never replays it', {timeout:30000}, async () => {
  const dir = await mkdtemp(join(tmpdir(),'codial-turn-crash-'));
  const fixture = fileURLToPath(new URL('./fixtures/acp-agent.mjs',import.meta.url));
  const auth = join(dir,'authorized');
  let child,ready,base;
  const call = async (path,body,method=body?'POST':'GET') => {
    const response = await fetch(base+path,{method,headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
    const value = await response.json();
    assert.equal(response.ok,true,JSON.stringify(value));
    return value;
  };
  try {
    execFileSync(binary,['init','--root',dir],{env:{...process.env,CODIAL_HOME:join(dir,'home')}});
    await writeFile(auth,'ok');
    ({child,ready}=start(dir));
    base=(await ready)+'/api/acp/';
    await call('agents/durable',{id:'durable',name:'durable',command:process.execPath,args:[fixture,auth]},'PUT');
    const open = chatId => call('sessions',{agentId:'durable',scope:'workspace',permissionMode:'review',chatId});
    const first = await open();
    const request = {requestId:'restart-proof',content:'wait for permission'};
    const result = await call('sessions/'+first.sessionId+'/prompt',request);
    for(let i=0;i<100;i++){
      if(await readFile(auth+'.prompt','utf8').catch(()=>'')) break;
      await new Promise(r=>setTimeout(r,50));
    }
    assert.match(await readFile(auth+'.prompt','utf8'),/wait for permission/);
    assert.equal((await call('turns/'+request.requestId)).state,'dispatching');
    await stop(child);
    ({child,ready}=start(dir));
    base=(await ready)+'/api/acp/';
    const status=await call('turns/'+request.requestId);
    assert.equal(status.state,'outcomeUnknown');
    const resumed=await open(result.chatId);
    const replay=await call('sessions/'+resumed.sessionId+'/prompt',request);
    assert.deepEqual(replay.duplicate,status);
    assert.equal((await call('chats/'+result.chatId)).chat.messages.length,1);
  } finally {
    await stop(child);
    await rm(dir,{recursive:true,force:true,maxRetries:5});
  }
});

test('ACP switches native children and validates incremental MCP history', {timeout:30000}, async () => {
  const dir = await mkdtemp(join(tmpdir(), 'codial-acp-'));
  const fixture = fileURLToPath(new URL('./fixtures/acp-sync.mjs',import.meta.url));
  let child, ready;
  try {
    execFileSync(binary,['init','--root',dir],{env:{...process.env,CODIAL_HOME:join(dir,'home')}});
    ({child,ready} = start(dir));
    const base = (await ready)+'/api/acp/';
    const api = async (path,body,method=body?'POST':'GET') => {
      const res = await fetch(base+path,{method,headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
      const value = await res.json();
      assert.equal(res.ok,true,JSON.stringify(value));
      return value;
    };
    for(const id of ['alpha','beta']){
      await api('agents/'+id,{id,name:id,command:process.execPath,args:[fixture,join(dir,id)]},'PUT');
    }
    let chatId, count=0;
    const logs=async id=>(await readFile(join(dir,id),'utf8')).trim().split('\n').map(JSON.parse);
    const open=async agentId=>(await api('sessions',{agentId,scope:'workspace',chatId})).sessionId;
    async function turn(agentId){
      const sid=await open(agentId);
      const intent={content:'hello '+count, requestId:'switch-'+count};
      const result=await api('sessions/'+sid+'/prompt',intent);
      assert.equal(result.requestId,intent.requestId);
      chatId??=result.chatId;
      assert.equal(result.chatId,chatId);
      count+=2;
      for(let i=0;i<100;i++){
        await new Promise(r=>setTimeout(r,50));
        const {chat}=await api('chats/'+chatId);
        if(chat.messages.length===count){
          assert.equal(chat.messages.at(-1).text,'reply');
          assert.equal(chat.messages.at(-1).agentId,agentId);
          const receipt=await api('turns/'+intent.requestId);
          assert.equal(receipt.state,'completed');
          assert.equal(receipt.chatId,chatId);
          const replay=await api('sessions/'+sid+'/prompt',intent);
          assert.deepEqual(replay.duplicate,receipt);
          const conflict=await fetch(base+'sessions/'+sid+'/prompt',{method:'POST',
            headers:{'Content-Type':'application/json'},body:JSON.stringify({...intent,content:'changed'})});
          assert.equal(conflict.status,400);
          return sid;
        }
      }
      assert.fail('missing response '+count+' '+JSON.stringify(await api('chats/'+chatId)));
    }
    const detail=async()=> (await api('chat-management?chat='+chatId)).chats.find(c=>c.id===chatId);
    const a=await turn('alpha');
    await api('sessions/'+a+'/config',{key:'model',value:'compact'});
    const reused=await api('sessions',{agentId:'alpha',scope:'workspace',chatId});
    assert.equal(reused.sessionId,a);
    assert.equal(reused.capabilities.session.configOptions.find(o=>o.id==='model').currentValue,'compact');
    assert.deepEqual(reused.capabilities.session.configOptions.find(o=>o.id==='reasoning_effort').options.map(o=>o.value),['low','high']);
    assert.equal(await turn('alpha'),a);
    const b=await turn('beta');
    const snapshot=await detail();
    assert.equal(snapshot.messageCount,6);
    assert.equal(snapshot.children.find(c=>c.agentId==='alpha').status,'pending');
    assert.equal(snapshot.children.find(c=>c.agentId==='beta').synced,6);
    assert.equal(snapshot.memory.coveredThroughSeq,4);
    assert.equal(snapshot.records[0].status,'success');
    assert.equal(snapshot.records[0].through,4);
    assert.equal((await api('chat-management')).chats[0].memory,null);
    assert.equal((await api('native-sessions?agentId=alpha')).supported,false);
    const native=await api('native-sessions?agentId=beta');
    assert.equal(native.sessions[0].sessionId,snapshot.children.find(c=>c.agentId==='beta').nativeId);
    assert.equal(native.nextCursor,'next');
    assert.equal((await api('native-sessions?agentId=beta&cursor=next')).sessions[0].sessionId,'unbound');
    const cli=await fetch(base+'chats/'+chatId+'/cli/alpha',{method:'POST'});
    assert.equal(cli.status,400); // no CLI mapping for a fixture
    assert.equal((await logs('beta')).length,2); // management queries never prompt

    assert.equal(await turn('alpha'),a);
    await api('sessions/'+a,undefined,'DELETE');
    await turn('alpha');
    await api('sessions/'+b,undefined,'DELETE');
    const b2=await turn('beta');
    const alpha=await logs('alpha'), beta=await logs('beta');
    assert.equal(new Set(alpha.map(e=>e.sessionId)).size,1);
    assert.equal(new Set(beta.map(e=>e.sessionId)).size,1);
    assert.deepEqual(alpha.filter(e=>e.sync).map(e=>[e.strategy,e.from,e.through]),[['incremental',5,4]]);
    assert.deepEqual(beta.filter(e=>e.sync).map(e=>[e.strategy,e.from]),[['initial',1],['incremental',7]]);
    await api('sessions/'+b2,undefined,'DELETE');
    await writeFile(join(dir,'beta.lost'),'');
    await turn('beta');
    assert.equal((await logs('beta')).at(-2).strategy,'rebuild');
    await writeFile(join(dir,'alpha.hold'),'');
    const pending=await open('alpha');
    await api('sessions/'+pending+'/prompt',{content:'cancel during sync'});
    for(let i=0;i<100;i++){
      if(await readFile(join(dir,'alpha.started'),'utf8').catch(()=>'')) break;
      await new Promise(r=>setTimeout(r,30));
    }
    assert.equal(await readFile(join(dir,'alpha.started'),'utf8'),'ready');
    assert.equal((await detail()).syncing,'alpha');
    const blocked=await fetch(base+'sessions/'+await open('beta')+'/prompt',{
      method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({content:'concurrent'})
    });
    assert.equal(blocked.status,400);
    await api('sessions/'+pending+'/cancel',{});
    for(let i=0;i<100 && (await api('chats/'+chatId)).activeSession?.busy;i++) await new Promise(r=>setTimeout(r,30));
    await rm(join(dir,'alpha.hold'));
    assert.equal((await api('chats/'+chatId)).chat.messages.length,count);
    await writeFile(join(dir,'alpha.skip'),'');
    const sid=await open('alpha');
    await api('sessions/'+sid+'/prompt',{content:'must not execute'});
    for(let i=0;i<80 && (await logs('alpha')).length<alpha.length+2;i++) await new Promise(r=>setTimeout(r,50));
    assert.deepEqual((await logs('alpha')).slice(alpha.length).map(e=>e.sync),[true,true]);
    for(let i=0;i<60 && (await detail()).syncing;i++)await new Promise(r=>setTimeout(r,50));
    const report=await detail();
    assert.equal(report.records[0].status,'failed');
    assert.match(report.records[1].reason,/取消/);
    assert.equal(report.children.find(c=>c.agentId==='alpha').status,'failed');
    assert.equal(report.records.filter(r=>r.status==='success').length,4);
    assert.equal(JSON.stringify(report).includes('syncId'),false);
    assert.equal((await api('chats/'+chatId)).chat.messages.length,count);
    await api('chats/'+chatId,{title:'renamed'},'PATCH');
    assert.equal((await detail()).title,'renamed');
    assert.equal((await detail()).records.length,report.records.length);
    await api('chats/'+chatId,undefined,'DELETE');
    assert.equal(await detail(),undefined);
  } finally {
    await stop(child);
    await rm(dir,{recursive:true,force:true,maxRetries:5});
  }
});

test('ACP connection verifies auth, masks secrets and cancels an active prompt', {timeout:30000}, async () => {
  const dir = await mkdtemp(join(tmpdir(), 'codial-acp-'));
  const fixture = fileURLToPath(new URL('./fixtures/acp-agent.mjs',import.meta.url));
  let child, ready;
  try {
    execFileSync(binary,['init','--root',dir],{env:{...process.env,CODIAL_HOME:join(dir,'home')}});
    ({child,ready} = start(dir));
    const base = (await ready)+'/api/acp/';
    const api = async (path,body,method=body?'POST':'GET') => {
      const res = await fetch(base+path,{method,headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
      const value = await res.json();
      assert.equal(res.ok,true,JSON.stringify(value));
      return value;
    };
    const {discovered} = await api('discover');
    assert.ok(discovered.some(d => d.id==='antigravity'));
    const saved = await api('agents/mock',{id:'mock',name:'Mock',command:process.execPath,
      args:[fixture,join(dir,'authorized')],env:{MOCK_TOKEN:'secret-value'},permissionPolicy:'auto-codial'},'PUT');
    assert.ok(!JSON.stringify(saved).includes('secret-value'));
    const waitFor=async(id,status)=>{
      const events = await fetch(base+'tasks/events',{signal:AbortSignal.timeout(8000)});
      const reader = events.body.pipeThrough(new TextDecoderStream()).getReader();
      let buf='';
      try {
        for (;;) {
          const {value,done}=await reader.read();
          assert.ok(!done);
          buf+=value;
          const lines=buf.split('\n');buf=lines.pop();
          for (const line of lines) {
            if (!line.startsWith('data:')) continue;
            const t=Object.values(JSON.parse(line.slice(5))).find(t=>t.id===id);
            if(!t)continue;
            assert.notEqual(t.status,'failed',t.message);
            if(t.status===status)return t;
          }
        }
      } finally { await reader.cancel(); }
    };
    const slow = await api('agents/slow',{id:'slow',name:'slow',command:process.execPath,args:['-e','setTimeout(()=>{},10000)']},'PUT');
    assert.ok(slow.agents.some(a=>a.id==='slow'));
    const pending = await api('agents/slow/tasks',{});
    const t=await api('agents/mock/tasks',{});
    const waiting=await waitFor(t.id,'waiting');
    assert.equal((await api('tasks')).mock.status,'waiting');
    assert.equal(waiting.result.authRequired,true);
    assert.equal((await api('tasks/'+pending.id+'/cancel',{})).cancelled,true);
    await waitFor(pending.id,'cancelled');
    const result = await api('agents/mock/setup',{});
    assert.equal(result.authRequired,true,JSON.stringify(result));
    assert.equal(result.authMethods[0].id,'browser');
    assert.equal((await api('agents/mock/setup',{methodId:'unknown'})).ok,false);
    const login=await api('agents/mock/tasks',{methodId:'browser'});
    assert.equal((await waitFor(login.id,'completed')).result.ok,true);
    assert.equal((await api('agents/mock/test',{})).ok,true);
    const shared={name:'example',enabled:true,agents:[],transport:'stdio',command:process.execPath,args:[fixture]};
    const caps = await api('capabilities',{revision:0,servers:[shared,{...shared,name:'other',agents:['other']},
      {...shared,name:'disabled',enabled:false},{...shared,name:'remote',transport:'http',command:'https://example.org/mcp'}],
      skills:[{name:'review',enabled:true,content:'fixture-instructions',agents:['mock']}]},'PUT');
    assert.equal(caps.revision,1);
    assert.deepEqual((await api('mcp/example/test',{})).tools,['fixture_read']);
    const session = await api('sessions',{agentId:'mock',scope:'workspace'});
    assert.deepEqual(session.capabilities.servers,['codial','example']);
    assert.deepEqual(session.capabilities.skipped,['remote']);
    const injected=JSON.parse(await readFile(join(dir,'authorized.servers'),'utf8'));
    assert.deepEqual(injected.map(i=>i.name),['codial','example']);
    const path='sessions/'+session.sessionId;
    const events=await fetch(base+path+'/events',{signal:AbortSignal.timeout(8000)});
    const reader=events.body.pipeThrough(new TextDecoderStream()).getReader();
    assert.equal((await api(path+'/config',{key:'$mode',value:'code'})).mode,'code');
    await api(path+'/prompt',{content:'say-hello'});
    let output='';
    while(!output.includes('"done"')) output+=(await reader.read()).value;
    assert.match(output,/hello-codial/);
    output='';
    await api(path+'/prompt',{content:'test',skill:'review'});
    while(!output.includes('permission_request')) output+=(await reader.read()).value;
    const ticket=output.split('\n').filter(line=>line.startsWith('data:')).map(line=>JSON.parse(line.slice(5))).find(evt=>evt.type==='permission_request');
    const invalid=await fetch(base+path+'/permission',{method:'POST',headers:{'Content-Type':'application/json'},
      body:JSON.stringify({requestId:ticket.requestId,optionId:'not-an-offered-option'})});
    assert.equal(invalid.status,400);
    assert.match(await readFile(join(dir,'authorized.prompt'),'utf8'),/fixture-instructions/);
    await api(path+'/cancel',{});
    while(!output.includes('"done"')) output+=(await reader.read()).value;
    assert.match(output,/cancelled/i);
    await reader.cancel();
    await api(path,undefined,'DELETE');
  } finally {
    await stop(child);
    await rm(dir,{recursive:true,force:true,maxRetries:5});
  }
});

test('classification queue preserves filters across pages and rejects mixed snapshots', async () => {
  let changed = false;
  const api = new CodialClient({url:'http://localhost', fetch: async url => {
    const q = new URL(url).searchParams;
    assert.equal(q.get('projectId'), 'p');
    assert.equal(q.get('reasonTag'), 'rule-conflict');
    const offset = Number(q.get('offset') || 0);
    return Response.json({snapshot: changed && offset ? 'b' : 'a', offset, total: 2,
      limit: 1, nextOffset: offset ? null : 1, nextCursor: null, reasonCounts: {'rule-conflict':2},
      items: [{unitId: 'unit-' + offset}]});
  }});
  const filter = {projectId:'p', reasonTag:'rule-conflict'};
  assert.equal((await api.classifyQueuePage(filter)).nextOffset, 1);
  assert.deepEqual((await api.classifyQueue(filter)).map(i=>i.unitId), ['unit-0','unit-1']);
  changed = true;
  await assert.rejects(api.classifyQueue(filter), /分类复核队列已更新/);
  const legacy = new CodialClient({fetch:async () => Response.json([{unitId:'old'}])});
  assert.deepEqual(await legacy.classifyQueue(), [{unitId:'old'}]);
});

test('method-level Spring, Vue and review decisions survive scoped rescans', { timeout: 40000 }, async () => {
  const dir = await mkdtemp(join(tmpdir(), 'codial-method-'));
  const cli = (args, input) => execFileSync(binary, [...args, '--root', dir], {encoding: 'utf8', input, timeout: 10000});
  const tool = (name, args) => JSON.parse(cli(['mcp'], JSON.stringify({
    jsonrpc: '2.0', id: 1, method: 'tools/call', params: {name: 'codial_' + name, arguments: args},
  }) + '\n')).result;
  let child, ready;
  try {
    const backend = join(dir, 'backend'), web = join(dir, 'web');
    await mkdir(backend);
    await mkdir(join(web, 'views', 'users'), {recursive: true});
    await mkdir(join(web, 'views', 'orders'), {recursive: true});
    await writeFile(join(backend, 'Controller.java'), `
      @RestController class Controller {
        QueryService service;
        @GetMapping("/orders") void load(){service.find(1);}
        @GetMapping("/users") void load(String name){service.find(name);}
      }`);
    const service = `@Service class QueryService {
      QueryMapper mapper;
      void find(String name){mapper.users();}
      void find(int id){mapper.orders();}
    }`;
    await writeFile(join(backend, 'QueryService.java'), service);
    await writeFile(join(backend, 'QueryMapper.java'),
      '@Mapper interface QueryMapper {void users(); void orders();}');
    const xml = (a, b) => `<mapper namespace="QueryMapper">
      <!-- <select id="users">SELECT * FROM stale</select> -->
      <sql id="base">SELECT * FROM ${a}</sql>
      <select id="users"><include refid="base"/></select>
      <select id="orders">SELECT * FROM ${b}</select>
    </mapper>`;
    await writeFile(join(backend, 'Queries.xml'), xml('users', 'orders'));
    await writeFile(join(web, 'router.ts'), `createRouter({routes:[
      {path:'/pages',children:[
        {path:'users',component:()=>import('./views/users/index.vue')},
        {path:'orders',component:()=>import('./views/orders/index.vue')}
      ]}]})`);
    for (const action of ['users', 'orders']) {
      await writeFile(join(web, 'views', action, 'index.vue'),
        `<script setup>import {${action} as query} from '../../api'; function open(){query()}</script>`);
    }
    await writeFile(join(web, 'api.ts'), `
      export function users(){return axios.get('/users')}
      export function orders(){return axios.get('/orders')}
      export function unused(){return axios.get('/unused')}
    `);
    cli(['init']);
    cli(['project', 'add', backend]);
    cli(['project', 'add', web]);
    ({child,ready} = start(dir));
    let api = new CodialClient({url: await ready});
    const scan = await api.scan();
    const unitId = scan.units.find(u => u.symbol === 'QueryService').id;
    const check = async (names) => {
      const back = await api.functionalChains('backend');
      const ui = await api.functionalChains('web');
      const {contracts} = await api.domains();
      assert.equal(back.length, 4);
      assert.equal(ui.length, 2);
      assert.equal(contracts.length, 2);
      for (const [action, table] of Object.entries(names)) {
        const related=back.filter(f=>f.entries[0].path==='/'+action);
        assert.equal(related.length,2);
        const entry=related.find(f=>f.id.includes('Controller#load'));
        const feature=related.find(f=>f.id.includes('QueryService#find'));
        assert.ok(entry && feature);
        const page = ui.find(f => f.entries[0].path === '/pages/' + action);
        assert.deepEqual(feature.tables, [table]);
        assert.deepEqual(page.requests, [{method:'GET',path:'/' + action}]);
        assert.equal(contracts.find(c => c.fromChainId === page.id).toChainId, entry.id);
        const graph = await api.relations('entry:' + page.entries[0].id);
        assert.equal(graph.relatedChains.length, 1);
        const fromPageMethod = await api.relations(page.anchorUnitId + '#open');
        assert.deepEqual(fromPageMethod.relatedChains.map(c=>c.id),page.sourceChainIds);
        assert.deepEqual(graph.nodes.filter(n => n.file.endsWith('.vue')).map(n => n.file), ['views/' + action + '/index.vue']);
        const center = (await api.relations(feature.id)).center;
        assert.equal(center.method.name, action === 'users' ? 'find(String)' : 'find(int)');
        assert.equal(center.siblings.filter(m => m.active).length, 1);
      }
    };
    await check({orders:'orders',users:'users'});
    await writeFile(join(backend, 'Queries.xml'), xml('orders', 'users'));
    assert.equal((await api.scan({projects:['backend']})).scanStats.parsed, 0);
    await stop(child);
    ({child,ready} = start(dir));
    api = new CodialClient({url: await ready});
    await check({orders:'users',users:'orders'});
    const target = {unitId,method:'find(String)'};
    const role = {category:'component',layer:'foundation'};
    const trace = await api.explainClassification(unitId);
    const decision = {target,role,fingerprint:trace.fingerprint,reason:'复核方法调用',evidence:[{kind:'unit',id:unitId}]};
    assert.equal(tool('classify_units',{decisions:[{...decision,target:{unitId,method:'find'}}]}).isError,true);
    assert.equal(JSON.parse(tool('classify_units',{decisions:[decision]}).content[0].text).updated,1);
    const explanation = JSON.parse(tool('classify_explain',{unitId}).content[0].text);
    assert.equal(explanation.methodDecisions[0].target.method, target.method);
    assert.equal(explanation.methodDecisions[0].stale,false);
    const chains = JSON.parse(tool('chains',{projectId:'backend'}).content[0].text);
    assert.equal(chains.find(c=>c.path==='/users').layers[1].layer,'foundation');
    assert.equal(chains.find(c=>c.path==='/orders').layers[1].layer,'function');
    // The HTTP process observes changes committed by the separate MCP process.
    let reviewed;
    for(let attempt=0;attempt<50;attempt++){
      reviewed = (await api.viewTree('backend')).categories;
      if(reviewed.find(c=>c.category==='foundation').groups.some(g=>g.items.some(i=>i.unitId===unitId)))break;
      await new Promise(resolve=>setTimeout(resolve,100));
    }
    const methods = layer => reviewed.find(c=>c.category===layer).groups.flatMap(g=>g.items)
      .filter(i=>i.kind==='method' && i.unitId===unitId).map(i=>i.label);
    assert.deepEqual(methods('function'),['find(int)']);
    assert.deepEqual(methods('foundation'),['find(String)']);
    assert.equal((await api.relations(unitId+'#find(String)')).center.layer,'foundation');
    await writeFile(join(backend, 'QueryService.java'), service.replace('String name','Long name'));
    await api.scan({projects:['backend']});
    const stale = await api.explainClassification(unitId);
    assert.equal(stale.staleOverride,true);
    assert.equal(stale.methodDecisions[0].stale,true);
    assert.notEqual(stale.fingerprint,trace.fingerprint);
    const queue = await api.classifyQueue({projectId:'backend',reasonTag:'stale-override'});
    assert.deepEqual(queue.map(u=>u.unitId),[unitId]);
    assert.deepEqual(queue[0].staleMethods,['find(String)']);
    assert.deepEqual(await api.classifyQueue({projectId:'web',reasonTag:'stale-override'}),[]);
    assert.equal(tool('classify_units',{decisions:[{...decision,target:{unitId,method:'find(Long)'}}]}).isError,true);
  } finally {
    await stop(child);
    await rm(dir,{recursive:true,force:true});
  }
});

test('frontend component roles reach the tree, page canvas, chains and review evidence', {timeout: 40000}, async () => {
  const dir = await mkdtemp(join(tmpdir(), 'codial-ui-roles-'));
  const web = join(dir, 'web');
  const cli = (...args) => execFileSync(binary, [...args, '--root', dir], {encoding: 'utf8', timeout: 10000});
  let child, ready;
  try {
    await mkdir(web);
    for (const [file, source] of Object.entries({
      'routes.ts': "import A from './a.vue';import B from './b.vue';createRouter({routes:[{path:'/a',component:A},{path:'/b',component:B}]})",
      'a.vue': "<script setup>import Panel from './panel.vue';import Unused from './unused.vue'</script><template><Panel/></template>",
      'b.vue': "<script setup>import Tile from './tile.vue'</script><template><Tile/></template>",
      'panel.vue': "<script setup>import Tile from './tile.vue';import Grid from './grid.vue';import {save} from './worker'</script><template><Grid @edit='save'/><Tile/></template>",
      'worker.ts': "export function save(){return fetch('/save')}",
      'tile.vue': "<script setup>defineProps(['size'])</script><template><div/></template>",
      'grid.vue': "<script setup>defineProps(['rows']);defineEmits(['edit'])</script><template><div/></template>",
      'unused.vue': "<script setup>fetch('/unrelated')</script>",
    })) await writeFile(join(web, file), source);
    cli('init');
    cli('project', 'add', web);
    ({child, ready} = start(dir));
    const api = new CodialClient({url: await ready});
    const {units} = await api.scan();
    const id = file => units.find(u => u.file === file).id;
    const tree = await api.viewTree('web');
    const core = tree.categories.find(c => c.category === 'function');
    assert.equal(core.label, '核心层');
    assert.equal(core.groups.find(g => g.id === id('panel.vue')).unitKind, 'business-component');
    const canvas = await api.relations(id('a.vue'));
    assert.deepEqual(canvas.nodes.map(n => n.file).sort(), ['a.vue','grid.vue','panel.vue','routes.ts','tile.vue','worker.ts']);
    assert.equal(canvas.nodes.find(n => n.file === 'grid.vue').unitKind, 'presentation');
    assert.equal(canvas.nodes.find(n => n.file === 'tile.vue').unitKind, 'shared-ui');
    const evidence = await api.explainClassification(id('panel.vue'));
    assert.ok(evidence.component.evidence.includes('api-call'));
    assert.deepEqual((await api.explainClassification(id('grid.vue'))).component.ownerUnitIds, [id('panel.vue')]);
    const features = await api.functionalChains('web');
    assert.equal(features.length, 2);
    assert.deepEqual(features.find(f => f.anchorUnitId === id('a.vue')).requests, [{method:'GET',path:'/save'}]);
    assert.deepEqual(features.find(f => f.anchorUnitId === id('b.vue')).requests, []);
    assert.equal((await api.scan()).scanStats.parsed, 0);
    assert.equal((await api.explainClassification(id('panel.vue'))).fingerprint, evidence.fingerprint);
  } finally {
    await stop(child);
    await rm(dir, {recursive:true, force:true});
  }
});

test('native CLI, isolated scan, HTTP, SDK, SQLite and MCP', { timeout: 40000 }, async () => {
  const dir = await mkdtemp(join(tmpdir(),'codial-rust-'));
  const cli = (args,input) => execFileSync(binary,[...args,'--root',dir],{encoding:'utf8',input,timeout:10000});
  let child,ready;
  try {
    const app = join(dir,'orders');
    await mkdir(app);
    await writeFile(join(app,'OrderController.java'),
      '@RestController class OrderController { OrderService s; @GetMapping("/orders") public String list() {return s.list();} }');
    await writeFile(join(app,'OrderService.java'),'@Service class OrderService {public String list(){return "ok";}}');
    cli(['init']);
    const registered = JSON.parse(cli(['project','add',app,'--id','retired-project','--stacks','java']));
    assert.equal(registered[0].id,'retired-project');
    assert.deepEqual(JSON.parse(cli(['project','list'])),registered);
    assert.deepEqual(JSON.parse(cli(['project','remove','retired-project'])),[]);
    assert.throws(()=>cli(['project','add',app,'--id','retired-project']),/已移除/);
    cli(['project','add',app,'--id','project-1']);
    const dbFile = join(dir,'codial','codial.db');
    await writeFile(dbFile,'old data');
    const before = await readFile(dbFile);
    assert.equal(JSON.parse(cli(['status'])).totals.units,0);
    ({child,ready} = start(dir));
    const url = await ready;
    let api = new CodialClient({url});
    assert.equal((await fetch(url + '/api/health').then(r=>r.json())).runtime,'rust');
    assert.equal((await fetch(url)).status,404);
    assert.equal((await api.units()).length,0);
    const stats = ({parsed,reused,projects})=>{
      assert.equal(projects['project-1'].reparsedFiles,parsed);
      return {parsed,reused};
    };
    assert.deepEqual(stats((await api.scan()).scanStats),{parsed:2,reused:0});
    assert.deepEqual(stats((await api.scan()).scanStats),{parsed:0,reused:2});
    assert.equal((await api.projectUnits('project-1',{layer:'function'})).total,1);
    const first = await api.projectUnits('project-1',{page:1,pageSize:1});
    const second = await api.projectUnits('project-1',{page:2,pageSize:1});
    assert.equal(first.total,2);
    assert.equal(first.items.length,1);
    assert.notEqual(first.items[0].id,second.items[0].id);
    const [entry] = await api.entries();
    assert.equal(entry.path,'/orders');
    assert.equal((await api.unitDetail(entry.ownerUnitId)).downstream.length,1);
    assert.equal((await api.chains())[0].layers.length,2);
    assert.equal((await api.relations(entry.ownerUnitId)).nodes.length,2);
    const [feature] = await api.functionalChains('project-1');
    assert.equal(feature.anchorMethod,'list');
    assert.equal((await api.relations(feature.id)).center.method.name,'list');
    assert.equal((await api.relations('entry:'+entry.id)).nodes.length,2);
    assert.equal((await api.domains()).domains[0].chainIds[0].chainId,feature.id);
    assert.equal((await api.taxonomy('layer')).groups.length,2);
    assert.equal((await api.search('OrderService')).length>0,true);
    assert.equal((await api.profiles()).available.some(p=>p.id==='spring'),true);
    await api.saveProfiles({genericOnly:true});
    assert.equal((await api.scan()).entries.length,0);
    await api.saveProfiles({genericOnly:false});
    assert.equal((await api.scan({projects:['project-1']})).entries.length,1);
    await assert.rejects(api.scan({projects:['other']}),/不存在/);
    assert.equal((await api.saveIntent("查订单")).exists,true);
    assert.equal((await api.domains()).domains.length,1);
    assert.equal((await api.viewTree('project-1')).categories[0].count,1);
    assert.equal(JSON.parse(cli(['status'])).totals.units,2);
    const request = {jsonrpc:'2.0',id:1,method:'tools/call',params:{name:'codial_status',arguments:{}}};
    const mcp = JSON.parse(cli(['mcp'],JSON.stringify(request)+'\n'));
    assert.equal(JSON.parse(mcp.result.content[0].text).totals.units,2);
    const [service] = (await api.projectUnits('project-1',{layer:'function'})).items;
    const target = {unitId:service.id};
    const decision = {target,role:{category:'support'},source:'human',step:'manual',confidence:1,evidence:[]};
    const callTool=(name,args={},flags=[])=>JSON.parse(cli(['mcp',...flags],JSON.stringify({...request,params:{name,arguments:args}})+'\n'));
    assert.equal(callTool('codial_classify_units',{decisions:[decision]},['--read-only']).error.code,-32602);
    const {fingerprint} = await api.explainClassification(service.id);
    const agentDecision = {target,role:{category:'data'},source:'human',fingerprint,reason:'复核源码结构',evidence:[{kind:'unit',id:service.id}]};
    const result = callTool('codial_classify_units',{decisions:[agentDecision]});
    assert.equal(JSON.parse(result.result.content[0].text).updated,1);
    assert.equal((await api.explainClassification(service.id)).finalRole.roleSource,'agent');
    assert.equal((await api.activity()).items[0].channel,'mcp');
    assert.equal((await api.classifyUnits([decision])).updated,1);
    assert.match(callTool('codial_classify_units',{decisions:[agentDecision]}).result.content[0].text,/不可覆盖人工裁决/);
    assert.equal(callTool('codial_classify_revert',{targets:[target]}).result.isError,true);
    assert.equal((await api.explainClassification(service.id)).finalRole.roleSource,'human');
    assert.equal((await api.chains())[0].layers.length,1);
    await assert.rejects(api.classifyUnits([{...decision,source:'agent'}]),/人工裁决/);
    await assert.rejects(api.classifyUnits([{...decision,target:{unitId:entry.ownerUnitId}},{...decision,confidence:2}]),/invalid_role_or_confidence|置信度/);
    assert.equal((await api.explainClassification(entry.ownerUnitId)).finalRole.layer,'entry');
    const noteTarget = {kind:'unit',id:service.id};
    await api.upsertAnnotation({target:noteTarget,summary:'订单'});
    const saved = (await api.activity()).items[0];
    await api.upsertAnnotation({target:noteTarget,summary:'新版订单'});
    await assert.rejects(api.revertActivity(saved.id),/已有更新/);
    const edit = (await api.activity()).items[0];
    assert.equal((await api.revertActivity(edit.id)).restoredCount,1);
    await assert.rejects(api.revertActivity(edit.id),/已撤销/);
    assert.equal((await api.scan()).units.find(u=>u.id===service.id).role.category,'support');
    await stop(child);
    ({child,ready} = start(dir));
    api = new CodialClient({url:await ready});
    assert.equal((await api.units()).find(u=>u.id===service.id).role.category,'support');
    assert.equal((await api.annotations(noteTarget))[0].summary,'订单');
    assert.equal((await api.intent()).content,'查订单');
    await api.init();
    assert.ok((await api.directories(dir)).entries.some(e=>e.name==='orders'));
    const doc=await api.createAnnotationDoc({target:noteTarget,title:'订单设计',kind:'req',content:'说明'});
    assert.match(await readFile(doc.filePath,'utf8'),/说明/);
    assert.equal((await api.requirements()).length,1);
    await assert.rejects(api.createAnnotationSkill({target:noteTarget,id:'../x'}),/Skill ID/);
    const skill=await api.createAnnotationSkill({target:noteTarget,id:'order-check',content:'验证'});
    assert.match(await readFile(skill.filePath,'utf8'),/验证/);
    assert.equal((await api.annotations(noteTarget))[0].docs.length,1);
    assert.equal((await api.removeAnnotation('unit',service.id)).removed,true);
    assert.equal((await api.annotations()).length,0);
    await writeFile(join(app,'OrderService.java'),'@Service class OrderService {public String list(){return "ok";} public void cancel(){}}');
    const changed = await api.scan();
    assert.deepEqual(stats(changed.scanStats),{parsed:1,reused:1});
    assert.equal(changed.units.find(u=>u.id===service.id).role.layer,'function');
    assert.equal((await api.explainClassification(service.id)).staleOverride,true);
    assert.equal((await api.chains())[0].layers.length,2);
    assert.equal((await api.classifyQueue()).find(u=>u.unitId===service.id).reasonTag,'stale-override');
    assert.equal((await api.revertClassification([target])).remaining,0);
    const ui = join(dir,'订单 UI');
    await mkdir(ui);
    await writeFile(join(ui,'Orders.vue'),'<template>Orders</template>');
    const added = await api.addProject({path:ui});
    assert.equal(added[1].id,'订单-ui');
    assert.deepEqual(added[1].stacks,['vue']);
    await assert.rejects(api.addProject({path:ui}),/已添加/);
    await assert.rejects(api.removeProject('missing'),/不存在/);
    assert.equal((await api.projects()).length,2);
    assert.equal((await api.scan()).units.length,3);
    assert.equal((await api.units({projectId:added[1].id})).length,1);
    assert.equal((await api.removeProject(added[1].id)).length,1);
    assert.equal((await api.units()).length,2);
    assert.equal(JSON.parse(cli(['status'])).totals.units,2);
    assert.equal(await readFile(join(ui,'Orders.vue'),'utf8'),'<template>Orders</template>');
    assert.deepEqual(await readFile(dbFile),before);
    const [home] = await api.workspaces();
    const other = await api.createDefaultWorkspace({baseDir:dir,name:'新工作区'});
    assert.equal((await api.workspaces()).length,2);
    await api.reorderWorkspaces([other.id,other.id]);
    assert.equal((await api.workspaces())[0].id,other.id);
    await api.switchWorkspace(other.root);
    assert.equal((await api.units()).length,0);
    await api.renameWorkspace(other.id,'重命名');
    assert.equal((await api.workspace()).workspace.name,'重命名');
    await api.removeWorkspace(other.id);
    assert.equal((await api.workspace()).root,home.path);
    assert.equal((await api.units()).length,2);
    const state = new Database(join(other.root,'.codial','state.sqlite3'),{readOnly:true});
    try { assert.equal(JSON.parse(state.prepare('SELECT body FROM workspace_config WHERE id=1').get().body).name,'重命名'); }
    finally { state.close(); }
    await api.removeWorkspace(home.id);
    assert.equal((await api.workspace()).root,'');
    await assert.rejects(api.scan(),/打开工作区|选择工作区目录/);
    await api.switchWorkspace(dir);
    await stop(child);
    ({child,ready} = start(dir,'--read-only'));
    const readOnly = new CodialClient({url:await ready});
    assert.equal((await readOnly.units()).length,2);
    await assert.rejects(readOnly.classifyUnits([decision]),/read-only/);
    await assert.rejects(readOnly.upsertAnnotation({target:noteTarget}),/read-only/);
    assert.deepEqual(await readFile(dbFile),before);
    await assert.rejects(readOnly.scan(),/read-only/);
    await assert.rejects(readOnly.createDefaultWorkspace(),/read-only/);
    await assert.rejects(readOnly.addProject({path:ui}),/read-only/);
    await assert.rejects(readOnly.removeProject('project-1'),/read-only/);
    assert.equal((await readOnly.projects()).length,1);
  } finally {
    await stop(child);
    await rm(dir,{recursive:true,force:true});
  }
});

test('Spring + MyBatis XML and Vue contract, partial scans and project isolation',{timeout:40000},async()=>{
  const dir=await mkdtemp(join(tmpdir(),'codial-contract-'));
  const cli=(...args)=>execFileSync(binary,[...args,'--root',dir],{encoding:'utf8',timeout:10000});
  let child,ready;
  try{
    const java=join(dir,'backend'),vue=join(dir,'web');
    await mkdir(java);
    await mkdir(join(vue,'views'),{recursive:true});
    await writeFile(join(java,'Controller.java'),'@RestController class Controller { OrderService s; @GetMapping("/orders/{id}") public void detail(){s.load();} }');
    await writeFile(join(java,'OrderService.java'),'@Service class OrderService { OrderMapper mapper; public void load(){mapper.select();} }');
    await writeFile(join(java,'OrderMapper.java'),'package app; @Mapper interface OrderMapper {void select();}');
    await writeFile(join(java,'OrderMapper.xml'),'<mapper namespace="app.OrderMapper"><select id="select">SELECT * FROM orders JOIN users ON 1=1</select></mapper>');
    await writeFile(join(vue,'router.ts'),"import Page from './views/Order.vue'; createRouter({routes:[{path:'/page',component:Page}]});");
    await writeFile(join(vue,'views/Order.vue'),"<script setup lang='ts'>import {load} from '../api'; function open(){load(5)}</script>");
    await writeFile(join(vue,'api.ts'),"export function load(id:number){return axios.get(`/orders/${id}`)}");
    cli('init');
    cli('project','add',java);
    cli('project','add',vue);
    ({child,ready}=start(dir));
    const api=new CodialClient({url:await ready});
    const first=await api.scan();
    assert.equal(first.units.length,6);
    const [backend]=await api.functionalChains('backend');
    assert.deepEqual(backend.tables,['orders','users']);
    const [ui]=await api.functionalChains('web');
    const [contract]=(await api.domains()).contracts;
    assert.equal(contract.fromChainId,ui.id);
    assert.equal(contract.toChainId,backend.id);
    assert.equal(contract.ambiguous,false);
    const db=new Database(join(dir,'.codial','state.sqlite3'));
    try{
      db.exec("CREATE TRIGGER protect_web BEFORE DELETE ON analysis_rows WHEN old.project_id='web' BEGIN SELECT RAISE(ABORT,'unchanged project was rewritten'); END");
      await writeFile(join(java,'OrderMapper.xml'),'<mapper namespace="app.OrderMapper"><select id="select">SELECT * FROM products</select></mapper>');
      await api.scan({projects:['backend']});
      assert.deepEqual((await api.functionalChains('backend'))[0].tables,['products']);
      await stop(child);
      ({child,ready}=start(dir));
      const reopened=new CodialClient({url:await ready});
      assert.deepEqual((await reopened.functionalChains('backend'))[0].tables,['products']);
      assert.equal((await reopened.domains()).contracts.length,1);
    } finally {db.close();}
  } finally {
    await stop(child);
    await rm(dir,{recursive:true,force:true});
  }
});

test('SDK module draft is scoped, revision checked and durable', {timeout:30000}, async()=>{
  const dir=await mkdtemp(join(tmpdir(),'codial-plan-'));
  const env={...process.env,CODIAL_HOME:join(dir,'home')};
  const cli=(...args)=>execFileSync(binary,[...args,'--root',dir],{env,timeout:10000});
  let child;
  try {
    const app=join(dir,'sample');
    await mkdir(app);
    await writeFile(join(app,'Orders.java'),'@RestController class Orders { @GetMapping("/orders") void list() {} }');
    cli('init');
    cli('project','add',app,'--id','orders','--stacks','java');
    cli('scan');
    const open=async()=>{
      const server=start(dir);
      child=server.child;
      return new CodialClient({url:await server.ready});
    };
    let api=await open();
    const {revision,chains}=await api.planContext('orders');
    const {chainId}=chains[0];
    const modules=[{id:'mall-order',name:'订单业务',summary:'查询订单',rationale:'按入口归类',
      evidence:[{kind:'chain',id:chainId}],chainIds:[{chainId,name:'查看订单'}]}];
    await assert.rejects(api.proposePlan('orders','stale',modules));
    const draft=await api.proposePlan('orders',revision,modules);
    assert.equal(draft.applied,false);
    assert.equal((await api.domains()).proposals[0].proposalId,draft.proposalId);
    await assert.rejects(api.applyPlan('orders','stale'));
    await assert.rejects(api.discardPlan('orders','stale'));
    await api.discardPlan('orders',draft.proposalId);
    assert.deepEqual((await api.domains()).proposals,[]);
    const next=await api.proposePlan('orders',revision,modules);
    await stop(child); child=null;
    api=await open();
    assert.equal((await api.applyPlan('orders',next.proposalId)).applied,true);
    await stop(child); child=null;
    api=await open();
    assert.ok((await api.domains()).domains.some(d=>d.id==='mall-order'));
    const board=await api.workbench();
    const domain={id:'bd-orders',name:'订单履约',summary:'查询订单',rationale:'订单模块',
      evidence:[{kind:'module',id:'mall-order'}],
      members:[{projectId:'orders',moduleId:'mall-order',scope:'all',role:'core'}]};
    await assert.rejects(api.saveBusinessDomain('stale',domain));
    assert.equal((await api.saveBusinessDomain(board.revision,domain)).applied,true);
    await stop(child); child=null;
    api=await open();
    const restored=await api.workbench();
    assert.ok(restored.businessDomains.some(d=>d.id===domain.id));
    assert.equal((await api.deleteBusinessDomain(restored.revision,domain.id)).deleted,true);
    assert.ok(!(await api.workbench()).businessDomains.some(d=>d.id===domain.id));
  } finally {
    if(child)await stop(child);
    await rm(dir,{recursive:true,force:true,maxRetries:5});
  }
});
