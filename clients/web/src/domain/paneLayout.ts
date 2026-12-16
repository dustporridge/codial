/**
 * 类 Zed 的右侧栏 Pane 二叉树布局模型（纯函数，无副作用）。
 *
 * 约定：
 *   - 支持 4 类功能视图（tree / agent / agent-settings / md），全局唯一，可按需打开或关闭；
 *   - 每个 LeafPane 至少包含 1 个 Tab；当最后一个 Tab 被移走或关闭时，自动折叠父 SplitNode；
 *   - 若整棵树所有 Tab 都被关闭，`closeTabInPane` 返回 null（由宿主自动折叠右侧栏）；
 *   - 支持向右拆分（horizontal）、向下拆分（vertical）、Tab 跨 Pane 移动、比例调节。
 */

export type PaneTabId = 'tree' | 'agent' | 'agent-settings' | 'md';
export type SplitDirection = 'horizontal' | 'vertical';

export interface LeafPane {
  kind: 'leaf';
  id: string;
  tabs: PaneTabId[];
  activeTab: PaneTabId;
}

export interface SplitPane {
  kind: 'split';
  id: string;
  direction: SplitDirection;
  /** 首子项占比（0.2 ~ 0.8）。 */
  ratio: number;
  first: PaneNode;
  second: PaneNode;
}

export type PaneNode = LeafPane | SplitPane;

export const ALL_PANE_TABS: readonly PaneTabId[] = [
  'tree',
  'agent',
  'agent-settings',
  'md',
];

export const PANE_TAB_LABEL: Record<PaneTabId, string> = {
  tree: '工程目录',
  agent: 'Agent 对话',
  'agent-settings': 'Agent 设置',
  md: 'MD 编辑器',
};

export function isPaneTabId(value: unknown): value is PaneTabId {
  return (
    value === 'tree' ||
    value === 'agent' ||
    value === 'agent-settings' ||
    value === 'md'
  );
}

let seq = 1;
function nextId(prefix: string): string {
  seq += 1;
  return `${prefix}-${Date.now().toString(36)}-${seq}`;
}

export function createDefaultPaneLayout(): PaneNode {
  return {
    kind: 'leaf',
    id: 'pane-main',
    tabs: ['tree', 'agent', 'md'],
    activeTab: 'tree',
  };
}

/** 收集树中所有 LeafPane。 */
export function listLeaves(node: PaneNode): LeafPane[] {
  if (node.kind === 'leaf') return [node];
  return [...listLeaves(node.first), ...listLeaves(node.second)];
}

/** 收集当前布局中所有已打开的 TabId。 */
export function listOpenTabs(node: PaneNode): Set<PaneTabId> {
  return new Set(listLeaves(node).flatMap((leaf) => leaf.tabs));
}

/** 计算水平并排列数（用于自动扩展右侧栏总宽度）。 */
export function countHorizontalColumns(node: PaneNode): number {
  if (node.kind === 'leaf') return 1;
  if (node.direction === 'horizontal') {
    return countHorizontalColumns(node.first) + countHorizontalColumns(node.second);
  }
  return Math.max(
    countHorizontalColumns(node.first),
    countHorizontalColumns(node.second),
  );
}

/** 校验并修复从 localStorage 恢复的布局树：去重、过滤非法 Tab，保留用户关闭的偏好。 */
export function normalizePaneLayout(raw: unknown): PaneNode {
  const seen = new Set<PaneTabId>();

  function clean(node: unknown): PaneNode | null {
    if (!node || typeof node !== 'object') return null;
    const obj = node as Record<string, unknown>;
    if (obj.kind === 'leaf') {
      const id = typeof obj.id === 'string' && obj.id ? obj.id : nextId('pane');
      const rawTabs = Array.isArray(obj.tabs) ? obj.tabs : [];
      const tabs: PaneTabId[] = [];
      for (const t of rawTabs) {
        if (isPaneTabId(t) && !seen.has(t)) {
          seen.add(t);
          tabs.push(t);
        }
      }
      if (tabs.length === 0) return null;
      const activeTab =
        isPaneTabId(obj.activeTab) && tabs.includes(obj.activeTab)
          ? obj.activeTab
          : tabs[0];
      return { kind: 'leaf', id, tabs, activeTab };
    }
    if (obj.kind === 'split') {
      const first = clean(obj.first);
      const second = clean(obj.second);
      if (!first && !second) return null;
      if (!first) return second;
      if (!second) return first;
      const direction: SplitDirection =
        obj.direction === 'vertical' ? 'vertical' : 'horizontal';
      const ratio =
        typeof obj.ratio === 'number' && Number.isFinite(obj.ratio)
          ? clampRatio(obj.ratio)
          : 0.5;
      const id = typeof obj.id === 'string' && obj.id ? obj.id : nextId('split');
      return { kind: 'split', id, direction, ratio, first, second };
    }
    return null;
  }

  return clean(raw) ?? createDefaultPaneLayout();
}

export function clampRatio(r: number): number {
  return Math.min(0.8, Math.max(0.2, r));
}

