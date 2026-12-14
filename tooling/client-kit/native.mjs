import { execFileSync, spawn } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build, createServer } from 'vite';
import { build as bundle } from 'esbuild';

const root = fileURLToPath(new URL('../../', import.meta.url));
const client = join(root, 'clients/web');
const out = join(client, 'dist-rust');
const src = join(root, 'server/application/src/api');
const binary = process.platform === 'win32' ? 'codial.exe' : 'codial';
const [command, ...args] = process.argv.slice(2);
const production = command !== 'dev';
const vite = {
  root: client,
  define: { 'import.meta.env.CODIAL_NATIVE': 'true' },
  configFile: join(client, 'vite.config.ts'),
  resolve: { alias: {
    '@dustporridge/codial-core/http/client': join(src, 'sdk/index.ts'),
    '@dustporridge/codial-core/http/contract': join(src, 'contracts/index.ts'),
  } },
  build: { outDir: join(out, 'web'), emptyOutDir: true },
};

if (!['dev', 'build', 'ui'].includes(command)) throw new Error('Expected dev, build or ui');
const target = join(root, 'server/target');
if (command !== 'ui') {
  execFileSync('cargo', ['build', '--manifest-path', join(root,'server/Cargo.toml'),
    '--target-dir', target, '-p', 'codial-server', ...(production ? ['--release'] : [])],
    { cwd: root, stdio: 'inherit' });
}
if (production) {
  await build(vite);
  await bundle({entryPoints: {client:join(src,'sdk/index.ts'), contract:join(src,'contracts/index.ts')},
    outdir:join(out,'http'), format:'esm', platform:'browser', bundle:true, minify:true });
  if (command === 'build') {
    mkdirSync(out, {recursive:true});
    copyFileSync(join(target,'release',binary),join(out,binary));
  }
} else {
  const port = process.env.CODIAL_PORT || '3780';
  const server = await createServer({...vite, server:{host:'127.0.0.1', port:Number(process.env.CODIAL_WEB_PORT || 5199)}});
  const executable = join(target,'debug',binary);
  const defaultWorkspace = existsSync(join(root,'codial/workspace.json')) ? root : join(root,'.codial-home','native-dev');
  const workspace = resolve(process.env.CODIAL_WORKSPACE || defaultWorkspace);
  if (!process.env.CODIAL_WORKSPACE && !args.includes('--original') && !existsSync(join(workspace,'codial/workspace.json'))) {
    execFileSync(executable, ['init','--root',workspace], {cwd:root,stdio:'inherit'});
  }
  console.log('[codial] 工作区', workspace);
  const check = args.includes('--check');
  const child = spawn(executable, ['serve','--root',workspace,'--port',port,...args.filter(a=>a!=='--check')],
    {cwd:root,stdio:'inherit'});
  child.once('exit', async code => {
    if (check && child.killed) return;
    await server.close();
    process.exitCode = code ?? 1;
  });
  process.once('exit', () => child.kill());
  try {
    await server.listen();
    server.printUrls();
    if (check) {
      const url = server.resolvedUrls.local[0];
      for (let i=0; i<60; i++) {
        if (child.exitCode !== null) throw new Error('Rust 服务启动失败');
        const health = await fetch(url+'api/health').then(r=>r.json()).catch(()=>null);
        if (health?.runtime === 'rust' && resolve(health.root) === workspace) {
          console.log('[codial] Vite 代理已连接 Rust 服务');
          child.kill();
          await server.close();
          break;
        }
        if (i===59) throw new Error('Rust 服务探活失败');
        await new Promise(done=>setTimeout(done,250));
      }
    }
  } catch (error) {
    child.kill();
    await server.close();
    throw error;
  }
}
