import '@/styles/workbench.css';
import '@/styles/moduleExplorer.css';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type React from 'react';
import { api } from '@/api/client';
import type { FunctionalChain } from '@/api/types';
import { projectModules, type ProjectModule } from '@/domain/projectModules';
import { useAppActions, useAppState } from '@/state/context';
import {
  buildProjectTrees,
  cssEscape,
  pickTreeTarget,
  ProjectBranch,
} from '@/features/workbench/ProjectTreeSidebar';

export { pickTreeTarget };
import { ModuleBoard, ModuleReview } from '@/features/explorer/ModuleBoard';
import { ModuleExplorer, type BrowseState } from '@/features/explorer/ModuleExplorer';
import { buildCatalog, pageKey, type Page } from '@/domain/moduleCatalog';
import { RelationPanel } from '@/features/canvas/RelationPanel';
import { UnitDetailPanel } from '@/features/inspector/UnitDetailPanel';
import { KnowledgeBindingSection, type BindingTargetKind } from '@/features/inspector/KnowledgeBindingSection';
import { WorkspacePicker } from '@/features/workbench/WorkspacePicker';
import { AddResourceModal } from '@/features/modals/AddResourceModal';
import { type TreeItem } from '@/domain/projectTree';

type RightTab = 'tree' | 'agent' | 'md';
type AgentScope = 'workspace' | 'project' | 'module';

