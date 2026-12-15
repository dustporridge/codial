#!/usr/bin/env node
import {execFileSync, spawn} from 'node:child_process';
import {existsSync, readFileSync} from 'node:fs';
import {homedir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {createHash} from 'node:crypto';

const dist=fileURLToPath(new URL('../dist/', import.meta.url));
const target=process.platform+'-'+process.arch;
const dir=join(dist,'server',target);
const binary=join(dir,process.platform==='win32'?'codial.exe':'codial');
if (!existsSync(binary)) {
  console.error('[codial] 发行包不包含 '+target+' 的服务端。请选择对应平台的版本。');
  process.exit(1);
}
const manifest=JSON.parse(readFileSync(join(dir,'manifest.json'),'utf8'));
if(manifest.target!==target || manifest.profile!=='release' ||
    manifest.sha256!==createHash('sha256').update(readFileSync(binary)).digest('hex')) {
  throw new Error('Codial 服务端产物校验失败');
}
const args=process.argv.slice(2);
if (!args.length) args.push('serve');
const has = flag => args.some(a=>a===flag || a.startsWith(flag+'='));
if (args.includes('serve') && !has('--help') && !has('-h')) {
  if (!has('--no-static') && !has('--static')) args.push('--static',join(dist,'web'));
  if (!has('--root') && !existsSync('codial/workspace.json')) {
    const workspace=process.env.CODIAL_WORKSPACE || join(homedir(),'.codial','default');
    if (!process.env.CODIAL_WORKSPACE && !has('--read-only') && !existsSync(join(workspace,'codial/workspace.json'))) {
      execFileSync(binary,['init','--root',workspace],{stdio:'inherit'});
    }
    args.push('--root',workspace);
  }
}
const proc=spawn(binary,args,{stdio:'inherit',windowsHide:true});
proc.on('error',err=>{console.error(err.message);process.exitCode=1;});
proc.on('exit', code=>{process.exitCode=code??1;});
for(const signal of ['SIGINT','SIGTERM']) process.once(signal,()=>proc.kill(signal));
