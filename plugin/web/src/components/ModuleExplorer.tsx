import { useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { FunctionalChain } from '../api/types';
import { UnifiedModuleCanvas } from './UnifiedModuleCanvas';
import {
  condenseFunctionalChain,
  type UnifiedModuleNode,
  type UnifiedRawEdge,
} from './unifiedCanvasLayout';
import { matchGroups, newOptions, type CatalogItem, type Feature, type ProjectCatalog, type ViewOptions, type Viewport } from './moduleCatalog';
import type { ProjectModule } from './projectModules';
import '../styles/moduleExplorer.css';

export interface BrowseState {
  options?: ViewOptions;
  scroll?: { x: number; y: number };
  mapScroll?: { x: number; y: number };
  viewport?: Viewport;
  highlighted?: string;
  direction?: 'horizontal' | 'vertical';
  scope?: 'core' | 'impact';
}
export type OpenItem = (item: ProjectModule, chain?: FunctionalChain) => void;
export type ChangeOptions = (next: Partial<ViewOptions>) => void;

function Pager({ page, total, size, change }: {
  page: number; total: number; size: number; change: (n: number) => void;
}) {
  const pages = Math.ceil(total / size);
  return pages <= 1 ? null : <div className="mx-pager">
    <button disabled={!page} onClick={() => change(page - 1)}>上一页</button>
    <span>{page + 1} / {pages}</span>
    <button disabled={page >= pages - 1} onClick={() => change(page + 1)}>下一页</button>
  </div>;
}

function FeatureRow({ feature, go }: { feature: Feature; go: () => void }) {
  const { chain: fc, name } = feature;
  const entry = fc.entries.find(e => !e.indirect && e.path);
  const request = fc.requests?.[0];
  const tech = request ? request.method + ' ' + request.path
    : name !== fc.label && name !== fc.anchorMethod ? fc.label : entry?.path;
  return <button className="mx-feature" onClick={go} title={[fc.label, fc.anchorFile, ...fc.entries.map(e => e.label)].join('\n')}>
    <span><b>{name}</b>{tech && <small>{tech}</small>}</span>
    {feature.secondary && <small>引用</small>}
    <em>{fc.stack === 'vue' ? fc.anchorMethod ? '交互' : '页面' : entry?.method ?? (fc.entries.some(e => !e.indirect) ? '入口' : '内部')}</em>
    <span aria-hidden>›</span>
  </button>;
}

interface ListingProps {
  module: CatalogItem; groups: Map<string, Feature[]>; detail: boolean;
  options: ViewOptions; set: ChangeOptions; go: OpenItem;
}
function FeatureList({ module: m, groups, detail, options, set, go }: ListingProps) {
  const size = detail ? 24 : 6;
  const toggle = (key: string) => {
    const expanded = new Set(options.expanded);
    if (expanded.has(key)) expanded.delete(key); else expanded.add(key);
    set({ expanded });
  };
  const groupKey = JSON.stringify([m.item.key, 'groups']);
  const entries = [...groups];
  const groupPage = Math.max(0, Math.min(options.pages[groupKey] ?? 0, Math.ceil(entries.length / 12) - 1));
  const change = (key: string, n: number) => set({ pages: { ...options.pages, [key]: n } });
  return <div className="mx-list">
    {entries.slice(groupPage * 12, groupPage * 12 + 12).map(([name, rows], i) => {
      const key = JSON.stringify([m.item.key, 'group', name]);
      const auto = !!options.query || (detail ? entries.length <= 4 : i === 0);
      const expanded = options.expanded.has(key) !== auto;
      const page = Math.min(options.pages[key] ?? 0, Math.ceil(rows.length / size) - 1);
      return <section className="mx-group" key={name}>
        <button className="mx-group-name" aria-expanded={expanded} onClick={() => toggle(key)}>
          <span aria-hidden>{expanded ? '▾' : '▸'}</span><b>{name}</b><small>{rows.length}</small>
        </button>
        {expanded && <>
          {rows.slice(page * size, (page + 1) * size).map(f =>
            <FeatureRow key={f.chain.id} feature={f} go={() => go(m.item, f.chain)} />)}
          <Pager page={page} total={rows.length} size={size} change={n => change(key, n)} />
        </>}
      </section>;
    })}
    <Pager page={groupPage} total={entries.length} size={12} change={n => change(groupKey, n)} />
  </div>;
}

function ModuleCard(props: ListingProps) {
  const { module: m, options, set, go } = props;
  const domain = m.item.domain;
  const expanded = options.expanded.has(m.item.key);
  const count = [...props.groups.values()].reduce((sum, a) => sum + a.length, 0);
  return <article className={'mx-card' + (domain ? '' : ' mx-pending')}>
    <header>
      <span className="mx-mark" aria-hidden>{domain ? '◫' : '?'}</span>
      <button className="mx-title" onClick={() => go(m.item)} title={domain?.id ?? m.title}>{m.title}</button>
      <small>{!domain ? '待复核' : domain.status === 'automatic' ? '自动' : '已确认'}</small>
    </header>
    <p title={m.summary}>{m.summary}</p>
    <div className="mx-info"><b>{m.features.length}</b> 项功能
      <span>{m.entries} 入口</span>{domain && <span>{m.dependencies.size} 依赖</span>}
    </div>
    <footer>
      <button disabled={!count} aria-expanded={expanded} aria-label={(expanded ? '收起功能 ' : '展开功能 ') + m.title} onClick={() => {
        const next = new Set(options.expanded);
        if (expanded) next.delete(m.item.key); else next.add(m.item.key);
        set({ expanded: next });
      }}>{expanded ? '▾ 收起功能' : '▸ 展开功能'}{count !== m.features.length ? ' · ' + count : ''}</button>
      <button onClick={() => go(m.item)}>查看详情 →</button>
    </footer>
    {expanded && <FeatureList {...props} />}
  </article>;
}

export function ModuleExplorer({ catalog, project, current, go, memory }: {
  catalog: ProjectCatalog; project: string; current?: CatalogItem;
  go: OpenItem; memory: BrowseState;
}) {
  const [options, update] = useState(() => memory.options ?? { ...newOptions(), graph: true });
  const area = useRef<HTMLDivElement>(null);
  const set: ChangeOptions = change => {
    const next = { ...options, ...change };
    memory.options = next;
    update(next);
  };
  useLayoutEffect(() => {
    if (area.current && memory.scroll) area.current.scrollTo(memory.scroll.x, memory.scroll.y);
  }, [memory, options.graph]);
  const query = options.query.toLowerCase().trim();
  const matches = useMemo(() => (current ? [current] : catalog.items).flatMap(m => {
    const groups = matchGroups(m, query);
    return groups.size || !query || m.search.includes(query) ? [{ module: m, groups }] : [];
  }), [current, catalog, query]);
  const cardSize = 36;
  const page = Math.max(0, Math.min(options.pages.cards ?? 0, Math.ceil(matches.length / cardSize) - 1));
  const total = catalog.total;
  const coverage = total ? ((total - catalog.pending) * 100 / total).toFixed(1) + '%' : '—';
  const visible = useMemo(() => current ? matches.flatMap(m => [...m.groups.values()].flatMap(a => a.map(f => f.chain))) : [], [current, matches]);
  const deps = current ? [...current.dependencies].flatMap(k => catalog.byKey.get(k) ?? []) : [];
  const graph = options.graph && (!current || !!current.item.domain);
  const showGraph = !current || !!current.item.domain;

  const { unifiedModules, unifiedEdges, initialExpandedIds } = useMemo(() => {
    const baseItems: CatalogItem[] = current
      ? [current, ...deps]
      : matches.map((m) => m.module).filter((m) => m.item.domain);
    const seenKeys = new Set<string>();
    const dedupItems = baseItems.filter((m) => {
      if (seenKeys.has(m.item.key)) return false;
      seenKeys.add(m.item.key);
      return true;
    });
    const uMods: UnifiedModuleNode[] = dedupItems.map((m) => {
      const modChains = current && m.item.key === current.item.key && visible.length ? visible : m.item.chains;
      return {
        id: m.item.key,
        key: m.item.key,
        title: m.title,
        projectId: m.item.projectId,
        status: m.item.domain?.status,
        chains: modChains.map((fc) => condenseFunctionalChain(fc, m.item.key)),
      };
    });
    const uEdges: UnifiedRawEdge[] = [];
    for (const conn of catalog.connections) {
      if (!seenKeys.has(conn.from.item.key) || !seenKeys.has(conn.to.item.key)) continue;
      if (conn.calls.length > 0) {
        for (const c of conn.calls) {
          uEdges.push({
            id: `${conn.id}:${c.source.chain.id}:${c.target.chain.id}`,
            fromModuleId: conn.from.item.key,
            toModuleId: conn.to.item.key,
            fromChainId: c.source.chain.id,
            toChainId: c.target.chain.id,
            kind: 'call',
            label: `${c.source.name} → ${c.target.name}`,
          });
        }
      } else if (conn.tables.length > 0) {
        uEdges.push({
          id: `${conn.id}:table`,
          fromModuleId: conn.from.item.key,
          toModuleId: conn.to.item.key,
          kind: 'shared-table',
          label: `共享表 ${conn.tables.slice(0, 2).join(', ')}`,
        });
      }
    }
    return {
      unifiedModules: uMods,
      unifiedEdges: uEdges,
      initialExpandedIds: current ? [current.item.key] : [],
    };
  }, [current, deps, matches, visible, catalog.connections]);

  return <section className="mx">
    <header className="mx-heading">
      <div className="mx-intro">
        <div><h2 title={current?.item.domain?.id}>{current?.title ?? '业务模块总览'}</h2>
          <small>{current ? current.item.domain?.status === 'automatic' ? '自动归纳' :
            current.item.domain ? '已确认' : '待复核' : project}</small></div>
        {showGraph && <div className="mx-switch">
          {[false, true].map(value => <button key={String(value)} aria-pressed={graph === value}
            onClick={() => set({ graph: value })}>
            {current ? value ? '功能关系图' : '功能列表' : value ? '模块关系图' : '模块卡片'}
          </button>)}
        </div>}
      </div>
      {current && <p title={current.item.domain?.id}>{current.summary}</p>}
      <div className="mx-metrics">
        {current ? <>
          <span><b>{current.features.length}</b> 项功能</span><span><b>{current.entries}</b> 入口</span>
          {current.features.some(f => f.chain.stack === 'vue') ?
            <span><b>{new Set(current.features.flatMap(f => f.chain.requests?.map(r => r.method + ' ' + r.path) ?? [])).size}</b> 请求接口</span> :
            <span><b>{current.tables.size}</b> 张表</span>}<span><b>{deps.length}</b> 依赖模块</span>
        </> : <>
          <span><b>{catalog.items.filter(m => m.item.domain).length}</b> 个模块</span>
          <span><b>{total}</b> 项功能</span><span><b>{catalog.pending}</b> 未归类</span>
          <span>覆盖率 <b>{coverage}</b></span>
        </>}
        <input type="search" aria-label="搜索业务功能" value={options.query}
          placeholder={current ? '搜索功能、方法或接口' : '搜索模块、功能或接口'}
          onChange={e => {
            if (area.current) area.current.scrollTop = 0;
            memory.scroll = memory.viewport = memory.mapScroll = memory.highlighted = undefined;
            set({ query: e.target.value, pages: {}, focus: undefined, edge: undefined, expanded: new Set() });
          }} />
      </div>
      {!!deps.length && <div className="mx-deps">依赖 {deps.map(m => <button key={m.item.key} onClick={() => go(m.item)}>{m.title} ↗</button>)}</div>}
      {current?.item.domain?.evidence?.length ? <details className="mx-proof"><summary>归属依据</summary>
        {current.item.domain.evidence.join('　')}</details> : null}
    </header>
    {graph ? (
      !unifiedModules.length ? (
        <div className="empty">{query ? '未找到匹配的模块或功能' : '暂无业务模块，请检查工程或重新扫描。'}</div>
      ) : (
        <UnifiedModuleCanvas
          modules={unifiedModules}
          edges={unifiedEdges}
          initialExpandedIds={initialExpandedIds}
          memory={memory}
          onOpenChain={(fc) => {
            const owner =
              catalog.items.find((m) => m.item.key === current?.item.key) ??
              catalog.items.find((m) => m.item.chains.some((c) => c.id === fc.id));
            if (owner) go(owner.item, fc);
          }}
        />
      )
    )
      : <div className="mx-scroll" ref={area} onScroll={e => {
          memory.scroll = { x: e.currentTarget.scrollLeft, y: e.currentTarget.scrollTop };
        }}>
        {!matches.length || (current && !visible.length)
          ? <div className="empty">{query ? '未找到匹配的模块或功能' : '暂无功能链路，请检查工程或重新扫描。'}</div>
          : current ? <FeatureList {...matches[0]} options={options} set={set} go={go} detail />
          : <div className="mx-grid">{matches.slice(page * cardSize, (page + 1) * cardSize)
              .map(m => <ModuleCard key={m.module.item.key} {...m} options={options} set={set} go={go} detail={false} />)}</div>}
        {!current && <Pager total={matches.length} size={cardSize} page={page} change={cards => {
          set({ pages: { ...options.pages, cards } });
          if (area.current) area.current.scrollTop = 0;
        }} />}
      </div>}
  </section>;
}
