import type React from 'react';
import { TONED_UML_MARKERS, type CanvasEdge } from '@/features/canvas/layout/canvasMeta';
import type { RenderEdgeItem } from '@/features/canvas/hooks/useCanvasEdgeRouting';

export function CanvasMarkerDefs(): React.ReactElement {
  return (
    <svg className="rc-marker-defs" width="0" height="0" aria-hidden="true">
      <defs>
        {TONED_UML_MARKERS.map((m) => (
          <marker
            key={m.id}
            id={m.id}
            viewBox="0 0 10 10"
            refX="9"
            refY="5"
            markerWidth="7"
            markerHeight="7"
            orient="auto-start-reverse"
          >
            {m.shape === 'triangle' ? (
              <path d="M 0 0 L 10 5 L 0 10 z" fill={m.fill} stroke={m.stroke} strokeWidth="1" />
            ) : m.shape === 'diamond' ? (
              <path d="M 5 0 L 10 5 L 5 10 L 0 5 z" fill={m.fill} stroke={m.stroke} strokeWidth="1" />
            ) : (
              <path d="M 0 0 L 10 5 L 0 10 z" fill={m.fill} />
            )}
          </marker>
        ))}
      </defs>
    </svg>
  );
}

export interface CanvasEdgeLayerProps {
  bounds: { w: number; h: number };
  renderEdges: RenderEdgeItem[];
  onClearSelection: () => void;
  onHoverEdge: (key: string | null) => void;
  onEdgeClick: (key: string, edge: CanvasEdge) => void;
}

export function CanvasEdgeLayer({
  bounds,
  renderEdges,
  onClearSelection,
  onHoverEdge,
  onEdgeClick,
}: CanvasEdgeLayerProps): React.ReactElement {
  return (
    <svg className="rc-edges" width={bounds.w} height={bounds.h}>
      {renderEdges.map(({ e, key, route, label, semantics, marker, labelPos, isSelected, isHovered, isDimmed }) => (
        <g
          key={key}
          className={`rc-edge-group rc-tone-${semantics}${isSelected ? ' is-selected' : ''}${
            isHovered ? ' is-hovered' : ''
          }${isDimmed ? ' is-dimmed' : ''}`}
        >
          <path
            d={route.d}
            className="rc-edge-hit"
            onPointerDown={(ev) => {
              ev.stopPropagation();
              onClearSelection();
            }}
            onMouseEnter={() => onHoverEdge(key)}
            onMouseLeave={() => onHoverEdge(null)}
            onClick={(ev) => {
              ev.stopPropagation();
              onEdgeClick(key, e);
            }}
          />
          <path
            d={route.d}
            className={`rc-edge rc-edge-${semantics} ${e.kind}`}
            markerEnd={marker ? `url(#${marker})` : undefined}
          />
          {label && labelPos && (
            <text
              x={labelPos.x}
              y={labelPos.y}
              className="rc-edge-label"
              textAnchor="middle"
            >
              {label}
            </text>
          )}
        </g>
      ))}
    </svg>
  );
}
