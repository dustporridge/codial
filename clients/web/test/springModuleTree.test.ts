import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { ProjectBranch } from '@/features/workbench/ProjectTreeSidebar';
import type { ProjectModule } from '@/domain/projectModules';

const item: ProjectModule = {
  projectId: 'mall', key: 'orders',
  domain: {
    id: 'orders', name: '订单管理', members: [], status: 'confirmed',
    chainIds: [{ chainId: 'fc:cancel', name: '取消订单', belong: 'primary' }],
  },
  chains: [{
    id: 'fc:cancel', projectId: 'mall', stack: 'java', label: 'OrderService.cancel',
    anchorKind: 'function', anchorUnitId: 'OrderService', anchorFile: 'OrderService.java',
    entries: [], foundations: [], supportUnits: [], tables: [], sourceChainIds: [], dataUnits: [],
  }],
};

function tree(expanded: boolean, feature?: string) {
  return renderToStaticMarkup(createElement(ProjectBranch, {
    project: { id: 'mall', name: 'Mall', stacks: ['java'], unitCount: 1,
      tree: { projectId: 'mall', categories: [] } },
    modules: [item], open: new Set(['mall', 'mall:modules', ...(expanded ? [item.key] : [])]),
    activeModuleKey: item.key, activeFeatureId: feature, selected: feature ?? null, revealed: null,
    overviewActive: false, toggle() {}, onModule() {}, onOverview() {}, onSelect() {},
  }));
}

it('keeps module expansion independent from the selected feature', () => {
  expect(tree(false, 'fc:cancel')).not.toContain('取消订单');
  expect(tree(true)).toContain('cb-group-head selected');
  expect(tree(true)).not.toContain('aria-current="true"');
  const focused = tree(true, 'fc:cancel');
  expect(focused).toContain('取消订单');
  expect(focused).toContain('aria-current="true"');
  expect(focused).not.toContain('cb-group-head selected');
});
