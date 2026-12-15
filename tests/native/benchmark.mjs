import {verify,host,inputs} from '../../tooling/client-kit/artifacts.mjs';
import {execFileSync} from 'node:child_process';
import {mkdtempSync,mkdirSync,writeFileSync,rmSync,statSync} from 'node:fs';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import {strict as assert} from 'node:assert';
import {DatabaseSync} from 'node:sqlite';

const server=verify(inputs(),'release',host).binary;
const root=mkdtempSync(join(tmpdir(),'codial-benchmark-'));
const cli=(...args)=>execFileSync(server,[...args,'--root',root],{encoding:'utf8',timeout:180000});
const count=Number(process.argv[2]||250);
const projects=Number(process.argv[3]||2);
const mixed = process.argv.includes('--mixed');
const webProjects = mixed ? Math.floor(projects / 2) : 0;
const units = (projects - webProjects) * count * 3 + webProjects * (count + 2);

function writeVueProject(app) {
  const routes = [], functions = [];
  for (let n = 0; n < count; n++) {
    const view = 'views/p' + n;
    mkdirSync(join(app, 'src', view), {recursive:true});
    routes.push(`{path:'p${n}',component:()=>import('@/${view}/index.vue')}`);
    writeFileSync(join(app,'src',view,'index.vue'),
      `<script setup lang="ts">import {load${n} as load} from '@/api'; onMounted(()=>load())</script>`);
    functions.push(`export function load${n}(){return axios.get('/orders/${n}')}`);
  }
  writeFileSync(join(app,'src/router.ts'), `createRouter({routes:[{path:'/orders',children:[${routes.join(',')}]}]})`);
  writeFileSync(join(app,'src/api.ts'), functions.join('\n'));
}

function verifyPages(reader) {
  let pages=0;
  const rows=reader.prepare("SELECT body FROM analysis_rows WHERE section='chains'");
  for(const {body} of rows.iterate()){
    const chain=JSON.parse(body);
    if(chain.stack!=='vue') continue;
    const n = /^\/orders\/p(\d+)$/.exec(chain.path)?.[1];
    assert.ok(n);
    assert.deepEqual(chain.layers.map(l=>l.file), ['src/router.ts', 'src/views/p'+n+'/index.vue', 'src/api.ts']);
    assert.equal(chain.layers[2].method.name, 'load'+n);
    pages++;
  }
  assert.equal(pages,webProjects*count);
}
function sample(label,parsed){
  const started=performance.now();
  const {totals}=JSON.parse(cli('scan'));
  const ms=Math.round(performance.now()-started);
  const db=join(root,'codial/analysis.sqlite3');
  const reader=new DatabaseSync(db,{readOnly:true});
  let stats;
  try {
    stats=JSON.parse(reader.prepare('SELECT metadata FROM snapshot_meta WHERE id=1').get().metadata).scanStats;
    if(mixed) verifyPages(reader);
  }
  finally {reader.close();}
  assert.equal(totals.units,units);
  assert.equal(totals.routes,count*projects);
  assert.equal(stats.parsed,parsed);
  assert.equal(stats.reused,totals.units-parsed);
  console.log(JSON.stringify({label,ms,dbBytes:statSync(db).size,...totals,...stats}));
}
try {
  assert.ok([count,projects].every(n=>Number.isSafeInteger(n)&&n>0));
  if(mixed) assert.ok(projects>=2,'混合样例至少需要两个工程');
  cli('init');
  for(let i=0;i<projects;i++){
    const app=join(root,'p'+i);
    mkdirSync(app);
    if(mixed && i%2===1){
      writeVueProject(app);
      cli('project','add',app);
      continue;
    }
    for(let j=0;j<count;j++){
      const name='Order'+j;
      writeFileSync(join(app,name+'Controller.java'),'@RestController class '+name+'Controller { '+name+'Service s; @GetMapping("/orders/'+j+'") public void list(){ s.list(); } }');
      writeFileSync(join(app,name+'Service.java'),'@Service class '+name+'Service { '+name+'Mapper m; public void list(){ m.selectAll(); } }');
      writeFileSync(join(app,name+'Mapper.java'),'@Mapper interface '+name+'Mapper { void selectAll(); }');
    }
    cli('project','add',app);
  }
  sample('cold',units);
  sample('unchanged',0);
  writeFileSync(join(root,'p0','Order0Mapper.java'),'@Mapper interface Order0Mapper { void selectAll(); void add(); }');
  sample('one-file',1);
} finally {
  rmSync(root,{recursive:true,force:true});
}
