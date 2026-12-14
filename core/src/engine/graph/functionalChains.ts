import type {
  Chain,
  CodeUnit,
  Entry,
  FoundationKind,
  HttpMethod,
  MethodEdge,
  Stack,
} from '../../kernel/ir/index.js';
import type { Link } from '../../kernel/ir/link.js';
import type { PlanModule } from '../planning/plan.js';
import { createJavaPathResolver, indexMethodEdges, type JavaFunctionalPath } from './javaFunctionalPaths.js';

export interface FunctionalChainEntry {
  id: string;
  indirect?: boolean;
  label: string;
  path?: string;
  method?: HttpMethod;
  ownerUnitId?: string;
}

export interface FunctionalChainUnit {
  unitId: string;
  label: string;
  file: string;
  kind?: string;
  foundationKind?: FoundationKind;
}

/**
 * 功能链路（Capability / Functional Chain）—— 以功能层（function）方法为核心锚点归纳的完整原子能力。
 * - 上游汇聚所有调用它的入口（entries）
 * - 下游关联它依赖的基础层单元（foundations）与物理表（tables）
 * - 横向伴随流转的数据体（dataUnits）与支撑层（supportUnits）
 * - 无功能层方法的直连/脚本入口，以入口方法自身兜底成链（anchorKind='entry'）
 */
export interface FunctionalChain {
  id: string;
  label: string;
  projectId: string;
  stack: Stack;
  anchorKind: 'function' | 'entry';
  anchorUnitId: string;
  anchorMethod?: string;
  anchorFile: string;
  entries: FunctionalChainEntry[];
  foundations: FunctionalChainUnit[];
  tables: string[];
  dataUnits: FunctionalChainUnit[];
  supportUnits: FunctionalChainUnit[];
  sourceChainIds: string[];
  /** Java 方法路径中的辅助步骤，保留源码定位。 */
  helperMethodIds?: string[];
  /** 直接调用的独立功能，包含经内部步骤发起的调用。 */
  calledChainIds?: string[];
  requests?: { method: string; path: string }[];
}

export interface ModuleOverviewLane {
  projectId: string;
  stack: Stack;
  functionalChains: FunctionalChain[];
  roles: {
    entry: FunctionalChainUnit[];
    function: FunctionalChainUnit[];
    foundation: FunctionalChainUnit[];
    data: FunctionalChainUnit[];
    support: FunctionalChainUnit[];
  };
}

export interface ModuleOverviewCrossLink {
  fromProject: string;
  toProject: string;
  fromUnitId: string;
  toUnitId: string;
  fromLabel: string;
  toLabel: string;
  kind: string;
  via?: string;
}

export interface ModuleChainLink {
  fromChainId: string;
  toChainId: string;
  kind: 'call' | 'shared-table' | 'interaction';
  label?: string;
}

export interface ModuleOverview {
  id: string;
  name?: string;
  summary?: string;
  purpose?: string;
  status?: string;
  dependsOn?: string[];
  functionalChains: FunctionalChain[];
  chainLinks: ModuleChainLink[];
  lanes: ModuleOverviewLane[];
  tables: string[];
  crossProjectLinks: ModuleOverviewCrossLink[];
}

function shortName(fqnOrId: string): string {
  const noPrefix = fqnOrId.includes(':') ? (fqnOrId.split(':').pop() ?? fqnOrId) : fqnOrId;
  return noPrefix.split('.').pop() ?? noPrefix;
}

function stripArity(name: string): string {
  const at = name.lastIndexOf('@');
  if (at === -1) return name;
  return /^\d+$/.test(name.slice(at + 1)) ? name.slice(0, at) : name;
}

function parseMethodNodeId(id: string): { unitId: string; method: string } | null {
  const hash = id.indexOf('#');
  if (hash <= 0) return null;
  return {
    unitId: id.slice(0, hash),
    method: stripArity(id.slice(hash + 1)),
  };
}

export interface BuildFunctionalChainsInput {
  units: CodeUnit[];
  entries: Entry[];
  chains: Chain[];
  methodEdges?: MethodEdge[];
  links?: Link[];
}

