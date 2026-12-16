import { useState } from 'react';
import type React from 'react';
import {
  closeCanvasTab,
  countCanvasTabs,
  focusCanvasPane,
  focusCanvasTab,
  moveCanvasTab,
  setCanvasSplitRatio,
  splitCanvasTab,
  type CanvasDropPlacement,
  type CanvasLeafPane,
  type CanvasPaneNode,
  type CanvasTab,
  type CanvasWorkspace,
} from '@/domain/canvasPaneLayout';

interface CanvasPaneHostProps {
  workspace: CanvasWorkspace;
  onChange: (next: CanvasWorkspace) => void;
  onAddTab: (paneId: string) => void;
  getTabTitle: (tab: CanvasTab) => string;
  renderTab: (tab: CanvasTab, paneId: string) => React.ReactNode;
}

const CANVAS_DRAG_MIME = 'application/x-codial-canvas-tab';

function computeDropPlacement(rect: DOMRect, clientX: number, clientY: number): CanvasDropPlacement {
  const rx = (clientX - rect.left) / Math.max(1, rect.width);
  const ry = (clientY - rect.top) / Math.max(1, rect.height);
  if (rx < 0.24) return 'left';
  if (rx > 0.76) return 'right';
  if (ry < 0.24) return 'top';
  if (ry > 0.76) return 'bottom';
  return 'center';
}

/**
 * 左侧主画布的多 Pane 分屏宿主（类 Zed/VS Code）：
 *   - 支持手动「+」新建画布 Tab、水平「◫」/ 垂直「⬓」分屏、Tab 内置「×」关闭；
 *   - 拖拽 Tab 到画布边缘 5 热区即可分屏或合并，拖拽分割条调整比例；
 *   - 点击分栏或切换 Tab 自动设为焦点分栏，右侧目录点击只更新当前焦点分栏的激活画布。
 */
