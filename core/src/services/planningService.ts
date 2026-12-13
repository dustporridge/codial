import fs from 'node:fs/promises';
import path from 'node:path';
import type {
  Domain,
  DomainIndex,
  DomainView,
  ModuleBinding,
  ModuleFact,
  ModuleSemanticsPatch,
  Requirement,
  RequirementStatus,
} from '../model/index.js';
import {
  buildDomainView,
  domainToPlanModule,
  planModuleToDomain,
  planToDomainIndex,
  projectPlanToModules,
  scopeProjectModules,
  type PlanFile,
  type PlanModule,
} from '../engine/planning/index.js';
import type { ActivityMeta } from '../kernel/store/activityStore.js';
import type { ActivityService } from './activityService.js';
import type { ServiceContext } from './types.js';

export class PlanningService {
  constructor(
    private readonly ctx: ServiceContext,
    private readonly activity?: ActivityService,
  ) {}

  private async syncFactsProjection(plan: PlanFile): Promise<void> {
    const facts = await this.ctx.factsStore.readTolerant();
    if (!facts) return;
    facts.modules = projectPlanToModules(plan, facts.modules, facts.units ?? []);
    if (plan.bindings?.length) {
      facts.bindings = plan.bindings;
    }
    await this.ctx.factsStore.write(facts);
    const links = await this.ctx.linkStore.read();
    this.ctx.withDb((db) => db.transaction(() => db.materializeModules(plan, facts, links)));
  }

  async getIntent(): Promise<{ content: string; exists: boolean }> {
    try {
      const content = await fs.readFile(this.ctx.paths.intentFile, 'utf8');
      return { content, exists: true };
    } catch {
      return { content: '', exists: false };
    }
  }

  async saveIntent(content: string, meta: ActivityMeta = {}): Promise<{ content: string; exists: true }> {
    const before = await this.getIntent();
    await fs.mkdir(path.dirname(this.ctx.paths.intentFile), { recursive: true });
    await fs.writeFile(this.ctx.paths.intentFile, content, 'utf8');
    await this.activity?.record({
      actor: meta.actor ?? 'human',
      channel: meta.channel ?? 'http',
      action: 'plan.propose',
      summary: '更新开发者模块意图契约 intent.md',
      items: [{ target: 'intent.md', before: before.content, after: content }],
    });
    return { content, exists: true };
  }

  async getPlan(): Promise<PlanFile> {
    return this.ctx.planStore.readOrMigrate(this.ctx.factsStore);
  }

  async proposePlan(modules: PlanModule[]): Promise<PlanFile> {
    const facts = await this.ctx.factsStore.readTolerant();
    const current = await this.getPlan();
    const plan = await this.ctx.planStore.saveProposals(
      scopeProjectModules(modules, current.modules, facts ?? undefined),
      this.ctx.factsStore,
    );
    if (facts) {
      const links = await this.ctx.linkStore.read();
      this.ctx.withDb((db) => db.transaction(() => db.materializeModules(plan, facts, links)));
    }
    return plan;
  }

  async applyPlan(
    confirmedBy: 'agent' | 'human' = 'agent',
    meta: ActivityMeta = {},
  ): Promise<PlanFile> {
    const beforePlan = await this.getPlan();
    const plan = await this.ctx.planStore.applyProposals(
      confirmedBy,
      this.ctx.factsStore,
    );
    await this.syncFactsProjection(plan);
    await this.activity?.record({
      actor: meta.actor ?? confirmedBy,
      channel: meta.channel ?? 'http',
      action: 'plan.apply',
      summary: `应用模块规划（共 ${plan.modules.length} 个模块）`,
      items: [
        {
          target: 'plan',
          before: { modules: beforePlan.modules },
          after: { modules: plan.modules },
        },
      ],
    });
    return plan;
  }

  async listDomains(): Promise<Domain[]> {
    const plan = await this.getPlan();
    return plan.modules.map(planModuleToDomain);
  }

  async domainIndex(): Promise<DomainIndex> {
    const plan = await this.getPlan();
    return planToDomainIndex(plan);
  }

  async domainView(domainId: string): Promise<DomainView | undefined> {
    const domains = await this.listDomains();
    const domain = domains.find((d) => d.id === domainId);
    if (!domain) return undefined;
    const facts = await this.ctx.factsStore.read();
    const links = await this.ctx.linkStore.read();
    return buildDomainView(domain, facts, links);
  }

  async proposeDomains(domains: Domain[]): Promise<DomainIndex> {
    const plan = await this.proposePlan(domains.map(domainToPlanModule));
    return planToDomainIndex(plan);
  }

  async applyDomains(confirmedBy: 'agent' | 'human' = 'agent'): Promise<Domain[]> {
    const plan = await this.applyPlan(confirmedBy);
    return plan.modules.map(planModuleToDomain);
  }

