import type { DomainIndex } from '@/api/types';
import type { ProjectModule } from '@/domain/projectModules';

export interface Pin { projectId: string; moduleId: string; x: number; y: number }
export const pinId = (pin: Pick<Pin, 'moduleId' | 'projectId'>) => JSON.stringify([pin.projectId, pin.moduleId]);
export const moduleId = (item: ProjectModule) => pinId({ projectId: item.projectId, moduleId: item.domain!.id });

export function readPins(raw: string | null): Pin[] {
  try {
    const pins = JSON.parse(raw ?? '[]') as Pin[];
    const seen = new Set<string>();
    return pins.filter(p => {
      if (!p || typeof p.projectId !== 'string' || typeof p.moduleId !== 'string' ||
          !Number.isFinite(p.x) || !Number.isFinite(p.y) || seen.has(pinId(p))) return false;
      seen.add(pinId(p));
      return true;
    });
  } catch { return []; }
}

export function addPin(pins: Pin[], item: ProjectModule) {
  if (!item.domain || pins.some(pin => pinId(pin) === moduleId(item))) return pins;
  let i = 0;
  const pos = () => ({ x: 28 + (i % 2) * 354, y: 28 + Math.floor(i / 2) * 232 });
  while (pins.some(p => Math.abs(p.x - pos().x) < 264 && Math.abs(p.y - pos().y) < 195)) i++;
  return [...pins, { projectId: item.projectId, moduleId: item.domain.id, ...pos() }];
}

export function boardEdges(items: ProjectModule[], index: DomainIndex | null) {
  const byChain = new Map<string, ProjectModule>();
  const byId = new Map(items.map(item => [moduleId(item), item]));
  const edges: { from: ProjectModule; to: ProjectModule; label: string; source?: string;
    target?: string; ambiguous?: boolean }[] = [];
  for (const item of items) {
    for (const fc of item.chains) {
      const owner = index?.decisions?.[fc.id]?.moduleId;
      if (owner === item.domain!.id || !owner) byChain.set(fc.id, item);
    }
    for (const id of item.domain!.dependsOn ?? []) {
      const to = byId.get(pinId({projectId: item.projectId, moduleId: id}));
      if (to && item !== to) edges.push({ from: item, to, label: '模块调用' });
    }
  }
  for (const c of index?.contracts ?? []) {
    const from = byChain.get(c.fromChainId);
    const to = byChain.get(c.toChainId);
    if (from && to && from !== to) edges.push({ from, to, source: c.fromChainId,
      target: c.toChainId, label: c.method + ' ' + c.path, ambiguous: c.ambiguous });
  }
  return edges;
}
