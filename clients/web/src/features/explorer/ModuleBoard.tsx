import { useEffect, useMemo, useState } from 'react';
import type { DomainIndex, FunctionalChain } from '@/api/types';
import type { ProjectModule } from '@/domain/projectModules';
import { addPin, boardEdges, moduleId, pinId, readPins, type Pin } from '@/features/canvas/layout/boardLayout';
import { RelationCanvas } from '@/features/canvas/RelationCanvas';
import {
  condenseFunctionalChain,
  type UnifiedModuleNode,
  type UnifiedRawEdge,
} from '@/features/canvas/layout/unifiedCanvasLayout';

type Open = (item: ProjectModule, fc?: FunctionalChain) => void;
interface Props {
  items: ProjectModule[];
  index: DomainIndex | null;
  open: Open;
}

export function ModuleBoard({ items, index, open, workspace, start }: Props & {
  workspace: string; start?: ProjectModule;
}) {
  const storageKey = 'codial.module-board.v1.' + workspace;
  const [pins, setPins] = useState<Pin[]>(() => {
    let saved: Pin[] = [];
    try { saved = readPins(localStorage.getItem(storageKey)); } catch { /* 临时会话 */ }
    return start ? addPin(saved, start) : saved;
  });
  const [unsaved, setUnsaved] = useState(false);
  useEffect(() => {
    try { localStorage.setItem(storageKey, JSON.stringify(pins)); }
    catch { setUnsaved(true); }
  }, [storageKey, pins]);
  const available = useMemo(() => items.filter(item => item.domain), [items]);
  const catalog = useMemo(() => new Map(available.map(item => [moduleId(item), item])), [available]);
  const pinned = new Map(pins.map(p => [pinId(p), p]));
  const flatIds = JSON.stringify(pins.map(pinId));
  const pinnedItems = useMemo(
    () => (JSON.parse(flatIds) as string[]).flatMap(id => catalog.get(id) ?? []),
    [flatIds, catalog],
  );
  const edges = useMemo(() => boardEdges(pinnedItems, index), [pinnedItems, index]);

  const { unifiedModules, unifiedEdges, initialExpandedIds } = useMemo(() => {
    const uMods: UnifiedModuleNode[] = pinnedItems.map((it) => {
      const id = moduleId(it);
      return {
        id,
        key: it.key,
        title: `${it.projectId} / ${it.domain?.name ?? it.domain?.id ?? id}`,
        projectId: it.projectId,
        status: it.domain?.status,
        chains: it.chains.map((fc) => condenseFunctionalChain(fc, id)),
      };
    });
    const uEdges: UnifiedRawEdge[] = edges.map((e, i) => ({
      id: `wb-${i}`,
      fromModuleId: moduleId(e.from),
      toModuleId: moduleId(e.to),
      fromChainId: e.source,
      toChainId: e.target,
      kind: 'call',
      label: e.ambiguous ? `候选 · ${e.label}` : e.label,
    }));
    return {
      unifiedModules: uMods,
      unifiedEdges: uEdges,
      initialExpandedIds: uMods.map((m) => m.id),
    };
  }, [pinnedItems, edges]);

  return <section className="wb-board" aria-label="跨工程画布">
    <div className="wb-bar">
      <select aria-label="添加工程模块" value="" onChange={e => {
        const item = catalog.get(e.target.value);
        if (item) setPins(prev => addPin(prev, item));
      }}>
        <option value="">＋ 添加工程模块</option>
        {available.map(item => <option key={item.key} value={moduleId(item)} disabled={pinned.has(moduleId(item))}>
          {item.projectId} / {item.domain!.name ?? item.domain!.id}
        </option>)}
      </select>
      <span>{pins.length} 个模块 · {edges.length} 条关联</span>
      <span>{unsaved ? '当前浏览器无法保存布局' : '统一画布 · 展开查看链路并双击进入详情'}</span>
    </div>
    {!pins.length ? (
      <div className="empty">从上方添加模块，查看工程间的接口关联。</div>
    ) : (
      <RelationCanvas
        nodes={[]}
        edges={[]}
        direction="horizontal"
        onDirectionChange={() => {}}
        unifiedModules={{
          modules: unifiedModules,
          edges: unifiedEdges,
          initialExpandedIds,
          onOpenChain: (fc) => {
            const owner = pinnedItems.find((it) => it.chains.some((c) => c.id === fc.id));
            if (owner) open(owner, fc);
          },
        }}
        toolbarExtra={
          <div className="wb-pinned-pills">
            {pins.map((pin) => {
              const id = pinId(pin);
              const item = catalog.get(id);
              const name = item?.domain?.name ?? pin.moduleId;
              return (
                <button
                  key={id}
                  type="button"
                  className="btn-sm"
                  aria-label={'从画布移除 ' + name}
                  onClick={() => setPins((prev) => prev.filter((p) => pinId(p) !== id))}
                  title={`移除 ${pin.projectId} / ${name}`}
                >
                  {pin.projectId}/{name} ×
                </button>
              );
            })}
          </div>
        }
      />
    )}
    {!!pins.length && <div className="wb-links">
      {!edges.length && <span>当前模块间没有可验证的调用或接口匹配。</span>}
      {edges.map((e, i) => <div className="wb-pair" key={i}>
        <button onClick={() => open(e.from, e.from.chains.find(fc => fc.id === e.source))}>
          {e.from.projectId} / {e.from.domain?.name ?? e.from.domain?.id}</button>
        <code>{e.ambiguous ? '候选 · ' : ''}{e.label} →</code>
        <button onClick={() => open(e.to, e.to.chains.find(fc => fc.id === e.target))}>
          {e.to.projectId} / {e.to.domain?.name ?? e.to.domain?.id}</button>
      </div>)}
    </div>}
  </section>;
}

