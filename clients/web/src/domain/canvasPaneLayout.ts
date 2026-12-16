import type { Page } from '@/domain/moduleCatalog';

export type CanvasSplitDirection = 'horizontal' | 'vertical';
export type CanvasDropPlacement = 'center' | 'left' | 'right' | 'top' | 'bottom';

export interface CanvasTab {
  id: string;
  page: Page;
}

export interface CanvasLeafPane {
  kind: 'leaf';
  id: string;
  tabIds: string[];
  activeTabId: string;
}

export interface CanvasSplitPane {
  kind: 'split';
  id: string;
  direction: CanvasSplitDirection;
  ratio: number;
  first: CanvasPaneNode;
  second: CanvasPaneNode;
}

export type CanvasPaneNode = CanvasLeafPane | CanvasSplitPane;

export interface CanvasWorkspace {
  root: CanvasPaneNode;
  tabs: Record<string, CanvasTab>;
  /** 当前焦点分栏 ID：目录点击仅更新该分栏内当前激活的画布 Tab。 */
  activePaneId: string;
}

let seq = 1;
function nextId(prefix: string): string {
  seq += 1;
  return `${prefix}-${Date.now().toString(36)}-${seq}`;
}

export function clampCanvasRatio(r: number): number {
  return Math.min(0.8, Math.max(0.2, r));
}

export function createCanvasWorkspace(initialPage: Page): CanvasWorkspace {
  const tabId = 'canvas-tab-1';
  const paneId = 'canvas-pane-1';
  return {
    root: {
      kind: 'leaf',
      id: paneId,
      tabIds: [tabId],
      activeTabId: tabId,
    },
    tabs: {
      [tabId]: { id: tabId, page: initialPage },
    },
    activePaneId: paneId,
  };
}

export function listCanvasLeaves(node: CanvasPaneNode): CanvasLeafPane[] {
  if (node.kind === 'leaf') return [node];
  return [...listCanvasLeaves(node.first), ...listCanvasLeaves(node.second)];
}

export function countCanvasTabs(ws: CanvasWorkspace): number {
  return Object.keys(ws.tabs).length;
}

export function getActiveCanvasLeaf(ws: CanvasWorkspace): CanvasLeafPane {
  const leaves = listCanvasLeaves(ws.root);
  return leaves.find((l) => l.id === ws.activePaneId) ?? leaves[0];
}

export function getActiveCanvasTab(ws: CanvasWorkspace): CanvasTab | undefined {
  const leaf = getActiveCanvasLeaf(ws);
  return ws.tabs[leaf.activeTabId];
}

/** 目录点击时原地更新当前焦点分栏的激活画布，绝不自动新建 Tab。 */
export function updateActiveCanvasPage(ws: CanvasWorkspace, nextPage: Page): CanvasWorkspace {
  const leaf = getActiveCanvasLeaf(ws);
  const current = ws.tabs[leaf.activeTabId];
  if (!current) return ws;
  return {
    ...ws,
    activePaneId: leaf.id,
    tabs: {
      ...ws.tabs,
      [current.id]: { ...current, page: nextPage },
    },
  };
}

/** 更新指定 Tab 的 page（用于某画布内部点击模块跳转）。 */
export function updateCanvasTabPage(
  ws: CanvasWorkspace,
  tabId: string,
  nextPage: Page,
): CanvasWorkspace {
  const current = ws.tabs[tabId];
  if (!current) return ws;
  return {
    ...ws,
    tabs: {
      ...ws.tabs,
      [tabId]: { ...current, page: nextPage },
    },
  };
}

/** 手动点击「+」在指定分栏新增画布 Tab 并激活。 */
export function addCanvasTab(
  ws: CanvasWorkspace,
  paneId: string,
  page: Page,
): CanvasWorkspace {
  const leaves = listCanvasLeaves(ws.root);
  const targetId = leaves.some((l) => l.id === paneId) ? paneId : leaves[0].id;
  const tabId = nextId('canvas-tab');

  function insert(node: CanvasPaneNode): CanvasPaneNode {
    if (node.kind === 'leaf') {
      if (node.id !== targetId) return node;
      return {
        ...node,
        tabIds: [...node.tabIds, tabId],
        activeTabId: tabId,
      };
    }
    return { ...node, first: insert(node.first), second: insert(node.second) };
  }

  return {
    root: insert(ws.root),
    tabs: {
      ...ws.tabs,
      [tabId]: { id: tabId, page },
    },
    activePaneId: targetId,
  };
}

export function focusCanvasPane(ws: CanvasWorkspace, paneId: string): CanvasWorkspace {
  if (ws.activePaneId === paneId) return ws;
  const exists = listCanvasLeaves(ws.root).some((l) => l.id === paneId);
  return exists ? { ...ws, activePaneId: paneId } : ws;
}

export function focusCanvasTab(
  ws: CanvasWorkspace,
  paneId: string,
  tabId: string,
): CanvasWorkspace {
  function update(node: CanvasPaneNode): CanvasPaneNode {
    if (node.kind === 'leaf') {
      if (node.id !== paneId || !node.tabIds.includes(tabId)) return node;
      if (node.activeTabId === tabId) return node;
      return { ...node, activeTabId: tabId };
    }
    const first = update(node.first);
    const second = update(node.second);
    if (first === node.first && second === node.second) return node;
    return { ...node, first, second };
  }
  return {
    ...ws,
    root: update(ws.root),
    activePaneId: paneId,
  };
}

