import { useMemo } from 'react';
import type { FunctionalChain } from '@/api/types';
import { RelationCanvas } from '@/features/canvas/RelationCanvas';
import {
  condenseFunctionalChain,
  type UnifiedModuleNode,
  type UnifiedRawEdge,
} from '@/features/canvas/layout/unifiedCanvasLayout';
import type { CatalogItem, ProjectCatalog, ViewOptions, Viewport } from '@/domain/moduleCatalog';
import type { ProjectModule } from '@/domain/projectModules';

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

export function ModuleExplorer({ catalog, current, go, memory, onSelectNode }: {
  catalog: ProjectCatalog;
  project?: string;
  current?: CatalogItem;
  go: OpenItem;
  memory: BrowseState;
  onSelectNode?: (id: string | null) => void;
}) {
  const deps = useMemo(
    () => (current ? [...current.dependencies].flatMap((k) => catalog.byKey.get(k) ?? []) : []),
    [current, catalog.byKey],
  );

  const { unifiedModules, unifiedEdges, initialExpandedIds } = useMemo(() => {
    const baseItems: CatalogItem[] = current
      ? [current, ...deps]
      : catalog.items.filter((m) => m.item.domain);
    const seenKeys = new Set<string>();
    const dedupItems = baseItems.filter((m) => {
      if (seenKeys.has(m.item.key)) return false;
      seenKeys.add(m.item.key);
      return true;
    });
    const uMods: UnifiedModuleNode[] = dedupItems.map((m) => ({
      id: m.item.key,
      key: m.item.key,
      title: m.title,
      projectId: m.item.projectId,
      status: m.item.domain?.status,
      chains: m.item.chains.map((fc) => condenseFunctionalChain(fc, m.item.key)),
    }));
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
  }, [current, deps, catalog.items, catalog.connections]);

  if (!unifiedModules.length) {
    return <div className="empty">暂无业务模块，请检查工程或重新扫描。</div>;
  }

  return (
    <div className="rp-panel">
      <RelationCanvas
        memory={memory}
        nodes={[]}
        edges={[]}
        direction="horizontal"
        onDirectionChange={() => {}}
        onHighlight={onSelectNode}
        unifiedModules={{
          modules: unifiedModules,
          edges: unifiedEdges,
          initialExpandedIds,
          onOpenModule: (modKey) => {
            const found = catalog.byKey.get(modKey);
            if (found) go(found.item);
          },
          onOpenChain: (fc) => {
            const owner =
              catalog.items.find((m) => m.item.key === current?.item.key) ??
              catalog.items.find((m) => m.item.chains.some((c) => c.id === fc.id));
            if (owner) go(owner.item, fc);
          },
        }}
      />
    </div>
  );
}
