import type { Domain, FunctionalChain } from '../api/types';

export interface ProjectModule {
  key: string;
  projectId: string;
  domain?: Domain;
  chains: FunctionalChain[];
}

export function projectModules(
  projectIds: string[],
  domains: Domain[],
  chains: FunctionalChain[],
  units: { id: string; projectId: string }[],
): Map<string, ProjectModule[]> {
  const result = new Map(projectIds.map(id => [id, [] as ProjectModule[]]));
  const owners = new Map(units.map(u => [u.id, u.projectId]));
  const claimed = new Set<string>();
  const byChain = new Map<string, Set<FunctionalChain>>();
  const byUnit = new Map<string, Set<FunctionalChain>>();
  function index(map: Map<string, Set<FunctionalChain>>, id: string, chain: FunctionalChain) {
    if (!map.has(id)) map.set(id, new Set());
    map.get(id)!.add(chain);
  }
  for (const fc of chains) {
    for (const id of [fc.id, ...fc.sourceChainIds]) index(byChain, id, fc);
    index(byUnit, fc.anchorUnitId, fc);
    for (const e of fc.entries) if (e.ownerUnitId) index(byUnit, e.ownerUnitId, fc);
  }

  for (const domain of domains) {
    const groups = new Map<string, ProjectModule>();
    function group(id: string) {
      if (!result.has(id) || (domain.projectId && domain.projectId !== id)) return;
      if (!groups.has(id)) {
        const key = JSON.stringify([id, domain.id]);
        const item = { key, domain, projectId: id, chains: [] };
        groups.set(id, item);
        result.get(id)!.push(item);
      }
      return groups.get(id);
    }
    if (domain.projectId) group(domain.projectId);
    const primary = new Set<FunctionalChain>();
    const matched = new Set<FunctionalChain>();
    if (domain.chainIds?.length) {
      for (const ref of domain.chainIds) {
        for (const fc of byChain.get(ref.chainId) ?? []) {
          matched.add(fc);
          if (ref.belong !== 'secondary') primary.add(fc);
        }
      }
    } else {
      for (const member of domain.members ?? []) {
        const owner = owners.get(member.unitId) ?? member.projectId;
        if (owner) group(owner);
        for (const fc of byUnit.get(member.unitId) ?? []) {
          matched.add(fc);
          if (member.belong !== 'secondary') primary.add(fc);
        }
      }
    }
    for (const fc of matched) {
      const item = group(fc.projectId);
      if (!item) continue;
      item.chains.push(fc);
      if (domain.status !== 'proposed' && primary.has(fc)) claimed.add(fc.id);
    }
  }

  const pending = new Map<string, ProjectModule>();
  for (const fc of chains) {
    const id = fc.projectId;
    if (claimed.has(fc.id) || !result.has(id)) continue;
    if (!pending.has(id)) {
      const item = { key: JSON.stringify([id, null]), projectId: id, chains: [] };
      result.get(id)!.push(item);
      pending.set(id, item);
    }
    pending.get(id)!.chains.push(fc);
  }
  return result;
}
