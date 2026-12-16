import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type React from 'react';
import {
  ALL_PANE_TABS,
  PANE_TAB_LABEL,
  closeTabInPane,
  focusTab,
  isPaneTabId,
  listLeaves,
  listOpenTabs,
  moveTabToPane,
  openTabInPane,
  setSplitRatio,
  splitTabToPane,
  type LeafPane,
  type PaneNode,
  type PaneTabId,
} from '@/domain/paneLayout';

type DropPlacement = 'center' | 'left' | 'right' | 'top' | 'bottom';

interface RightPaneHostProps {
  layout: PaneNode;
  onChange: (next: PaneNode) => void;
  onCollapse: () => void;
  views: Record<PaneTabId, React.ReactNode>;
}

const DRAG_MIME = 'application/x-codial-pane-tab';

function computeDropPlacement(rect: DOMRect, clientX: number, clientY: number): DropPlacement {
  const rx = (clientX - rect.left) / Math.max(1, rect.width);
  const ry = (clientY - rect.top) / Math.max(1, rect.height);
  if (rx < 0.24) return 'left';
  if (rx > 0.76) return 'right';
  if (ry < 0.24) return 'top';
  if (ry > 0.76) return 'bottom';
  return 'center';
}

/**
 * 类 Zed 的右侧栏多 Pane 容器：
 *   - 通过 4 个稳定 DOM 容器 + React Portal 保活，拆分/关闭/切 Tab 时绝不卸载组件或中断 SSE；
 *   - 每个 Pane 顶部提供「+ 添加视图」菜单、向右/向下拆分按钮；
 *   - 每个 Tab 内置「×」关闭按钮，关闭最后 1 个 Tab 自动折叠右侧栏（方案 A）。
 */
