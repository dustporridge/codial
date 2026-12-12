import fs from 'node:fs/promises';
import path from 'node:path';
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
 * 四级单元知识绑定档案 —— `codial/annotations.json`。
 *
 * 将开发目标、进度 checklist、文档与专属 Skill 挂载到 method / unit / chain / module，
 * 永不被 scan() 覆盖。
 */
export class AnnotationStore {
  constructor(private readonly paths: WorkspacePaths) {}

  private get file(): string {
    return this.paths.annotationsFile;
  }

  async readFile(): Promise<AnnotationsFile> {
    try {
      const raw = await fs.readFile(this.file, 'utf8');
      const parsed = JSON.parse(raw) as AnnotationsFile;
      if (parsed.version !== 1 || !Array.isArray(parsed.annotations)) {
        return { version: 1, annotations: [] };
      }
      return parsed;
    } catch {
      return { version: 1, annotations: [] };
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
    await fs.mkdir(path.dirname(this.file), { recursive: true });
    const tmp = `${this.file}.tmp`;
    await fs.writeFile(tmp, `${JSON.stringify(payload, null, 2)}\n`, 'utf8');
    await fs.rename(tmp, this.file);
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
