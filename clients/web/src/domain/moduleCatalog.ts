import type { DomainIndex, Entry, FunctionalChain } from '@/api/types';
import type { ProjectModule } from '@/domain/projectModules';

export interface Feature {
  chain: FunctionalChain;
  name: string;
  group: string;
  search: string;
  secondary: boolean;
}
export interface CatalogItem {
  item: ProjectModule;
  title: string;
  summary: string;
  features: Feature[];
  groups: Map<string, Feature[]>;
  entries: number;
  tables: Set<string>;
  dependencies: Set<string>;
  search: string;
}
export interface Connection {
  id: string;
  from: CatalogItem;
  to: CatalogItem;
  calls: { source: Feature; target: Feature }[];
  tables: string[];
  declared: boolean;
}
export interface ProjectCatalog {
  items: CatalogItem[];
  byKey: Map<string, CatalogItem>;
  connections: Connection[];
  related: Map<string, { item: CatalogItem; feature: Feature }[]>;
  total: number;
  pending: number;
}
const verbs: Record<string,string> = {
  list: '查询列表', get: '查询详情', create: '创建', add: '新增', update: '更新', edit: '编辑',
  remove: '移除', delete: '删除', search: '搜索', save: '保存', submit: '提交', cancel: '取消',
  enable: '启用', disable: '停用', start: '启动', stop: '停止', export: '导出', import: '导入',
  send: '发送', find: '查找', load: '加载', query: '查询', upload: '上传', download: '下载',
  confirm: '确认', close: '关闭', open: '打开', clear: '清空', validate: '校验', copy: '复制',
  login: '登录', logout: '退出登录', refresh: '刷新', reset: '重置', detail: '查看详情',
};
function readable(name: string) {
  const words = name.replace(/([a-z\d])([A-Z])/g, '$1 $2').replace(/[_-]+/g, ' ');
  return words.charAt(0).toUpperCase() + words.slice(1);
}
function featureGroup(fc: FunctionalChain, entries: Map<string, Entry>) {
  const file = fc.anchorFile.split('/').pop()?.replace(/\.\w+$/, '') || fc.anchorUnitId;
  if (fc.stack === 'vue') {
    const title = fc.entries.map(e => entries.get(e.id)?.meta?.title).find(Boolean);
    return title || file;
  }
  const tag = fc.entries.filter(e => !e.indirect).map(e => entries.get(e.id)?.meta?.businessTag).find(Boolean);
  return tag || readable(file.replace(/(?:Controller|Service|Impl|Facade|Handler)+$/, '') || file);
}

function describe(item: ProjectModule, entries: Map<string, Entry>): CatalogItem {
  const domain = item.domain;
  const refs = new Map(domain?.chainIds?.map(r => [r.chainId, r]));
  const endpoints = new Set<string>();
  const tables = new Set<string>();
  const groups = new Map<string, Feature[]>();
  const features = item.chains.map(chain => {
    const ref = refs.get(chain.id) ?? chain.sourceChainIds.map(id => refs.get(id)).find(Boolean);
    const direct = chain.entries.filter(e => !e.indirect);
    for (const e of direct) endpoints.add(e.id);
    for (const t of chain.tables) tables.add(t);
    const group = ref?.group?.trim() || featureGroup(chain, entries);
    const summaries = new Set(direct.map(e => entries.get(e.id)?.meta?.summary).filter(Boolean));
    const action = chain.anchorMethod?.replace(/^(?:on|handle)(?=[A-Z])/, '').toLowerCase();
    const name = ref?.name?.trim() || (summaries.size === 1 && [...summaries][0])
      || (action && Object.hasOwn(verbs, action) && verbs[action])
      || (chain.stack === 'vue' && chain.anchorMethod) || chain.label;
    const search = [name, group, chain.label, chain.anchorFile, chain.anchorMethod, ...chain.tables,
      ...(chain.requests ?? []).map(e => e.method + ' ' + e.path),
      ...chain.entries.map(e => [e.method, e.path, e.label].join(' '))].join(' ').toLowerCase();
    const feature = { chain, name, group, search, secondary: ref?.belong === 'secondary' };
    if (!groups.has(group)) groups.set(group, []);
    groups.get(group)!.push(feature);
    return feature;
  });
  const labels = [...groups.keys()];
  const title = domain ? domain.name?.trim() || domain.id : '未归类';
  const preview = labels.length > 1 ? labels : [...new Set(features.map(f =>
    f.name === f.chain.label && f.chain.anchorMethod ? f.chain.anchorMethod : f.name).filter(s => s !== title))];
  const summary = domain?.summary?.trim() || domain?.purpose?.trim() || (!domain
    ? '查看归属依据，复核证据不足或候选冲突的功能。'
    : preview.slice(0, 3).join('、') + (preview.length > 3 ? ' 等' : '')
      || features[0]?.chain.entries[0]?.path || features[0]?.chain.anchorFile || '暂无功能链路');
  return { item, title, summary, features, groups, entries: endpoints.size, tables,
    dependencies: new Set(), search: [title, domain?.id, domain?.name, domain?.summary, domain?.purpose].join(' ').toLowerCase() };
}

