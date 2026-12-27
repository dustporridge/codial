import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, writeFile, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

test('Windows HTTP exit releases nested MCP processes even on forced shutdown',
  {skip: process.platform !== 'win32', timeout: 20000}, async () => {
    const binary = process.env.CODIAL_TEST_EXE || process.env.CODIAL_TEST_BINARY || fileURLToPath(
      new URL('../../server/target/release/codial.exe', import.meta.url));
    const root = await mkdtemp(join(tmpdir(), 'codial-job-'));
    const env = {...process.env, CODIAL_HOME: join(root, 'home')};
    const fixture = join(root, 'agent.cjs');
    const pidFile = join(root, 'mcp.pid');
    let host;
    try {
      await writeFile(fixture, [
        "const {spawn} = require('node:child_process');",
        "require('node:readline').createInterface({input:process.stdin}).on('line',line=>{",
        "  const {id,method,params}=JSON.parse(line);",
        "  if(method==='session/new'){",
        "    const spec=params.mcpServers[0];",
        "    const child=spawn(spec.command,spec.args);",
        "    require('node:fs').writeFileSync(process.argv[2],String(child.pid));",
        "  }",
        "  const result=method==='initialize'?{protocolVersion:1,agentCapabilities:{}}:{sessionId:'test'};",
        "  console.log(JSON.stringify({jsonrpc:'2.0',id,result}));",
        "});",
        "setTimeout(()=>process.exit(0),15000);"
      ].join('\n'));
      execFileSync(binary,['init','--root',root],{env});
      host = spawn(binary,['serve','--root',root,'--port','0','--no-static'],{env});
      let address,log='';
      for await(const line of host.stderr) {
        log+=line;
        address=log.match(/http:\/\/127\.0\.0\.1:\d+(?=\s)/)?.[0];
        if(address) break;
      }
      assert.ok(address,log);
      const call = async (method,path,body) => {
        const res=await fetch(address+'/api/acp/'+path,{method,headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
        assert.ok(res.ok,await res.text());
      };
      await call('PUT','agents/test',{id:'test',name:'test',command:process.execPath,args:[fixture,pidFile]});
      await call('POST','sessions',{agentId:'test',scope:'workspace'});
      const pid=Number(await readFile(pidFile,'utf8'));
      process.kill(pid,0);
      const exited=once(host,'exit');
      host.kill();
      await exited;
      for(let n=0;n<50;n++){
        try {process.kill(pid,0);} catch(e){if(e.code==='ESRCH')return;throw e;}
        await delay(50);
      }
      assert.fail('Nested MCP process survived server exit');
    } finally {
      if(host && host.exitCode===null && host.signalCode===null)host.kill();
      await rm(root,{force:true,recursive:true,maxRetries:5});
    }
  });
