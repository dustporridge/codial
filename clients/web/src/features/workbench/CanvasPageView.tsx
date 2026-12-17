import { useMemo } from 'react';
import type React from 'react';
import type { DomainIndex, Entry, FunctionalChain } from '@/api/types';
import { buildCatalog, pageKey, type Page } from '@/domain/moduleCatalog';
import type { ProjectModule } from '@/domain/projectModules';
import { ModuleBoard, ModuleReview } from '@/features/explorer/ModuleBoard';
import { ModuleExplorer, type BrowseState } from '@/features/explorer/ModuleExplorer';
import { RelationPanel } from '@/features/canvas/RelationPanel';

export interface ProjectInfo {
  id: string;
  name: string;
}

interface CanvasPageViewProps {
  tabId: string;
  page: Page;
  workspaceRoot?: string;
  projects: ProjectInfo[];
  modules: Map<string, ProjectModule[]>;
  items: ProjectModule[];
  entries: Map<string, Entry>;
  domains: DomainIndex | null;
  loaded: boolean;
  chainError: string;
  pinOnOpen?: ProjectModule;
  getMemory: (cacheKey: string) => BrowseState;
  onOpenModule: (item: ProjectModule, fc?: FunctionalChain) => void;
  onProjectHome: (projectId: string) => void;
  onSelectNode: (id: string | null) => void;
  onRevealInTree: (nodeId: string) => void;
  onApplyDomains: () => Promise<void>;
  onDiscardDomains: () => Promise<void>;
}

/** 计算画布 Tab 显示标题。 */
export function resolveCanvasTabTitle(
  page: Page,
  projects: ProjectInfo[],
  modules: Map<string, ProjectModule[]>,
  entries: Map<string, Entry>,
  domains: DomainIndex | null,
): string {
  if (page.kind === 'board') return '跨工程画布';
  if (page.kind === 'review') return '复核';
  const project = projects.find((p) => p.id === page.projectId) ?? projects[0];
  if (!project) return '画布';
  if (page.kind === 'overview') return `${project.name} · 概览`;
  if (page.label) return page.label;
  if (page.moduleKey) {
    const catalog = buildCatalog(modules.get(project.id) ?? [], entries, domains);
    const mod = catalog.byKey.get(page.moduleKey);
    if (mod) return mod.title;
  }
  return project.name;
}

/**
 * 单个画布 Tab 的纯内容渲染器（无面包屑，支持多画布分屏独立渲染与独立视图记忆）。
 */
export function CanvasPageView({
  tabId,
  page,
  workspaceRoot,
  projects,
  modules,
  items,
  entries,
  domains,
  loaded,
  chainError,
  pinOnOpen,
  getMemory,
  onOpenModule,
  onProjectHome,
  onSelectNode,
  onRevealInTree,
  onApplyDomains,
  onDiscardDomains,
}: CanvasPageViewProps): React.ReactElement {
  const project = projects.find((p) => p.id === page.projectId) ?? projects[0];
  const projectId = project?.id ?? '';
  const resolvedPage: Page =
    page.kind === 'board' || page.kind === 'review' || page.projectId === projectId
      ? page
      : { kind: 'overview', projectId };
  const identity = pageKey(resolvedPage);


  const catalog = useMemo(
    () => buildCatalog(modules.get(projectId) ?? [], entries, domains),
    [modules, entries, projectId, domains],
  );
  const detail = resolvedPage.moduleKey ? catalog.byKey.get(resolvedPage.moduleKey) : undefined;
  const activeModule = detail?.item.domain;
  const methodModule = activeModule && detail?.item.chains.length &&
    detail.item.chains.every(fc => fc.stack === 'java' && fc.methodIds?.length)
    ? activeModule.id : undefined;
  const canvasKey = methodModule ? `module:${methodModule}` : identity;
  const memory = getMemory(`${tabId}::${canvasKey}`);
  const selected = resolvedPage.center ?? null;
  const selectedFeature = detail?.features.find((f) => f.chain.id === selected);
  const decision = selected ? domains?.decisions?.[selected] : undefined;

  if (chainError) {
    return <div className="error-bar">功能链路加载失败　{chainError}</div>;
  }
  if (resolvedPage.kind === 'board' && workspaceRoot) {
    return (
      <ModuleBoard
        workspace={workspaceRoot}
        key={`${tabId}:${workspaceRoot}`}
        items={items}
        index={domains}
        open={onOpenModule}
        start={pinOnOpen}
      />
    );
  }
  if (resolvedPage.kind === 'review') {
    return (
      <ModuleReview
        key={`${tabId}:${workspaceRoot ?? ''}`}
        items={items}
        index={domains}
        open={onOpenModule}
        apply={onApplyDomains}
        discard={onDiscardDomains}
      />
    );
  }
  if (!loaded && resolvedPage.kind !== 'code') {
    return <div className="empty">正在加载工程功能…</div>;
  }
  if (
    (resolvedPage.moduleKey && !detail) ||
    (resolvedPage.kind === 'chain' && !selectedFeature)
  ) {
    return (
      <div className="empty">
        该归属已变更。
        <button className="btn" onClick={() => onProjectHome(projectId)}>
          返回业务模块
        </button>
      </div>
    );
  }
  if (resolvedPage.kind === 'overview' || (resolvedPage.kind === 'module' && !methodModule)) {
    return (
      <div className="cb-main-canvas">
        <ModuleExplorer
          key={`${tabId}:${identity}`}
          project={project?.name ?? ''}
          catalog={catalog}
          current={detail}
          memory={memory}
          go={onOpenModule}
          onSelectNode={onSelectNode}
        />
      </div>
    );
  }
  return (
    <div className="cb-main-canvas">
      {resolvedPage.kind === 'chain' && decision && (
        <div className="wb-evidence">
          <strong>
            {activeModule?.status === 'automatic'
              ? '自动归纳'
              : activeModule
                ? '已确认'
                : '未归类'}
          </strong>
          {decision.reason} {decision.evidence.join('　')}
        </div>
      )}
      <RelationPanel
        key={`${tabId}:${canvasKey}`}
        centerId={methodModule ? canvasKey : selected}
        focusedFeatureId={methodModule ? selected : null}
        centerLabel={resolvedPage.label}
        memory={memory}
        onSelectNode={onSelectNode}
        onRevealInTree={onRevealInTree}
      />
    </div>
  );
}
