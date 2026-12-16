import { describe, expect, it } from 'vitest';
import {
  addCanvasTab,
  closeCanvasTab,
  countCanvasTabs,
  createCanvasWorkspace,
  focusCanvasPane,
  getActiveCanvasTab,
  listCanvasLeaves,
  moveCanvasTab,
  setCanvasSplitRatio,
  splitCanvasTab,
  updateActiveCanvasPage,
} from '@/domain/canvasPaneLayout';

describe('canvasPaneLayout —— 左侧多画布 Tab 与分屏模型', () => {
  it('目录点击 updateActiveCanvasPage 只更新当前激活画布，不新增 Tab', () => {
    let ws = createCanvasWorkspace({ kind: 'overview', projectId: 'p1' });
    ws = updateActiveCanvasPage(ws, {
      kind: 'code',
      projectId: 'p1',
      center: 'u1',
      label: 'OrderController',
    });
    expect(countCanvasTabs(ws)).toBe(1);
    expect(getActiveCanvasTab(ws)?.page.center).toBe('u1');
  });

  it('手动 addCanvasTab 新增画布后，两个分栏各自独立响应焦点分栏的目录切换', () => {
    let ws = createCanvasWorkspace({ kind: 'code', projectId: 'p1', center: 'u1', label: 'A' });
    ws = addCanvasTab(ws, ws.activePaneId, { kind: 'overview', projectId: 'p1' });
    expect(countCanvasTabs(ws)).toBe(2);

    const activeTab = getActiveCanvasTab(ws)!;
    ws = splitCanvasTab(ws, activeTab.id, ws.activePaneId, 'right');
    expect(listCanvasLeaves(ws.root)).toHaveLength(2);

    // 焦点在右侧新分栏，更新它不影响左侧分栏
    ws = updateActiveCanvasPage(ws, { kind: 'code', projectId: 'p1', center: 'u2', label: 'B' });
    const [left, right] = listCanvasLeaves(ws.root);
    expect(ws.tabs[left.activeTabId].page.center).toBe('u1');
    expect(ws.tabs[right.activeTabId].page.center).toBe('u2');

    // 切回焦点到左侧分栏后，再更新只影响左侧
    ws = focusCanvasPane(ws, left.id);
    ws = updateActiveCanvasPage(ws, { kind: 'code', projectId: 'p1', center: 'u3', label: 'C' });
    expect(ws.tabs[left.activeTabId].page.center).toBe('u3');
    expect(ws.tabs[right.activeTabId].page.center).toBe('u2');
  });

  it('单 Tab 时启用 cloneIfSingle 拆分一步克隆出双画布，关闭最后 1 个 Tab 保留不清空', () => {
    let ws = createCanvasWorkspace({ kind: 'code', projectId: 'p1', center: 'u1', label: 'A' });
    const firstId = getActiveCanvasTab(ws)!.id;
    ws = splitCanvasTab(ws, firstId, ws.activePaneId, 'bottom', true);
    expect(listCanvasLeaves(ws.root)).toHaveLength(2);
    expect(countCanvasTabs(ws)).toBe(2);

    const secondId = getActiveCanvasTab(ws)!.id;
    ws = closeCanvasTab(ws, secondId);
    expect(listCanvasLeaves(ws.root)).toHaveLength(1);
    expect(countCanvasTabs(ws)).toBe(1);

    // 最后 1 个 Tab 不可被关闭
    ws = closeCanvasTab(ws, firstId);
    expect(countCanvasTabs(ws)).toBe(1);
  });

  it('moveCanvasTab 合并分栏，setCanvasSplitRatio 限制在 0.2~0.8', () => {
    let ws = createCanvasWorkspace({ kind: 'overview', projectId: 'p1' });
    const firstId = getActiveCanvasTab(ws)!.id;
    ws = splitCanvasTab(ws, firstId, ws.activePaneId, 'right', true);
    if (ws.root.kind !== 'split') throw new Error('expected split');
    ws = setCanvasSplitRatio(ws, ws.root.id, 0.99);
    expect(ws.root.kind === 'split' && ws.root.ratio).toBe(0.8);

    const [left, right] = listCanvasLeaves(ws.root);
    ws = moveCanvasTab(ws, right.activeTabId, left.id);
    expect(listCanvasLeaves(ws.root)).toHaveLength(1);
    expect(listCanvasLeaves(ws.root)[0].tabIds).toHaveLength(2);
  });
});