  async updateDomain(domainId: string, patch: Partial<Domain>): Promise<Domain | undefined> {
    const updated = await this.ctx.planStore.updateModule(
      domainId,
      patch,
      this.ctx.factsStore,
    );
    if (!updated) return undefined;
    await this.syncFactsProjection(await this.getPlan());
    return planModuleToDomain(updated);
  }

  async removeDomain(domainId: string): Promise<boolean> {
    return this.ctx.planStore.removeModule(domainId, this.ctx.factsStore);
  }

  async updateSemantics(moduleId: string, patch: ModuleSemanticsPatch): Promise<ModuleFact> {
    const updatedPlanMod = await this.ctx.planStore.updateSemantics(
      moduleId,
      patch,
      this.ctx.factsStore,
    );
    await this.syncFactsProjection(await this.getPlan());
    const facts = await this.ctx.factsStore.readTolerant();
    const projected = facts?.modules.find((m) => m.id === moduleId);
    if (projected) return projected;
    return {
      id: updatedPlanMod.id,
      name: updatedPlanMod.name,
      summary: updatedPlanMod.summary,
      purpose: updatedPlanMod.purpose,
      next: updatedPlanMod.next,
      owner: updatedPlanMod.owner,
      notes: updatedPlanMod.notes,
    };
  }

  async confirmModule(binding: ModuleBinding): Promise<void> {
    const plan = await this.ctx.planStore.addBinding(
      binding,
      this.ctx.factsStore,
    );
    await this.syncFactsProjection(plan);
  }

  async mergeModules(from: string, into: string): Promise<void> {
    const facts = await this.ctx.factsStore.read();
    const source = facts.modules.find((m) => m.id === from);
    const target = facts.modules.find((m) => m.id === into);
    if (!source) throw new Error(`模块不存在：${from}`);
    if (!target) throw new Error(`模块不存在：${into}`);
    target.paths = [...(target.paths ?? []), ...(source.paths ?? [])];
    target.tables = [...(target.tables ?? []), ...(source.tables ?? [])];
    target.codeUnits = [...(target.codeUnits ?? []), ...(source.codeUnits ?? [])];
    target.routes = [...(target.routes ?? []), ...(source.routes ?? [])];
    target.dependsOn = [...new Set([...(target.dependsOn ?? []), ...(source.dependsOn ?? [])])];
    facts.modules = facts.modules.filter((m) => m.id !== from);
    await this.ctx.factsStore.write(facts);
  }

  async splitModule(from: string, to: string, units: string[]): Promise<void> {
    const facts = await this.ctx.factsStore.read();
    const source = facts.modules.find((m) => m.id === from);
    let target = facts.modules.find((m) => m.id === to);
    if (!source) throw new Error(`模块不存在：${from}`);
    if (!target) {
      target = { id: to };
      facts.modules.push(target);
    }
    const moving = new Set(units);
    const staying: ModuleFact['codeUnits'] = [];
    const movingUnits: ModuleFact['codeUnits'] = [];
    for (const unit of source.codeUnits ?? []) {
      (moving.has(unit.id) ? movingUnits : staying).push(unit);
    }
    source.codeUnits = staying;
    target.codeUnits = [...(target.codeUnits ?? []), ...movingUnits];
    await this.ctx.factsStore.write(facts);
  }

  async assignUnit(unitId: string, moduleId: string): Promise<void> {
    const facts = await this.ctx.factsStore.read();
    for (const module of facts.modules) {
      const units = module.codeUnits ?? [];
      const index = units.findIndex((u) => u.id === unitId);
      if (index >= 0) {
        const [unit] = units.splice(index, 1);
        if (unit) unit.moduleId = moduleId;
        module.codeUnits = units;
      }
    }
    for (const unit of facts.units ?? []) {
      if (unit.id === unitId) unit.moduleId = moduleId;
    }
    await this.ctx.factsStore.write(facts);
  }

  async listRequirements(filter?: {
    module?: string;
    status?: RequirementStatus;
  }): Promise<Requirement[]> {
    return this.ctx.requirementStore.list(filter);
  }

  async createRequirement(input: {
    title: string;
    module?: string;
    owner?: string;
    body?: string;
  }): Promise<Requirement> {
    return this.ctx.requirementStore.create(input);
  }

  async updateRequirement(
    id: string,
    patch: Partial<Pick<Requirement, 'title' | 'status' | 'module' | 'owner'>>,
  ): Promise<Requirement> {
    return this.ctx.requirementStore.update(id, patch);
  }

  async appendAnalysis(id: string, content: string, author: 'agent' | 'human' = 'agent'): Promise<void> {
    await this.ctx.requirementStore.appendAnalysis(id, content, author);
  }
}
