import {test} from 'node:test';
import assert from 'node:assert/strict';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import {copyFileSync,mkdtempSync,mkdirSync,rmSync,writeFileSync,readFileSync,readdirSync} from 'node:fs';
import {verify,host,binaryName,sha256,developmentArtifact,writeArtifact} from '../../tooling/client-kit/artifacts.mjs';
import {execFileSync,spawn} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {once} from 'node:events';
import {installBinary} from '../../tooling/server/install.mjs';

test('升级构建产物时旧进程仍能响应，下一次启动使用新文件', {timeout: 15000}, async t=>{
  const dir=mkdtempSync(join(tmpdir(),'codial-replace-'));
  t.after(()=>rmSync(dir,{recursive:true,force:true,maxRetries:3}));
  const dest=join(dir,binaryName(host));
  const source=join(dir,'new-build');
  copyFileSync(process.execPath,dest);
  writeFileSync(source,'replacement');
  const child=spawn(dest,['-e',`process.stdin.once('data',()=>{process.stdout.write('ok');process.exit(0)});process.stdout.write('ready')`],
    {stdio:['pipe','pipe','inherit'], windowsHide:true});
  const exited=once(child,'exit');
  try {
    const read=async()=>String((await Promise.race([once(child.stdout,'data'),exited]))[0]);
    assert.equal(await read(),'ready');
    installBinary(source,dest);
    assert.equal(readFileSync(dest,'utf8'),'replacement');
    const reply=read();
    child.stdin.write('check');
    assert.equal(await reply,'ok');
    assert.equal((await exited)[0],0);
  } finally {
    if (child.exitCode===null && child.signalCode===null) child.kill();
    await exited;
  }
});

test('客户端要求平台、发行模式、API、校验和一致，缺少产物时不编译',t=>{
  const root=mkdtempSync(join(tmpdir(),'codial-bundle-'));
  t.after(()=>rmSync(root,{recursive:true,force:true}));
  const dir=join(root,'release',host);
  mkdirSync(dir,{recursive:true});
  assert.throws(()=>verify(root,'release',host),/CODIAL_SERVER_ARTIFACTS/);
  const bin=join(dir,binaryName(host)), spec=join(dir,'openapi.json');
  writeFileSync(bin,'test');
  writeFileSync(spec,JSON.stringify({info:{version:'1'},'x-codial-api-version':1}));
  const expected={apiVersion:1,openapiSha256:sha256(spec)};
  const meta={target:host,version:'1',profile:'release',sha256:sha256(bin),...expected};
  const set = patch=>writeFileSync(join(dir,'manifest.json'),JSON.stringify({...meta,...patch}));
  set({});
  assert.equal(verify(root,'release',host,expected).binary,bin);
  const packageRoot=join(root,'package');
  writeArtifact(join(packageRoot,'release',host),verify(root,'release',host,expected));
  assert.deepEqual(verify(packageRoot,'release',host,expected).meta,meta);
  assert.throws(()=>writeArtifact(join(root,'broken'),verify(root,'release',host),
    (_,dest)=>writeFileSync(dest,'changed')),/复制期间/);
  assert.equal(developmentArtifact(root,host,expected).binary,bin);
  const debug=join(root,'debug',host);
  mkdirSync(debug,{recursive:true});
  const debugBin=join(debug,binaryName(host));
  copyFileSync(bin,debugBin);
  const makeDebug=version=>{
    const schema=join(debug,'openapi.json');
    writeFileSync(schema,JSON.stringify({info:{version:'1'},'x-codial-api-version':version}));
    writeFileSync(join(debug,'manifest.json'),JSON.stringify({...meta,profile:'debug',apiVersion:version,openapiSha256:sha256(schema)}));
  };
  makeDebug(1);
  assert.equal(developmentArtifact(root,host,expected).binary,debugBin);
  makeDebug(2);
  assert.equal(developmentArtifact(root,host,expected).binary,bin);
  assert.throws(()=>developmentArtifact(root,host,expected,'debug'),/API/);
  writeFileSync(debugBin,'corrupt');
  assert.throws(()=>developmentArtifact(root,host,expected),/校验失败/);
  assert.throws(()=>verify(root,'release',host,{...expected,apiVersion:2}),/API/);
  for(const patch of [{profile:'debug'},{target:'other'},{sha256:'bad'},{openapiSha256:'bad'}]){
    set(patch);
    assert.throws(()=>verify(root,'release',host,expected),/校验失败/);
  }
});

test('本地缺少 Release 时提示 Cargo 命令，不能打包 Debug 或旧缓存',t=>{
  const root=mkdtempSync(join(tmpdir(),'codial-target-'));
  t.after(()=>rmSync(root,{recursive:true,force:true}));
  const previous=process.env.CARGO_TARGET_DIR;
  try {
    process.env.CARGO_TARGET_DIR=root;
    mkdirSync(join(root,'debug'));
    writeFileSync(join(root,'debug',binaryName(host)),'debug');
    assert.throws(()=>verify(undefined,'release',host),/cargo build --release --locked/);
    assert.throws(()=>verify(undefined,'invalid',host),/不支持/);
  } finally {
    if(previous===undefined) delete process.env.CARGO_TARGET_DIR;
    else process.env.CARGO_TARGET_DIR=previous;
  }
});

test('七个 crate 遵守模块依赖，Web 不引入旧版服务端',()=>{
  const root=fileURLToPath(new URL('../../',import.meta.url));
  const check=execFileSync(process.execPath,['tooling/scripts/check-server-boundaries.mjs','--strict'],{cwd:root,encoding:'utf8'});
  assert.match(check,/7 crates, bin=codial-app:codial/);
  for(const dir of ['app','shared','modules/found','modules/classifier','modules/classifier/engine','modules/agent','modules/spec']){
    const files=readdirSync(join(root,'server',dir,'src'),{recursive:true});
    assert.ok(!files.some(f=>f.endsWith('.ts')),dir);
  }
  for(const f of ['tooling/client-kit/native.mjs','tooling/client-kit/artifacts.mjs','clients/web/package.json']){
    // Error messages may teach the user how to invoke the compiler.
    assert.doesNotMatch(readFileSync(join(root,f),'utf8'),/(?:spawn|exec)(?:File)?(?:Sync)?\s*\(\s*['"`]cargo\b|["']:\s*["']cargo\b|codial-core|legacy\//i);
  }
});
