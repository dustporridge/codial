import type { CodeUnit, DomainIndex, Entry } from '../../model/index.js';
import type { FunctionalChain } from '../graph/functionalChains.js';
import type { PlanFile, PlanModule } from './plan.js';
import { summarizeQuality } from './moduleQuality.js';

export interface ModuleAnalysis {
  quality: NonNullable<DomainIndex['quality']>;
  contracts: NonNullable<DomainIndex['contracts']>;
  modules: PlanModule[];
  decisions: NonNullable<DomainIndex['decisions']>;
  changes: NonNullable<DomainIndex['changes']>;
}

const common = /^(?:api|app|apiimpl|web|ui|index|page|admin|system|manager|public|common|shared|base|core|data|domain|service|impl|controller|mapper|entity|repository|model|dto|vo|config|infra|util|utils|log|audit|redis|cache|dict|dictionary|layout|view|component|src|main|java|com|org|net|internal|rest|open|client|server|backend|frontend|list|detail|create|update|edit|delete|query|search|action|v\d+|\d+)$/i;

function keyOf(value: string) {
  const raw = value.replace(/\.(?:vue|tsx?|jsx?|java)$/i, '')
    .replace(/(?:Controller|Service|Impl|Facade|Manager|Mapper|Repository|Handler|Page|View|List|Detail|Edit|Form|Index|Api|Client|DTO|VO|PO|Entity|Row)+$/g, '')
    .replace(/^(?:t_|tbl_|biz_)/i, '')
    .replace(/(?:管理|模块|列表|详情|页面)$/u, '').replace(/[-_\s]/g, '').toLowerCase();
  const key = /^(news|series|species|analytics)$/.test(raw) ? raw
    : raw.replace(/ies$/, 'y').replace(/([^sui])s$/, '$1');
  return key.length > 1 && !common.test(key) && /^[\p{L}\p{N}]+$/u.test(key) ? key : '';
}

