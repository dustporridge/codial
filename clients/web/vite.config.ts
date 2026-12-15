import fs from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';

const require = createRequire(import.meta.url);

/**
 * 把 `libavoid-js` 自带的 `libavoid.wasm` 暴露给 dev 服务器与最终 `dist/web/` 产物：
 * 既避免深层子路径 import 被 package exports 拦下，也确保 `base: './'` 下总能同级取到 WASM。
 */
function libavoidWasmPlugin(): Plugin {
  const wasmPath = path.join(path.dirname(require.resolve('libavoid-js')), 'libavoid.wasm');
  return {
    name: 'codial-libavoid-wasm',
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const reqPath = (req.url ?? '').split('?')[0];
        if (!reqPath.endsWith('/libavoid.wasm') && reqPath !== 'libavoid.wasm') {
          next();
          return;
        }
        res.statusCode = 200;
        res.setHeader('Content-Type', 'application/wasm');
        fs.createReadStream(wasmPath).pipe(res);
      });
    },
    generateBundle() {
      this.emitFile({
        type: 'asset',
        fileName: 'libavoid.wasm',
        source: fs.readFileSync(wasmPath),
      });
    },
  };
}

export default defineConfig({
  root: '.',
  // ★ 必须相对路径 —— 内核可能把 Web 托管在任意子路径下（反代 / 子目录部署）。
  base: './',
  resolve: {
    alias: {
      '@': path.resolve(path.dirname(fileURLToPath(import.meta.url)), 'src'),
    },
  },
  plugins: [react(), libavoidWasmPlugin()],
  build: {
    // ★ 输出到 dist/web/ —— 与 core 的产物并列，互不覆盖。
    //   最终布局：
    //     dist/core/…   内核
    //     dist/http/…   内核的 browser 产物（客户端 SDK + 契约）
    //     dist/web/…   本包的 Web 界面
    outDir: 'dist/web',
    emptyOutDir: true,
  },
  server: {
    port: 5199,
    proxy: {
      '/api': 'http://127.0.0.1:' + (process.env.CODIAL_PORT ?? '3780'),
    },
  },
});
