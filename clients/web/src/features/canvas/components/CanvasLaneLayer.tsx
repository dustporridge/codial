import type React from 'react';
import type { CanvasLaneSlot } from '@/features/canvas/layout/canvasMeta';
import {
  TRUNK_LANE_WINDOW_SIZE,
  type CanvasDirection,
  type TrunkLaneWindowMeta,
} from '@/features/canvas/layout/swimlaneWindow';

export interface CanvasLaneLayerProps {
  lanes: CanvasLaneSlot[];
  laneMetaMap: Record<string, TrunkLaneWindowMeta>;
  direction: CanvasDirection;
  draggingLane: string | null;
  draggingLaneScroll: string | null;
  onLaneHeadPointerDown: (layer: string, e: React.PointerEvent<HTMLDivElement>) => void;
  onLaneTrackPointerDown: (
    layer: string,
    meta: TrunkLaneWindowMeta,
    e: React.PointerEvent<HTMLDivElement>,
  ) => void;
  onLaneThumbPointerDown: (
    layer: string,
    meta: TrunkLaneWindowMeta,
    thumbRatio: number,
    e: React.PointerEvent<HTMLDivElement>,
  ) => void;
}

export function CanvasLaneLayer({
  lanes,
  laneMetaMap,
  direction,
  draggingLane,
  draggingLaneScroll,
  onLaneHeadPointerDown,
  onLaneTrackPointerDown,
  onLaneThumbPointerDown,
}: CanvasLaneLayerProps): React.ReactElement {
  return (
    <>
      {lanes.map((lane) => {
        const meta = laneMetaMap[lane.layer];
        const isVirtual = Boolean(meta?.virtualized);
        const cap = meta?.windowSize ?? TRUNK_LANE_WINDOW_SIZE;
        const maxOffset = meta ? Math.max(0, meta.filteredTotal - cap) : 0;
        const thumbRatio =
          meta && meta.filteredTotal > 0 ? Math.min(1, cap / meta.filteredTotal) : 1;
        const thumbHeightPct = Math.max(12, thumbRatio * 100);
        const thumbTopPct =
          maxOffset > 0 ? (meta!.start / maxOffset) * (100 - thumbHeightPct) : 0;
        const canDragLane = direction === 'horizontal';
        const isLaneDragging = draggingLane === lane.layer;
        return (
          <div
            key={lane.layer}
            data-lane-layer={lane.layer}
            className={`rc-lane-slot ${lane.empty ? 'is-empty' : ''} ${isVirtual ? 'is-virtualized' : ''} ${isLaneDragging ? 'is-dragging' : ''}`}
            style={{
              left: lane.x,
              top: lane.y,
              width: lane.w,
              height: lane.h,
            }}
          >
            <div
              className={`rc-lane-head ${canDragLane ? 'is-draggable' : ''}`}
              title={canDragLane ? '按住拖动可移动该泳道位置，周边节点将自动重排' : undefined}
              onPointerDown={(e) => onLaneHeadPointerDown(lane.layer, e)}
            >
              {canDragLane && (
                <span className="rc-lane-grip" aria-hidden="true">
                  ⋮⋮
                </span>
              )}
              <span>
                {lane.label}
                {isVirtual && meta ? (
                  <em className="rc-lane-range">
                    {` ${meta.start + 1}-${meta.end}/${meta.filteredTotal}`}
                  </em>
                ) : lane.empty ? (
                  ' · 无'
                ) : null}
              </span>
            </div>
            {lane.contractSplit !== undefined && (
              <div className="rc-contract-divider" style={{ left: lane.contractSplit }}>
                <span>契约</span><span>实现</span>
              </div>
            )}
            {isVirtual && meta && maxOffset > 0 && direction === 'horizontal' && (
              <div
                className={`rc-lane-scrollbar ${draggingLaneScroll === lane.layer ? 'is-dragging' : ''}`}
                data-lane-scrollbar={lane.layer}
                title="上下滑动查看泳道中更多节点"
                onPointerDown={(e) => onLaneTrackPointerDown(lane.layer, meta, e)}
              >
                <div
                  className="rc-lane-scrollbar-thumb"
                  style={{
                    top: `${thumbTopPct}%`,
                    height: `${thumbHeightPct}%`,
                  }}
                  onPointerDown={(e) => onLaneThumbPointerDown(lane.layer, meta, thumbRatio, e)}
                />
              </div>
            )}
          </div>
        );
      })}
    </>
  );
}