function routeKey(path: string, vue: boolean) {
  for (const part of path.split(/[?#]/)[0]!.split('/')) {
    if (!part || part.startsWith(':') || part.startsWith('{')) continue;
    if (vue && /^(home|shell|layout)$/i.test(part)) continue;
    const value = keyOf(part);
    if (value) return value;
  }
  return '';
}

function infer(fc: FunctionalChain, unit: CodeUnit, entries: Map<string, Entry>) {
  const votes = new Map<string, Map<string, string>>();
  function vote(source: string, raw?: string, key = raw && keyOf(raw)) {
    if (!raw || !key) return;
    if (!votes.has(key)) votes.set(key, new Map());
    votes.get(key)!.set(source, source + ' · ' + raw);
  }

  const vue = fc.stack === 'vue';
  if (vue && unit.kind === 'component') {
    return { reason: '子组件缺少可追溯的宿主页面', evidence: ['组件 · ' + unit.file] };
  }
  const name = vue ? unit.file.split('/').pop() : unit.fqn.split('.').pop();
  vote(vue ? '页面' : '功能单元', name);
  const parts = vue ? unit.file.split('/') : unit.fqn.split('.');
  // auth 包常包含用户、角色和权限。只有接口与实现也指向认证时才归入认证模块。
  const folders = parts.slice(0, -1).reverse();
  const folder = folders.find(p => keyOf(p) && (vue || keyOf(p) !== 'auth'));
  vote(vue ? '页面目录' : '业务包', folder);
  vote('声明', unit.domain);
  let title: string | undefined;
  for (const ref of fc.entries) {
    const e = entries.get(ref.id);
    if (ref.indirect || !e || e.projectId !== fc.projectId) continue;
    if (ref.path) {
      const key = routeKey(ref.path, vue);
      vote(vue ? '路由' : '接口', ref.path, key);
      // 嵌套路由与目录须逐段吻合，不能仅凭任意祖先目录认领页面。
      if (vue && key && folders[1] && keyOf(folders[1]) === key && folders[0]) {
        const segments = ref.path.split('/').map(keyOf).filter(Boolean);
        if (segments[segments.indexOf(key) + 1] === keyOf(folders[0])) {
          vote('页面目录', folders[1] + '/' + folders[0], key);
        }
      }
    }
    if (e.permission) {
      const permission = e.permission.match(/[\w-]+(?::[\w-]+)+/)?.[0];
      if (permission) vote('权限', permission, keyOf(permission.split(':').slice(-2)[0]!));
    }
    const tag = e.meta?.businessTag ?? e.meta?.module;
    if (tag) {
      vote('声明', tag);
      title = tag;
    }
  }
  // 只使用完整表名，不将公共表、表名前缀或间接调用作为业务归属。
  if (fc.tables.length === 1) vote('关联表', fc.tables[0]);
  let candidates = [...votes].filter(([, sources]) => sources.size >= 2);
  // 包、接口和权限一致时，类与表可能只标识该模块内的具体对象。
  // 要求完整词边界，避免将 Stockholder 误解为 Stock 的子对象。
  if (!vue && candidates.length === 2) {
    const parent = candidates.find(([, s]) => s.has('业务包') && s.has('接口') && s.has('权限'));
    const entity = candidates.find(([, s]) => s.size === 2 && s.has('功能单元') && s.has('关联表'));
    const words = name?.split(/(?=[A-Z][a-z])|[_-]/).filter(Boolean) ?? [];
    if (parent && entity && words.length > 1 && keyOf(words[0]!) === parent[0]) candidates = [parent];
  }
  const evidence = [...votes.values()].flatMap(group => [...group.values()]).sort();
  if (candidates.length !== 1) return { evidence,
    reason: candidates.length ? '多个业务候选冲突' : '缺少两类互相印证的业务证据' };
  const [key, sources] = candidates[0]!;
  const display = name?.replace(/\.\w+$/, '').replace(/(?:Controller|Service|Impl|Manager|Page|View|List|Detail|Form|Edit|Index)+$/g, '');
  return { key, name: title || (display && keyOf(display) === key ? display : key),
    evidence: [...sources.values()].sort() };
}

function index(map: Map<string, Set<FunctionalChain>>, key: string, fc: FunctionalChain) {
  if (!map.has(key)) map.set(key, new Set());
  map.get(key)!.add(fc);
}

/** 旧规划可能以入口链或类作为引用。确认和扫描都要先展开到同一组功能。 */
function chainReferences(chains: FunctionalChain[]) {
  const byRef = new Map<string, Set<FunctionalChain>>();
  const byMember = new Map<string, Set<FunctionalChain>>();
  for (const fc of chains) {
    for (const id of [fc.id, ...fc.sourceChainIds]) index(byRef, id, fc);
    index(byMember, fc.anchorUnitId, fc);
    for (const e of fc.entries) if (e.ownerUnitId) index(byMember, e.ownerUnitId, fc);
  }
  function primaryIds(m: PlanModule) {
    const ids = new Set<string>();
    const collect = (items?: Set<FunctionalChain>) => {
      for (const fc of items ?? []) if (!m.projectId || m.projectId === fc.projectId) ids.add(fc.id);
    };
    if (m.chainIds?.length) {
      for (const ref of m.chainIds) {
        if (ref.belong !== 'secondary') collect(byRef.get(ref.chainId));
      }
    } else {
      for (const member of m.members ?? []) {
        if (member.belong !== 'secondary') collect(byMember.get(member.unitId));
      }
    }
    return ids;
  }
  return { byRef, primaryIds };
}

export function checkPrimaryAssignments(modules: Iterable<PlanModule>, chains: FunctionalChain[]) {
  const { primaryIds } = chainReferences(chains);
  const claims = new Map<string, string>();
  for (const m of modules) {
    if (m.status === 'rejected') continue;
    const ids = primaryIds(m);
    // 未命中当前扫描的引用也不能被两份规划同时认领。
    for (const ref of m.chainIds ?? []) if (ref.belong !== 'secondary') ids.add(ref.chainId);
    for (const id of ids) {
      const owner = claims.get(id);
      if (owner && owner !== m.id) throw new Error('功能主归属冲突 ' + id);
      claims.set(id, m.id);
    }
  }
}

/** 规划是持久输入，自动结果可以丢弃重建。一次只处理一个工程中的功能。 */
export function analyzeModules(
  chains: FunctionalChain[], units: CodeUnit[], entries: Entry[], plan: PlanFile, previous?: ModuleAnalysis,
): ModuleAnalysis {
  const byUnit = new Map(units.map(u => [u.id, u]));
  const byEntry = new Map(entries.map(e => [e.id, e]));
  const ordered = [...chains].sort((a, b) => a.id.localeCompare(b.id));
  const { byRef, primaryIds } = chainReferences(ordered);

  // 跨端匹配只连接发起请求的操作和接收入口。多个服务命中同一契约时保留全部候选。
  const contracts: ModuleAnalysis['contracts'] = [];
  const endpoints = new Map<string, Set<FunctionalChain>>();
  const contractKey = (method: string, path: string) => method.toUpperCase() + ' ' +
    path.split(/[?#]/)[0]!.replace(/^\/api\//, '/').replace(/\/$/, '').replace(/\{[^}]+\}|:[\w]+/g, '{}');
  for (const fc of ordered) {
    if (fc.stack !== 'java') continue;
    for (const entry of fc.entries) {
      if (!entry.indirect && entry.method && entry.path) index(endpoints, contractKey(entry.method, entry.path), fc);
    }
  }
  for (const fc of ordered) {
    for (const { method, path } of fc.requests ?? []) {
      const targets = [...(endpoints.get(contractKey(method, path)) ?? [])].filter(t => t.projectId !== fc.projectId);
      for (const target of targets) contracts.push({ fromChainId: fc.id, toChainId: target.id,
        method, path, ambiguous: targets.length > 1 });
    }
  }
  const decisions: ModuleAnalysis['decisions'] = Object.create(null);
  const changes: ModuleAnalysis['changes'] = [];
  const modules = new Map<string, PlanModule>();
  for (const m of plan.modules) {
    if (m.status === 'rejected' || m.status === 'proposed' || m.status === 'automatic') continue;
    modules.set(m.id, { ...m, members: [...(m.members ?? [])], dependsOn: [...(m.dependsOn ?? [])] });
    for (const id of primaryIds(m)) {
      decisions[id] ??= { moduleId: m.id, evidence: ['已确认 · ' + (m.name ?? m.id)] };
    }
  }

  // 路由标题只参与展示，不能作为新的归属证据，也不影响模块 ID。
  const pageTitles = new Map<string, Set<string>>();
  const memberSets = new Map<string, Set<string>>();
  for (const fc of ordered) {
    const u = byUnit.get(fc.anchorUnitId);
    const owner = decisions[fc.id]?.moduleId;
    if (owner) {
      // 仅提交功能 ID 时，也让模块上下文和单元查询能找到对应的实现。
      const mod = modules.get(owner)!;
      if (u && mod.chainIds?.length) {
        if (!memberSets.has(owner)) memberSets.set(owner, new Set(mod.members.map(m => m.unitId)));
        const ids = memberSets.get(owner)!;
        if (!ids.has(u.id)) {
          mod.members.push({ unitId: u.id, projectId: u.projectId, stack: u.stack, file: u.file, belong: 'primary' });
          ids.add(u.id);
        }
      }
      continue;
    }
    if (!u || u.projectId !== fc.projectId || !['java', 'vue'].includes(fc.stack)) {
      decisions[fc.id] = { evidence: [], reason: '缺少受支持的工程内功能锚点' };
      continue;
    }
    const result = infer(fc, u, byEntry);
    if (!result.key) {
      decisions[fc.id] = { evidence: result.evidence, reason: result.reason };
      continue;
    }
    const id = 'auto:' + encodeURIComponent(fc.projectId) + ':' + result.key;
    let mod = modules.get(id);
    if (mod && mod.status !== 'automatic') {
      decisions[fc.id] = { evidence: result.evidence, reason: '已有同名确认模块，需要复核新成员' };
      continue;
    }
    if (!mod) {
      mod = { id, projectId: fc.projectId, name: result.name, status: 'automatic',
        chainIds: [], members: [], dependsOn: [], evidence: result.evidence,
        rationale: '根据工程内功能、业务结构和资源证据自动归纳' };
      modules.set(id, mod);
      memberSets.set(id, new Set());
    }
    if (fc.stack === 'vue') {
      if (!pageTitles.has(id)) pageTitles.set(id, new Set());
      const titles = pageTitles.get(id)!;
      for (const ref of fc.entries) {
        const entry = byEntry.get(ref.id);
        if (ref.indirect || !entry || entry.projectId !== fc.projectId) continue;
        const title = entry.meta?.title?.trim();
        if (entry.meta?.businessTag || entry.meta?.module || !title) titles.add('');
        else titles.add(title);
      }
    }
    mod.chainIds!.push({ chainId: fc.id, belong: 'primary' });
    if (!memberSets.get(id)!.has(u.id)) {
      mod.members.push({ unitId: u.id, projectId: u.projectId, stack: u.stack, file: u.file, belong: 'primary' });
      memberSets.get(id)!.add(u.id);
    }
    decisions[fc.id] = { moduleId: id, evidence: result.evidence };
  }

  for (const [id, titles] of pageTitles) {
    if (titles.size === 1 && !titles.has('')) modules.get(id)!.name = [...titles][0]!;
  }

  const projects = new Map(ordered.map(fc => [fc.id, fc.projectId]));
  for (const fc of ordered) {
    const id = decisions[fc.id]?.moduleId;
    const deps = id && modules.get(id)?.dependsOn;
    if (deps) for (const target of fc.calledChainIds ?? []) {
      const to = decisions[target]?.moduleId;
      if (to && id !== to && projects.get(target) === fc.projectId && !deps.includes(to)) deps.push(to);
    }
    if (!previous) continue;
    const old = previous.decisions[fc.id];
    if (!old || old.moduleId !== id) changes.push({ projectId: fc.projectId, chainId: fc.id,
      detail: old ? (old.moduleId ?? '未归类') + ' → ' + (id ?? '未归类') : '新增功能' });
  }
  const oldProjects = new Map(previous?.modules.map(m => [m.id, m.projectId]));
  for (const [chainId, old] of Object.entries(previous?.decisions ?? {})) {
    if (decisions[chainId]) continue;
    const projectId = oldProjects.get(old.moduleId ?? '') ?? chainId.split(':')[0]!;
    changes.push({ projectId, chainId, detail: '功能已移除或重命名' });
  }
  for (const m of [...plan.modules, ...(plan.proposals ?? [])]) {
    for (const ref of m.chainIds ?? []) {
      const items = byRef.get(ref.chainId);
      if (items && [...items].some(fc => !m.projectId || fc.projectId === m.projectId)) continue;
      changes.push({ projectId: m.projectId ?? '', chainId: ref.chainId, detail: (m.name ?? m.id) + ' 引用失效，请复核' });
    }
  }
  const effective = [...modules.values()];
  return { modules: effective, decisions, changes, contracts, quality: summarizeQuality(ordered, decisions, effective) };
}
