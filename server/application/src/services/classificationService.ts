import fs from 'node:fs/promises';
import path from 'node:path';
import type { TaxonomyDimension, TaxonomyIndex } from '../model/index.js';
import {
  buildClassificationQueue,
  buildUnitTrace,
  unitFingerprint,
  type ClassificationDecision,
  type ClassificationQueueItem,
  type ClassificationTarget,
  type ClassificationTrace,
} from '../analysis/classify/index.js';
import { buildTaxonomy, findGroup, groupsByDimension } from '../analysis/planning/index.js';
import {
  type ChainOverridesFile,
  type ChainPatch,
  type ChainRevertFilter,
} from '../kernel/store/chainOverrideStore.js';
import { projectAbsPath, toAbsolute } from '../kernel/store/paths.js';
import type { ActivityMeta, ActivityItem } from '../kernel/store/activityStore.js';
import type { ActivityService } from './activityService.js';
import type { ScanService } from './scanService.js';
import type { ServiceContext } from './types.js';

function decisionTargetKey(t: ClassificationTarget): string {
  return t.method ? `${t.unitId}#${t.method}` : t.unitId;
}

export interface UnitSourceResult {
  unitId: string;
  file: string;
  role: unknown;
  methods: string[];
  fields: string[];
  snippet: string;
  startLine: number;
  endLine: number;
  totalLines: number;
  truncated: boolean;
}

export interface OverlayDiffResult {
  classificationOverrides: {
    total: number;
    items: {
      unitId: string;
      method?: string;
      role: ClassificationDecision['role'];
      source: ClassificationDecision['source'];
      reason?: string;
    }[];
  };
  chainPatches: {
    appliedCount: number;
    proposalCount: number;
    applied: ChainPatch[];
    proposals: ChainPatch[];
  };
}

export class ClassificationService {
  constructor(
    private readonly ctx: ServiceContext,
    private readonly scan?: ScanService,
    private readonly activity?: ActivityService,
  ) {}

  async taxonomy(): Promise<TaxonomyIndex> {
    const facts = await this.ctx.factsStore.read();
    const config = await this.ctx.getWorkspace();
    const links = await this.ctx.linkStore.read();
    return buildTaxonomy(facts.units ?? [], config, {
      links,
      entries: facts.entries ?? [],
      chains: facts.chains ?? [],
    });
  }

  async taxonomyGroups(dimension: TaxonomyDimension) {
    const taxonomy = await this.taxonomy();
    return groupsByDimension(taxonomy, dimension);
  }

  async taxonomyGroup(id: string) {
    const taxonomy = await this.taxonomy();
    return findGroup(taxonomy, id);
  }

  async queue(): Promise<ClassificationQueueItem[]> {
    const facts = await this.ctx.factsStore.read();
    const links = await this.ctx.linkStore.read();
    const overrides = await this.ctx.overrideStore.read();
    return buildClassificationQueue(facts.units ?? [], links, overrides);
  }

  async explain(unitId: string): Promise<ClassificationTrace | undefined> {
    const facts = await this.ctx.factsStore.read();
    const unit = (facts.units ?? []).find((u) => u.id === unitId);
    if (!unit) return undefined;
    const overrides = await this.ctx.overrideStore.read();
    return buildUnitTrace(unit, overrides);
  }

