import type React from 'react';
import {
  UML_LEGEND_LEN,
  UML_MARKER_OF,
  UML_RELATION_LABEL,
  type CanvasEdgeKind,
} from '@/features/canvas/layout/canvasMeta';

export interface CanvasLegendProps {
  umlKinds: CanvasEdgeKind[];
}

export function CanvasLegend({ umlKinds }: CanvasLegendProps): React.ReactElement {
  return (
    <div className="rc-legend">
      <span className="rc-legend-item rc-layer-entry">入口层</span>
      <span className="rc-legend-item rc-layer-function">核心层</span>
      <span className="rc-legend-item rc-layer-foundation">出口层</span>
      <span className="rc-legend-item rc-layer-data">数据体</span>
      <span className="rc-legend-item rc-layer-support">支撑层</span>
      <span className="rc-legend-item rc-layer-table">表</span>
      <span className="rc-legend-sep" />
      <span className="rc-legend-item rc-legend-method">
        <i className="rc-legend-dot rc-legend-dot-active" />
        链路上
      </span>
      <span className="rc-legend-item rc-legend-method">
        <i className="rc-legend-dot rc-legend-dot-sibling" />
        同文件其它方法
      </span>

      {umlKinds.length > 0 && (
        <>
          <span className="rc-legend-sep" />
          {umlKinds.map((k) => (
            <span
              key={k}
              className="rc-legend-item rc-legend-relation"
              title={UML_RELATION_LABEL[k] ?? k}
            >
              <svg width="22" height="10" className="rc-legend-svg">
                <path
                  d={`M 1 5 L ${UML_LEGEND_LEN - 8} 5`}
                  className={`rc-edge ${k}`}
                  markerEnd={`url(#${UML_MARKER_OF[k]})`}
                />
              </svg>
              {UML_RELATION_LABEL[k]}
            </span>
          ))}
        </>
      )}
    </div>
  );
}