export function buildFunctionalChains(input: BuildFunctionalChainsInput): FunctionalChain[] {
  const { units, entries, chains, methodEdges = [], links = [] } = input;
  const unitById = new Map(units.map((u) => [u.id, u]));
  const entryById = new Map(entries.map((e) => [e.id, e]));
  const methodIndex = indexMethodEdges(methodEdges);
  const resolveJava = createJavaPathResolver(units, unitById, methodIndex);

  // 单元 → 触达的表 key 索引（来自 table link）
  const tablesByUnit = new Map<string, Set<string>>();
  for (const l of links) {
    if (l.kind !== 'table') continue;
    const tKey = l.tableKey ?? (l.to.startsWith('db:') ? l.to.slice(3) : l.to);
    if (!tKey) continue;
    const set = tablesByUnit.get(l.from) ?? new Set<string>();
    set.add(tKey);
    tablesByUnit.set(l.from, set);
  }

  interface MutableFC {
    id: string;
    label: string;
    projectId: string;
    stack: Stack;
    anchorKind: 'function' | 'entry';
    anchorUnitId: string;
    anchorMethod?: string;
    anchorFile: string;
    entries: Map<string, FunctionalChainEntry>;
    foundations: Map<string, FunctionalChainUnit>;
    tables: Set<string>;
    dataUnits: Map<string, FunctionalChainUnit>;
    supportUnits: Map<string, FunctionalChainUnit>;
    sourceChainIds: Set<string>;
    helperMethodIds?: Set<string>;
    calledChainIds?: Set<string>;
    requests?: Map<string, { method: string; path: string }>;
  }

  const acc = new Map<string, MutableFC>();

  const ensureFC = (
    id: string,
    init: Omit<
      MutableFC,
      'entries' | 'foundations' | 'tables' | 'dataUnits' | 'supportUnits' | 'sourceChainIds'
    >,
  ): MutableFC => {
    let fc = acc.get(id);
    if (!fc) {
      fc = {
        ...init,
        entries: new Map(),
        foundations: new Map(),
        tables: new Set(),
        dataUnits: new Map(),
        supportUnits: new Map(),
        sourceChainIds: new Set(),
      };
      acc.set(id, fc);
    }
    return fc;
  };

  const toUnitRef = (u: CodeUnit): FunctionalChainUnit => ({
    unitId: u.id,
    label: shortName(u.fqn),
    file: u.file,
    kind: u.kind,
    foundationKind: u.role.foundationKind,
  });

  const attachChainData = (fc: MutableFC, c: Chain, path?: JavaFunctionalPath): void => {
    fc.sourceChainIds.add(c.id);
    const entry = entryById.get(c.entryId);
    fc.entries.set(c.entryId, {
      id: c.entryId,
      ...(path?.indirect && { indirect: true }),
      label: entry?.label ?? c.label,
      path: entry?.path ?? c.path,
      method: entry?.method ?? c.method,
      ownerUnitId: entry?.ownerUnitId,
    });

    if (path) {
      fc.helperMethodIds ??= new Set();
      fc.calledChainIds ??= new Set();
      for (const id of path.helpers) fc.helperMethodIds.add(id);
      for (const id of path.calls) fc.calledChainIds.add(id);
      for (const [id, kind] of path.foundations) {
        const unit = unitById.get(id)!;
        fc.foundations.set(id, { ...toUnitRef(unit), foundationKind: kind });
        for (const table of tablesByUnit.get(id) ?? []) fc.tables.add(table);
      }
    } else {
      for (const node of c.layers) {
        const u = unitById.get(node.unitId);
        if (u && u.projectId !== c.projectId) continue;
        if (node.layer === 'foundation') {
          fc.foundations.set(node.unitId, u ? toUnitRef(u) : {
            unitId: node.unitId, label: node.label, file: node.file,
          });
        }
        for (const t of tablesByUnit.get(node.unitId) ?? []) fc.tables.add(t);
      }
    }

    for (const sat of c.satellites ?? []) {
      if (path && sat.kind !== 'util' && sat.kind !== 'config') continue;
      const u = unitById.get(sat.unitId);
      if (u && u.projectId !== c.projectId) continue;
      const ref: FunctionalChainUnit = u
        ? toUnitRef(u)
        : { unitId: sat.unitId, label: shortName(sat.unitId), file: '' };
      if (sat.kind === 'util' || sat.kind === 'config') {
        fc.supportUnits.set(sat.unitId, ref);
      } else {
        fc.foundations.set(sat.unitId, ref);
      }
      if (!path) {
        for (const t of tablesByUnit.get(sat.unitId) ?? []) fc.tables.add(t);
      }
    }

    const mounts = (c.mounts ?? []).filter(m => !path ||
      [m.host, m.from, m.to].some(id => id && path.units.has(id)));
    const mounted = new Set(mounts.map(m => m.unitId));
    for (const d of c.data ?? []) {
      if (path && !mounted.has(d.unitId) && !path.units.has(d.unitId)) continue;
      const u = unitById.get(d.unitId);
      fc.dataUnits.set(
        d.unitId,
        u ? toUnitRef(u) : { unitId: d.unitId, label: d.label, file: d.file },
      );
    }

    for (const m of mounts) {
      const u = unitById.get(m.unitId);
      if (m.domain === 'data') {
        fc.dataUnits.set(
          m.unitId,
          u ? toUnitRef(u) : { unitId: m.unitId, label: shortName(m.unitId), file: '' },
        );
      } else if (m.domain === 'support') {
        fc.supportUnits.set(
          m.unitId,
          u ? toUnitRef(u) : { unitId: m.unitId, label: shortName(m.unitId), file: '' },
        );
      }
    }
  };

  // 仅沿同一工程中有模板使用证据的组件边展开，普通 import 不代表页面实际组合。
  const children = new Map<string, Set<string>>();
  for (const link of links) {
    if (link.kind !== 'code' || !link.note?.startsWith('模板使用 <')) continue;
    const child = unitById.get(link.to);
    const parent = unitById.get(link.from);
    if (child?.stack !== 'vue' || child.kind !== 'component' || parent?.projectId !== child.projectId) continue;
    if (!children.has(link.from)) children.set(link.from, new Set());
    children.get(link.from)!.add(link.to);
  }
  const pagesByChild = new Map<string, Set<string>>();
  const pageOf = (c: Chain) => c.trigger?.ownerUnitId ?? c.layers.find(n =>
    n.layer === 'function' && unitById.get(n.unitId)?.kind === 'view')?.unitId;
  for (const c of chains) {
    if (c.stack !== 'vue' || c.trigger) continue;
    const page = pageOf(c);
    if (!page || !children.has(page) || unitById.get(page)?.projectId !== c.projectId) continue;
    const seen = new Set([page]);
    for (const id of seen) for (const child of children.get(id) ?? []) {
      if (seen.has(child)) continue;
      seen.add(child);
      if (!pagesByChild.has(child)) pagesByChild.set(child, new Set());
      pagesByChild.get(child)!.add(page);
    }
  }
  const nestedTriggers: Chain[] = [];
  function collectAction(fc: MutableFC, c: Chain, start: string) {
    const reached = new Set<string>();
    const queue = new Set([start]);
    for (const current of queue) {
      const parts = parseMethodNodeId(current);
      if (!parts) continue;
      const u = unitById.get(parts.unitId);
      if (!u || u.projectId !== fc.projectId) continue;
      reached.add(u.id);
      const sig = u.methods?.find(m => m.name === parts.method);
      for (const req of sig?.signals?.requests ?? []) {
        fc.requests ??= new Map();
        fc.requests.set(req.method + ' ' + req.path, req);
      }
      const edges = methodIndex.outgoing.get(current) ?? c.methodEdges?.filter(e => e.from === current) ?? [];
      for (const edge of edges) if (edge.via !== 'fallback') queue.add(edge.to);
    }
    return reached;
  }

  for (const c of chains) {
    const entry = entryById.get(c.entryId);
    // Vue 的独立功能以页面和交互处理方法命名，共用 composable 和请求库不单独成链。
    if (c.stack === 'vue') {
      const pageId = pageOf(c);
      if (pageId && c.trigger?.handler && pagesByChild.has(pageId)) {
        nestedTriggers.push(c);
        continue;
      }
      const page = pageId && unitById.get(pageId);
      if (page && page.projectId === c.projectId && page.kind === 'view') {
        const method = c.trigger?.handler;
        const id = method ? page.id + '#' + method : page.id;
        const title = entry?.meta?.title ?? page.file.split('/').pop()?.replace(/\.vue$/, '') ?? page.fqn;
        const fc = ensureFC(id, { id, label: method ? title + ' · ' + method : title,
          projectId: page.projectId, stack: page.stack, anchorKind: 'function', anchorUnitId: page.id,
          anchorMethod: method, anchorFile: page.file });
        const reached = method ? collectAction(fc, c, id) : new Set([page.id]);
        attachChainData(fc, { ...c, layers: c.layers.filter(n => reached.has(n.unitId)),
          satellites: [], mounts: c.mounts?.filter(m => [m.from, m.host, m.to].some(uid => uid && reached.has(uid))) });
        continue;
      }
    }
    const paths = c.stack === 'java' ? resolveJava(c, entry) : undefined;
    if (paths) {
      for (const path of paths) {
        const { id, unit, method, kind } = path;
        const fc = ensureFC(id, {
          id, label: `${shortName(unit.fqn)}.${method}`,
          projectId: unit.projectId, stack: unit.stack,
          anchorKind: kind, anchorUnitId: unit.id, anchorMethod: method, anchorFile: unit.file,
        });
        // 只有入口到单一功能的边、没有任何方法声明的旧快照仍使用类级资源。
        const legacy = paths.length === 1 && kind === 'function' &&
          !unitById.get(entry?.ownerUnitId ?? '')?.methods?.length &&
          !unit.methods?.length && !unit.methodRoles && !path.foundations.size &&
          !path.helpers.size && c.layers.filter(n => n.layer === 'function').length === 1;
        attachChainData(fc, c, legacy ? undefined : path);
      }
      continue;
    }
    const fnNodes = c.layers.filter((n) => n.layer === 'function' &&
      (unitById.get(n.unitId)?.projectId ?? c.projectId) === c.projectId);
    const fnAnchors: { unitId: string; method?: string; unit?: CodeUnit; file: string; label: string }[] = [];
    const seenAnchor = new Set<string>();

    // 1. 优先从链路的 methodEdges 中提取被调用的 function 层方法
    const candidateEdges: MethodEdge[] = [...(c.methodEdges ?? [])];
    if (c.entryMethod && entry?.ownerUnitId) {
      const key = `${entry.ownerUnitId}#${stripArity(c.entryMethod.name)}`;
      candidateEdges.push(...(methodIndex.outgoing.get(key) ?? []));
    }

    for (const me of candidateEdges) {
      const toParsed = parseMethodNodeId(me.to);
      if (!toParsed) continue;
      const toUnit = unitById.get(toParsed.unitId);
      if (!toUnit || toUnit.projectId !== c.projectId) continue;
      const role = c.stack === 'java' ? toUnit.methodRoles?.[toParsed.method] : undefined;
      if (c.stack === 'java' && (me.via === 'fallback' || role?.helper)) continue;
      if (role ? role.layer === 'function' : toUnit.role.category === 'component' && toUnit.role.layer === 'function') {
        const anchorId = `${toUnit.id}#${toParsed.method}`;
        if (!seenAnchor.has(anchorId)) {
          seenAnchor.add(anchorId);
          fnAnchors.push({
            unitId: toUnit.id,
            method: toParsed.method,
            unit: toUnit,
            file: toUnit.file,
            label: `${shortName(toUnit.fqn)}.${toParsed.method}`,
          });
        }
      }
    }

    // 2. 若方法边未命中，但链路层中有 function 单元，则退化为该 function 单元锚点
    if (!fnAnchors.length && fnNodes.length) {
      for (const fn of fnNodes) {
        const u = unitById.get(fn.unitId);
        if (!seenAnchor.has(fn.unitId)) {
          seenAnchor.add(fn.unitId);
          fnAnchors.push({
            unitId: fn.unitId,
            unit: u,
            file: fn.file,
            label: u ? shortName(u.fqn) : fn.label,
          });
        }
      }
    }

    if (fnAnchors.length) {
      for (const a of fnAnchors) {
        const id = a.method ? `${a.unitId}#${a.method}` : a.unitId;
        const fc = ensureFC(id, {
          id,
          label: a.label,
          projectId: a.unit?.projectId ?? c.projectId,
          stack: a.unit?.stack ?? c.stack,
          anchorKind: 'function',
          anchorUnitId: a.unitId,
          anchorMethod: a.method,
          anchorFile: a.file,
        });
        attachChainData(fc, c);
      }
    } else {
      // 3. 兜底：无功能层（直连透传或脚本路由），以入口方法或入口节点本身成链
      const ownerUnit = entry?.ownerUnitId ? unitById.get(entry.ownerUnitId) : undefined;
      const methodName = c.entryMethod ? stripArity(c.entryMethod.name) : entry?.handler;
      const id =
        ownerUnit && methodName ? `${ownerUnit.id}#${methodName}` : `entry:${c.entryId}`;
      const label =
        ownerUnit && methodName
          ? `${shortName(ownerUnit.fqn)}.${methodName}`
          : entry?.label ?? c.label;
      const fc = ensureFC(id, {
        id,
        label,
        projectId: ownerUnit?.projectId ?? c.projectId,
        stack: ownerUnit?.stack ?? c.stack,
        anchorKind: 'entry',
        anchorUnitId: ownerUnit?.id ?? `entry:${c.entryId}`,
        anchorMethod: methodName,
        anchorFile: ownerUnit?.file ?? c.layers[0]?.file ?? '',
      });
      attachChainData(fc, c);
    }
  }

  // 子组件保留原始触发链和方法。共享组件不能把多个页面并成一个功能，
  // 也不能把其请求直接推定为每个宿主页面都触发的请求。
  for (const c of nestedTriggers) {
    const child = unitById.get(c.trigger!.ownerUnitId!)!;
    const pages = pagesByChild.get(child.id)!;
    const method = child.id + '#' + c.trigger!.handler;
    for (const pageId of pages) {
      const page = acc.get(pageId)!;
      page.supportUnits.set(child.id, toUnitRef(child));
      page.sourceChainIds.add(c.id);
      (page.helperMethodIds ??= new Set()).add(method);
      if (pages.size === 1) collectAction(page, c, method);
    }
  }

  return [...acc.values()]
    .map((fc) => ({
      id: fc.id,
      label: fc.label,
      projectId: fc.projectId,
      stack: fc.stack,
      anchorKind: fc.anchorKind,
      anchorUnitId: fc.anchorUnitId,
      anchorMethod: fc.anchorMethod,
      anchorFile: fc.anchorFile,
      entries: [...fc.entries.values()],
      foundations: [...fc.foundations.values()],
      tables: [...fc.tables].sort(),
      dataUnits: [...fc.dataUnits.values()],
      supportUnits: [...fc.supportUnits.values()],
      sourceChainIds: [...fc.sourceChainIds],
      ...(fc.helperMethodIds && { helperMethodIds: [...fc.helperMethodIds].sort() }),
      ...(fc.requests && { requests: [...fc.requests.values()] }),
      ...(fc.calledChainIds && { calledChainIds: [...fc.calledChainIds].sort() }),
    }))
    .sort((a, b) => b.entries.length - a.entries.length || a.label.localeCompare(b.label));
}