  async applyDecisions(
    decisions: ClassificationDecision[],
    meta: ActivityMeta = {},
  ): Promise<{ updated: number; totalOverrides: number; activityId?: string }> {
    const facts = await this.ctx.factsStore.readTolerant();
    const existingOverrides = await this.ctx.overrideStore.read();
    const existingMap = new Map(existingOverrides.map((d) => [decisionTargetKey(d.target), d]));
    const unitById = new Map((facts?.units ?? []).map((u) => [u.id, u]));

    const activityItems: ActivityItem[] = decisions.map((d) => {
      const key = decisionTargetKey(d.target);
      const unit = unitById.get(d.target.unitId);
      return {
        target: key,
        before: {
          override: existingMap.get(key),
          role: unit?.role,
          ...(d.target.method ? { methodRole: unit?.methodRoles?.[d.target.method] } : {}),
        },
        after: {
          role: d.role,
          source: d.source,
        },
        reason: d.reason,
        confidence: d.confidence,
      };
    });

    const stamped = decisions.map((d) => {
      const u = unitById.get(d.target.unitId);
      return {
        ...d,
        fingerprint: d.fingerprint ?? (u ? unitFingerprint(u) : undefined),
        decidedAt: d.decidedAt ?? new Date().toISOString(),
      };
    });

    const saved = await this.ctx.overrideStore.upsert(stamped);
    let updated = 0;

    if (facts) {
      for (const decision of stamped) {
        const unit = unitById.get(decision.target.unitId);
        if (!unit) continue;
        if (decision.target.method) {
          unit.methodRoles = unit.methodRoles ?? {};
          unit.methodRoles[decision.target.method] = {
            layer: decision.role.layer,
            foundationKind: decision.role.foundationKind,
            supportKind: decision.role.supportKind,
            roleSource: decision.source,
            state: 'resolved',
            evidence: decision.reason
              ? [decision.reason]
              : decision.evidence.map((e) => e.value),
          };
          updated++;
        } else {
          const trace = buildUnitTrace(unit, saved.decisions);
          unit.role = trace.finalRole;
          updated++;
        }
      }
      if (updated > 0) {
        await this.ctx.factsStore.write(facts);
        const links = await this.ctx.linkStore.read();
        const plan = await this.ctx.planStore.readOrMigrate(this.ctx.factsStore);
        this.ctx.withDb((db) => db.materializeAll(facts, links, plan));
      }
    }

    const actor = meta.actor ?? (decisions[0]?.source === 'human' ? 'human' : 'agent');
    const entry = decisions.length
      ? await this.activity?.record({
          actor,
          channel: meta.channel ?? 'http',
          action: 'classify.apply',
          summary: `${actor === 'human' ? '人工' : 'Agent'} 分类了 ${decisions.length} 个目标`,
          items: activityItems,
        })
      : undefined;

    return {
      updated,
      totalOverrides: saved.decisions.length,
      ...(entry ? { activityId: entry.id } : {}),
    };
  }

  async revertDecisions(
    targets: ClassificationTarget[],
    meta: ActivityMeta = {},
  ): Promise<{ remaining: number; activityId?: string }> {
    const existingOverrides = await this.ctx.overrideStore.read();
    const existingMap = new Map(existingOverrides.map((d) => [decisionTargetKey(d.target), d]));
    const saved = await this.ctx.overrideStore.revert(targets);
    if (targets.length && this.scan && (await this.ctx.factsStore.readTolerant())) {
      await this.scan.scan(undefined, meta);
    }

    const entry = targets.length
      ? await this.activity?.record({
          actor: meta.actor ?? 'human',
          channel: meta.channel ?? 'http',
          action: 'classify.revert',
          summary: `撤销了 ${targets.length} 个分类覆写`,
          items: targets.map((t) => {
            const key = decisionTargetKey(t);
            return {
              target: key,
              before: existingMap.get(key),
              after: null,
            };
          }),
        })
      : undefined;

    return {
      remaining: saved.decisions.length,
      ...(entry ? { activityId: entry.id } : {}),
    };
  }

