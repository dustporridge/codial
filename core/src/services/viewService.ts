import fs from 'node:fs/promises';
import type { Drift, Graph } from '../model/index.js';
import {
  buildContext,
  buildGraph,
  buildProjectTree,
  buildRelations,
  buildUnitDetail,
  renderViews,
  runDriftRules,
  type DetailFlags,
  type ProjectTree,
  type RelationDensity,
  type RelationDetail,
  type RelationScope,
  type RelationView,
  type UnitDetail,
} from '../engine/views/index.js';
import type {
  FchainPreviewRow,
  FchainUnitPreviewRow,
  UnitSummaryRow,
} from '../kernel/db/database.js';
import {
  buildModuleOverview,
  type FunctionalChain,
  type ModuleChainLink,
  type ModuleOverview,
} from '../engine/graph/functionalChains.js';
import type { CheckOptions, ContextOptions, ServiceContext } from './types.js';
import type { WorkspaceService } from './workspaceService.js';
import type { DatabaseService } from './databaseService.js';

export class ViewService {
  constructor(
    private readonly ctx: ServiceContext,
    private readonly workspaces: WorkspaceService,
    private readonly databases: DatabaseService,
  ) {}

  private async withMigratedDb<T>(fn: (db: import('../kernel/db/database.js').CodialDatabase) => T): Promise<T> {
    const needsMigration = this.ctx.withDb((db) => db.getMeta('migrated_json') !== '1');
    if (needsMigration) {
      const facts = await this.ctx.factsStore.readTolerant();
      if (facts) {
        const links = await this.ctx.linkStore.read();
        const plan = await this.ctx.planStore.readOrMigrate(this.ctx.factsStore);
        return this.ctx.withDb((db) => {
          db.materializeAll(facts, links, plan);
          return fn(db);
        });
      }
    }
    return this.ctx.withDb(fn);
  }

  async graph(): Promise<Graph> {
    const facts = await this.ctx.factsStore.read();
    return buildGraph(facts);
  }

  async functionalChains(projectId?: string): Promise<FunctionalChain[]> {
    return this.withMigratedDb((db) => db.queryFunctionalChains(projectId));
  }

  async moduleOverview(moduleId: string): Promise<ModuleOverview | null> {
    await this.withMigratedDb(() => undefined);
    const facts = await this.ctx.factsStore.read();
    const links = await this.ctx.linkStore.read();
    const plan = await this.ctx.planStore.readOrMigrate(this.ctx.factsStore);
    const mod =
      plan.modules.find((m) => m.id === moduleId) ??
      plan.proposals?.find((m) => m.id === moduleId);
    if (!mod) return null;
    return buildModuleOverview(mod, {
      units: facts.units ?? [],
      entries: facts.entries ?? [],
      chains: facts.chains ?? [],
      methodEdges: facts.methodEdges ?? [],
      links,
    });
  }

  /** L3 -> L2：查询某业务模块下的功能链路预览（不拉取底层类细节）。 */
  async moduleFchains(moduleId: string): Promise<{
    chains: FchainPreviewRow[];
    links: ModuleChainLink[];
    tables: string[];
  } | null> {
    const plan = await this.ctx.planStore.readOrMigrate(this.ctx.factsStore);
    const exists =
      plan.modules.some((m) => m.id === moduleId) ||
      (plan.proposals ?? []).some((m) => m.id === moduleId);
    if (!exists) return null;
    return this.withMigratedDb((db) => db.queryModuleFchains(moduleId));
  }

  /** L2 -> L1：查询某条功能链路内的类预览（仅摘要列，不含 methods/fields 大数组）。 */
  async fchainUnits(fchainId: string): Promise<FchainUnitPreviewRow[]> {
    return this.withMigratedDb((db) => db.queryFchainUnitPreviews(fchainId));
  }

  /** L1 分层分页查询工程内的类摘要（避免一次加载全量 CodeUnit[] 导致卡顿）。 */
  async projectUnits(
    projectId: string,
    opts?: { layer?: string; category?: string; page?: number; pageSize?: number },
  ): Promise<{ items: UnitSummaryRow[]; total: number }> {
    return this.withMigratedDb((db) => db.queryProjectUnits(projectId, opts));
  }

  async tree(projectId = ''): Promise<ProjectTree> {
    const facts = await this.ctx.factsStore.read();
    const links = await this.ctx.linkStore.read();
    const units = projectId
      ? (facts.units ?? []).filter((u) => u.projectId === projectId)
      : (facts.units ?? []);
    const entries = projectId
      ? (facts.entries ?? []).filter((e) => e.projectId === projectId)
      : (facts.entries ?? []);
    return buildProjectTree({
      projectId,
      units,
      entries,
      tables: facts.tables ?? [],
      links,
    });
  }