/** 激活包含指定 Tab 的 Pane 中的该 Tab。 */
export function focusTab(root: PaneNode, tab: PaneTabId): PaneNode {
  if (root.kind === 'leaf') {
    if (!root.tabs.includes(tab) || root.activeTab === tab) return root;
    return { ...root, activeTab: tab };
  }
  const first = focusTab(root.first, tab);
  const second = focusTab(root.second, tab);
  if (first === root.first && second === root.second) return root;
  return { ...root, first, second };
}

/**
 * 在指定 Pane（默认第一个 LeafPane）中打开并激活 Tab。
 * 若该 Tab 已在任意 Pane 中打开，则直接聚焦激活它。
 */
export function openTabInPane(
  root: PaneNode,
  tab: PaneTabId,
  targetPaneId?: string,
): PaneNode {
  if (listOpenTabs(root).has(tab)) {
    return focusTab(root, tab);
  }
  const leaves = listLeaves(root);
  const resolvedId =
    targetPaneId && leaves.some((l) => l.id === targetPaneId)
      ? targetPaneId
      : leaves[0]?.id;
  if (!resolvedId) return root;

  function insert(node: PaneNode): PaneNode {
    if (node.kind === 'leaf') {
      if (node.id !== resolvedId) return node;
      return { ...node, tabs: [...node.tabs, tab], activeTab: tab };
    }
    return { ...node, first: insert(node.first), second: insert(node.second) };
  }

  return insert(root);
}

/** 从树中移除指定 Tab（若某 Leaf 清空则自动折叠其父 Split；整棵树清空返回 null）。 */
export function closeTabInPane(root: PaneNode, tab: PaneTabId): PaneNode | null {
  if (root.kind === 'leaf') {
    if (!root.tabs.includes(tab)) return root;
    const tabs = root.tabs.filter((t) => t !== tab);
    if (tabs.length === 0) return null;
    const activeTab = root.activeTab === tab ? tabs[0] : root.activeTab;
    return { ...root, tabs, activeTab };
  }
  const first = closeTabInPane(root.first, tab);
  const second = closeTabInPane(root.second, tab);
  if (!first && !second) return null;
  if (!first) return second;
  if (!second) return first;
  return { ...root, first, second };
}

/**
 * 将某个 Tab 拆分到目标 Pane 的指定方向（right / left / bottom / top）。
 * 若该 Tab 本来就在目标 Pane 且目标 Pane 只有这 1 个 Tab，则不做无意义拆分。
 */
export function splitTabToPane(
  root: PaneNode,
  tab: PaneTabId,
  targetPaneId: string,
  placement: 'left' | 'right' | 'top' | 'bottom',
): PaneNode {
  const leaves = listLeaves(root);
  const target = leaves.find((l) => l.id === targetPaneId);
  if (!target) return root;
  if (target.tabs.length === 1 && target.tabs[0] === tab) {
    return root;
  }

  const pruned = closeTabInPane(root, tab);
  if (!pruned) return root;

  const newLeaf: LeafPane = {
    kind: 'leaf',
    id: nextId('pane'),
    tabs: [tab],
    activeTab: tab,
  };
  const direction: SplitDirection =
    placement === 'left' || placement === 'right' ? 'horizontal' : 'vertical';
  const before = placement === 'left' || placement === 'top';

  function insert(node: PaneNode): PaneNode {
    if (node.kind === 'leaf') {
      if (node.id !== targetPaneId) return node;
      return {
        kind: 'split',
        id: nextId('split'),
        direction,
        ratio: 0.5,
        first: before ? newLeaf : node,
        second: before ? node : newLeaf,
      };
    }
    return { ...node, first: insert(node.first), second: insert(node.second) };
  }

  return insert(pruned);
}

/** 将某个 Tab 移动并合并到目标 Pane 中，并设为激活项。 */
export function moveTabToPane(
  root: PaneNode,
  tab: PaneTabId,
  targetPaneId: string,
): PaneNode {
  const leaves = listLeaves(root);
  const target = leaves.find((l) => l.id === targetPaneId);
  if (!target) return root;
  if (target.tabs.includes(tab)) {
    return focusTab(root, tab);
  }

  const pruned = closeTabInPane(root, tab);
  if (!pruned) return root;

  function insert(node: PaneNode): PaneNode {
    if (node.kind === 'leaf') {
      if (node.id !== targetPaneId) return node;
      return { ...node, tabs: [...node.tabs, tab], activeTab: tab };
    }
    return { ...node, first: insert(node.first), second: insert(node.second) };
  }

  return insert(pruned);
}

/** 更新指定 SplitPane 的分割比例。 */
export function setSplitRatio(root: PaneNode, splitId: string, ratio: number): PaneNode {
  if (root.kind === 'leaf') return root;
  if (root.id === splitId) {
    return { ...root, ratio: clampRatio(ratio) };
  }
  return {
    ...root,
    first: setSplitRatio(root.first, splitId, ratio),
    second: setSplitRatio(root.second, splitId, ratio),
  };
}
