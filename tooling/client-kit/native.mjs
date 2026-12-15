import {execFileSync, spawn} from 'node:child_process';
import {copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, rmSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {build, createServer} from 'vite';
import {build as bundle} from 'esbuild';
import {host, inputs, verify, binaryName} from './artifacts.mjs';

const root=fileURLToPath(new URL('../../', import.meta.url));
const client=join(root,'clients/web');
const sdk=join(root,'clients/sdk');
const out=join(client,'dist');
const [command,...args]=process.argv.slice(2);
const expected=JSON.parse(readFileSync(join(sdk,'src/generated/compat.json'),'utf8'));
const port=process.env.CODIAL_PORT || '3780';
const vite={
  root:client,
  configFile:join(client,'vite.config.ts'),
  server:{host:'127.0.0.1',port:Number(process.env.CODIAL_WEB_PORT||5199)},
};
function selectServer() {
  const profile=process.env.CODIAL_SERVER_PROFILE || (existsSync(join(inputs(),'debug',host,'manifest.json')) ? 'debug':'release');
  return verify(inputs(),profile,host,expected).binary;
}

async function buildWeb() {
  await build(vite);
  const src=join(sdk,'src');
  await bundle({entryPoints:{client:join(src,'sdk/index.ts'),contract:join(src,'contracts/index.ts')},
    outdir:join(out,'http'),format:'esm',platform:'browser',bundle:true,minify:true});
  execFileSync(process.execPath,[join(root,'node_modules/typescript/bin/tsc'),'--emitDeclarationOnly'],{cwd:sdk,stdio:'inherit'});
  rmSync(join(out,'types'),{recursive:true,force:true});
  cpSync(join(sdk,'dist'),join(out,'types'),{recursive:true});
}

if(command==='build'||command==='ui') {
  const targets=command==='build' ? (process.env.CODIAL_SERVER_TARGETS||host).split(',').map(t=>t.trim()) : [];
  const artifacts=[...new Set(targets)].map(target=>verify(inputs(),'release',target,expected));
  if(new Set(artifacts.map(a=>a.meta.version)).size>1) throw new Error('服务端发行版本必须一致');
  await buildWeb();
  if(command==='build') {
    const dest=join(out,'server');
    rmSync(dest,{recursive:true,force:true});
    for(const a of artifacts) {
      const dir=join(dest,a.meta.target);
      mkdirSync(dir,{recursive:true});
      copyFileSync(a.binary,join(dir,binaryName(a.meta.target)));
      copyFileSync(a.manifest,join(dir,'manifest.json'));
      copyFileSync(a.schema,join(dir,'openapi.json'));
      console.log('[codial] 复用已校验的服务端',a.meta.target,a.meta.version,a.meta.sha256);
    }
  }
} else if(command==='ui-dev'){
  const server=await createServer(vite);
  await server.listen();
  server.printUrls();
} else if(command==='dev'||command==='server') {
  const executable=selectServer();
  const server=command==='dev' ? await createServer(vite) : undefined;
  const defaultWorkspace = existsSync(join(root,'codial/workspace.json')) ? root : join(root,'.codial-home','native-dev');
  const workspace = resolve(process.env.CODIAL_WORKSPACE || defaultWorkspace);
  if (!process.env.CODIAL_WORKSPACE && !args.includes('--read-only') && !existsSync(join(workspace,'codial/workspace.json'))) {
    execFileSync(executable, ['init','--root',workspace], {cwd:root,stdio:'inherit'});
  }
  console.log('[codial] 工作区', workspace);
  const check = args.includes('--check');
  const child = spawn(executable, ['serve','--root',workspace,'--port',port,...args.filter(a=>a!=='--check')],
    {cwd:root,stdio:'inherit'});
  child.on('error',error=>{console.error(error.message); process.exitCode=1; server?.close();});
  child.once('exit', async code => {
    if (check && child.killed) return;
    await server?.close();
    process.exitCode = code ?? 1;
  });
  process.once('exit', () => child.kill());
  try {
    await server?.listen();
    server?.printUrls();
    if (check) {
      const url = server?.resolvedUrls.local[0] ?? 'http://127.0.0.1:'+port+'/';
      for (let i=0; i<60; i++) {
        if (child.exitCode !== null) throw new Error('Rust 服务启动失败');
        const ready = await fetch('http://127.0.0.1:'+port+'/api/health').then(r=>r.ok).catch(()=>false);
        const health = ready && await fetch(url+'api/health').then(r=>r.json()).catch(()=>null);
        if (health?.runtime === 'rust' && resolve(health.root) === workspace) {
          console.log('[codial] Vite 代理已连接 Rust 服务');
          child.kill();
          await server?.close();
          break;
        }
        if (i===59) throw new Error('Rust 服务探活失败');
        await new Promise(done=>setTimeout(done,250));
      }
    }
  } catch (error) {
    child.kill();
    await server?.close();
    throw error;
  }
} else throw new Error('Unknown command '+command);
