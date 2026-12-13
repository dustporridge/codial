import type { Link } from '../ir/link.js';
import { CodialDatabase } from '../db/database.js';
import type { WorkspacePaths } from './paths.js';

/**
 * 关系层存储 —— 基于 SQLite (`codial/codial.db`) 读写代码关系边。
 */
export class LinkStore {
  constructor(private readonly paths: WorkspacePaths) {}

  /** 读全部关系边（不存在返回空）。 */
  async read(): Promise<Link[]> {
    const db = new CodialDatabase(this.paths.codialDir);
    try {
      return db.readLinks();
    } finally {
      db.close();
    }
  }

  /** 全量写入（替换）。 */
  async write(links: Link[]): Promise<void> {
    const db = new CodialDatabase(this.paths.codialDir);
    try {
      db.writeLinks(links);
    } finally {
      db.close();
    }
  }

  /** 查某单元的全部边。 */
  async linksOf(unitId: string): Promise<Link[]> {
    const links = await this.read();
    return links.filter((l) => l.from === unitId || l.to === unitId);
  }

  /** 按 kind 过滤。 */
  async readByKind(kind: Link['kind']): Promise<Link[]> {
    const links = await this.read();
    return links.filter((l) => l.kind === kind);
  }
}