export function RightPaneHost({
  layout,
  onChange,
  onCollapse,
  views,
}: RightPaneHostProps): React.ReactElement {
  const [draggingTab, setDraggingTab] = useState<PaneTabId | null>(null);
  const [dropHint, setDropHint] = useState<{ paneId: string; placement: DropPlacement } | null>(
    null,
  );
  const [addMenuPaneId, setAddMenuPaneId] = useState<string | null>(null);
  const addMenuRef = useRef<HTMLDivElement | null>(null);

  // 点击外部或按 Escape 关闭「+ 添加面板」下拉菜单
  useEffect(() => {
    if (!addMenuPaneId) return;
    const onDown = (e: PointerEvent) => {
      if (addMenuRef.current && !addMenuRef.current.contains(e.target as Node)) {
        setAddMenuPaneId(null);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setAddMenuPaneId(null);
    };
    document.addEventListener('pointerdown', onDown);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('pointerdown', onDown);
      document.removeEventListener('keydown', onKey);
    };
  }, [addMenuPaneId]);

  // 为 4 个唯一视图创建稳定 DOM 容器，跨拆分/合并生命周期保持不变
  const portalHostsRef = useRef<Record<PaneTabId, HTMLDivElement> | null>(null);
  if (!portalHostsRef.current && typeof document !== 'undefined') {
    const makeHost = (tab: PaneTabId): HTMLDivElement => {
      const el = document.createElement('div');
      el.className = 'pane-portal-host';
      el.dataset.paneTab = tab;
      return el;
    };
    portalHostsRef.current = {
      tree: makeHost('tree'),
      agent: makeHost('agent'),
      'agent-settings': makeHost('agent-settings'),
      md: makeHost('md'),
    };
  }

  // 离屏暂存容器：存放当前未激活或已关闭 Tab 的稳定 DOM，保证 React 状态与 SSE 常驻
  const stagingRef = useRef<HTMLDivElement | null>(null);
  const slotRefs = useRef<Map<string, HTMLDivElement>>(new Map());

  const leaves = useMemo(() => listLeaves(layout), [layout]);
  const openTabs = useMemo(() => listOpenTabs(layout), [layout]);

  // 找最右上角的 LeafPane 放置「收起右侧栏」按钮，避免每个 Pane 重复出现
  const topRightLeafId = useMemo(() => {
    let cur: PaneNode = layout;
    while (cur.kind === 'split') {
      cur = cur.direction === 'horizontal' ? cur.second : cur.first;
    }
    return cur.id;
  }, [layout]);

  // 每次布局或激活 Tab 变化后，把稳定 DOM 容器精准搬运到对应 LeafPane 槽位或暂存区
  useLayoutEffect(() => {
    const hosts = portalHostsRef.current;
    const staging = stagingRef.current;
    if (!hosts || !staging) return;

    const activeAssignments = new Map<PaneTabId, string>();
    for (const leaf of leaves) {
      activeAssignments.set(leaf.activeTab, leaf.id);
    }

    for (const tab of ALL_PANE_TABS) {
      const host = hosts[tab];
      const targetPaneId = activeAssignments.get(tab);
      const slot = targetPaneId ? slotRefs.current.get(targetPaneId) : null;
      if (slot) {
        if (host.parentElement !== slot) {
          slot.appendChild(host);
        }
      } else if (host.parentElement !== staging) {
        staging.appendChild(host);
      }
    }
  }, [leaves]);

  const registerSlot = useCallback((paneId: string, el: HTMLDivElement | null) => {
    if (el) slotRefs.current.set(paneId, el);
    else slotRefs.current.delete(paneId);
  }, []);

  const readDraggedTab = (e: React.DragEvent): PaneTabId | null => {
    if (draggingTab) return draggingTab;
    const raw = e.dataTransfer.getData(DRAG_MIME) || e.dataTransfer.getData('text/plain');
    return isPaneTabId(raw) ? raw : null;
  };

  const handleDropOnPane = (
    paneId: string,
    placement: DropPlacement,
    e: React.DragEvent,
  ): void => {
    e.preventDefault();
    const tab = readDraggedTab(e);
    setDraggingTab(null);
    setDropHint(null);
    if (!tab) return;
    if (placement === 'center') {
      onChange(moveTabToPane(layout, tab, paneId));
    } else {
      onChange(splitTabToPane(layout, tab, paneId, placement));
    }
  };

  const handleCloseTab = (tab: PaneTabId): void => {
    const next = closeTabInPane(layout, tab);
    if (next) {
      onChange(next);
    } else {
      // 方案 A：关闭全栏最后一个 Tab 时自动折叠右侧栏
      onCollapse();
    }
  };

  const renderNode = (node: PaneNode): React.ReactElement => {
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
          onChange(setSplitRatio(layout, node.id, nextRatio));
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
            title={isHoriz ? '拖拽调整左右比例' : '拖拽调整上下比例'}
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

  const renderLeaf = (leaf: LeafPane): React.ReactElement => {
    const hint = dropHint?.paneId === leaf.id ? dropHint.placement : null;
    const canSplit = leaf.tabs.length > 1;
    const showCollapse = leaf.id === topRightLeafId;
    const menuOpen = addMenuPaneId === leaf.id;

    return (
      <section
        key={leaf.id}
        className="pane-leaf"
        aria-label={PANE_TAB_LABEL[leaf.activeTab]}
        onDragOver={(e) => {
          if (!draggingTab) return;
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
          className="cb-right-tabs pane-tabbar"
          role="tablist"
          onDragOver={(e) => {
            if (!draggingTab) return;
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
            {leaf.tabs.map((tab) => {
              const active = leaf.activeTab === tab;
              return (
                <div
                  key={tab}
                  role="tab"
                  tabIndex={0}
                  draggable
                  aria-selected={active}
                  className={`cb-right-tab pane-tab-item ${active ? 'active' : ''} ${
                    draggingTab === tab ? 'is-dragging' : ''
                  }`}
                  title="拖拽到边缘可分屏，拖到其他 Tab 栏可合并"
                  onClick={() => onChange(focusTab(layout, tab))}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      onChange(focusTab(layout, tab));
                    }
                  }}
                  onDragStart={(e) => {
                    setDraggingTab(tab);
                    e.dataTransfer.effectAllowed = 'move';
                    e.dataTransfer.setData(DRAG_MIME, tab);
                    e.dataTransfer.setData('text/plain', tab);
                  }}
                  onDragEnd={() => {
                    setDraggingTab(null);
                    setDropHint(null);
                  }}
                >
                  <span className="pane-tab-label">{PANE_TAB_LABEL[tab]}</span>
                  <button
                    type="button"
                    className="pane-tab-close"
                    title={`关闭「${PANE_TAB_LABEL[tab]}」`}
                    aria-label={`关闭 ${PANE_TAB_LABEL[tab]}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      handleCloseTab(tab);
                    }}
                  >
                    ×
                  </button>
                </div>
              );
            })}
          </div>

          <div className="pane-tabbar-actions">
            <div className="pane-add-wrap" ref={menuOpen ? addMenuRef : undefined}>
              <button
                type="button"
                className={`btn-icon sm ${menuOpen ? 'active' : ''}`}
                title="添加面板到当前分栏"
                aria-label="添加面板"
                aria-expanded={menuOpen}
                onClick={() => setAddMenuPaneId((prev) => (prev === leaf.id ? null : leaf.id))}
              >
                +
              </button>
              {menuOpen && (
                <div className="pane-add-menu" role="menu" aria-label="添加面板">
                  {ALL_PANE_TABS.map((tab) => {
                    const opened = openTabs.has(tab);
                    return (
                      <button
                        key={tab}
                        type="button"
                        role="menuitem"
                        className="pane-add-item"
                        onClick={() => {
                          onChange(openTabInPane(layout, tab, leaf.id));
                          setAddMenuPaneId(null);
                        }}
                      >
                        <span>{PANE_TAB_LABEL[tab]}</span>
                        {opened && <span className="pane-add-badge">已打开</span>}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>

            {canSplit && (
              <>
                <button
                  type="button"
                  className="btn-icon sm"
                  title={`向右拆分「${PANE_TAB_LABEL[leaf.activeTab]}」`}
                  onClick={() =>
                    onChange(splitTabToPane(layout, leaf.activeTab, leaf.id, 'right'))
                  }
                >
                  ◫
                </button>
                <button
                  type="button"
                  className="btn-icon sm"
                  title={`向下拆分「${PANE_TAB_LABEL[leaf.activeTab]}」`}
                  onClick={() =>
                    onChange(splitTabToPane(layout, leaf.activeTab, leaf.id, 'bottom'))
                  }
                >
                  ⬓
                </button>
              </>
            )}

            {showCollapse && (
              <button
                type="button"
                className="btn-icon sm"
                title="收起右侧功能栏"
                onClick={onCollapse}
              >
                »
              </button>
            )}
          </div>
        </div>

        <div className="pane-content-slot" ref={(el) => registerSlot(leaf.id, el)} />

        {hint && <div className={`pane-drop-overlay is-${hint}`} aria-hidden="true" />}
      </section>
    );
  };

  return (
    <aside className="cb-right-sidebar pane-host" aria-label="右侧功能栏">
      {renderNode(layout)}
      {/* 离屏暂存区：承载非激活或已关闭 Tab 的常驻 DOM，防止状态与 SSE 丢失 */}
      <div ref={stagingRef} className="pane-staging" aria-hidden="true" />
      {portalHostsRef.current && (
        <>
          {createPortal(views.tree, portalHostsRef.current.tree)}
          {createPortal(views.agent, portalHostsRef.current.agent)}
          {createPortal(
            views['agent-settings'],
            portalHostsRef.current['agent-settings'],
          )}
          {createPortal(views.md, portalHostsRef.current.md)}
        </>
      )}
    </aside>
  );
}
