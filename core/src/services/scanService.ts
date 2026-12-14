import type { CodeUnit, Facts, Link, ModuleBinding, ModuleFact } from '../model/index.js';
import { scanWorkspace } from '../kernel/scan/index.js';
import { buildLinks } from '../engine/graph/index.js';
import { applyLinkPatches } from '../kernel/taxonomy/chainOverlay.js';
import { projectPlanToModules } from '../engine/planning/index.js';
import { listProfiles, type ProfileMeta } from '../kernel/taxonomy/profiles/index.js';
import type { ActivityMeta } from '../kernel/store/activityStore.js';
import type { ActivityService } from './activityService.js';
import type { ScanOptions, SearchHit, ServiceContext, StatusSummary } from './types.js';
import type { WorkspaceService } from './workspaceService.js';
import type { DatabaseService } from './databaseService.js';

export class ScanService {
  constructor(
    private readonly ctx: ServiceContext,
    private readonly workspaces: WorkspaceService,
    private readonly databases: DatabaseService,
    private readonly activity?: ActivityService,
  ) {}

  async getProfiles(): Promise<{
    available: ProfileMeta[];
    active: { genericOnly?: boolean; enabled?: Record<string, boolean> };
  }> {
    const config = await this.ctx.getWorkspace();
    return {
      available: listProfiles(),
      active: config.profiles ?? {},
    };
  }

  async saveProfiles(profiles: {
    genericOnly?: boolean;
    enabled?: Record<string, boolean>;
  }): Promise<{ genericOnly?: boolean; enabled?: Record<string, boolean> }> {
    const config = await this.ctx.getWorkspace();
    const next = {
      ...config,
      profiles: {
        ...(profiles.genericOnly !== undefined ? { genericOnly: profiles.genericOnly } : {}),
        ...(profiles.enabled ? { enabled: profiles.enabled } : {}),
      },
    };
    await this.workspaces.writeWorkspace(next);
    return next.profiles ?? {};
  }

  async scan(options: ScanOptions = {}, meta: ActivityMeta = {}): Promise<Facts> {
    const config = await this.ctx.getWorkspace();
    const previous = (await this.ctx.factsStore.readTolerant()) ?? undefined;
    const overrides = await this.ctx.overrideStore.read();
    const chainPatches = await this.ctx.chainOverrideStore.read();
    const facts = await scanWorkspace(this.ctx.root, config, {
      ...options,
      previous,
      overrides,
      chainPatches,
    });
    facts.tables = await this.databases.collectTables(config);

    const plan = await this.ctx.planStore.readOrMigrate(this.ctx.factsStore);
    if (plan.bindings?.length) {
      facts.bindings = plan.bindings;
    }
    if (plan.modules.length) {
      facts.modules = projectPlanToModules(plan, facts.modules, facts.units ?? []);
    }

    await this.ctx.factsStore.write(facts);

    const rawLinks = buildLinks(facts.units ?? [], {
      dbIds: (config.databases ?? []).map((d) => d.id),
    });
    const links = chainPatches.length
      ? applyLinkPatches(rawLinks, facts.units ?? [], chainPatches)
      : rawLinks;
    await this.ctx.linkStore.write(links);

    // 采集源码文件指纹（mtime:size），用于 SQLite 物化与增量扫描比对
    const fileHashes = new Map<string, string>();
    const fsPromises = await import('node:fs/promises');
    const pathMod = await import('node:path');
    const projPathById = new Map(
      (config.projects ?? []).map((p) => [p.id, pathMod.resolve(this.ctx.root, p.path)]),
    );
    await Promise.all(
      (facts.units ?? []).map(async (u) => {
        const base = projPathById.get(u.projectId);
        if (!base || !u.file) return;
        const key = `${u.projectId}:${u.file}`;
        if (fileHashes.has(key)) return;
        try {
          const st = await fsPromises.stat(pathMod.join(base, u.file));
          fileHashes.set(key, `${st.mtimeMs}:${st.size}`);
        } catch {
          /* ignore missing files */
        }
      }),
    );

    // 原子写入 SQLite（L0/L1/L2/L3 全量物化）
    this.ctx.withDb((db) => db.materializeAll(facts, links, plan, fileHashes));

    await this.activity?.record({
      actor: meta.actor ?? 'system',
      channel: meta.channel ?? 'http',
      action: 'scan',
      summary: `扫描工作区（${facts.units?.length ?? 0} 个单元，${facts.entries?.length ?? 0} 个入口）`,
    });
    return facts;
  }

  async facts(): Promise<Facts> {
    return this.ctx.factsStore.read();
  }

  async links(filter?: { kind?: Link['kind'] }): Promise<Link[]> {
    const all = await this.ctx.linkStore.read();
    return filter?.kind ? all.filter((l) => l.kind === filter.kind) : all;
  }