export function ModuleReview({ items, index, open, apply, discard }: Props & {
  apply: () => Promise<void>; discard: () => Promise<void>;
}) {
  const drafts = index?.proposals ?? [];
  const changes = index?.changes ?? [];
  const [busy, setBusy] = useState(false);
  const targets = new Map<string, [ProjectModule, FunctionalChain]>();
  const names = new Map(index?.domains.map(d => [d.id, d.name ?? d.id]));
  for (const item of items) for (const fc of item.chains) {
    const primary = index?.decisions?.[fc.id]?.moduleId;
    if (!targets.has(fc.id) || primary === item.domain?.id) targets.set(fc.id, [item, fc]);
  }
  const [filter, setFilter] = useState<{ projectId: string; reason: string }>();
  const pending = [...targets.values()].filter(([item]) => !item.domain);
  const unresolved = pending.filter(([item, fc]) => !filter || (
    item.projectId === filter.projectId && index?.decisions?.[fc.id]?.reason === filter.reason
  ));
  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    try { await action(); } finally { setBusy(false); }
  };
  return <section className="wb-review">
    {!!index?.quality?.length && <>
      <h3>工程归属概览</h3>
      <div className="wb-quality">
        {index.quality.map(q => {
          const coverage = q.total ? (q.total - q.unassigned) / q.total * 100 : 0;
          return <section key={q.projectId} aria-label={q.projectId + ' 归属统计'}>
            <div><strong>{q.projectId}</strong><span>覆盖 {coverage.toFixed(1)}%</span></div>
            <progress aria-label="主归属覆盖率" value={coverage} max={100} />
            <p>{q.moduleCount} 个模块 · {q.total} 条功能</p>
            <p>自动 {q.automatic}　已确认 {q.confirmed}　未归类 {q.unassigned}</p>
            {q.reasons.map(({ reason, count }) => {
              const active = filter?.projectId === q.projectId && filter.reason === reason;
              return <button key={reason} aria-pressed={active} onClick={() =>
                setFilter(active ? undefined : { projectId: q.projectId, reason })}>
                {reason} · {count}</button>;
            })}
          </section>;
        })}
      </div>
    </>}
    <h3>规划提案 · {drafts.length}</h3>
    {!!drafts.length && <>
      {drafts.map(d => <details key={d.id} open>
        <summary>{d.projectId} / {d.name ?? d.id} · {d.rationale ?? '待应用'}</summary>
        {d.summary && <p>{d.summary}</p>}
        {d.chainIds?.map(ref => <p key={ref.chainId}>
          {ref.group && <strong>{ref.group} / </strong>}{ref.name && <strong>{ref.name} · </strong>}
          {ref.belong === 'secondary' ? '引用' : '主归属'} · {targets.get(ref.chainId)?.[1].label ?? ref.chainId}
          {' · '}{names.get(index?.decisions?.[ref.chainId]?.moduleId ?? '') ?? '未归类'}
          {index?.decisions?.[ref.chainId]?.moduleId === d.id ? '（确认归属）' : ' → ' + (d.name ?? d.id)}</p>)}
        {!d.chainIds?.length && <p>{d.members.map(m => m.file).join('、') || '空模块'}</p>}
      </details>)}
      <button className="btn sm" disabled={busy} onClick={() => run(apply)}>应用本批提案</button>
      <button className="btn sm" disabled={busy} onClick={() => run(discard)}>放弃本批提案</button>
    </>}
    <h3>未归类 · {unresolved.length}</h3>
    {filter && <button className="btn sm" onClick={() => setFilter(undefined)}>清除筛选 · {filter.projectId} / {filter.reason} ×</button>}
    {unresolved.map(([item, fc]) => <button key={fc.id} className="wb-review-row"
      onClick={() => open(item, fc)}>{item.projectId}　{fc.label} · {index?.decisions?.[fc.id]?.reason ?? '待补充证据'}</button>)}
    <h3>重扫与归属变化 · {changes.length}</h3>
    {changes.map((c, i) => {
      const target = targets.get(c.chainId);
      return <button className="wb-review-row" key={i} disabled={!target}
        onClick={() => target && open(...target)}>{c.projectId}　{target?.[1].label ?? c.chainId} · {c.detail}</button>;
    })}
    {!drafts.length && !changes.length && !pending.length && <p>暂无待处理项。</p>}
  </section>;
}
