import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, mkdir, writeFile, rm, readFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import Database from 'better-sqlite3';
import { CodialClient } from '../../clients/web/dist-rust/http/client.js';

const out = fileURLToPath(new URL('../../clients/web/dist-rust/',import.meta.url));
const binary = join(out,process.platform === 'win32' ? 'codial.exe' : 'codial');

function start(dir,...args) {
    const child = spawn(binary,['serve','--root',dir,'--port','0','--static',join(out,'web'),...args],{stdio:['ignore','ignore','pipe']});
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

test('native CLI, isolated scan, HTTP, Web SDK, SQLite and MCP', { timeout: 40000 }, async () => {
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
    const registered = JSON.parse(cli(['project','add',app,'--id','project-1','--stacks','java']));
    assert.equal(registered[0].id,'project-1');
    assert.deepEqual(JSON.parse(cli(['project','list'])),registered);
    assert.deepEqual(JSON.parse(cli(['project','remove','project-1'])),[]);
    cli(['project','add',app,'--id','project-1']);
    const dbFile = join(dir,'codial','codial.db');
    const db = new Database(dbFile);
    try {
      db.exec('CREATE TABLE meta(key TEXT PRIMARY KEY,value TEXT NOT NULL)');
      for (const table of ['units','entries','raw_chains','modules','db_tables']) {
        db.exec('CREATE TABLE ' + table + '(raw_json TEXT NOT NULL)');
      }
      db.exec('CREATE TABLE code_links(id,from_id,to_id,kind,via,confidence,table_key,note)');
      db.prepare('INSERT INTO units VALUES(?)').run(JSON.stringify({id:'original',projectId:'project-1'}));
    } finally { db.close(); }
    const before = await readFile(dbFile);
    assert.equal(JSON.parse(cli(['status'])).totals.units,1);
    ({child,ready} = start(dir));
    const url = await ready;
    const api = new CodialClient({url});
    assert.equal((await fetch(url + '/api/health').then(r=>r.json())).runtime,'rust');
    assert.match(await fetch(url).then(r=>r.text()),/<script/);
    assert.equal((await api.units())[0].id,'original');
    assert.equal((await api.scan()).units.length,2);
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
    assert.equal(JSON.parse(cli(['status'])).totals.units,2);
    const request = {jsonrpc:'2.0',id:1,method:'tools/call',params:{name:'codial_status',arguments:{}}};
    const mcp = JSON.parse(cli(['mcp'],JSON.stringify(request)+'\n'));
    assert.equal(JSON.parse(mcp.result.content[0].text).totals.units,2);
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
    await stop(child);
    ({child,ready} = start(dir,'--original'));
    const readOnly = new CodialClient({url:await ready});
    assert.equal((await readOnly.units())[0].id,'original');
    await assert.rejects(readOnly.scan(),/read-only/);
    await assert.rejects(readOnly.addProject({path:ui}),/read-only/);
    await assert.rejects(readOnly.removeProject('project-1'),/read-only/);
    assert.equal((await readOnly.projects()).length,1);
  } finally {
    await stop(child);
    await rm(dir,{recursive:true,force:true});
  }
});