/** 工程分析使用单个主视图。历史只保留定位信息，数据始终取自当前扫描。 */
export function CombinedView(): React.ReactElement {
  const state = useAppState();
  const actions = useAppActions();

  const [history, setHistory] = useState<Page[]>([]);
  const cache = useRef(new Map<string, BrowseState>());
  const [pinOnOpen, setPinOnOpen] = useState<ProjectModule>();
  const [open, setOpen] = useState<Set<string>>(() => new Set());
  /** ★ 「添加工程 / 数据库」弹窗是否打开 */
  const [addResourceOpen, setAddResourceOpen] = useState(false);
  /** ★ 右侧统一功能栏（工程目录 / Agent / MD）是否展开，默认展开工程目录 */
  const [rightOpen, setRightOpen] = useState(true);
  const [rightTab, setRightTab] = useState<RightTab>('tree');
  const [rightWidth, setRightWidth] = useState(340);
  /** ★ Agent 作用域胶囊：全工作区 / 当前工程 / 当前模块 */
  const [agentScope, setAgentScope] = useState<AgentScope>('workspace');
  /** ★ 画布下方可折叠终端槽位（默认收起） */
  const [terminalOpen, setTerminalOpen] = useState(false);
  const [terminalHeight, setTerminalHeight] = useState(220);
  /** ★ 展开详情的单元 id —— 点画布节点时在工程目录 Tab 内临时切入详情视图 */
  const [detailUnitId, setDetailUnitId] = useState<string | null>(null);
  const [detailModuleKey, setDetailModuleKey] = useState<string | null>(null);
  const [detailChainId, setDetailChainId] = useState<string | null>(null);
  /** ★ 详情面板的 DOM 引用 —— 展开后要滚到它那里 */
  const detailRef = useRef<HTMLDivElement | null>(null);
  /** ★ 被双击定位到的树节点 id —— 用于高亮 + 滚动 */
  const [revealed, setRevealed] = useState<string | null>(null);

  const startResizeRight = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      e.preventDefault();
      const startX = e.clientX;
      const startW = rightWidth;
      const onMove = (ev: PointerEvent) => {
        const next = Math.min(640, Math.max(260, startW + (startX - ev.clientX)));
        setRightWidth(next);
      };
      const onUp = () => {
        window.removeEventListener('pointermove', onMove);
        window.removeEventListener('pointerup', onUp);
      };
      window.addEventListener('pointermove', onMove);
      window.addEventListener('pointerup', onUp);
    },
    [rightWidth],
  );

  const startResizeTerminal = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      e.preventDefault();
      const startY = e.clientY;
      const startH = terminalHeight;
      const onMove = (ev: PointerEvent) => {
        const next = Math.min(520, Math.max(120, startH + (startY - ev.clientY)));
        setTerminalHeight(next);
      };
      const onUp = () => {
        window.removeEventListener('pointermove', onMove);
        window.removeEventListener('pointerup', onUp);
      };
      window.addEventListener('pointermove', onMove);
      window.addEventListener('pointerup', onUp);
    },
    [terminalHeight],
  );

  const toggle = (id: string) => {
    setOpen((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  // ── 业务模块与功能链路映射（以功能层方法为核心锚点归纳）──
  const [functionalChains, setFunctionalChains] = useState<FunctionalChain[]>([]);
  const [chainError, setChainError] = useState('');
  const [loaded, setLoaded] = useState(false);

  useEffect(() => {
    let cancelled = false;
    api
      .functionalChains()
      .then((list) => {
        if (!cancelled) { setFunctionalChains(list); setChainError(''); setLoaded(true); }
      })
      .catch((err: Error) => {
        if (!cancelled) { setChainError(err.message); setLoaded(true); }
      });
    return () => {
      cancelled = true;
    };
  }, [state.units, state.chains, state.domains]);

  const allModules = useMemo(
    () => state.domains?.domains ?? [],
    [state.domains],
  );

  const projects = useMemo(() => buildProjectTrees(state),
    [state.units, state.entries, state.tables, state.links, state.projects, state.status]);
  const modules = useMemo(() => projectModules(
    projects.map(p => p.id), allModules, functionalChains, state.units ?? [],
  ), [projects, allModules, functionalChains, state.units]);
  const items = useMemo(() => [...modules.values()].flat(), [modules]);
  const entries = useMemo(() => new Map(state.entries?.map(e => [e.id, e])), [state.entries]);
  const unitIds = useMemo(() => new Set(state.units?.map(u => u.id)), [state.units]);
  const first = projects.find(p => modules.get(p.id)?.some(m => m.domain)) ?? projects[0];
  const last = history.at(-1);
  const project = projects.find(p => p.id === last?.projectId) ?? first;
  const projectId = project?.id ?? '';
  const overview: Page = { kind: 'overview', projectId };
  const page = last?.projectId === projectId ? last : overview;
  const identity = pageKey(page);
  const memory = useMemo(() => {
    const saved = cache.current.get(identity) ?? {};
    if (cache.current.size > 80) cache.current.delete(cache.current.keys().next().value!);
    cache.current.set(identity, saved);
    return saved;
  }, [identity]);
  const catalog = useMemo(() => buildCatalog(modules.get(projectId) ?? [], entries, state.domains),
    [modules, entries, projectId, state.domains]);
  const mode = page.kind === 'review' || page.kind === 'board' ? page.kind : 'project';
  const activeModuleKey = page.moduleKey ?? null;
  const highlightedChainId = page.kind === 'chain' ? page.center ?? null : null;
  const detail = page.moduleKey ? catalog.byKey.get(page.moduleKey) : undefined;
  const activeModule = detail?.item.domain;
  const selected = page.center ?? null;
  const selectedFeature = detail?.features.find(f => f.chain.id === selected);
  const decision = selected ? state.domains?.decisions?.[selected] : undefined;
  const initialized = useRef(false);
  useEffect(() => {
    if (loaded && projectId && !initialized.current) {
      initialized.current = true;
      setOpen(prev => new Set([...prev, projectId, projectId + ':modules']));
    }
  }, [loaded, projectId]);

  function clearSelection() {
    setDetailUnitId(null);
    setDetailModuleKey(null);
    setDetailChainId(null);
    setRevealed(null);
    setPinOnOpen(undefined);
  }
  function navigate(next: Page, ancestor = false) {
    if (pageKey(next) === identity) return;
    clearSelection();
    const previous = history.length && last === page ? history : [page];
    const pos = ancestor ? previous.map(pageKey).lastIndexOf(pageKey(next)) : -1;
    setHistory(pos >= 0 ? previous.slice(0, pos + 1) : [...previous.slice(-49), next]);
  }
  function back() {
    if (history.length < 2) return;
    clearSelection();
    setHistory(history.slice(0, -1));
  }
  function projectHome(id: string) {
    setOpen(prev => new Set([...prev, id, id + ':modules']));
    navigate({ kind: 'overview', projectId: id }, true);
  }
  function openModule(item: ProjectModule, fc?: FunctionalChain) {
    setOpen(prev => new Set([...prev, item.projectId, item.projectId + ':modules', item.key]));
    navigate({ projectId: item.projectId, moduleKey: item.key, kind: fc ? 'chain' : 'module',
      center: fc?.id, label: fc?.label });
    if (item.domain) actions.selectDomain(item.domain.id);
  }
  function showNode(id: string | null) {
    if (!id) {
      setDetailUnitId(null);
      setDetailModuleKey(null);
      setDetailChainId(null);
      return;
    }
    if (catalog.byKey.has(id)) {
      setDetailModuleKey(id);
      setDetailChainId(null);
      setDetailUnitId(null);
      setRightOpen(true);
      setRightTab('tree');
      return;
    }
    if (functionalChains.some((fc) => fc.id === id)) {
      setDetailChainId(id);
      setDetailModuleKey(null);
      setDetailUnitId(null);
      setRightOpen(true);
      setRightTab('tree');
      return;
    }
    const unit = id.startsWith('entry:') ? entries.get(id.slice(6))?.ownerUnitId : id.split('#')[0];
    if (!unit || !unitIds.has(unit)) return;
    setDetailUnitId(unit);
    setDetailModuleKey(null);
    setDetailChainId(null);
    setRightOpen(true);
    setRightTab('tree');
  }
  function selectNode(id: string, item: TreeItem) {
    const picked = pickTreeTarget(item);
    navigate({ kind: 'code', projectId: id, center: picked.centerId, label: picked.label });
  }

  const activeDocTarget = useMemo((): {
    kind: BindingTargetKind;
    id: string;
    label: string;
  } | null => {
    if (detailUnitId) {
      return {
        kind: 'unit',
        id: detailUnitId,
        label: detailUnitId.split(':').pop() ?? detailUnitId,
      };
    }
    if (detailChainId) {
      const fc = functionalChains.find((c) => c.id === detailChainId);
      return {
        kind: 'chain',
        id: detailChainId,
        label: fc?.label ?? detailChainId,
      };
    }
    if (detailModuleKey) {
      const modItem = catalog.byKey.get(detailModuleKey);
      const dom = modItem?.item.domain;
      return {
        kind: 'module',
        id: dom?.id ?? detailModuleKey,
        label: modItem?.title ?? detailModuleKey,
      };
    }
    if (highlightedChainId) {
      const fc = functionalChains.find((c) => c.id === highlightedChainId);
      return {
        kind: 'chain',
        id: highlightedChainId,
        label: fc?.label ?? highlightedChainId,
      };
    }
    if (activeModule) {
      return {
        kind: 'module',
        id: activeModule.id,
        label: activeModule.name ?? activeModule.id,
      };
    }
    if (
      selected &&
      !selected.startsWith('entry:') &&
      !selected.startsWith('table:') &&
      !selected.startsWith('module:')
    ) {
      const isMethod = selected.includes('#');
      return {
        kind: isMethod ? 'method' : 'unit',
        id: selected,
        label: selected.split(':').pop() ?? selected,
      };
    }
    return null;
  }, [detailUnitId, highlightedChainId, functionalChains, activeModule, selected]);

  /**
   * ★★★ 双击画布节点 / 方法 —— **在左边的树里展开并定位**。
   *
   *   不切换画布中心 —— 用户说的是「我要去看这个对象的原始出处」，
   *   不是「以它为中心重画关系」。两件事混在一起会让人失去方向感。
   *
   *   做的事：
   *     ① 展开工程 → 分类 → 分组 三层，让目标节点可见
   *     ② 高亮该节点
   *     ③ 滚动到它
   *
   *   ★★★ v11：支持**方法级**定位
   *
   *   双击画布上的方法行时，传进来的是 `<unitId>#<methodName>`。
   *   树里这个 id 对应两种东西：
   *     · 功能层/基础层的**方法项** —— id 正好是 `<unitId>#<methodName>`
   *     · 入口层的**接口项** —— id 是 `entry:<id>`，但它有 `handler`
   *       （哪个方法实现的）和 `ownerUnitId`（哪个类实现的）
   *
   *   ★ 所以要**两种方式都试**：
   *     ① 直接按 id 找（方法项）
   *     ② 按「单元 + 方法名」反查（入口项）
   */
  const revealInTree = useCallback(
    (nodeId: string) => {
      setRightOpen(true);
      setRightTab('tree');
      setDetailUnitId(null);
      setDetailModuleKey(null);
      setDetailChainId(null);
      // ★★★ v11/v17：方法 id —— `<unitId>#<methodName>@<arity>`
      //
      //   ★ arity 必须在拆名字时剥掉 —— 否则 methodName 会变成
      //     `login@1`，和树里的 `handler`（只有方法名）对不上。
      const hash = nodeId.indexOf('#');
      const methodUnitId = hash > 0 ? nodeId.slice(0, hash) : null;
      const methodName = hash > 0 ? stripArity(nodeId.slice(hash + 1)) : null;

      // ★ 找到这个节点在哪个工程、哪个分类、哪个分组里
      for (const p of projects) {
        for (const cat of p.tree.categories) {
          for (const g of cat.groups) {
            // ★★★ v11：两种匹配方式
            //   ① 精确 id 匹配（方法项 / 单元项 / 入口项）
            //   ② 「同单元 + 同方法名」—— 入口项用它反查
            const hit = g.items.find(it => it.id === nodeId) ?? g.items.find((it) => {
              if (it.kind === 'method' && stripArity(it.id) === stripArity(nodeId)) return true;
              if (!methodUnitId || !methodName) return false;
              if (it.kind !== 'entry') return false;
              return it.ownerUnitId === methodUnitId && it.handler === methodName;
            });
            if (!hit) continue;

            const projectId = p.tree.projectId;
            const catId = `${projectId}:cat:${cat.category}`;
            const groupId = g.id;

            // ① 展开工程 → 基础分类 → 分类 → 分组
            setOpen((prev) => {
              const next = new Set(prev);
              next.add(projectId);
              next.add(`${projectId}:base`);
              next.add(catId);
              next.add(groupId);
              return next;
            });

            // ② 高亮 —— 用**实际找到的**那个 id
            //   （入口反查时，找到的是 `entry:<id>`，不是 `<unitId>#<method>`）
            setRevealed(hit.id);

            // ③ 滚动到它 —— 等 DOM 渲染出来再滚
            requestAnimationFrame(() => {
              requestAnimationFrame(() => {
                const el = document.querySelector<HTMLElement>(
                  `[data-node-id="${cssEscape(hit.id)}"]`,
                );
                el?.scrollIntoView({ behavior: 'smooth', block: 'center' });
              });
            });
            return;
          }
        }
      }
      // ★ 没在树里找到 —— 说明它是折叠出来的入口组，
      //   或者这个对象根本不在树里（比如表快照里的表）。
      //   那就只高亮，不做别的。
      setRevealed(nodeId);
    },
    [projects],
  );

/**
 * ★★★ v17：剥掉方法 id 里的 arity 后缀。
 *
 *   `login@1` → `login`
 *
 * ★ 为什么要剥：
 *   树里的入口项只有 `handler`（方法名，没有 arity）。
 *   如果不剥，`methodName` 会变成 `login@1`，跟 handler 对不上 ——
 *   「双击画布方法 → 树里定位」就失效了。
 */
function stripArity(name: string): string {
  const at = name.lastIndexOf('@');
  if (at === -1) return name;
  const tail = name.slice(at + 1);
  // ★ 只在尾巴是纯数字时才剥 —— 方法名本身可能带 `@`
  if (!/^\d+$/.test(tail)) return name;
  return name.slice(0, at);
}

  const removeProject = useCallback(
    async (id: string, name: string): Promise<void> => {
      if (!window.confirm(`移除工程「${name}」？`)) return;
      try {
        await actions.removeProject(id);
      } catch (e) {
        actions.reportError((e as Error).message);
      }
    },
    [actions],
  );

  const removeDatabase = useCallback(
    async (id: string, name: string): Promise<void> => {
      if (!window.confirm(`移除数据库「${name}」？`)) return;
      try {
        await actions.removeDatabase(id);
      } catch (e) {
        actions.reportError((e as Error).message);
      }
    },
    [actions],
  );

  const hasDetail = Boolean(
    detailUnitId ||
      (detailModuleKey && catalog.byKey.get(detailModuleKey)) ||
      (detailChainId && functionalChains.some((c) => c.id === detailChainId)),
  );

  const openRightTab = (tab: RightTab): void => {
    setRightTab(tab);
    setRightOpen(true);
  };

  return (
    <div
      className={`combined ${rightOpen ? 'is-right-open' : 'is-right-collapsed'}`}
      style={
        rightOpen
          ? ({ '--cb-right-w': `${rightWidth}px` } as React.CSSProperties)
          : undefined
      }
    >
      {/* ══════════════════════════════════════════════════════════
          左：主画布 + 下方可折叠终端槽位
          ══════════════════════════════════════════════════════════ */}
      <div className="cb-left-stage">
        <div className="combined-board">
          {projects.length === 0 ? (
            <div className="empty cb-empty-board">
              <p>{state.loading ? '正在加载工作区…' : '当前工作区还没有工程目录'}</p>
              {!state.loading && (
                <button
                  type="button"
                  className="btn primary"
                  onClick={() => setAddResourceOpen(true)}
                >
                  + 添加工程目录
                </button>
              )}
            </div>
          ) : (() => {
            const crumbs = (
              <nav className="mx-crumbs" aria-label="浏览路径">
                <button onClick={back} disabled={history.length < 2} title="返回上一视图">← 返回</button>
                {mode === 'project' ? <>
                  <button onClick={() => projectHome(projectId)}>{project.name}</button>
                  <span>/</span>
                  {page.kind === 'code' ? <b>基础分类</b> :
                    <button onClick={() => projectHome(projectId)}>业务模块</button>}
                  {detail && <><span>/</span><button onClick={() => navigate({
                    kind: 'module', projectId, moduleKey: detail.item.key,
                  }, true)}>{detail.title}</button></>}
                  {page.label && <><span>/</span><b title={page.label}>{selectedFeature?.name ?? page.label}</b></>}
                  {selectedFeature && <button className="mx-locate" onClick={() => {
                    const fc = selectedFeature.chain;
                    const target = fc.anchorMethod ? fc.anchorUnitId + '#' + fc.anchorMethod : fc.anchorUnitId;
                    navigate({ kind: 'code', projectId, center: target, label: fc.label });
                    revealInTree(target);
                  }}>定位基础分类 ↗</button>}
                </> : <b>{mode === 'board' ? '跨工程画布' : '复核'}</b>}
              </nav>
            );
            if (chainError) {
              return <>{crumbs}<div className="error-bar">功能链路加载失败　{chainError}</div></>;
            }
            if (page.kind === 'board' && state.current) {
              return <>{crumbs}<ModuleBoard workspace={state.current.root}
                key={state.current.root} items={items} index={state.domains} open={openModule} start={pinOnOpen} /></>;
            }
            if (page.kind === 'review') {
              return <>{crumbs}<ModuleReview key={state.current?.root} items={items} index={state.domains} open={openModule}
                apply={actions.applyDomains} discard={() => actions.proposeDomains([])} /></>;
            }
            if (!loaded && page.kind !== 'code') {
              return <>{crumbs}<div className="empty">正在加载工程功能…</div></>;
            }
            if ((page.moduleKey && !detail) || (page.kind === 'chain' && !selectedFeature)) {
              return <>{crumbs}<div className="empty">该归属已变更。<button className="btn" onClick={() => projectHome(projectId)}>返回业务模块</button></div></>;
            }
            if (page.kind === 'overview' || page.kind === 'module') {
              return (
                <div className="cb-main-canvas">
                  {crumbs}
                  <ModuleExplorer key={identity} project={project.name} catalog={catalog}
                    current={detail} memory={memory} go={openModule} onSelectNode={showNode} />
                </div>
              );
            }
            return (
              <div className="cb-main-canvas">
                {crumbs}
                {page.kind === 'chain' && decision && <div className="wb-evidence">
                  <strong>{activeModule?.status === 'automatic' ? '自动归纳' : activeModule ? '已确认' : '未归类'}</strong>
                  {decision.reason} {decision.evidence.join('　')}
                </div>}
                <RelationPanel key={identity} centerId={selected} centerLabel={page.label} memory={memory}
                  onSelectNode={showNode} onRevealInTree={revealInTree} />
              </div>
            );
          })()}
        </div>

        {/* ── 画布下方：可折叠终端槽位 ── */}
        <section
          className={`cb-terminal-dock ${terminalOpen ? 'is-open' : ''}`}
          style={terminalOpen ? { height: `${terminalHeight}px` } : undefined}
          aria-label="终端"
        >
          {terminalOpen && (
            <div
              className="cb-terminal-resizer"
              title="拖拽调整终端高度"
              onPointerDown={startResizeTerminal}
            />
          )}
          <div className="cb-terminal-bar">
            <button
              type="button"
              className="cb-terminal-toggle"
              aria-expanded={terminalOpen}
              onClick={() => setTerminalOpen((v) => !v)}
            >
              <span>{terminalOpen ? '▾' : '▸'}</span>
              <span>终端</span>
            </button>
            {terminalOpen && (
              <button
                type="button"
                className="btn-icon sm"
                title="收起终端"
                onClick={() => setTerminalOpen(false)}
              >
                ×
              </button>
            )}
          </div>
          {terminalOpen && (
            <div className="cb-terminal-body">
              <div className="cb-slot-placeholder">
                <span className="cb-slot-badge">终端槽位已就绪</span>
                <p>后续接入本机 Shell / PTY，在此执行构建、扫描、测试等命令。</p>
              </div>
            </div>
          )}
        </section>
      </div>

      {/* ══════════════════════════════════════════════════════════
          右：拖拽分割线 + 统一功能栏（工程目录 / Agent / MD）
          ══════════════════════════════════════════════════════════ */}
      {rightOpen && (
        <div
          className="cb-split-handle"
          title="拖拽调整右侧功能栏宽度"
          onPointerDown={startResizeRight}
        />
      )}

      {!rightOpen ? (
        <aside className="combined-right-rail" aria-label="右侧功能栏（已收起）">
          <button
            type="button"
            className="btn-icon cb-rail-btn"
            title="工程目录"
            onClick={() => openRightTab('tree')}
          >
            ▤
          </button>
          <button
            type="button"
            className="btn-icon cb-rail-btn"
            title="Agent 对话"
            onClick={() => openRightTab('agent')}
          >
            ✦
          </button>
          <button
            type="button"
            className="btn-icon cb-rail-btn"
            title="MD 编辑器"
            onClick={() => openRightTab('md')}
          >
            ✎
          </button>
        </aside>
      ) : (
        <aside className="cb-right-sidebar" aria-label="功能栏">
          <div className="cb-right-tabs" role="tablist" aria-label="功能区切换">
            <button
              type="button"
              role="tab"
              aria-selected={rightTab === 'tree'}
              className={`cb-right-tab ${rightTab === 'tree' ? 'active' : ''}`}
              onClick={() => setRightTab('tree')}
            >
              工程目录
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={rightTab === 'agent'}
              className={`cb-right-tab ${rightTab === 'agent' ? 'active' : ''}`}
              onClick={() => setRightTab('agent')}
            >
              Agent
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={rightTab === 'md'}
              className={`cb-right-tab ${rightTab === 'md' ? 'active' : ''}`}
              onClick={() => setRightTab('md')}
            >
              MD
            </button>
            <button
              type="button"
              className="btn-icon sm cb-right-collapse"
              title="收起右侧功能栏"
              onClick={() => setRightOpen(false)}
            >
              »
            </button>
          </div>

          {/* ── Tab 1: 工程目录（含临时节点详情视图）── */}
          <div
            className="cb-right-pane"
            style={{ display: rightTab === 'tree' ? 'flex' : 'none' }}
          >
            {hasDetail ? (
              <div className="cb-detail-wrap">
                <div className="cb-detail-backbar">
                  <button
                    type="button"
                    className="btn-sm"
                    onClick={() => {
                      setDetailUnitId(null);
                      setDetailModuleKey(null);
                      setDetailChainId(null);
                    }}
                  >
                    ← 返回工程目录
                  </button>
                  {activeDocTarget && (
                    <span className="cb-detail-label" title={activeDocTarget.label}>
                      {activeDocTarget.label}
                    </span>
                  )}
                </div>
                <div className="cb-right-body" ref={detailRef}>
                  {detailUnitId ? (
                    <UnitDetailPanel unitId={detailUnitId} onClose={() => setDetailUnitId(null)} />
                  ) : detailModuleKey && catalog.byKey.get(detailModuleKey) ? (
                    (() => {
                      const modEntry = catalog.byKey.get(detailModuleKey)!;
                      const mod = modEntry.item;
                      const dom = mod.domain;
                      return (
                        <div className="udp-body umc-side-detail">
                          <div className="umc-side-head">
                            <div>
                              <h4>{modEntry.title}</h4>
                              <small>{dom?.status === 'automatic' ? '自动归纳' : '已确认'} · {mod.chains.length} 项功能</small>
                            </div>
                            <button
                              type="button"
                              className="btn-sm"
                              onClick={() => openModule(mod)}
                            >
                              进入模块 ↗
                            </button>
                          </div>
                          {dom?.summary && <p className="umc-side-summary">{dom.summary}</p>}
                          <div className="umc-side-section">
                            <h5>包含的功能链路（{mod.chains.length}）</h5>
                            <div className="umc-side-list">
                              {mod.chains.map((fc) => (
                                <button
                                  key={fc.id}
                                  type="button"
                                  className="umc-side-item"
                                  onClick={() => openModule(mod, fc)}
                                  title={fc.anchorFile}
                                >
                                  <span className="umc-side-item-title">{fc.label}</span>
                                  <span className="umc-side-item-sub">
                                    {fc.entries.length} 入口 · {fc.foundations.length} 出口 · {fc.tables.length} 表
                                  </span>
                                </button>
                              ))}
                            </div>
                          </div>
                        </div>
                      );
                    })()
                  ) : detailChainId && functionalChains.find((c) => c.id === detailChainId) ? (
                    (() => {
                      const fc = functionalChains.find((c) => c.id === detailChainId)!;
                      const ownerMod = items.find((m) => m.chains.some((c) => c.id === fc.id));
                      return (
                        <div className="udp-body umc-side-detail">
                          <div className="umc-side-head">
                            <div>
                              <h4>{fc.label}</h4>
                              <small>{fc.stack} · {fc.anchorFile}</small>
                            </div>
                            {ownerMod && (
                              <button
                                type="button"
                                className="btn-sm"
                                onClick={() => openModule(ownerMod, fc)}
                              >
                                完整链路 ↗
                              </button>
                            )}
                          </div>
                          {fc.entries.length > 0 && (
                            <div className="umc-side-section">
                              <h5>入口层（{fc.entries.length}）</h5>
                              <ul className="umc-side-bullets">
                                {fc.entries.map((e) => (
                                  <li key={e.id}>{e.path ? `${e.method ?? ''} ${e.path}`.trim() : e.label}</li>
                                ))}
                              </ul>
                            </div>
                          )}
                          <div className="umc-side-section">
                            <h5>核心功能</h5>
                            <div className="umc-side-mono">
                              {fc.anchorUnitId.split(/[:./]/).pop()}
                              {fc.anchorMethod ? `.${fc.anchorMethod}()` : ''}
                            </div>
                          </div>
                          {fc.foundations.length > 0 && (
                            <div className="umc-side-section">
                              <h5>出口层（{fc.foundations.length}）</h5>
                              <ul className="umc-side-bullets">
                                {fc.foundations.map((f) => (
                                  <li key={f.unitId}>{f.label}</li>
                                ))}
                              </ul>
                            </div>
                          )}
                          {(fc.supportUnits.length > 0 || fc.dataUnits.length > 0) && (
                            <div className="umc-side-section">
                              <h5>支撑与数据体</h5>
                              <ul className="umc-side-bullets">
                                {fc.supportUnits.map((s) => (
                                  <li key={s.unitId}>[支撑] {s.label}</li>
                                ))}
                                {fc.dataUnits.map((d) => (
                                  <li key={d.unitId}>[数据] {d.label}</li>
                                ))}
                              </ul>
                            </div>
                          )}
                          {fc.tables.length > 0 && (
                            <div className="umc-side-section">
                              <h5>涉及表（{fc.tables.length}）</h5>
                              <ul className="umc-side-bullets">
                                {fc.tables.map((t) => (
                                  <li key={t}>{t}</li>
                                ))}
                              </ul>
                            </div>
                          )}
                        </div>
                      );
                    })()
                  ) : null}
                </div>
              </div>
            ) : (
              <div className="combined-tree">
                <div className="cb-ws-bar">
                  <WorkspacePicker />
                </div>
                <div className="cb-tree-bar">
                  <span className="cb-tree-bar-title">工程目录</span>
                  <div className="cb-tree-bar-actions">
                    <button
                      type="button"
                      className="btn-icon sm"
                      title="添加工程目录或数据库"
                      onClick={() => setAddResourceOpen(true)}
                    >
                      +
                    </button>
                  </div>
                </div>
                {projects.length === 0 ? (
                  <div className="cb-tree-empty">
                    <span>{state.loading ? '正在加载…' : '暂无工程目录'}</span>
                    {!state.loading && (
                      <button
                        type="button"
                        className="btn sm"
                        onClick={() => setAddResourceOpen(true)}
                      >
                        + 添加工程
                      </button>
                    )}
                  </div>
                ) : (
                  projects.map((p) => (
                    <ProjectBranch
                      key={p.tree.projectId}
                      project={p}
                      modules={modules.get(p.id) ?? []}
                      activeModuleKey={activeModuleKey}
                      onModule={openModule}
                      onOverview={projectHome}
                      overviewActive={page.kind === 'overview' && projectId === p.id}
                      open={open}
                      toggle={toggle}
                      selected={selected}
                      revealed={revealed}
                      onSelect={item => selectNode(p.id, item)}
                      onRemove={(id, name) => void removeProject(id, name)}
                    />
                  ))
                )}
                {state.databases.length > 0 && (
                  <section className="cb-db-section">
                    <div className="cb-db-head">
                      <span>数据库</span>
                      <span className="cb-branch-count">{state.databases.length}</span>
                    </div>
                    <ul className="cb-db-list">
                      {state.databases.map((db) => (
                        <li
                          key={db.id}
                          className="cb-db-item"
                          title={`${db.driver ?? ''}${db.endpoint ? ` · ${db.endpoint}` : ''}`}
                        >
                          <span className="cb-db-icon" aria-hidden="true">⛁</span>
                          <span className="cb-db-name">{db.name ?? db.id}</span>
                          <button
                            type="button"
                            className="btn-icon sm cb-db-act"
                            title="生成 tbls 快照"
                            onClick={() => void actions.snapshotDatabase(db.id)}
                          >
                            ⟳
                          </button>
                          <button
                            type="button"
                            className="btn-icon sm cb-db-act"
                            title={`移除数据库「${db.name ?? db.id}」`}
                            onClick={() => void removeDatabase(db.id, db.name ?? db.id)}
                          >
                            ×
                          </button>
                        </li>
                      ))}
                    </ul>
                  </section>
                )}
              </div>
            )}
          </div>

          {/* ── Tab 2: Agent 对话区（三颗粒度作用域）── */}
          <div
            className="cb-right-pane"
            style={{ display: rightTab === 'agent' ? 'flex' : 'none' }}
          >
            <div className="cb-agent-scope-bar">
              <button
                type="button"
                className={`cb-scope-pill ${agentScope === 'workspace' ? 'active' : ''}`}
                onClick={() => setAgentScope('workspace')}
              >
                全工作区
              </button>
              <button
                type="button"
                className={`cb-scope-pill ${agentScope === 'project' ? 'active' : ''}`}
                disabled={!project}
                onClick={() => setAgentScope('project')}
              >
                {project ? `工程 · ${project.name}` : '单工程'}
              </button>
              <button
                type="button"
                className={`cb-scope-pill ${agentScope === 'module' ? 'active' : ''}`}
                disabled={!detail}
                onClick={() => setAgentScope('module')}
              >
                {detail ? `模块 · ${detail.title}` : '单模块'}
              </button>
            </div>
            <div className="cb-right-body">
              <div className="cb-slot-placeholder">
                <span className="cb-slot-badge">Agent (ACP) 对话槽位</span>
                <p>
                  当前作用域：
                  <strong>
                    {agentScope === 'workspace'
                      ? '全工作区（跨工程关联编排）'
                      : agentScope === 'project'
                        ? `单工程 · ${project?.name ?? '未选择'}（分类整理与模块优化）`
                        : `单模块 · ${detail?.title ?? '未选择'}（文档与代码创作）`}
                  </strong>
                </p>
                <p className="cb-slot-sub">后续接入全局 ACP Agent 配置后，将自动注入当前工作区 MCP 工具并在此流式对话。</p>
              </div>
            </div>
          </div>

          {/* ── Tab 3: MD 编辑与知识绑定区 ── */}
          <div
            className="cb-right-pane"
            style={{ display: rightTab === 'md' ? 'flex' : 'none' }}
          >
            <div className="cb-right-body">
              {activeDocTarget ? (
                <div className="udp-body">
                  <KnowledgeBindingSection
                    targetKind={activeDocTarget.kind}
                    targetId={activeDocTarget.id}
                  />
                </div>
              ) : (
                <div className="cb-slot-placeholder">
                  <span className="cb-slot-badge">Markdown 编辑区</span>
                  <p>在工程目录或画布中选中业务模块、功能链路或代码单元后，可在此查看与编辑关联文档和 Skill。</p>
                </div>
              )}
            </div>
          </div>
        </aside>
      )}
      {addResourceOpen && (
        <AddResourceModal onClose={() => setAddResourceOpen(false)} />
      )}
    </div>
  );
}

