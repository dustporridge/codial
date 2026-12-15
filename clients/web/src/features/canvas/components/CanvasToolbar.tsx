import type React from 'react';
import type { CanvasDirection } from '@/features/canvas/layout/swimlaneWindow';
import type { UnifiedModuleNode } from '@/features/canvas/layout/unifiedCanvasLayout';

export interface CanvasToolbarProps {
  scale: number;
  direction: CanvasDirection;
  onZoomAt: (factor: number) => void;
  onFit: () => void;
  onDirectionChange: (d: CanvasDirection) => void;
  hasLaneDrags: boolean;
  onResetLaneDrags: () => void;
  unifiedModules?: {
    modules: UnifiedModuleNode[];
  };
  expandedModuleIds: Set<string>;
  onExpandAllModules: () => void;
  onCollapseAllModules: () => void;
  toolbarExtra?: React.ReactNode;
}

export function CanvasToolbar({
  scale,
  direction,
  onZoomAt,
  onFit,
  onDirectionChange,
  hasLaneDrags,
  onResetLaneDrags,
  unifiedModules,
  expandedModuleIds,
  onExpandAllModules,
  onCollapseAllModules,
  toolbarExtra,
}: CanvasToolbarProps): React.ReactElement {
  return (
    <div className="rc-toolbar">
      <button type="button" className="rc-tool" onClick={() => onZoomAt(1.2)} title="放大">
        ＋
      </button>
      <button type="button" className="rc-tool" onClick={() => onZoomAt(0.83)} title="缩小">
        －
      </button>
      <button type="button" className="rc-tool" onClick={onFit} title="适配窗口">
        ⤢
      </button>
      <span className="rc-zoom">{Math.round(scale * 100)}%</span>

      {!unifiedModules ? (
        <>
          <span className="rc-sep" />
          <button
            type="button"
            className={`rc-tool rc-dir ${direction === 'horizontal' ? 'active' : ''}`}
            onClick={() => onDirectionChange('horizontal')}
            title="横向排列（自左而右）"
          >
            ←→
          </button>
          <button
            type="button"
            className={`rc-tool rc-dir ${direction === 'vertical' ? 'active' : ''}`}
            onClick={() => onDirectionChange('vertical')}
            title="纵向排列（自上而下）"
          >
            ↕
          </button>
          {hasLaneDrags && (
            <button
              type="button"
              className="rc-tool rc-lane-reset"
              onClick={onResetLaneDrags}
              title="恢复入口、功能、基础层泳道的默认对齐位置"
            >
              复位泳道
            </button>
          )}
        </>
      ) : (
        <>
          <span className="rc-sep" />
          <div className="rp-mode" title="批量展开或收起画布中的所有业务模块">
            <button
              type="button"
              className={`rp-mode-btn ${
                unifiedModules.modules.length > 0 &&
                expandedModuleIds.size >= unifiedModules.modules.length
                  ? 'active'
                  : ''
              }`}
              onClick={onExpandAllModules}
            >
              全部展开
            </button>
            <button
              type="button"
              className={`rp-mode-btn ${expandedModuleIds.size === 0 ? 'active' : ''}`}
              onClick={onCollapseAllModules}
            >
              全部收起
            </button>
          </div>
        </>
      )}

      {toolbarExtra && <span className="rc-sep" />}
      {toolbarExtra}
    </div>
  );
}
