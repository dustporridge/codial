import type { ClassificationDecision } from '../analysis/classify/index.js';
import { isDeepStrictEqual } from 'node:util';
import { checkPrimaryAssignments, projectPlanToModules, type PlanModule } from '../analysis/planning/index.js';
import type {
  ActivityAction,
  ActivityActor,
  ActivityChannel,
  ActivityEntry,
  ActivityItem,
  ActivityListOptions,
  ActivityMeta,
} from '../kernel/store/activityStore.js';
import { collectGitAnchors } from '../kernel/store/gitAnchor.js';
import type { ScanService } from './scanService.js';
import type { ServiceContext } from './types.js';

function targetKey(unitId: string, method?: string): string {
  return method ? `${unitId}#${method}` : unitId;
}

function parseTarget(target: string): { unitId: string; method?: string } {
  const idx = target.lastIndexOf('#');
  if (idx <= 0) return { unitId: target };
  return { unitId: target.slice(0, idx), method: target.slice(idx + 1) };
}

export interface ActivityRevertResult {
  revertedEntry: ActivityEntry;
  auditEntry: ActivityEntry;
  restoredCount: number;
  rescanned?: boolean;
}

export class ActivityService {
  private scan?: ScanService;

  constructor(private readonly ctx: ServiceContext) {}

  attachScan(scan: ScanService): void {
    this.scan = scan;
  }

  async list(options: ActivityListOptions = {}): Promise<{ items: ActivityEntry[]; total: number }> {
    return this.ctx.activityStore.list(options);
  }

  async record(input: {
    actor: ActivityActor;
    channel: ActivityChannel;
    action: ActivityAction;
    summary: string;
    revertedEntryId?: string;
    items?: ActivityItem[];
  }): Promise<ActivityEntry> {
    const cfg = await this.ctx.getWorkspace().catch(() => null);
    const gitAnchors = cfg?.projects?.length
      ? await collectGitAnchors(this.ctx.root, cfg.projects)
      : [];
    return this.ctx.activityStore.append({
      ...input,
      gitAnchors,
    });
  }

  /**
   * 按日志条目 ID 整批回撤。
   * 恢复 overrides / chainOverrides / plan 的同时，同步恢复 facts.json 并追加回撤审计记录。
   */
  async revert(entryId: string, meta: ActivityMeta = {}): Promise<ActivityRevertResult> {
    const entry = await this.ctx.activityStore.get(entryId);
    if (!entry) {
      throw new Error(`找不到操作记录：${entryId}`);
    }

    const actor = meta.actor ?? 'human';
    const channel = meta.channel ?? 'http';
    let restoredCount = 0;
    let rescanned = false;

    if (entry.action === 'classify.apply') {
      const existingOverrides = await this.ctx.overrideStore.read();
      const overrideMap = new Map(
        existingOverrides.map((d) => [targetKey(d.target.unitId, d.target.method), d]),
      );
      const facts = await this.ctx.factsStore.readTolerant();
      const unitById = new Map((facts?.units ?? []).map((u) => [u.id, u]));

      for (const item of entry.items ?? []) {
        const { unitId, method } = parseTarget(item.target);
        const key = targetKey(unitId, method);
        const before = item.before as
          | {
              override?: ClassificationDecision;
              role?: unknown;
              methodRole?: unknown;
            }
          | undefined;

        if (before?.override) {
          overrideMap.set(key, before.override);
        } else {
          overrideMap.delete(key);
        }

        const unit = unitById.get(unitId);
        if (unit) {
          if (method) {
            if (before?.methodRole) {
              unit.methodRoles = unit.methodRoles ?? {};
              unit.methodRoles[method] = before.methodRole as NonNullable<
                typeof unit.methodRoles
              >[string];
            } else if (unit.methodRoles) {
              delete unit.methodRoles[method];
            }
          } else if (before?.role) {
            unit.role = before.role as typeof unit.role;
          }
        }
        restoredCount++;
      }

      await this.ctx.overrideStore.write([...overrideMap.values()]);
      if (facts && restoredCount > 0) {
        await this.ctx.factsStore.write(facts);
        if (this.scan) {
          await this.scan.scan();
          rescanned = true;
        }
      }
    } else if (entry.action === 'chain.apply') {
      const patchIds = (entry.items ?? []).map((i) => i.target).filter(Boolean);
      const res = await this.ctx.chainOverrideStore.revert({ patchIds });
      restoredCount = res.removedCount;
      if (restoredCount > 0 && this.scan && (await this.ctx.factsStore.readTolerant())) {
        await this.scan.scan();
        rescanned = true;
      }
    } else if (entry.action === 'plan.apply') {
      const before = entry.items?.[0]?.before as { modules?: PlanModule[] } | undefined;
      const after = entry.items?.[0]?.after as { modules?: PlanModule[] } | undefined;
      if (!before?.modules || !after?.modules) {
        throw new Error(`该规划记录缺少变更快照，无法回撤：${entryId}`);
      }
      const currentPlan = await this.ctx.planStore.readOrMigrate(
        this.ctx.factsStore,
      );
      // 仅恢复该批实际变更过的模块，后续独立确认的模块保留。
      const old = new Map(before.modules.map(m => [m.id, m]));
      const current = new Map(currentPlan.modules.map(m => [m.id, m]));
      const touched = new Set<string>();
      for (const m of after.modules) {
        const prior = old.get(m.id);
        if (isDeepStrictEqual(prior, m)) continue;
        if (!isDeepStrictEqual(current.get(m.id), m)) {
          throw new Error(`模块 ${m.id} 在该批次后已修改，请先复核后续操作`);
        }
        touched.add(m.id);
        if (prior) current.set(m.id, prior);
        else current.delete(m.id);
      }
      checkPrimaryAssignments(current.values(), this.ctx.withDb(db => db.queryFunctionalChains()));
      const restoredPlan = await this.ctx.planStore.write({ ...currentPlan, modules: [...current.values()] });
      const facts = await this.ctx.factsStore.readTolerant();
      if (facts) {
        const configured = new Set((await this.ctx.getWorkspace()).modules?.map(m => m.id));
        const base = facts.modules.filter(m => !touched.has(m.id) || configured.has(m.id));
        facts.modules = projectPlanToModules(restoredPlan, base, facts.units ?? []);
        await this.ctx.factsStore.write(facts);
        const links = await this.ctx.linkStore.read();
        this.ctx.withDb(db => db.transaction(() => db.materializeModules(restoredPlan, facts, links)));
      }
      restoredCount = touched.size;
    } else {
      throw new Error(`不支持回撤该类型的操作记录：${entry.action}`);
    }

    const auditEntry = await this.record({
      actor,
      channel,
      action: 'activity.revert',
      revertedEntryId: entry.id,
      summary: `回撤「${entry.summary}」（恢复 ${restoredCount} 项）`,
      items: (entry.items ?? []).map((item) => ({
        target: item.target,
        before: item.after,
        after: item.before,
        reason: `回撤 ${entry.id}`,
      })),
    });

    return {
      revertedEntry: entry,
      auditEntry,
      restoredCount,
      ...(rescanned ? { rescanned } : {}),
    };
  }
}