export function buildModuleOverview(
  mod: PlanModule,
  input: BuildFunctionalChainsInput,
  allFCs = buildFunctionalChains(input),
): ModuleOverview {
  const { units, methodEdges = [], links = [] } = input;
  const unitById = new Map(units.map((u) => [u.id, u]));
  const memberIds = new Set((mod.members ?? []).map((m) => m.unitId));
  const declaredChainIds = new Set((mod.chainIds ?? []).map((r) => r.chainId));

  const moduleFCs = allFCs.filter((fc) => {
    if (mod.projectId && fc.projectId !== mod.projectId) return false;
    if (declaredChainIds.size) {
      return declaredChainIds.has(fc.id) || fc.sourceChainIds.some(sid => declaredChainIds.has(sid));
    }
    if (memberIds.has(fc.anchorUnitId)) return true;
    if (fc.entries.some((e) => e.ownerUnitId && memberIds.has(e.ownerUnitId))) return true;
    return false;
  });

  // 收集模块内所有相关单元（显式成员 + 功能链路覆盖的单元）
  const relevantUnitIds = new Set<string>(memberIds);
  for (const fc of moduleFCs) {
    relevantUnitIds.add(fc.anchorUnitId);
    for (const e of fc.entries) if (e.ownerUnitId) relevantUnitIds.add(e.ownerUnitId);
    for (const f of fc.foundations) relevantUnitIds.add(f.unitId);
    for (const d of fc.dataUnits) relevantUnitIds.add(d.unitId);
    for (const s of fc.supportUnits) relevantUnitIds.add(s.unitId);
  }

  const lanesMap = new Map<string, ModuleOverviewLane>();
  const ensureLane = (projectId: string, stack: Stack): ModuleOverviewLane => {
    let lane = lanesMap.get(projectId);
    if (!lane) {
      lane = {
        projectId,
        stack,
        functionalChains: [],
        roles: { entry: [], function: [], foundation: [], data: [], support: [] },
      };
      lanesMap.set(projectId, lane);
    }
    return lane;
  };

  for (const fc of moduleFCs) {
    ensureLane(fc.projectId, fc.stack).functionalChains.push(fc);
  }

  const seenInLane = new Set<string>();
  for (const uid of relevantUnitIds) {
    const u = unitById.get(uid);
    if (!u || (mod.projectId && u.projectId !== mod.projectId) || seenInLane.has(uid)) continue;
    seenInLane.add(uid);
    const lane = ensureLane(u.projectId, u.stack);
    const ref: FunctionalChainUnit = {
      unitId: u.id,
      label: shortName(u.fqn),
      file: u.file,
      kind: u.kind,
      foundationKind: u.role.foundationKind,
    };
    if (u.role.category === 'data') {
      lane.roles.data.push(ref);
    } else if (u.role.category === 'support') {
      lane.roles.support.push(ref);
    } else if (u.role.category === 'component') {
      if (u.role.layer === 'entry') lane.roles.entry.push(ref);
      else if (u.role.layer === 'foundation') lane.roles.foundation.push(ref);
      else lane.roles.function.push(ref);
    }
  }

  const tableSet = new Set<string>(mod.tables ?? []);
  for (const fc of moduleFCs) {
    for (const t of fc.tables) tableSet.add(t);
  }

  const crossProjectLinks: ModuleOverviewCrossLink[] = [];
  const crossSeen = new Set<string>();
  for (const l of links) {
    if (l.kind !== 'http' && l.kind !== 'code') continue;
    const fromU = unitById.get(l.from);
    const toU = unitById.get(l.to);
    if (!fromU || !toU || fromU.projectId === toU.projectId) continue;
    if (!relevantUnitIds.has(fromU.id) && !relevantUnitIds.has(toU.id)) continue;
    const key = `${fromU.id}->${toU.id}:${l.kind}`;
    if (crossSeen.has(key)) continue;
    crossSeen.add(key);
    crossProjectLinks.push({
      fromProject: fromU.projectId,
      toProject: toU.projectId,
      fromUnitId: fromU.id,
      toUnitId: toU.id,
      fromLabel: shortName(fromU.fqn),
      toLabel: shortName(toU.fqn),
      kind: l.kind,
      via: l.via,
    });
  }

  const chainLinks = moduleChainLinks(moduleFCs, methodEdges, links);

  return {
    id: mod.id,
    name: mod.name,
    summary: mod.summary,
    purpose: mod.purpose,
    status: mod.status,
    dependsOn: mod.dependsOn,
    functionalChains: moduleFCs,
    chainLinks,
    lanes: [...lanesMap.values()],
    tables: [...tableSet].sort(),
    crossProjectLinks,
  };
}

