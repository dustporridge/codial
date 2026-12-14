import type { Chain, CodeUnit, Entry, FoundationKind, MethodEdge } from '../../kernel/ir/index.js';
import { methodId, parseMethodId } from '../../kernel/ir/methodId.js';
import { classifyMethodKind } from '../../kernel/taxonomy/helper.js';

/** 从一个功能出发，到下一项独立功能为止。入口路径用于没有 Service 的情况。 */
export interface JavaFunctionalPath {
  id: string;
  unit: CodeUnit;
  method: string;
  kind: 'entry' | 'function';
  /** 只有经过其他独立功能才能从该入口到达。 */
  indirect: boolean;
  helpers: Set<string>;
  calls: Set<string>;
  units: Set<string>;
  foundations: Map<string, FoundationKind | undefined>;
}

function pathFor(unit: CodeUnit, method: string, kind: JavaFunctionalPath['kind']): JavaFunctionalPath {
  return {
    id: methodId(unit.id, method), unit, method, kind, indirect: false,
    helpers: new Set(), calls: new Set(), units: new Set([unit.id]), foundations: new Map(),
  };
}

// 和现有功能 ID 一致，兼容旧快照中携带 @arity 的方法边。
function key(id: string): string {
  const parsed = parseMethodId(id);
  return parsed ? methodId(parsed.unitId, parsed.name) : id;
}

export function indexMethodEdges(edges: MethodEdge[]) {
  const outgoing = new Map<string, MethodEdge[]>();
  const incoming = new Map<string, MethodEdge[]>();
  for (const edge of edges) {
    const from = key(edge.from);
    const to = key(edge.to);
    if (!outgoing.has(from)) outgoing.set(from, []);
    outgoing.get(from)!.push(edge);
    if (!incoming.has(to)) incoming.set(to, []);
    incoming.get(to)!.push(edge);
  }
  return { outgoing, incoming };
}

export function createJavaPathResolver(
  units: CodeUnit[],
  byId: Map<string, CodeUnit>,
  global: ReturnType<typeof indexMethodEdges>,
) {
  return (chain: Chain, entry?: Entry): JavaFunctionalPath[] | undefined => {
    const entryNode = chain.layers.find(n => n.layer === 'entry');
    const ownerId = entry?.ownerUnitId ?? chain.entryMethod?.unitId ?? entryNode?.unitId;
    const owner = ownerId && byId.get(ownerId);
    if (!owner || owner.projectId !== chain.projectId) return;
    const handler = chain.entryMethod?.name ?? entry?.handler ?? entryNode?.method?.name;
    if (!handler) return;

    const local = indexMethodEdges(chain.methodEdges ?? []);
    const root = pathFor(owner, handler.replace(/@\d+$/, ''), 'entry');
    if (!local.outgoing.has(root.id) && !global.outgoing.has(root.id)) {
      // 已明确入口但无可追踪的出边时，不能借用同一控制器其他方法的依赖。
      // 缺乏方法声明的旧快照仍交给原有的类级归纳。
      return owner.methods?.some(m => m.name === root.method) ? [root] : undefined;
    }

    const satellites = new Set(chain.satellites?.map(s => s.unitId));
    const functions = new Map<string, JavaFunctionalPath>();
    const pending = [root];
    // 每个功能各自追踪内部方法。共享辅助步骤可以服务多个功能，递归不重复展开。
    for (const path of pending) {
      const visited = new Set([path.id]);
      const queue = [path.id];
      for (const current of queue) {
        const outgoing = [...(local.outgoing.get(current) ?? []), ...(global.outgoing.get(current) ?? [])];
        for (const edge of outgoing) {
          // 文件级猜测保留在原始链路供复核，不作为业务调用或资源访问证据。
          if (edge.via === 'fallback') continue;
          const target = parseMethodId(edge.to);
          if (!target) continue;
          const unit = byId.get(target.unitId);
          if (!unit || unit.projectId !== chain.projectId || satellites.has(unit.id)) continue;
          const id = methodId(unit.id, target.name);
          if (visited.has(id)) continue;
          visited.add(id);

          const role = unit.methodRoles?.[target.name];
          const sig = unit.methods?.find(m => m.name === target.name);
          // 仅非公开方法需要复核调用者，避免为每个入口重复遍历公共方法的全部入边。
          const needsCheck = sig?.visibility === 'protected' || sig?.visibility === 'private';
          const helper = role?.helper || (needsCheck && classifyMethodKind(sig, unit, {
            units, methodEdges: global.incoming.get(id) ?? local.incoming.get(id) ?? [],
          }) === 'helper');
          const locked = unit.role.roleSource === 'human' || unit.role.roleSource === 'agent';
          const layer = locked || !role ? unit.role.layer : role.layer;
          if (!locked && (role?.state === 'conflicted' || role?.state === 'unresolved')) continue;
          if (id === root.id) continue;
          if (layer === 'function' && !helper && !sig?.signals?.isTrivialAccessor) {
            if (!functions.has(id)) {
              const next = pathFor(unit, target.name, 'function');
              next.indirect = path !== root;
              functions.set(id, next);
              pending.push(next);
            }
            if (path !== root) path.calls.add(id);
            continue;
          }

          path.units.add(unit.id);
          if (helper) path.helpers.add(id);
          if (layer === 'foundation') {
            path.foundations.set(unit.id, role?.foundationKind ?? unit.role.foundationKind);
          } else queue.push(id);
        }
      }
    }
    return functions.size ? [...functions.values()] : [root];
  };
}
