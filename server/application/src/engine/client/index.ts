import { existsSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { moduleDir } from '../../host/moduleDir.js';
import { EngineProcess } from '../process/index.js';
import type { AnalysisEngine } from '../protocol/index.js';
import { LegacyEngine } from './legacy.js';

export async function openEngine(): Promise<AnalysisEngine> {
  const mode = process.env.CODIAL_ENGINE ?? 'auto';
  if (!['auto', 'rust', 'ts'].includes(mode)) throw new Error('CODIAL_ENGINE 必须是 auto、rust 或 ts');
  if (mode === 'ts') return new LegacyEngine();
  const base = moduleDir();
  const binary = process.platform + '-' + process.arch + '-codial-engine' + (process.platform === 'win32' ? '.exe' : '');
  const override = process.env.CODIAL_ENGINE_BIN;
  const executable = override ? resolve(override) : [
    join(base, 'native', binary), join(base, '..', 'native', binary),
    join(base, 'dist', 'native', binary),
  ].find(existsSync);
  if (!executable) {
    if (mode === 'rust') throw new Error('未发现 Rust 引擎，请构建引擎或设置 CODIAL_ENGINE_BIN');
    return new LegacyEngine();
  }
  const engine = new EngineProcess(executable);
  try {
    await engine.request('engine.initialize', {});
    return engine;
  } catch (error) {
    engine.close();
    throw error;
  }
}
