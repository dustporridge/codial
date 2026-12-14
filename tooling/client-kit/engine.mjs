import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
const engine = join(root, 'server', 'engine');
const name = process.platform === 'win32' ? 'codial-engine.exe' : 'codial-engine';
export const nativeName = process.platform + '-' + process.arch + '-' + name;

export function buildEngine(production) {
  if (process.env.CODIAL_ENGINE === 'ts') return;
  const env = { ...process.env };
  const local = join(root, '.codial-home', 'cargo');
  if (!env.CARGO_HOME && existsSync(join(local, 'bin', process.platform === 'win32' ? 'cargo.exe' : 'cargo'))) {
    env.CARGO_HOME = local;
    env.RUSTUP_HOME = join(root, '.codial-home', 'rustup');
    env.PATH = join(local, 'bin') + (process.platform === 'win32' ? ';' : ':') + env.PATH;
  }
  if (process.env.CODIAL_ENGINE_BIN) {
    if (!existsSync(process.env.CODIAL_ENGINE_BIN)) throw new Error('CODIAL_ENGINE_BIN does not exist');
    return process.env.CODIAL_ENGINE_BIN;
  }
  const options = { cwd: engine, env, windowsHide: true };
  const check = spawnSync('cargo', ['--version'], options);
  if (check.error?.code === 'ENOENT' && env.CODIAL_ENGINE !== 'rust') {
    console.warn('[codial-kit] 未检测到 Cargo，本次使用 TS 兼容引擎');
    return;
  }
  if (check.error || check.status !== 0) throw check.error ?? new Error(check.stderr.toString());
  const target = join(engine, 'target');
  execFileSync('cargo', ['build', '--target-dir', target, ...(production ? ['--release'] : [])],
    { ...options, stdio: 'inherit' });
  return join(target, production ? 'release' : 'debug', name);
}
