import {execFileSync} from 'node:child_process';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {mkdtempSync,rmSync,readFileSync,writeFileSync,existsSync} from 'node:fs';
import {strict as assert} from 'node:assert';
import {sha256,host,binaryName,inputs} from '../../tooling/client-kit/artifacts.mjs';

const tmp=mkdtempSync(join(tmpdir(),'codial-npm-'));
const npm=(cwd,args)=>execFileSync(process.execPath,[process.env.npm_execpath,...args],{cwd,encoding:'utf8',maxBuffer:4*1024*1024});
try {
  const packed=npm(resolve('clients/web'),['pack','--silent','--pack-destination',tmp]).trim().split(/\r?\n/).at(-1);
  writeFileSync(join(tmp,'package.json'),'{"private":true}');
  npm(tmp,['install','--no-audit','--no-fund','--offline','--ignore-scripts',join(tmp,packed)]);
  const base=join(tmp,'node_modules','@dustporridge','codial');
  const meta=JSON.parse(readFileSync(join(base,'package.json'),'utf8'));
  assert.deepEqual(meta.dependencies||{},{});
  for(const f of ['dist/core','src','node_modules']) assert.ok(!existsSync(join(base,f)));
  const exe=join(base,'dist/server',host,binaryName(host));
  assert.equal(sha256(exe),sha256(join(inputs(),'release',host,binaryName(host))));
  const cli=(...args)=>execFileSync(process.execPath,[join(base,'bin/codial.js'),...args],{cwd:tmp,encoding:'utf8'});
  cli('init');
  assert.equal(JSON.parse(cli('status')).totals.units,0);
  execFileSync(process.execPath,['--input-type=module','-e',"import {CodialClient} from '@dustporridge/codial'; if(!CodialClient)process.exit(1)"],{cwd:tmp});
  console.log('npm 离线安装、零运行时依赖、CLI、SDK 和服务端校验通过',packed);
} finally {rmSync(tmp,{recursive:true,force:true});}