  async unitSource(
    unitId: string,
    options: { method?: string; maxLines?: number } = {},
  ): Promise<UnitSourceResult | undefined> {
    const facts = await this.ctx.factsStore.readTolerant();
    const unit = (facts?.units ?? []).find((u) => u.id === unitId);
    if (!unit) return undefined;

    const config = await this.ctx.getWorkspace();
    const project = (config.projects ?? []).find((p) => p.id === unit.projectId);
    const roots = [
      ...(project ? [projectAbsPath(this.ctx.root, project.path)] : []),
      this.ctx.root,
    ];

    let resolvedPath: string | undefined;
    let rawContent: string | undefined;
    for (const base of roots) {
      const candidate = path.resolve(base, unit.file);
      const rel = path.relative(base, candidate);
      if (rel.startsWith('..') || path.isAbsolute(rel)) continue;
      try {
        rawContent = await fs.readFile(candidate, 'utf8');
        resolvedPath = candidate;
        break;
      } catch {
        // try next base
      }
    }

    if (rawContent === undefined) {
      const fallback = toAbsolute(this.ctx.root, unit.file);
      try {
        rawContent = await fs.readFile(fallback, 'utf8');
        resolvedPath = fallback;
      } catch {
        return undefined;
      }
    }

    const lines = rawContent.split(/\r?\n/);
    const maxLines = Math.max(10, Math.min(options.maxLines ?? 200, 600));
    let startIdx = 0;
    let endIdx = Math.min(lines.length, maxLines);

    if (options.method) {
      const escaped = options.method.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
      const sigRegex = new RegExp(`\\b${escaped}\\s*\\(`);
      const hitIdx = lines.findIndex((line) => sigRegex.test(line));
      if (hitIdx !== -1) {
        startIdx = Math.max(0, hitIdx - 5);
        endIdx = Math.min(lines.length, startIdx + maxLines);
      }
    }

    const snippet = lines
      .slice(startIdx, endIdx)
      .map((line, i) => `L${startIdx + i + 1}: ${line}`)
      .join('\n');

    return {
      unitId: unit.id,
      file: resolvedPath ? path.relative(this.ctx.root, resolvedPath).split(path.sep).join('/') : unit.file,
      role: unit.role,
      methods: (unit.methods ?? []).map((m) => m.name),
      fields: (unit.fields ?? []).map((f) => `${f.name}: ${f.type}`),
      snippet,
      startLine: startIdx + 1,
      endLine: endIdx,
      totalLines: lines.length,
      truncated: startIdx > 0 || endIdx < lines.length,
    };
  }

  async proposeChainPatches(
    patches: ChainPatch[],
    batchId?: string,
  ): Promise<ChainOverridesFile> {
    return this.ctx.chainOverrideStore.propose(patches, batchId);
  }

  async applyChainPatches(
    batchId?: string,
    meta: ActivityMeta = {},
  ): Promise<{ file: ChainOverridesFile; appliedCount: number; rescanned: boolean }> {
    const beforeFile = await this.ctx.chainOverrideStore.readFile();
    const pendingPatches = batchId
      ? beforeFile.proposals.filter((p) => p.batchId === batchId)
      : beforeFile.proposals;
    const res = await this.ctx.chainOverrideStore.apply(batchId);
    let rescanned = false;
    if (res.appliedCount > 0 && this.scan && (await this.ctx.factsStore.readTolerant())) {
      await this.scan.scan(undefined, meta);
      rescanned = true;
    }
    if (res.appliedCount > 0) {
      await this.activity?.record({
        actor: meta.actor ?? 'agent',
        channel: meta.channel ?? 'http',
        action: 'chain.apply',
        summary: `应用了 ${res.appliedCount} 条链路增强补丁`,
        items: pendingPatches.map((p) => ({
          target: p.id,
          before: null,
          after: p,
          reason: p.reason,
          confidence: p.confidence,
        })),
      });
    }
    return { ...res, rescanned };
  }

  async revertChainPatches(
    filter: ChainRevertFilter,
    meta: ActivityMeta = {},
  ): Promise<{ file: ChainOverridesFile; removedCount: number; rescanned: boolean }> {
    const res = await this.ctx.chainOverrideStore.revert(filter);
    let rescanned = false;
    if (res.removedCount > 0 && this.scan && (await this.ctx.factsStore.readTolerant())) {
      await this.scan.scan(undefined, meta);
      rescanned = true;
    }
    if (res.removedCount > 0) {
      await this.activity?.record({
        actor: meta.actor ?? 'human',
        channel: meta.channel ?? 'http',
        action: 'chain.revert',
        summary: `撤销了 ${res.removedCount} 条链路增强补丁`,
      });
    }
    return { ...res, rescanned };
  }

  async overlayDiff(): Promise<OverlayDiffResult> {
    const overrides = await this.ctx.overrideStore.read();
    const chainFile = await this.ctx.chainOverrideStore.readFile();
    return {
      classificationOverrides: {
        total: overrides.length,
        items: overrides.map((o) => ({
          unitId: o.target.unitId,
          ...(o.target.method ? { method: o.target.method } : {}),
          role: o.role,
          source: o.source,
          ...(o.reason ? { reason: o.reason } : {}),
        })),
      },
      chainPatches: {
        appliedCount: chainFile.patches.length,
        proposalCount: chainFile.proposals.length,
        applied: chainFile.patches,
        proposals: chainFile.proposals,
      },
    };
  }
}