  async context(moduleId: string, options: ContextOptions = {}): Promise<unknown> {
    const facts = await this.ctx.factsStore.read();
    const pkg = buildContext(facts, moduleId, options);
    if (options.includeRequirements !== false) {
      pkg.requirements = await this.ctx.requirementStore.toRefs({ module: moduleId });
    }
    if (options.includeDrift !== false) {
      const allDrifts = await this.check({ includeInfo: false });
      pkg.drift = allDrifts.filter(
        (d) => d.subject === moduleId || d.detail.includes(moduleId),
      );
    }
    const intent = await fs.readFile(this.ctx.paths.intentFile, 'utf8').catch(() => undefined);
    const allAnnotations = await this.ctx.annotationStore.readAll();
    const mod = facts.modules.find((m) => m.id === moduleId);
    const modUnitIds = new Set((mod?.codeUnits ?? []).map((u) => u.id));
    const modEntryIds = new Set(
      (facts.entries ?? []).filter((e) => e.ownerUnitId && modUnitIds.has(e.ownerUnitId)).map((e) => e.id),
    );
    const annotations = allAnnotations.filter(
      (a) =>
        (a.target.kind === 'module' && a.target.id === moduleId) ||
        (a.target.kind === 'chain' && modEntryIds.has(a.target.id)) ||
        (a.target.kind === 'unit' && modUnitIds.has(a.target.id)) ||
        (a.target.kind === 'method' && modUnitIds.has(a.target.id.split('#')[0] ?? '')),
    );
    return {
      ...pkg,
      ...(intent ? { intent } : {}),
      ...(annotations.length ? { annotations } : {}),
    };
  }

  /** 自底向上聚合任意方法 / 单元 / 链路 / 模块的知识绑定上下文。 */
  async targetContext(target: { kind: 'method' | 'unit' | 'chain' | 'module'; id: string }) {
    const facts = await this.ctx.factsStore.readTolerant();
    const allAnnotations = await this.ctx.annotationStore.readAll();
    const plan = await this.ctx.planStore.readOrMigrate(this.ctx.factsStore);

    const relatedTargets: { kind: string; id: string }[] = [target];
    if (target.kind === 'method') {
      const unitId = target.id.split('#')[0] ?? '';
      if (unitId) relatedTargets.push({ kind: 'unit', id: unitId });
    }
    const unitIdForLookup =
      target.kind === 'method'
        ? target.id.split('#')[0] ?? ''
        : target.kind === 'unit'
          ? target.id
          : '';
    if (unitIdForLookup && facts) {
      for (const c of facts.chains ?? []) {
        if (c.layers.some((n) => n.unitId === unitIdForLookup)) {
          relatedTargets.push({ kind: 'chain', id: c.entryId });
        }
      }
      for (const m of plan.modules) {
        if (m.members.some((mem) => mem.unitId === unitIdForLookup)) {
          relatedTargets.push({ kind: 'module', id: m.id });
        }
      }
    }
    if (target.kind === 'chain') {
      for (const m of plan.modules) {
        if ((m.chainIds ?? []).some((c) => c.chainId === target.id)) {
          relatedTargets.push({ kind: 'module', id: m.id });
        }
      }
    }

    const keys = new Set(relatedTargets.map((t) => `${t.kind}:${t.id}`));
    const matched = allAnnotations.filter((a) => keys.has(`${a.target.kind}:${a.target.id}`));
    const docs = matched.flatMap((a) => a.docs ?? []);
    const skills = matched.flatMap((a) => a.skills ?? []);
    return {
      target,
      chainOfScope: relatedTargets,
      annotations: matched,
      docs,
      skills,
    };
  }

  async unitDetail(unitId: string): Promise<UnitDetail | null> {
    const facts = await this.ctx.factsStore.read();
    const links = await this.ctx.linkStore.read();
    const cfg = await this.ctx.getWorkspace();
    const tables = await this.databases.collectTables(cfg);
    return buildUnitDetail(unitId, {
      units: facts.units ?? [],
      links,
      tables,
    });
  }

