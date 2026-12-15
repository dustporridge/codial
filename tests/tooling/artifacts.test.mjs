import {test} from 'node:test';
import assert from 'node:assert/strict';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import {mkdtempSync,mkdirSync,rmSync,writeFileSync,readFileSync,readdirSync} from 'node:fs';
import {verify,host,binaryName,sha256} from '../../tooling/client-kit/artifacts.mjs';

test('客户端要求平台、发行模式、API、校验和一致，缺少产物时不编译',t=>{
  const root=mkdtempSync(join(tmpdir(),'codial-bundle-'));
  t.after(()=>rmSync(root,{recursive:true,force:true}));
  const dir=join(root,'release',host);
  mkdirSync(dir,{recursive:true});
  assert.throws(()=>verify(root,'release',host),/server:release/);
  const bin=join(dir,binaryName(host)), spec=join(dir,'openapi.json');
  writeFileSync(bin,'test');
  writeFileSync(spec,JSON.stringify({info:{version:'1'},'x-codial-api-version':1}));
  const expected={apiVersion:1,openapiSha256:sha256(spec)};
  const meta={target:host,version:'1',profile:'release',sha256:sha256(bin),...expected};
  const set = patch=>writeFileSync(join(dir,'manifest.json'),JSON.stringify({...meta,...patch}));
  set({});
  assert.equal(verify(root,'release',host,expected).binary,bin);
  assert.throws(()=>verify(root,'release',host,{...expected,apiVersion:2}),/API/);
  for(const patch of [{profile:'debug'},{target:'other'},{sha256:'bad'},{openapiSha256:'bad'}]){
    set(patch);
    assert.throws(()=>verify(root,'release',host,expected),/校验失败/);
  }
});

test('五个 crate 仅允许约定方向的依赖，Web 不引入旧版服务端',()=>{
  const allowed={domain:[],engine:['domain'],application:['domain','engine'],infra:['domain','application'],server:['application','domain','infra','engine']};
  for (const [name,targets] of Object.entries(allowed)){
    const manifest=readFileSync('server/'+name+'/Cargo.toml','utf8');
    for (const [,dep] of manifest.matchAll(/^codial-([\w-]+)(?:\.|\s*=)/gm)) assert.ok(targets.includes(dep),name+' -> '+dep);
    assert.ok(!readdirSync('server/'+name+'/src',{recursive:true}).some(f=>f.endsWith('.ts')));
  }
  for(const f of ['tooling/client-kit/native.mjs','tooling/client-kit/artifacts.mjs','clients/web/package.json']){
    assert.doesNotMatch(readFileSync(f,'utf8'),/\bcargo\b|codial-core|legacy\//i);
  }
});