export function buildCatalog(items: ProjectModule[], entries: Map<string, Entry>, index: DomainIndex | null): ProjectCatalog {
  const catalog = items.map(item => describe(item, entries))
    .sort((a, b) => Number(!a.item.domain) - Number(!b.item.domain) || b.features.length - a.features.length
      || a.title.localeCompare(b.title));
  const byKey = new Map(catalog.map(m => [m.item.key, m]));
  const byDomain = new Map(catalog.flatMap(m => m.item.domain ? [[m.item.domain.id, m] as const] : []));
  const primary = new Map<string, { item: CatalogItem; feature: Feature }>();
  const related: ProjectCatalog['related'] = new Map();
  const tableMap = new Map<string, CatalogItem[]>();
  const pairs = new Map<string, Connection>();
  function pair(from: CatalogItem, to: CatalogItem, weak = false) {
    const id = JSON.stringify([from.item.key, to.item.key, weak]);
    if (!pairs.has(id)) pairs.set(id, { id, from, to, calls: [], tables: [], declared: false });
    if (!weak) from.dependencies.add(to.item.key);
    return pairs.get(id)!;
  }
  for (const item of catalog) {
    for (const feature of item.features) {
      const fc = feature.chain;
      const owner = index?.decisions?.[fc.id]?.moduleId;
      if ((owner && owner !== item.item.domain?.id) || (!owner && feature.secondary)) continue;
      const ref = { item, feature };
      primary.set(fc.id, ref);
      const ids = new Set([fc.id, fc.anchorUnitId, ...(fc.helperMethodIds ?? []),
        ...fc.foundations.map(u => u.unitId), ...fc.supportUnits.map(u => u.unitId),
        ...fc.dataUnits.map(u => u.unitId), ...fc.tables.map(t => 'table:' + t)]);
      if (fc.anchorMethod) ids.add(fc.anchorUnitId + '#' + fc.anchorMethod);
      for (const e of fc.entries) {
        ids.add('entry:' + e.id);
        if (e.ownerUnitId) {
          ids.add(e.ownerUnitId);
          const handler = entries.get(e.id)?.handler;
          if (handler) ids.add(e.ownerUnitId + '#' + handler);
        }
      }
      for (const id of ids) {
        if (!related.has(id)) related.set(id, []);
        related.get(id)!.push(ref);
      }
    }
    if (!item.item.domain) continue;
    for (const dep of item.item.domain.dependsOn ?? []) {
      const target = byDomain.get(dep);
      if (target && target !== item) pair(item, target).declared = true;
    }
    for (const t of item.tables) {
      if (!tableMap.has(t)) tableMap.set(t, []);
      tableMap.get(t)!.push(item);
    }
  }
  for (const { item, feature } of primary.values()) {
    if (!item.item.domain) continue;
    for (const id of feature.chain.calledChainIds ?? []) {
      const target = primary.get(id);
      if (target?.item.item.domain && target.item !== item)
        pair(item, target.item).calls.push({ source: feature, target: target.feature });
    }
  }
  for (const [table, members] of tableMap) {
    if (members.length > 24) continue;
    members.forEach((a, i) => {
      for (const b of members.slice(i + 1)) pair(a, b, true).tables.push(table);
    });
  }
  return { items: catalog, byKey, connections: [...pairs.values()], related,
    total: primary.size, pending: catalog.find(m => !m.item.domain)?.features.length ?? 0 };
}

export type Page = {
  kind: 'overview' | 'module' | 'chain' | 'code' | 'board' | 'review';
  projectId: string;
  moduleKey?: string;
  center?: string;
  label?: string;
};
export type Viewport = { scale: number; x: number; y: number; page?: number };
export type ViewOptions = {
  query: string; graph: boolean; expanded: Set<string>; pages: Record<string, number>;
  focus?: string; edge?: string; shared?: boolean; zoom: number;
};
export function newOptions(): ViewOptions {
  return { query: '', graph: false, expanded: new Set(), pages: {}, zoom: 1 };
}
export function pageKey(p: Page) {
  return JSON.stringify([p.kind, p.projectId, p.moduleKey, p.center]);
}
export function matchGroups(item: CatalogItem, query: string) {
  if (!query || item.search.includes(query)) return item.groups;
  const groups = new Map<string, Feature[]>();
  for (const [group, features] of item.groups) {
    const matches = features.filter(f => f.search.includes(query));
    if (matches.length) groups.set(group, matches);
  }
  return groups;
}
