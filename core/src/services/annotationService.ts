import fs from 'node:fs/promises';
import path from 'node:path';
import type { ActivityMeta } from '../kernel/store/activityStore.js';
import type {
  AnnotationDoc,
  AnnotationSkill,
  TargetKind,
  TargetRef,
  UnitAnnotation,
} from '../kernel/store/annotationStore.js';
import type { ActivityService } from './activityService.js';
import type { ServiceContext } from './types.js';

function slugify(raw: string): string {
  const s = raw
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9\u4e00-\u9fa5_-]+/g, '-')
    .replace(/^-+|-+$/g, '');
  return s || `item-${Date.now()}`;
}

export class AnnotationService {
  constructor(
    private readonly ctx: ServiceContext,
    private readonly activity?: ActivityService,
  ) {}

  async list(filter?: { kind?: TargetKind; id?: string }): Promise<UnitAnnotation[]> {
    const all = await this.ctx.annotationStore.readAll();
    return all.filter(
      (a) =>
        (!filter?.kind || a.target.kind === filter.kind) &&
        (!filter?.id || a.target.id === filter.id),
    );
  }

  async get(kind: TargetKind, id: string): Promise<UnitAnnotation | undefined> {
    return this.ctx.annotationStore.get(kind, id);
  }

  async upsert(
    input: Omit<UnitAnnotation, 'updatedAt'> & { updatedAt?: string },
    meta: ActivityMeta = {},
  ): Promise<UnitAnnotation> {
    const before = await this.ctx.annotationStore.get(input.target.kind, input.target.id);
    const saved = await this.ctx.annotationStore.upsert(input);
    await this.activity?.record({
      actor: meta.actor ?? 'human',
      channel: meta.channel ?? 'http',
      action: 'plan.propose',
      summary: `更新知识绑定 ${input.target.kind}:${input.target.id}`,
      items: [{ target: `${input.target.kind}:${input.target.id}`, before, after: saved }],
    });
    return saved;
  }

  async remove(kind: TargetKind, id: string, meta: ActivityMeta = {}): Promise<boolean> {
    const before = await this.ctx.annotationStore.get(kind, id);
    const removed = await this.ctx.annotationStore.remove(kind, id);
    if (removed) {
      await this.activity?.record({
        actor: meta.actor ?? 'human',
        channel: meta.channel ?? 'http',
        action: 'plan.propose',
        summary: `移除知识绑定 ${kind}:${id}`,
        items: [{ target: `${kind}:${id}`, before, after: null }],
      });
    }
    return removed;
  }

  /** 在工作区 codial/docs/ 下创建开发文档并自动绑定到目标单元。 */
  async createDoc(
    input: {
      target: TargetRef;
      title: string;
      kind?: AnnotationDoc['kind'];
      content?: string;
    },
    meta: ActivityMeta = {},
  ): Promise<{ annotation: UnitAnnotation; doc: AnnotationDoc; filePath: string }> {
    const fileName = `${slugify(input.title)}-${Date.now().toString(36)}.md`;
    const absPath = path.join(this.ctx.paths.docsDir, fileName);
    const relPath = `codial/docs/${fileName}`;
    await fs.mkdir(this.ctx.paths.docsDir, { recursive: true });

    const body =
      input.content ??
      [
        `# ${input.title}`,
        '',
        `- **绑定目标**：\`${input.target.kind}:${input.target.id}\``,
        `- **文档类型**：${input.kind ?? 'design'}`,
        `- **创建时间**：${new Date().toISOString()}`,
        '',
        '## 背景与目标',
        '',
        '## 实现要点与约束',
        '',
      ].join('\n');
    await fs.writeFile(absPath, body, 'utf8');

    const doc: AnnotationDoc = {
      title: input.title,
      pathOrUrl: relPath,
      kind: input.kind ?? 'design',
    };
    const existing = await this.ctx.annotationStore.get(input.target.kind, input.target.id);
    const docs = [...(existing?.docs ?? []), doc];
    const annotation = await this.upsert(
      {
        ...(existing ?? { target: input.target }),
        docs,
      },
      meta,
    );
    return { annotation, doc, filePath: relPath };
  }

  /** 在工作区 codial/skills/<id>/SKILL.md 创建专属 Skill 并绑定到目标单元。 */
  async createSkill(
    input: {
      target: TargetRef;
      id: string;
      description?: string;
      content?: string;
    },
    meta: ActivityMeta = {},
  ): Promise<{ annotation: UnitAnnotation; skill: AnnotationSkill; filePath: string }> {
    const safeId = slugify(input.id);
    const skillDir = path.join(this.ctx.paths.skillsDir, safeId);
    const absPath = path.join(skillDir, 'SKILL.md');
    const relPath = `codial/skills/${safeId}/SKILL.md`;
    await fs.mkdir(skillDir, { recursive: true });

    const desc =
      input.description?.trim() ||
      `针对 ${input.target.kind}:${input.target.id} 的开发与改造规范`;
    const body =
      input.content ??
      [
        '---',
        `name: ${safeId}`,
        `description: ${desc}`,
        '---',
        '',
        `# ${safeId}`,
        '',
        `> 绑定目标：\`${input.target.kind}:${input.target.id}\``,
        '',
        '## 规范与检查清单',
        '',
        '1. 修改前先通过 `codial_context` 获取最新上下文与关联表结构。',
        '2. 保持接口契约与下游调用方兼容。',
        '',
      ].join('\n');
    await fs.writeFile(absPath, body, 'utf8');

    const skill: AnnotationSkill = {
      id: safeId,
      path: relPath,
      trigger: desc,
    };
    const existing = await this.ctx.annotationStore.get(input.target.kind, input.target.id);
    const skills = [...(existing?.skills ?? []).filter((s) => s.id !== safeId), skill];
    const annotation = await this.upsert(
      {
        ...(existing ?? { target: input.target }),
        skills,
      },
      meta,
    );
    return { annotation, skill, filePath: relPath };
  }
}
