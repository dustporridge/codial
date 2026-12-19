import { test } from 'node:test';
import { execFileSync,spawn } from 'node:child_process';
import { once } from 'node:events';
import { CodialClient } from '../../clients/web/dist/http/client.js';
import { setTimeout as delay } from 'node:timers/promises';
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
    const dist = fileURLToPath(new URL('../../clients/web/dist/',import.meta.url));
    const binary = join(dist,'server',process.platform+'-'+process.arch,process.platform==='win32'?'codial.exe':'codial');
    const cli=(args,input)=>execFileSync(binary,[...args,'--root',dir],{encoding:'utf8',input,timeout:10000});
    cli(['scan']);
    server=spawn(binary,['serve','--root',dir,'--port','0','--static',join(dist,'web')],{stdio:['ignore','ignore','pipe']});
    const url=await new Promise((resolve,reject)=>{
      const timeout=setTimeout(()=>reject(new Error('Rust startup timeout')),10000);
      server.once('error',reject);
      server.once('exit',()=>{clearTimeout(timeout);reject(new Error('Rust exited'));});
      let log='';
      server.stderr.on('data',chunk=>{
        log+=chunk;
        const match=log.match(/http:\/\/127\.0\.0\.1:\d+(?=\s)/);
        if(match){clearTimeout(timeout);resolve(match[0]);}
      });
    });
    const response = await fetch(url);
    assert.equal(response.status, 200);
    assert.match(await response.text(), /<script/);
    const client = new CodialClient({url});
    const [unit]=await client.units();
    const {fingerprint}=await client.explainClassification(unit.id);
    assert.equal(unit.file,'Order.java');
    const request={jsonrpc:'2.0',id:1,method:'tools/call',params:{name:'codial_classify_units',arguments:{
      decisions:[{target:{unitId:unit.id},role:{category:'data'},fingerprint,reason:'仅包含数据字段',evidence:[{kind:'unit',id:unit.id}]}]
    }}};
    assert.ok(!JSON.parse(cli(['mcp'],JSON.stringify(request)+'\n')).result.isError);
    for(let i=0;i<40;i++){
      if((await client.units())[0].role.roleSource==='agent')break;
      await delay(100);
    }
    assert.equal((await client.units())[0].role.roleSource,'agent');
  } finally {
    if (server?.pid && server.exitCode===null && server.signalCode===null) {
      const closed=once(server,'exit');
      server.kill();
      await closed;
    }
    await rm(dir, { recursive: true, force: true });
  }
});
