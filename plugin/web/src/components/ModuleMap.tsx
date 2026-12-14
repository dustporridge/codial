import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { ElkNode } from 'elkjs/lib/elk-api';
import type { BrowseState, ChangeOptions, OpenItem } from './ModuleExplorer';
import type { CatalogItem, Connection, ProjectCatalog, ViewOptions } from './moduleCatalog';

const width = 184, height = 72;
const key = (m: CatalogItem) => m.item.key;
function touches(edge: Connection, id: string) {
  return key(edge.from) === id || key(edge.to) === id;
}
export function ModuleMap({ catalog, matches, options, set, go, memory }: {
  catalog: ProjectCatalog; matches: { module: CatalogItem }[]; options: ViewOptions;
  set: ChangeOptions; go: OpenItem; memory: BrowseState;
}) {
  const [layout, setLayout] = useState<ElkNode>();
  const [error, setError] = useState(false);
  const area = useRef<HTMLDivElement>(null);
  const { shared, focus, zoom } = options;
  const nodes = useMemo(() => matches.map(m => m.module).filter(m => m.item.domain), [matches]);
  const edges = useMemo(() => {
    const ids = new Set(nodes.map(key));
    return catalog.connections.filter(e => ids.has(key(e.from)) && ids.has(key(e.to)) &&
      (e.calls.length || (shared && e.tables.length)));
  }, [catalog, nodes, shared]);
  const edge = edges.find(e => e.id === options.edge);
  const many = nodes.length > 80 || edges.length > 160;
  const center = many ? focus || (edges[0] && key(edges[0].from)) : undefined;
  const graph = useMemo(() => {
    const lines = center ? edges.filter(e => touches(e, center)).slice(0, 80) : edges;
    const linked = new Set(lines.flatMap(e => [key(e.from), key(e.to)]));
    return { lines, nodes: nodes.filter(m => linked.has(key(m))), others: nodes.filter(m => !linked.has(key(m))) };
  }, [nodes, edges, center]);
  const neighbors = new Set(edges.filter(e => focus && touches(e, focus)).flatMap(e => [key(e.from), key(e.to)]));
  useEffect(() => {
    let cancelled = false;
    setLayout(undefined);
    setError(false);
    if (!graph.nodes.length) return;
    const ids = new Map(graph.nodes.map((m, i) => [key(m), 'n' + i]));
    import('elkjs/lib/elk.bundled.js').then(({ default: Elk }) => new Elk().layout({
      id: 'modules', layoutOptions: {
        'elk.algorithm': 'layered', 'elk.direction': 'RIGHT',
        'elk.layered.spacing.nodeNodeBetweenLayers': '72', 'elk.spacing.nodeNode': '26',
        'elk.padding': '[top=28,left=28,bottom=28,right=28]',
      },
      children: graph.nodes.map(m => ({ id: ids.get(key(m))!, width, height })),
      edges: graph.lines.map((e, i) => ({ id: 'e' + i, sources: [ids.get(key(e.from))!], targets: [ids.get(key(e.to))!] })),
    })).then(result => { if (!cancelled) setLayout(result); })
      .catch(() => { if (!cancelled) setError(true); });
    return () => { cancelled = true; };
  }, [graph]);
  useLayoutEffect(() => {
    if (layout && area.current && memory.mapScroll) area.current.scrollTo(memory.mapScroll.x, memory.mapScroll.y);
  }, [layout, memory]);
  const choose = (id: string) => set({ focus: id === focus ? undefined : id, edge: undefined });
  const inspect = (e: Connection) => set({ edge: e === edge ? undefined : e.id, focus: key(e.from) });
  const focused = focus && catalog.byKey.get(focus);
  const list = focus ? edges.filter(e => touches(e, focus)) : edges;
  return <section className="mm">
    <div className="mm-tools">
      <button aria-label="缩小模块图" disabled={zoom <= .4} onClick={() => set({ zoom: Math.max(.4, zoom - .2) })}>−</button>
      <button title="恢复原始比例" onClick={() => set({ zoom: 1 })}>{Math.round(zoom * 100)}%</button>
      <button aria-label="放大模块图" disabled={zoom >= 2} onClick={() => set({ zoom: Math.min(2, zoom + .2) })}>＋</button>
      <label><input type="checkbox" checked={!!shared} onChange={e => set({ shared: e.target.checked, edge: undefined })} /> 共享表</label>
      <span>{many ? '按所选模块显示前 80 条关联' : '实线表示调用，虚线表示共享表'}</span>
      {focus && <button onClick={() => set({ focus: undefined, edge: undefined })}>清除选择</button>}
    </div>
    <div ref={area} className="mm-area" onScroll={e => {
      memory.mapScroll = { x: e.currentTarget.scrollLeft, y: e.currentTarget.scrollTop };
    }}>
      {layout && <div style={{ width: (layout.width ?? 0) * zoom, height: (layout.height ?? 0) * zoom }}>
        <div className="mm-plane" style={{ width: layout.width, height: layout.height, transform: 'scale(' + zoom + ')' }}>
          <svg width={layout.width} height={layout.height}>
            <defs><marker id="mm-arrow" markerWidth="7" markerHeight="7" refX="6.8" refY="3.5" orient="auto">
              <path fill="var(--accent)" d="M0,0 L7,3.5 L0,7 Z" /></marker></defs>
            {layout.edges?.map(l => {
              const line = graph.lines[Number(l.id.slice(1))];
              const s = l.sections?.[0];
              if (!line || !s) return null;
              const points = [s.startPoint, ...(s.bendPoints ?? []), s.endPoint].map(p => p.x + ',' + p.y).join(' ');
              return <g key={line.id} opacity={focus && !touches(line, focus) ? .18 : 1} onClick={() => inspect(line)}>
                <polyline points={points} fill="none" stroke={line === edge ? 'var(--warn)' : 'var(--accent)'}
                  strokeWidth={line === edge ? 3 : 1.6} strokeDasharray={line.tables.length ? '5 4' : undefined}
                  markerEnd={line.tables.length ? undefined : 'url(#mm-arrow)'} />
                <polyline points={points} fill="none" stroke="transparent" strokeWidth={16} cursor="pointer">
                  <title>{line.from.title} {line.tables.length ? '共享表' : '调用'} {line.to.title}</title>
                </polyline>
              </g>;
            })}
          </svg>
          {layout.children?.map(n => {
            const m = graph.nodes[Number(n.id.slice(1))];
            if (!m) return null;
            return <button key={n.id} className="mm-node" aria-pressed={focus === key(m)} onClick={() => choose(key(m))}
              style={{ left: n.x, top: n.y, width, height, opacity: focus && focus !== key(m) && !neighbors.has(key(m)) ? .4 : 1 }}>
              <b>{m.title}</b><small>{m.features.length} 项功能 · {m.dependencies.size} 依赖</small>
            </button>;
          })}
        </div>
      </div>}
      {error && <p>布局加载失败，可从下方关联列表查看调用。</p>}
      {!error && !layout && !!graph.nodes.length && <p>正在排列模块…</p>}
      {!edges.length && <p>{nodes.length ? '当前范围内没有可验证的模块调用。' : '没有匹配的业务模块。'}</p>}
      {!!graph.others.length && <div className="mm-others"><small>{center ? '切换中心' : '无可见关联'}</small>
        {graph.others.map(m => <button key={key(m)} onClick={() => center ? choose(key(m)) : go(m.item)}>{m.title}</button>)}
      </div>}
    </div>
    <div className="mm-inspect">
      {focused && <button className="mm-open" onClick={() => go(focused.item)}>进入 {focused.title} →</button>}
      {edge ? <>
        <button onClick={() => set({ edge: undefined })}>← 全部关联</button>
        <b>{edge.from.title} {edge.tables.length ? '与' : '→'} {edge.to.title}</b>
        {edge.tables.length ? <p>共享表　{edge.tables.join('、')}</p> : edge.calls.map(({ source, target }) =>
          <div key={source.chain.id + ':' + target.chain.id}>
            <button onClick={() => go(edge.from.item, source.chain)}>{source.name}</button> →
            <button onClick={() => go(edge.to.item, target.chain)}>{target.name}</button>
          </div>)}
      </> : list.map(e => <button key={e.id} onClick={() => inspect(e)}>
        {e.from.title} {e.tables.length ? '↔' : '→'} {e.to.title} · {e.tables.length ? e.tables.length + ' 张表' : e.calls.length + ' 次调用'}
      </button>)}
    </div>
  </section>;
}
