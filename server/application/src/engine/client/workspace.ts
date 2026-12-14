import { resolve } from 'node:path';
import { scanWorkspace, type WorkspaceScanOptions } from '../../kernel/scan/index.js';
import type { WorkspaceConfig } from '../../kernel/ir/index.js';
import { openEngine } from './index.js';

export async function analyzeWorkspace(root: string, config: WorkspaceConfig, options: WorkspaceScanOptions) {
  const engine = await openEngine();
  try {
    const facts = await scanWorkspace(root, config, options, engine);
    const roots = new Map(config.projects.map(p => [p.id, resolve(root, p.path)]));
    const files = new Map<string, string>();
    for (const unit of facts.units ?? []) {
      const base = roots.get(unit.projectId);
      if (base && unit.file) files.set(unit.projectId + ':' + unit.file, resolve(base, unit.file));
    }
    const entries = [...files];
    const fileHashes = new Map<string, string>();
    for (let i = 0; i < entries.length; i += 2048) {
      const batch = entries.slice(i, i + 2048);
      const stamps = await engine.request('files.fingerprints', { files: batch.map(([, file]) => file) });
      if (stamps.length !== batch.length) throw new Error('引擎返回的文件指纹数量不匹配');
      stamps.forEach((stamp, j) => { if (stamp) fileHashes.set(batch[j]![0], stamp); });
    }
    return { facts, fileHashes };
  } finally {
    engine.close();
  }
}