  async relations(
    centerId: string,
    density: RelationDensity = 'standard',
    showInjected = false,
    detail?: RelationDetail,
    flags?: DetailFlags,
    scope?: RelationScope,
  ): Promise<RelationView | null> {
    const facts = await this.ctx.factsStore.read();
    const links = await this.ctx.linkStore.read();
    const cfg = await this.ctx.getWorkspace();
    const tables = await this.databases.collectTables(cfg);

    if (centerId.startsWith('module:')) {
      const moduleId = centerId.slice('module:'.length);
      const plan = await this.ctx.planStore.readOrMigrate(this.ctx.factsStore);
      const mod =
        plan.modules.find((m) => m.id === moduleId) ??
        plan.proposals?.find((m) => m.id === moduleId);
      if (!mod) return null;

      const unitById = new Map((facts.units ?? []).map((u) => [u.id, u]));
      const entryByUnit = new Map<string, string[]>();
      for (const e of facts.entries ?? []) {
        if (!e.ownerUnitId) continue;
        const arr = entryByUnit.get(e.ownerUnitId) ?? [];
        arr.push(e.label);
        entryByUnit.set(e.ownerUnitId, arr);
      }

      // 业务模块主画板：按功能链路汇聚入口层 / 功能层 / 基础层三类节点（不显示支撑层与数据体）
      const overview = buildModuleOverview(mod, {
        units: facts.units ?? [],
        entries: facts.entries ?? [],
        chains: facts.chains ?? [],
        methodEdges: facts.methodEdges ?? [],
        links,
      });

      const memberIds = new Set<string>();
      for (const fc of overview.functionalChains) {
        for (const e of fc.entries) if (e.ownerUnitId) memberIds.add(e.ownerUnitId);
        memberIds.add(fc.anchorUnitId);
        for (const f of fc.foundations) memberIds.add(f.unitId);
      }
      for (const m of mod.members ?? []) {
        memberIds.add(m.unitId);
      }

      const nodes: RelationView['nodes'] = [];
      const includedIds = new Set<string>();

      for (const uid of memberIds) {
        const u = unitById.get(uid);
        if (!u) continue;
        if (u.role.category !== 'component') continue;
        if (
          u.role.layer !== 'entry' &&
          u.role.layer !== 'function' &&
          u.role.layer !== 'foundation'
        ) {
          continue;
        }
        includedIds.add(u.id);
        const routeLabels = entryByUnit.get(u.id);
        nodes.push({
          id: u.id,
          kind: 'unit',
          label: u.fqn.split('.').pop() ?? u.fqn,
          file: u.file,
          sub: routeLabels?.slice(0, 2).join(' · '),
          layer: u.role.layer,
          depth: 1,
        });
      }

      const edges: RelationView['edges'] = [];
      const edgeSeen = new Set<string>();
      for (const l of links) {
        if (l.kind !== 'code' && l.kind !== 'http') continue;
        if (!includedIds.has(l.from) || !includedIds.has(l.to) || l.from === l.to) continue;
        const eKey = `${l.from}->${l.to}:${l.kind}`;
        if (edgeSeen.has(eKey)) continue;
        edgeSeen.add(eKey);
        edges.push({
          from: l.from,
          to: l.to,
          kind: l.kind,
          via: l.via,
          direction: 'out',
        });
      }

      const byLayer = (layer: 'entry' | 'function' | 'foundation') =>
        nodes.filter((n) => n.layer === layer);
      const groups: RelationView['groups'] = (
        [
          { layer: 'entry' as const, label: '入口层', nodes: byLayer('entry') },
          { layer: 'function' as const, label: '功能层', nodes: byLayer('function') },
          { layer: 'foundation' as const, label: '基础层', nodes: byLayer('foundation') },
        ] satisfies RelationView['groups']
      ).filter((g) => g.nodes.length > 0);

      const centerNode: RelationView['nodes'][number] = {
        id: centerId,
        kind: 'unit',
        label: mod.name ?? mod.id,
        sub: mod.summary ?? `${nodes.length} 个核心节点`,
        layer: 'function',
        depth: 0,
      };

      return {
        center: centerNode,
        nodes,
        edges,
        groups,
        tables: [],
        entries: [],
        mounts: [],
        relatedChains: [],
      };
    }

    return buildRelations(centerId, {
      units: facts.units ?? [],
      links,
      entries: facts.entries ?? [],
      chains: facts.chains ?? [],
      methodEdges: facts.methodEdges ?? [],
      tables,
      density,
      showInjected,
      detail,
      flags,
      scope,
    });
  }

  async project(): Promise<{ path: string; bytes: number }[]> {
    const facts = await this.ctx.factsStore.read();
    const files = renderViews(facts);
    const written: { path: string; bytes: number }[] = [];
    for (const file of files) {
      const abs = `${this.ctx.paths.viewsDir}/${file.path}`;
      await fs.mkdir(abs.slice(0, abs.lastIndexOf('/')), { recursive: true });
      await fs.writeFile(abs, file.content, 'utf8');
      written.push({ path: file.path, bytes: Buffer.byteLength(file.content, 'utf8') });
    }
    return written;
  }

