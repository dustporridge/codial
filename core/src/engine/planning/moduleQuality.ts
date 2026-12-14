import type { DomainIndex, ProjectModuleQuality } from '../../kernel/ir/link.js';
import type { FunctionalChain } from '../graph/functionalChains.js';
import type { PlanModule } from './plan.js';

type Decisions = NonNullable<DomainIndex['decisions']>;
type Assignment = {
  projectId: string; chainId: string; label: string; moduleId: string | null;
  anchorUnitId?: string; sourceChainIds?: string[];
};

/** 功能总数以 L2 为准。模块数只统计实际承载主归属的模块。 */
export function summarizeQuality(
  chains: Pick<FunctionalChain, 'id' | 'projectId'>[], decisions: Decisions,
  modules: Pick<PlanModule, 'id' | 'status'>[],
): ProjectModuleQuality[] {
  const statuses = new Map(modules.map(m => [m.id, m.status]));
  const groups = new Map<string, {
    owners: Set<string>; automatic: number; confirmed: number; unassigned: number; reasons: Map<string, number>;
  }>();
  for (const { id, projectId } of chains) {
    if (!groups.has(projectId)) groups.set(projectId, {
      owners: new Set(), automatic: 0, confirmed: 0, unassigned: 0, reasons: new Map(),
    });
    const group = groups.get(projectId)!;
    const d = decisions[id];
    if (d?.moduleId && statuses.has(d.moduleId)) {
      group.owners.add(d.moduleId);
      if (statuses.get(d.moduleId) === 'automatic') group.automatic++;
      else group.confirmed++;
    } else {
      group.unassigned++;
      const reason = d?.reason ?? '缺少归属记录';
      group.reasons.set(reason, (group.reasons.get(reason) ?? 0) + 1);
    }
  }
  return [...groups].map(([projectId, { owners, automatic, confirmed, unassigned, reasons }]) => ({
    projectId, total: automatic + confirmed + unassigned, moduleCount: owners.size,
    automatic, confirmed, unassigned,
    reasons: [...reasons].map(([reason, count]) => ({ reason, count }))
      .sort((a, b) => b.count - a.count || a.reason.localeCompare(b.reason)),
  })).sort((a, b) => a.projectId.localeCompare(b.projectId));
}

/** 同一份显式标注可以对比两次扫描。缺失的链路单列，不能通过删除难例提高得分。 */
export function qualityReport(
  chains: FunctionalChain[], index: DomainIndex,
  options: { baseline?: unknown; labels?: unknown; projectId?: string } = {},
) {
  const decisions = index.decisions;
  if (!decisions) throw new Error('工作区缺少归属记录，请先重新扫描');
  const { projectId, labels, baseline } = options;
  const selected = chains.filter(c => !projectId || c.projectId === projectId);
  if (projectId && !selected.length) throw new Error('工程不存在或没有功能链路 ' + projectId);
  const assignments = selected.map(c => ({
    projectId: c.projectId, chainId: c.id, label: c.label, moduleId: decisions[c.id]?.moduleId ?? null,
    anchorUnitId: c.anchorUnitId, sourceChainIds: c.sourceChainIds,
    reason: decisions[c.id]?.reason, evidence: decisions[c.id]?.evidence ?? [],
  })).sort((a, b) => a.chainId.localeCompare(b.chainId));
  const now = new Map(assignments.map(a => [a.chainId, a]));
  const previous = new Map<string, Assignment>();
  if (baseline !== undefined) {
    if (!isRecord(baseline) || baseline.version !== 1 || !Array.isArray(baseline.assignments)
        || (baseline.projectId && baseline.projectId !== projectId)) throw new Error('无效的基线格式或工程范围不一致');
    for (const item of baseline.assignments as unknown[]) {
      if (!isRecord(item) || typeof item.projectId !== 'string' || typeof item.chainId !== 'string'
          || !isModuleId(item.moduleId) || typeof item.label !== 'string') throw new Error('基线中存在无效的功能记录');
      if (projectId && item.projectId !== projectId) continue;
      if (previous.has(item.chainId)) throw new Error('基线中存在重复功能 ' + item.chainId);
      previous.set(item.chainId, {
        projectId: item.projectId, chainId: item.chainId, label: item.label, moduleId: item.moduleId,
        anchorUnitId: typeof item.anchorUnitId === 'string' ? item.anchorUnitId : undefined,
        sourceChainIds: Array.isArray(item.sourceChainIds) ? item.sourceChainIds : undefined,
      });
    }
    if (projectId && !previous.size) throw new Error('基线没有该工程的功能记录 ' + projectId);
  }
  // 旧组件功能的触发链仍完整存在于页面时，单列聚合去向，不能把它们算作功能丢失。
  const pages = new Map<string, { pageId: string; sources: Set<string> }[]>();
  if (previous.size) for (const fc of selected) {
    if (fc.stack !== 'vue' || fc.anchorMethod) continue;
    const page = { pageId: fc.id, sources: new Set(fc.sourceChainIds) };
    for (const child of fc.supportUnits) {
      if (!pages.has(child.unitId)) pages.set(child.unitId, []);
      pages.get(child.unitId)!.push(page);
    }
  }
  const removed: string[] = [];
  const folded: { chainId: string; pages: string[] }[] = [];
  for (const old of previous.values()) {
    if (now.has(old.chainId)) continue;
    const refs = old.sourceChainIds;
    const hosts = refs?.length && old.anchorUnitId ? pages.get(old.anchorUnitId)
      ?.filter(p => refs.every(ref => p.sources.has(ref))).map(p => p.pageId) : undefined;
    if (hosts?.length) folded.push({ chainId: old.chainId, pages: hosts });
    else removed.push(old.chainId);
  }
  const changes = baseline === undefined ? undefined : {
    added: assignments.filter(a => !previous.has(a.chainId)).map(a => a.chainId),
    removed, folded,
    moved: assignments.flatMap(a => {
      const old = previous.get(a.chainId);
      return old && old.moduleId !== a.moduleId
        ? [{ chainId: a.chainId, from: old.moduleId, to: a.moduleId }] : [];
    }),
  };
  const checks = labels === undefined ? undefined : checkLabels(labels, now, previous);
  return { version: 1, projectId, projects: summarizeQuality(selected, decisions, index.domains),
    assignments, changes, checks };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value);
}
function isModuleId(value: unknown): value is string | null {
  return value === null || (typeof value === 'string' && value.trim().length > 0);
}

function checkLabels(labels: unknown, now: Map<string, Assignment>, previous: Map<string, Assignment>) {
  if (!isRecord(labels) || !Object.keys(labels).length) throw new Error('标注需要提供功能 ID 与期望模块 ID 的映射');
  const results = Object.entries(labels).map(([chainId, expected]) => {
    if (!chainId || !isModuleId(expected)) throw new Error('无效的模块标注 ' + chainId);
    const current = now.get(chainId), old = previous.get(chainId);
    const correct = current?.moduleId === expected;
    return { chainId, expected, actual: current?.moduleId, missing: !current, correct,
      regression: !correct && old?.moduleId === expected,
      improved: correct && !!old && old.moduleId !== expected };
  });
  return {
    total: results.length, matched: results.filter(r => r.correct).length,
    regressions: results.filter(r => r.regression).map(r => r.chainId),
    improvements: results.filter(r => r.improved).map(r => r.chainId),
    mismatches: results.filter(r => !r.correct),
  };
}