  async linksOf(unitId: string): Promise<Link[]> {
    return this.ctx.linkStore.linksOf(unitId);
  }

  /** 旧版模块、统计和搜索接口也能看到首扫模块，避免将自动结果写回用户规划。 */
  private visibleModules(facts: Facts): ModuleFact[] {
    const modules = this.ctx.withDb(db => db.queryModules());
    return modules.length
      ? projectPlanToModules({ version: 1, modules }, facts.modules, facts.units ?? [])
      : facts.modules;
  }

  async listModules(): Promise<ModuleFact[]> {
    return this.visibleModules(await this.ctx.factsStore.read());
  }

  async listUnits(filter?: { projectId?: string; moduleId?: string }): Promise<CodeUnit[]> {
    const facts = await this.ctx.factsStore.read();
    const moduleId = filter?.moduleId;
    const members = moduleId ? this.ctx.withDb(db => db.queryModule(moduleId)?.members) : undefined;
    const ids = new Set(members?.map(m => m.unitId));
    return (facts.units ?? []).filter(
      (u) =>
        (!filter?.projectId || u.projectId === filter.projectId) &&
        (!filter?.moduleId ||
          ids.has(u.id) ||
          u.moduleId === filter.moduleId ||
          (u.moduleCandidates ?? []).some((c) => c.module === filter.moduleId)),
    );
  }

  async listBindings(): Promise<ModuleBinding[]> {
    return (await this.ctx.factsStore.read()).bindings ?? [];
  }

  async status(): Promise<StatusSummary> {
    const facts = await this.ctx.factsStore.read();
    const modules = this.visibleModules(facts);
    const projects = await this.workspaces.listWorkspaceProjects();
    const requirements = await this.ctx.requirementStore.list();
    const projectStats = new Map((facts.projects ?? []).map((p) => [p.id, p]));

    return {
      project: facts.project.name,
      projects: projects.map((p) => {
        const stat = projectStats.get(p.id);
        return {
          id: p.id,
          name: p.name,
          path: p.path,
          exists: p.exists,
          unitCount: stat?.unitCount ?? 0,
          routeCount: stat?.routeCount ?? 0,
          tableCount: stat?.tableCount ?? 0,
          errors: stat?.errors,
        };
      }),
      modules: modules.map((m) => ({
        id: m.id,
        name: m.name,
        status: m.status,
        next: m.next,
        owner: m.owner,
        summary: m.summary,
        tableCount: m.tables?.length ?? 0,
        routeCount: m.routes?.length ?? 0,
        unitCount: m.codeUnits?.length ?? 0,
      })),
      totals: {
        projects: projects.length,
        modules: modules.length,
        tables: facts.tables?.length ?? 0,
        routes: facts.projects?.reduce((n, p) => n + p.routeCount, 0)
          ?? facts.modules.reduce((n, m) => n + (m.routes?.length ?? 0), 0),
        units: facts.units?.length ?? 0,
        requirements: requirements.length,
        openRequirements: requirements.filter((r) => r.status !== 'done' && r.status !== 'dropped').length,
      },
    };
  }

  async search(query: string): Promise<SearchHit[]> {
    const facts = await this.ctx.factsStore.read();
    const q = query.toLowerCase();
    const hits: SearchHit[] = [];
    for (const p of await this.workspaces.listWorkspaceProjects()) {
      if (p.id.toLowerCase().includes(q) || p.name?.toLowerCase().includes(q)) {
        hits.push({ kind: 'project', id: p.id, title: p.name ?? p.id, path: p.path });
      }
    }
    for (const m of this.visibleModules(facts)) {
      if (
        m.id.toLowerCase().includes(q) ||
        m.name?.toLowerCase().includes(q) ||
        m.summary?.toLowerCase().includes(q)
      ) {
        hits.push({ kind: 'module', id: m.id, title: m.name ?? m.id, excerpt: m.summary });
      }
    }
    for (const u of facts.units ?? []) {
      if (u.fqn.toLowerCase().includes(q)) {
        hits.push({ kind: 'code', id: u.id, title: u.fqn, path: u.file });
      }
    }
    for (const t of facts.tables ?? []) {
      if (t.key.toLowerCase().includes(q)) {
        hits.push({ kind: 'table', id: t.key, title: t.key, excerpt: t.comment });
      }
    }
    for (const r of await this.ctx.requirementStore.list()) {
      if (
        r.id.toLowerCase().includes(q) ||
        r.title?.toLowerCase().includes(q) ||
        r.excerpt?.toLowerCase().includes(q)
      ) {
        hits.push({
          kind: 'requirement',
          id: r.id,
          title: r.title ?? r.id,
          path: r.path,
          excerpt: r.excerpt,
        });
      }
    }
    return hits;
  }
}
