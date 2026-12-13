import { CodialDatabase } from '../db/database.js';
import type { WorkspacePaths } from './paths.js';

export type TargetKind = 'method' | 'unit' | 'chain' | 'module';

export interface TargetRef {
  kind: TargetKind;
  id: string;
}

export type AnnotationStatus = 'todo' | 'analyzing' | 'developing' | 'verifying' | 'done';

export interface AnnotationDoc {
  title: string;
  pathOrUrl: string;
  kind?: 'req' | 'design' | 'api' | 'note';
}

export interface AnnotationSkill {
  id: string;
  path: string;
  trigger?: string;
}

export interface AnnotationChecklistItem {
  item: string;
  done: boolean;
}

export interface UnitAnnotation {
  target: TargetRef;
  goal?: string;
  status?: AnnotationStatus;
  progress?: number;
  checklist?: AnnotationChecklistItem[];
  summary?: string;
  docs?: AnnotationDoc[];
  skills?: AnnotationSkill[];
  owner?: string;
  signatureHint?: string;
  updatedAt: string;
}

export interface AnnotationsFile {
  version: 1;
  updatedAt?: string;
  annotations: UnitAnnotation[];
}

function targetKey(t: TargetRef): string {
  return `${t.kind}:${t.id}`;
}

/**
 * 四级单元知识绑定档案 —— 基于 SQLite (`codial/codial.db` 的 `annotations` 表)。
 *
 * 将开发目标、进度 checklist、文档与专属 Skill 挂载到 method / unit / chain / module，
 * 永不被 scan() 覆盖。
 */
export class AnnotationStore {
  constructor(private readonly paths: WorkspacePaths) {}

  async readFile(): Promise<AnnotationsFile> {
    const db = new CodialDatabase(this.paths.codialDir);
    try {
      return db.readAnnotations();
    } finally {
      db.close();
    }
  }

  async readAll(): Promise<UnitAnnotation[]> {
    return (await this.readFile()).annotations;
  }

  async get(kind: TargetKind, id: string): Promise<UnitAnnotation | undefined> {
    const all = await this.readAll();
    return all.find((a) => a.target.kind === kind && a.target.id === id);
  }

  async write(annotations: UnitAnnotation[]): Promise<AnnotationsFile> {
    const payload: AnnotationsFile = {
      version: 1,
      updatedAt: new Date().toISOString(),
      annotations,
    };
    const db = new CodialDatabase(this.paths.codialDir);
    try {
      db.writeAnnotations(payload);
    } finally {
      db.close();
    }
    return payload;
  }

  async upsert(
    input: Omit<UnitAnnotation, 'updatedAt'> & { updatedAt?: string },
  ): Promise<UnitAnnotation> {
    const all = await this.readAll();
    const map = new Map(all.map((a) => [targetKey(a.target), a]));
    const next: UnitAnnotation = {
      ...input,
      updatedAt: input.updatedAt ?? new Date().toISOString(),
    };
    map.set(targetKey(next.target), next);
    await this.write([...map.values()]);
    return next;
  }

  async remove(kind: TargetKind, id: string): Promise<boolean> {
    const all = await this.readAll();
    const filtered = all.filter((a) => !(a.target.kind === kind && a.target.id === id));
    if (filtered.length === all.length) return false;
    await this.write(filtered);
    return true;
  }
}