  async check(options: CheckOptions = {}): Promise<Drift[]> {
    const facts = await this.ctx.factsStore.read();
    const config = await this.ctx.getWorkspace();
    const drifts = runDriftRules(facts, config as never, options);
    const ruleFilter = options.rules ? new Set(options.rules) : undefined;
    const enabled = (rule: string) => !ruleFilter || ruleFilter.has(rule);

    for (const p of await this.workspaces.listWorkspaceProjects()) {
      if (!p.exists && enabled('project.missing')) {
        drifts.push({
          rule: 'project.missing',
          severity: 'error',
          detail: `工程 ${p.id} 的路径不存在：${p.absolutePath}`,
          subject: p.id,
          hint: '更新 workspace.json 里的 projects[].path',
        });
      }
    }

    // 校验四级知识绑定防悬空（binding.orphaned / binding.stale）
    const annotations = await this.ctx.annotationStore.readAll();
    const unitById = new Map((facts.units ?? []).map((u) => [u.id, u]));
    const entryIds = new Set((facts.entries ?? []).map((e) => e.id));
    const plan = await this.ctx.planStore.readOrMigrate(this.ctx.factsStore);
    const moduleIds = new Set(plan.modules.map((m) => m.id));

    for (const ann of annotations) {
      if (ann.target.kind === 'unit') {
        const u = unitById.get(ann.target.id);
        if (!u && enabled('binding.orphaned')) {
          drifts.push({
            rule: 'binding.orphaned',
            severity: 'warn',
            detail: `知识绑定指向的单元已不存在：${ann.target.id}`,
            subject: ann.target.id,
            hint: '代码单元可能已重命名或删除，请在详情面板重新锚定或清理绑定',
          });
        }
      } else if (ann.target.kind === 'method') {
        const [uid, methodName] = ann.target.id.split('#');
        const u = uid ? unitById.get(uid) : undefined;
        const m = u?.methods?.find((x) => x.name === methodName);
        if ((!u || !m) && enabled('binding.orphaned')) {
          drifts.push({
            rule: 'binding.orphaned',
            severity: 'warn',
            detail: `知识绑定指向的方法已不存在：${ann.target.id}`,
            subject: ann.target.id,
            hint: '方法可能已重命名或移除，请复核关联文档与 Skill',
          });
        } else if (m && ann.signatureHint && enabled('binding.stale')) {
          const currentSig = `${m.name}(${(m.params ?? []).map((p) => p.type ?? p.name).join(',')})`;
          if (currentSig !== ann.signatureHint) {
            drifts.push({
              rule: 'binding.stale',
              severity: 'warn',
              detail: `方法签名已变化（${ann.signatureHint} -> ${currentSig}），关联知识待复核`,
              subject: ann.target.id,
              hint: '请复核该方法绑定的开发文档与 Skill 是否仍适用',
            });
          }
        }
      } else if (ann.target.kind === 'chain' && !entryIds.has(ann.target.id) && enabled('binding.orphaned')) {
        drifts.push({
          rule: 'binding.orphaned',
          severity: 'warn',
          detail: `知识绑定指向的链路入口已不存在：${ann.target.id}`,
          subject: ann.target.id,
          hint: '接口路由可能已变更，请重新绑定链路',
        });
      } else if (ann.target.kind === 'module' && !moduleIds.has(ann.target.id) && enabled('binding.orphaned')) {
        drifts.push({
          rule: 'binding.orphaned',
          severity: 'warn',
          detail: `知识绑定指向的业务模块已不存在：${ann.target.id}`,
          subject: ann.target.id,
          hint: '模块可能已合并或重命名',
        });
      }
    }

    // 校验跨模块链路主归属重复声明（module.duplicate.primary）
    if (enabled('module.duplicate.primary')) {
      const primaryClaim = new Map<string, string[]>();
      for (const mod of plan.modules) {
        for (const c of mod.chainIds ?? []) {
          if (c.belong !== 'primary') continue;
          const owners = primaryClaim.get(c.chainId) ?? [];
          owners.push(mod.id);
          primaryClaim.set(c.chainId, owners);
        }
      }
      for (const [chainId, owners] of primaryClaim) {
        if (owners.length > 1) {
          drifts.push({
            rule: 'module.duplicate.primary',
            severity: 'warn',
            detail: `链路 ${chainId} 被多个业务模块同时声明为 primary：${owners.join(', ')}`,
            subject: chainId,
            hint: '每条链路只能有一个 primary 主归属模块，其余模块请改为 secondary',
          });
        }
      }
    }

    return drifts;
  }
}
