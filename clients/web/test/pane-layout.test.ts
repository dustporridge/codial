import { describe, expect, it } from 'vitest';
import {
  closeTabInPane,
  countHorizontalColumns,
  createDefaultPaneLayout,
  focusTab,
  listLeaves,
  listOpenTabs,
  moveTabToPane,
  normalizePaneLayout,
  openTabInPane,
  setSplitRatio,
  splitTabToPane,
} from '@/domain/paneLayout';

describe('paneLayout —— 类 Zed 右侧栏 Pane 分屏与 4 视图开关模型', () => {
  it('默认创建单 Pane，包含工程目录/Agent 对话/MD 编辑器且水平列数为 1', () => {
    const root = createDefaultPaneLayout();
    expect(root.kind).toBe('leaf');
    expect(listLeaves(root)).toHaveLength(1);
    expect(listLeaves(root)[0].tabs).toEqual(['tree', 'agent', 'md']);
    expect(countHorizontalColumns(root)).toBe(1);
  });

  it('通过 openTabInPane 在指定 Pane 添加 Agent 设置并激活，重复打开则聚焦不重复添加', () => {
    let root = createDefaultPaneLayout();
    root = splitTabToPane(root, 'agent', 'pane-main', 'right');
    const agentLeaf = listLeaves(root).find((l) => l.tabs.includes('agent'))!;

    root = openTabInPane(root, 'agent-settings', agentLeaf.id);
    const updatedLeaf = listLeaves(root).find((l) => l.id === agentLeaf.id)!;
    expect(updatedLeaf.tabs).toEqual(['agent', 'agent-settings']);
    expect(updatedLeaf.activeTab).toBe('agent-settings');

    // 再次打开已在另一分栏的 tree，应直接聚焦而不重复插入
    root = openTabInPane(root, 'tree', agentLeaf.id);
    expect(listOpenTabs(root).size).toBe(4);
    expect(listLeaves(root).find((l) => l.id === 'pane-main')?.activeTab).toBe('tree');
  });

  it('closeTabInPane 关闭分栏最后一个 Tab 时自动折叠父 Split，关闭全栏最后一个 Tab 返回 null', () => {
    let root = createDefaultPaneLayout();
    root = splitTabToPane(root, 'agent', 'pane-main', 'right');
    expect(listLeaves(root)).toHaveLength(2);

    // 关闭右侧唯一 Tab -> 自动折叠回单 Pane
    const afterCloseAgent = closeTabInPane(root, 'agent');
    expect(afterCloseAgent).not.toBeNull();
    expect(listLeaves(afterCloseAgent!)).toHaveLength(1);
    expect(listLeaves(afterCloseAgent!)[0].tabs).toEqual(['tree', 'md']);

    // 依次关闭剩余 Tab -> 最终返回 null 触发折叠侧栏
    const afterCloseMd = closeTabInPane(afterCloseAgent!, 'md');
    expect(afterCloseMd).not.toBeNull();
    const afterCloseLast = closeTabInPane(afterCloseMd!, 'tree');
    expect(afterCloseLast).toBeNull();
  });

  it('moveTabToPane 与 focusTab 正确移动并激活 Tab，空 Pane 自动折叠', () => {
    let root = createDefaultPaneLayout();
    root = splitTabToPane(root, 'md', 'pane-main', 'bottom');
    const mdLeaf = listLeaves(root).find((l) => l.tabs.includes('md'))!;
    root = moveTabToPane(root, 'md', 'pane-main');
    expect(listLeaves(root)).toHaveLength(1);
    expect(listLeaves(root)[0].activeTab).toBe('md');
    expect(mdLeaf.id).not.toBe('pane-main');

    root = focusTab(root, 'tree');
    expect(listLeaves(root)[0].activeTab).toBe('tree');
  });

  it('setSplitRatio 限制在 0.2~0.8，normalizePaneLayout 去重过滤并尊重已关闭状态', () => {
    let root = createDefaultPaneLayout();
    root = splitTabToPane(root, 'agent', 'pane-main', 'right');
    if (root.kind !== 'split') throw new Error('expected split');
    const clamped = setSplitRatio(root, root.id, 0.95);
    expect(clamped.kind === 'split' && clamped.ratio).toBe(0.8);

    const repaired = normalizePaneLayout({
      kind: 'leaf',
      id: 'x',
      tabs: ['agent', 'agent', 'agent-settings', 'bogus'],
      activeTab: 'unknown',
    });
    expect(listLeaves(repaired)[0].tabs).toEqual(['agent', 'agent-settings']);
    expect(listLeaves(repaired)[0].activeTab).toBe('agent');
  });
});
