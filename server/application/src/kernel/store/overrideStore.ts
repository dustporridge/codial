import type {
  ClassificationDecision,
  ClassificationTarget,
  OverridesFile,
} from '../../analysis/classify/decisions.js';
import { CodialDatabase } from '../db/database.js';
import type { WorkspacePaths } from './paths.js';

function targetKey(t: ClassificationTarget): string {
  return t.method ? `${t.unitId}#${t.method}` : t.unitId;
}

/**
 * L3 分类裁决持久化存储 —— 基于 SQLite (`codial/codial.db` 的 `overrides` 表)。
 *
 * 扫描器只读不覆写，Agent 与人工提交的裁决跨重扫永久保留。
 */
export class OverrideStore {
  constructor(private readonly paths: WorkspacePaths) {}

  async readFile(): Promise<OverridesFile> {
    const db = new CodialDatabase(this.paths.codialDir);
    try {
      return db.readOverrides();
    } finally {
      db.close();
    }
  }

  async read(): Promise<ClassificationDecision[]> {
    return (await this.readFile()).decisions;
  }

  async write(decisions: ClassificationDecision[]): Promise<OverridesFile> {
    const payload: OverridesFile = {
      version: 1,
      updatedAt: new Date().toISOString(),
      decisions,
    };
    const db = new CodialDatabase(this.paths.codialDir);
    try {
      db.writeOverrides(payload);
    } finally {
      db.close();
    }
    return payload;
  }

  async upsert(incoming: ClassificationDecision[]): Promise<OverridesFile> {
    const existing = await this.read();
    const map = new Map(existing.map((d) => [targetKey(d.target), d]));
    const now = new Date().toISOString();
    for (const d of incoming) {
      map.set(targetKey(d.target), {
        ...d,
        decidedAt: d.decidedAt ?? now,
      });
    }
    return this.write([...map.values()]);
  }

  async revert(targets: ClassificationTarget[]): Promise<OverridesFile> {
    const removeKeys = new Set(targets.map(targetKey));
    const existing = await this.read();
    const remaining = existing.filter((d) => !removeKeys.has(targetKey(d.target)));
    return this.write(remaining);
  }
}