export function CanvasPaneHost({
  workspace,
  onChange,
  onAddTab,
  getTabTitle,
  renderTab,
}: CanvasPaneHostProps): React.ReactElement {
  const [draggingTabId, setDraggingTabId] = useState<string | null>(null);
  const [dropHint, setDropHint] = useState<{
    paneId: string;
    placement: CanvasDropPlacement;
  } | null>(null);

  const totalTabs = countCanvasTabs(workspace);

  const readDraggedTab = (e: React.DragEvent): string | null => {
    if (draggingTabId) return draggingTabId;
    const raw = e.dataTransfer.getData(CANVAS_DRAG_MIME);
    return raw && workspace.tabs[raw] ? raw : null;
  };

  const handleDropOnPane = (
    paneId: string,
    placement: CanvasDropPlacement,
    e: React.DragEvent,
  ): void => {
    e.preventDefault();
    const tabId = readDraggedTab(e);
    setDraggingTabId(null);
    setDropHint(null);
    if (!tabId) return;
    if (placement === 'center') {
      onChange(moveCanvasTab(workspace, tabId, paneId));
    } else {
      onChange(splitCanvasTab(workspace, tabId, paneId, placement, false));
    }
  };

  const renderNode = (node: CanvasPaneNode): React.ReactElement => {
    if (node.kind === 'split') {
      const isHoriz = node.direction === 'horizontal';
      const firstPct = `${(node.ratio * 100).toFixed(2)}%`;
      const secondPct = `${((1 - node.ratio) * 100).toFixed(2)}%`;

      const startResize = (e: React.PointerEvent<HTMLDivElement>) => {
        e.preventDefault();
        const container = e.currentTarget.parentElement;
        if (!container) return;
        const rect = container.getBoundingClientRect();
        const onMove = (ev: PointerEvent) => {
          const nextRatio = isHoriz
            ? (ev.clientX - rect.left) / Math.max(1, rect.width)
            : (ev.clientY - rect.top) / Math.max(1, rect.height);
          onChange(setCanvasSplitRatio(workspace, node.id, nextRatio));
        };
        const onUp = () => {
          window.removeEventListener('pointermove', onMove);
          window.removeEventListener('pointerup', onUp);
        };
        window.addEventListener('pointermove', onMove);
        window.addEventListener('pointerup', onUp);
      };

      return (
        <div key={node.id} className={`pane-split is-${node.direction}`}>
          <div
            className="pane-split-child"
            style={isHoriz ? { width: firstPct } : { height: firstPct }}
          >
            {renderNode(node.first)}
          </div>
          <div
            className={`pane-splitter is-${node.direction}`}
            title={isHoriz ? '拖拽调整左右画布比例' : '拖拽调整上下画布比例'}
            onPointerDown={startResize}
          />
          <div
            className="pane-split-child"
            style={isHoriz ? { width: secondPct } : { height: secondPct }}
          >
            {renderNode(node.second)}
          </div>
        </div>
      );
    }

    return renderLeaf(node);
  };

  const renderLeaf = (leaf: CanvasLeafPane): React.ReactElement => {
    const isFocused = workspace.activePaneId === leaf.id;
    const activeTab = workspace.tabs[leaf.activeTabId];
    const hint = dropHint?.paneId === leaf.id ? dropHint.placement : null;
    const canClose = totalTabs > 1;

    return (
      <section
        key={leaf.id}
        className={`pane-leaf canvas-pane-leaf ${isFocused ? 'is-focused' : ''}`}
        aria-label="画布分栏"
        onPointerDownCapture={() => {
          if (!isFocused) onChange(focusCanvasPane(workspace, leaf.id));
        }}
        onDragOver={(e) => {
          if (!draggingTabId) return;
          e.preventDefault();
          e.dataTransfer.dropEffect = 'move';
          const rect = e.currentTarget.getBoundingClientRect();
          const placement = computeDropPlacement(rect, e.clientX, e.clientY);
          if (dropHint?.paneId !== leaf.id || dropHint.placement !== placement) {
            setDropHint({ paneId: leaf.id, placement });
          }
        }}
        onDragLeave={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
            setDropHint((prev) => (prev?.paneId === leaf.id ? null : prev));
          }
        }}
        onDrop={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          const placement = computeDropPlacement(rect, e.clientX, e.clientY);
          handleDropOnPane(leaf.id, placement, e);
        }}
      >
        <div
          className={`cb-right-tabs pane-tabbar canvas-pane-tabbar ${
            isFocused ? 'is-focused' : ''
          }`}
          role="tablist"
          onDragOver={(e) => {
            if (!draggingTabId) return;
            e.preventDefault();
            e.stopPropagation();
            if (dropHint?.paneId !== leaf.id || dropHint.placement !== 'center') {
              setDropHint({ paneId: leaf.id, placement: 'center' });
            }
          }}
          onDrop={(e) => {
            e.stopPropagation();
            handleDropOnPane(leaf.id, 'center', e);
          }}
        >
          <div className="pane-tabbar-tabs">
            {leaf.tabIds.map((tabId) => {
              const tab = workspace.tabs[tabId];
              if (!tab) return null;
              const active = leaf.activeTabId === tabId;
              const title = getTabTitle(tab);
              return (
                <div
                  key={tabId}
                  role="tab"
                  tabIndex={0}
                  draggable
                  aria-selected={active}
                  className={`cb-right-tab pane-tab-item ${active ? 'active' : ''} ${
                    draggingTabId === tabId ? 'is-dragging' : ''
                  }`}
                  title={`${title}（拖拽到边缘可分屏，拖到其他 Tab 栏可合并）`}
                  onClick={() => onChange(focusCanvasTab(workspace, leaf.id, tabId))}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      onChange(focusCanvasTab(workspace, leaf.id, tabId));
                    }
                  }}
                  onDragStart={(e) => {
                    setDraggingTabId(tabId);
                    e.dataTransfer.effectAllowed = 'move';
                    e.dataTransfer.setData(CANVAS_DRAG_MIME, tabId);
                  }}
                  onDragEnd={() => {
                    setDraggingTabId(null);
                    setDropHint(null);
                  }}
                >
                  <span className="pane-tab-label canvas-tab-label">{title}</span>
                  {canClose && (
                    <button
                      type="button"
                      className="pane-tab-close"
                      title={`关闭画布「${title}」`}
                      aria-label={`关闭画布 ${title}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        onChange(closeCanvasTab(workspace, tabId));
                      }}
                    >
                      ×
                    </button>
                  )}
                </div>
              );
            })}
          </div>

          <div className="pane-tabbar-actions">
            <button
              type="button"
              className="btn-icon sm"
              title="新建画布 Tab"
              aria-label="新建画布 Tab"
              onClick={() => onAddTab(leaf.id)}
            >
              +
            </button>
            {activeTab && (
              <>
                <button
                  type="button"
                  className="btn-icon sm"
                  title="向右拆分画布"
                  aria-label="向右拆分画布"
                  onClick={() =>
                    onChange(splitCanvasTab(workspace, activeTab.id, leaf.id, 'right', true))
                  }
                >
                  ◫
                </button>
                <button
                  type="button"
                  className="btn-icon sm"
                  title="向下拆分画布"
                  aria-label="向下拆分画布"
                  onClick={() =>
                    onChange(splitCanvasTab(workspace, activeTab.id, leaf.id, 'bottom', true))
                  }
                >
                  ⬓
                </button>
              </>
            )}
          </div>
        </div>

        <div className="canvas-pane-body">
          {activeTab ? renderTab(activeTab, leaf.id) : null}
        </div>

        {hint && <div className={`pane-drop-overlay is-${hint}`} aria-hidden="true" />}
      </section>
    );
  };

  return <div className="canvas-pane-host">{renderNode(workspace.root)}</div>;
}
