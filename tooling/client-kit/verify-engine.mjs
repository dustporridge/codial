import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { nativeName } from './engine.mjs';

const env = { ...process.env, CODIAL_ENGINE: 'rust' };
delete env.CODIAL_ENGINE_BIN;
function npm(...args) {
  execFileSync(process.execPath, [process.env.npm_execpath, ...args], { env, stdio: 'inherit' });
}

npm('run', 'engine:test');
npm('run', 'build:prod', '-w', '@dustporridge/codial');
// Require the distributed application to discover its bundled binary on its own.
npm('run', 'test:integration');
env.CODIAL_ENGINE_BIN = join(process.cwd(), 'clients/web/dist/core/native', nativeName);
npm('test', '-w', '@dustporridge/codial-core', '--', 'test/engine-protocol.test.ts');