function removeTabFromTree(node: CanvasPaneNode, tabId: string): CanvasPaneNode | null {
  if (node.kind === 'leaf') {
    if (!node.tabIds.includes(tabId)) return node;
    const tabIds = node.tabIds.filter((id) => id !== tabId);
    if (tabIds.length === 0) return null;
    const activeTabId = node.activeTabId === tabId ? tabIds[0] : node.activeTabId;
    return { ...node, tabIds, activeTabId };
  }
  const first = removeTabFromTree(node.first, tabId);
  const second = removeTabFromTree(node.second, tabId);
  if (!first && !second) return null;
  if (!first) return second;
  if (!second) return first;
  return { ...node, first, second };
}

/** 关闭画布 Tab；全画布仅剩最后 1 个 Tab 时保留不关闭。 */
export function closeCanvasTab(ws: CanvasWorkspace, tabId: string): CanvasWorkspace {
  if (countCanvasTabs(ws) <= 1 || !ws.tabs[tabId]) return ws;
  const nextRoot = removeTabFromTree(ws.root, tabId);
  if (!nextRoot) return ws;

  const { [tabId]: _removed, ...restTabs } = ws.tabs;
  const leaves = listCanvasLeaves(nextRoot);
  const nextActivePaneId = leaves.some((l) => l.id === ws.activePaneId)
    ? ws.activePaneId
    : leaves[0].id;

  return {
    root: nextRoot,
    tabs: restTabs,
    activePaneId: nextActivePaneId,
  };
}

/**
 * 拆分画布 Tab 到目标分栏的指定方向。
 * 若 targetPane 只有这 1 个 Tab 且 `cloneIfSingle=true`（工具栏按钮拆分），
 * 自动克隆当前画布内容到新分栏，一步到位双画布对照。
 */
export function splitCanvasTab(
  ws: CanvasWorkspace,
  tabId: string,
  targetPaneId: string,
  placement: 'left' | 'right' | 'top' | 'bottom',
  cloneIfSingle = false,
): CanvasWorkspace {
  const leaves = listCanvasLeaves(ws.root);
  const target = leaves.find((l) => l.id === targetPaneId);
  const sourceTab = ws.tabs[tabId];
  if (!target || !sourceTab) return ws;

  const isSingleSelf = target.tabIds.length === 1 && target.tabIds[0] === tabId;
  if (isSingleSelf && !cloneIfSingle) {
    return ws;
  }

  let nextTabs = ws.tabs;
  let prunedRoot: CanvasPaneNode | null;
  let splitTabId = tabId;

  if (isSingleSelf) {
    splitTabId = nextId('canvas-tab');
    nextTabs = {
      ...ws.tabs,
      [splitTabId]: { id: splitTabId, page: { ...sourceTab.page } },
    };
    prunedRoot = ws.root;
  } else {
    prunedRoot = removeTabFromTree(ws.root, tabId);
    if (!prunedRoot) return ws;
  }

  const newPaneId = nextId('canvas-pane');
  const newLeaf: CanvasLeafPane = {
    kind: 'leaf',
    id: newPaneId,
    tabIds: [splitTabId],
    activeTabId: splitTabId,
  };
  const direction: CanvasSplitDirection =
    placement === 'left' || placement === 'right' ? 'horizontal' : 'vertical';
  const before = placement === 'left' || placement === 'top';

  function insert(node: CanvasPaneNode): CanvasPaneNode {
    if (node.kind === 'leaf') {
      if (node.id !== targetPaneId) return node;
      return {
        kind: 'split',
        id: nextId('canvas-split'),
        direction,
        ratio: 0.5,
        first: before ? newLeaf : node,
        second: before ? node : newLeaf,
      };
    }
    return { ...node, first: insert(node.first), second: insert(node.second) };
  }

  return {
    root: insert(prunedRoot),
    tabs: nextTabs,
    activePaneId: newPaneId,
  };
}

/** 拖拽 Tab 合并到目标分栏。 */
export function moveCanvasTab(
  ws: CanvasWorkspace,
  tabId: string,
  targetPaneId: string,
): CanvasWorkspace {
  const leaves = listCanvasLeaves(ws.root);
  const target = leaves.find((l) => l.id === targetPaneId);
  if (!target || !ws.tabs[tabId]) return ws;
  if (target.tabIds.includes(tabId)) {
    return focusCanvasTab(ws, targetPaneId, tabId);
  }

  const pruned = removeTabFromTree(ws.root, tabId);
  if (!pruned) return ws;

  function insert(node: CanvasPaneNode): CanvasPaneNode {
    if (node.kind === 'leaf') {
      if (node.id !== targetPaneId) return node;
      return {
        ...node,
        tabIds: [...node.tabIds, tabId],
        activeTabId: tabId,
      };
    }
    return { ...node, first: insert(node.first), second: insert(node.second) };
  }

  return {
    ...ws,
    root: insert(pruned),
    activePaneId: targetPaneId,
  };
}

export function setCanvasSplitRatio(
  ws: CanvasWorkspace,
  splitId: string,
  ratio: number,
): CanvasWorkspace {
  function update(node: CanvasPaneNode): CanvasPaneNode {
    if (node.kind === 'leaf') return node;
    if (node.id === splitId) {
      return { ...node, ratio: clampCanvasRatio(ratio) };
    }
    return { ...node, first: update(node.first), second: update(node.second) };
  }
  return { ...ws, root: update(ws.root) };
}
