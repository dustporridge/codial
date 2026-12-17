import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type React from 'react';
import type { TreeInterfaceImplRef, TreeInterfaceRef, TreeItem } from '@/domain/projectTree';

export interface InterfacePopoverState {
  interfaces: TreeInterfaceRef[];
  activeIndex: number;
  currentUnitId: string;
  anchorRect: { top: number; left: number; right: number; bottom: number };
}

interface InterfaceNavPopoverProps {
  state: InterfacePopoverState;
  onClose: () => void;
  onSelectInterfaceGraph: (unitItem: TreeItem) => void;
  onSelectMethod: (methodItem: TreeItem) => void;
  onLocateImpl: (impl: TreeInterfaceImplRef) => void;
}

export function InterfaceNavPopover({
  state,
  onClose,
  onSelectInterfaceGraph,
  onSelectMethod,
  onLocateImpl,
}: InterfaceNavPopoverProps): React.ReactElement | null {
  const [idx, setIdx] = useState(state.activeIndex);
  const popRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    setIdx(state.activeIndex);
    popRef.current?.focus({ preventScroll: true });
  }, [state]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (popRef.current && !popRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    document.addEventListener('mousedown', onDown);
    document.addEventListener('keydown', onKey);
    window.addEventListener('resize', onClose);
    return () => {
      document.removeEventListener('mousedown', onDown);
      document.removeEventListener('keydown', onKey);
      window.removeEventListener('resize', onClose);
    };
  }, [onClose]);

  const iface = state.interfaces[idx] ?? state.interfaces[0];
  if (!iface) return null;

  const vw = typeof window !== 'undefined' ? window.innerWidth : 1280;
  const vh = typeof window !== 'undefined' ? window.innerHeight : 800;
  const popWidth = Math.min(280, vw - 24);
  const preferLeft = state.anchorRect.left - popWidth - 8;
  const left =
    preferLeft >= 12
      ? preferLeft
      : Math.min(Math.max(12, state.anchorRect.right + 8), vw - popWidth - 12);
  const top = Math.max(12, Math.min(state.anchorRect.top - 8, vh - 372));

  return createPortal(
    <div
      ref={popRef}
      tabIndex={-1}
      className="cb-iface-popover"
      role="dialog"
      aria-label={`接口 ${iface.label} 关联信息`}
      style={{ top, left, width: popWidth }}
    >
      {state.interfaces.length > 1 && (
        <div className="cb-iface-tabs">
          {state.interfaces.map((item, i) => (
            <button
              key={item.id}
              type="button"
              className={`cb-iface-tab ${i === idx ? 'active' : ''}`}
              onClick={() => setIdx(i)}
            >
              {item.label}
            </button>
          ))}
        </div>
      )}

      <div className="cb-iface-head">
        <span className="cb-iface-stereo">«interface»</span>
        <strong className="cb-iface-name" title={iface.file ?? iface.label}>
          {iface.label}
        </strong>
      </div>

      <div className="cb-iface-section">
        <div className="cb-iface-sec-head">
          <span>实现类</span>
          <span className="cb-iface-sec-count">{iface.implementations.length}</span>
        </div>
        <div className="cb-iface-list">
          {iface.implementations.map((impl) => {
            const isCurrent = impl.id === state.currentUnitId;
            return (
              <button
                key={impl.id}
                type="button"
                className={`cb-iface-row ${isCurrent ? 'is-current' : ''}`}
                title={impl.file ?? impl.label}
                onClick={() => {
                  onClose();
                  onLocateImpl(impl);
                }}
              >
                <span className="cb-iface-dot">{isCurrent ? '●' : ''}</span>
                <span className="cb-sym-icon is-class">C</span>
                <span className="cb-iface-row-name">{impl.label}</span>
                {isCurrent && <span className="cb-iface-current-tag">当前</span>}
              </button>
            );
          })}
        </div>
      </div>

      {iface.methods.length > 0 && (
        <div className="cb-iface-section">
          <div className="cb-iface-sec-head">
            <span>接口方法</span>
            <span className="cb-iface-sec-count">{iface.methods.length}</span>
          </div>
          <div className="cb-iface-list">
            {iface.methods.map((m) => (
              <button
                key={m.id}
                type="button"
                className="cb-iface-row"
                title={m.signature ?? m.label}
                onClick={() => {
                  onClose();
                  onSelectMethod(m);
                }}
              >
                <span className="cb-sym-icon is-method">ƒ</span>
                <span className="cb-iface-row-name">{m.label}</span>
              </button>
            ))}
          </div>
        </div>
      )}

      <div className="cb-iface-foot">
        <button
          type="button"
          className="cb-iface-graph-btn"
          onClick={() => {
            onClose();
            onSelectInterfaceGraph(iface.unitItem);
          }}
        >
          查看接口关系图 ↗
        </button>
      </div>
    </div>,
    document.body,
  );
}
