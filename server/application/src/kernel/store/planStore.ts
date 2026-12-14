import type { ModuleBinding, ModuleSemanticsPatch } from '../../model/index.js';
import {
  applySemanticsPatchToPlanModule,
  migrateLegacyToPlan,
  type PlanFile,
  type PlanModule,
} from '../../analysis/planning/index.js';
import { CodialDatabase } from '../db/database.js';
import type { FactsStore } from './factsStore.js';
import type { WorkspacePaths } from './paths.js';

/**
 * 统一规划真相存储 —— 基于 SQLite (`codial/codial.db`)。
 *
 * 扫描器刷新不会丢失模块规划与语义真相。
 */
export class PlanStore {
  constructor(private readonly paths: WorkspacePaths) {}

  async exists(): Promise<boolean> {
    const db = new CodialDatabase(this.paths.codialDir);
    try {
      return db.hasPlan();
    } finally {
      db.close();
    }
  }

  async read(): Promise<PlanFile> {
    const db = new CodialDatabase(this.paths.codialDir);
    try {
      return db.readPlan() ?? { version: 1, modules: [] };
    } finally {
      db.close();
    }
  }

  async readOrMigrate(factsStore?: FactsStore): Promise<PlanFile> {
    if (await this.exists()) {
      return this.read();
    }

    const legacyFacts = factsStore ? ((await factsStore.readTolerant()) ?? undefined) : undefined;
    const hasLegacy =
      Boolean(legacyFacts?.bindings?.length) ||
      Boolean(
        legacyFacts?.modules?.some(
          (m) => m.name || m.summary || m.purpose || m.status || m.next || m.owner || m.notes,
        ),
      );

    const plan = migrateLegacyToPlan(undefined, legacyFacts);
    if (hasLegacy) {
      await this.write(plan);
    }
    return plan;
  }

  async write(plan: PlanFile): Promise<PlanFile> {
    const next: PlanFile = {
      ...plan,
      version: 1,
      updatedAt: new Date().toISOString(),
    };
    const db = new CodialDatabase(this.paths.codialDir);
    try {
      db.writePlan(next);
    } finally {
      db.close();
    }
    return next;
  }

  async saveProposals(
    proposals: PlanModule[],
    factsStore?: FactsStore,
  ): Promise<PlanFile> {
    const plan = await this.readOrMigrate(factsStore);
    const stamped = proposals.map((m) => ({
      ...m,
      status: 'proposed' as const,
      updatedAt: new Date().toISOString(),
    }));
    return this.write({ ...plan, proposals: stamped });
  }

  async applyProposals(
    confirmedBy: 'agent' | 'human' = 'agent',
    factsStore?: FactsStore,
  ): Promise<PlanFile> {
    const plan = await this.readOrMigrate(factsStore);
    const proposals = plan.proposals ?? [];
    if (!proposals.length) return plan;

    const now = new Date().toISOString();
    const byId = new Map(plan.modules.map((m) => [m.id, m]));
    for (const p of proposals) {
      byId.set(p.id, {
        ...p,
        status: 'confirmed',
        confirmedBy,
        confirmedAt: now,
        updatedAt: now,
      });
    }

    return this.write({
      ...plan,
      modules: [...byId.values()],
      proposals: undefined,
    });
  }

  async updateModule(
    moduleId: string,
    patch: Partial<PlanModule>,
    factsStore?: FactsStore,
  ): Promise<PlanModule | undefined> {
    const plan = await this.readOrMigrate(factsStore);
    const idx = plan.modules.findIndex((m) => m.id === moduleId);
    if (idx < 0) return undefined;
    const updated: PlanModule = {
      ...plan.modules[idx]!,
      ...patch,
      id: moduleId,
      updatedAt: new Date().toISOString(),
    };
    const modules = [...plan.modules];
    modules[idx] = updated;
    await this.write({ ...plan, modules });
    return updated;
  }

  async removeModule(
    moduleId: string,
    factsStore?: FactsStore,
  ): Promise<boolean> {
    const plan = await this.readOrMigrate(factsStore);
    const next = plan.modules.filter((m) => m.id !== moduleId);
    if (next.length === plan.modules.length) return false;
    await this.write({ ...plan, modules: next });
    return true;
  }

  async updateSemantics(
    moduleId: string,
    patch: ModuleSemanticsPatch,
    factsStore?: FactsStore,
  ): Promise<PlanModule> {
    const plan = await this.readOrMigrate(factsStore);
    const idx = plan.modules.findIndex((m) => m.id === moduleId);
    const base: PlanModule =
      idx >= 0 ? plan.modules[idx]! : { id: moduleId, members: [] };
    const updated = applySemanticsPatchToPlanModule(base, patch);
    const modules = [...plan.modules];
    if (idx >= 0) modules[idx] = updated;
    else modules.push(updated);
    await this.write({ ...plan, modules });
    return updated;
  }

  async addBinding(
    binding: ModuleBinding,
    factsStore?: FactsStore,
  ): Promise<PlanFile> {
    const plan = await this.readOrMigrate(factsStore);
    const key = (b: ModuleBinding) =>
      `${b.moduleId}:${b.unitId ?? b.tableKey ?? b.paths?.join(',') ?? ''}`;
    const bindings = (plan.bindings ?? []).filter((b) => key(b) !== key(binding));
    bindings.push({ ...binding, confirmedAt: binding.confirmedAt ?? new Date().toISOString() });
    return this.write({ ...plan, bindings });
  }
}