export function moduleChainLinks(
  moduleFCs: FunctionalChain[], methodEdges: MethodEdge[] = [], links: Link[] = [],
): ModuleChainLink[] {
  // 模块内区分功能调用、页面交互和共享表。
  const chainLinks: ModuleChainLink[] = [];
  const chainLinkSeen = new Set<string>();
  const chainsByAnchorUnit = new Map<string, FunctionalChain[]>();
  for (const fc of moduleFCs) {
    const arr = chainsByAnchorUnit.get(fc.anchorUnitId) ?? [];
    arr.push(fc);
    chainsByAnchorUnit.set(fc.anchorUnitId, arr);
  }

  // 同一 Vue 页面上的交互隶属于页面，不能把它当作函数调用或跨模块依赖。
  for (const siblings of chainsByAnchorUnit.values()) {
    const page = siblings.find(fc => fc.stack === 'vue' && !fc.anchorMethod);
    if (!page) continue;
    for (const fc of siblings) {
      if (fc.stack === 'vue' && fc.anchorMethod && fc.projectId === page.projectId) {
        chainLinks.push({ fromChainId: page.id, toChainId: fc.id, kind: 'interaction', label: '页面交互' });
      }
    }
  }

  const moduleFCSet = new Set(moduleFCs.map((f) => f.id));
  // Java 已沿内部方法找到下一项独立功能。避免类级引用把同类中所有方法两两相连。
  const traced = new Set<string>();
  for (const fc of moduleFCs) {
    if (!fc.calledChainIds) continue;
    traced.add(fc.id);
    for (const to of fc.calledChainIds) {
      if (!moduleFCSet.has(to)) continue;
      chainLinkSeen.add(`${fc.id}->${to}:call`);
      chainLinks.push({ fromChainId: fc.id, toChainId: to, kind: 'call', label: '调用' });
    }
  }
  // 1. 方法级调用边：fcA.anchorUnitId#method -> fcB.anchorUnitId#method
  for (const me of methodEdges) {
    const fromP = parseMethodNodeId(me.from);
    const toP = parseMethodNodeId(me.to);
    if (!fromP || !toP) continue;
    const fromId = `${fromP.unitId}#${fromP.method}`;
    const toId = `${toP.unitId}#${toP.method}`;
    if (traced.has(fromId) || fromId === toId || !moduleFCSet.has(fromId) || !moduleFCSet.has(toId)) continue;
    const key = `${fromId}->${toId}:call`;
    if (chainLinkSeen.has(key)) continue;
    chainLinkSeen.add(key);
    chainLinks.push({ fromChainId: fromId, toChainId: toId, kind: 'call', label: '调用' });
  }

  // 2. 类级代码/HTTP 边：fcA.anchorUnitId -> fcB.anchorUnitId
  for (const l of links) {
    if (l.kind !== 'code' && l.kind !== 'http') continue;
    const fromFCs = chainsByAnchorUnit.get(l.from);
    const toFCs = chainsByAnchorUnit.get(l.to);
    if (!fromFCs?.length || !toFCs?.length) continue;
    for (const a of fromFCs) {
      if (l.kind === 'code' && traced.has(a.id)) continue;
      for (const b of toFCs) {
        if (a.id === b.id) continue;
        const callKey = `${a.id}->${b.id}:call`;
        if (chainLinkSeen.has(callKey)) continue;
        chainLinkSeen.add(callKey);
        chainLinks.push({
          fromChainId: a.id,
          toChainId: b.id,
          kind: 'call',
          label: l.kind === 'http' ? l.via ?? 'HTTP' : '引用',
        });
      }
    }
  }

  // 共享表按倒排索引生成关联。高扇入表保留成员和表清单，避免绘制完全图。
  const readers = new Map<string, FunctionalChain[]>();
  for (const fc of moduleFCs) {
    for (const table of fc.tables) {
      if (!readers.has(table)) readers.set(table, []);
      readers.get(table)!.push(fc);
    }
  }
  const shared = new Map<string, { a: string; b: string; tables: string[] }>();
  for (const [table, group] of readers) {
    if (group.length > 24) continue;
    for (let i = 0; i < group.length; i++) {
      for (let j = i + 1; j < group.length; j++) {
        const a = group[i]!.id, b = group[j]!.id;
        if (chainLinkSeen.has(a + '->' + b + ':call') || chainLinkSeen.has(b + '->' + a + ':call')) continue;
        const pair = JSON.stringify([a, b]);
        if (!shared.has(pair)) shared.set(pair, { a, b, tables: [] });
        shared.get(pair)!.tables.push(table);
      }
    }
  }
  for (const { a, b, tables } of shared.values()) {
    chainLinks.push({ fromChainId: a, toChainId: b, kind: 'shared-table',
      label: tables.slice(0, 2).join(', ') + (tables.length > 2 ? ' 等' + tables.length + '表' : '') });
  }
  return chainLinks;
}
