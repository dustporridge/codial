import { useCallback, useEffect, useRef, useState } from 'react';
import type React from 'react';
import { api } from '@/api/client';
import { useAppActions, useAppState } from '@/state/context';
import { computeButtonAnchor } from '@/features/workbench/ResourcePicker';

interface AddResourceModalProps {
  onClose: () => void;
}

/**
 * 统一的「添加工程 / 数据库」弹窗 —— 从工程目录栏右侧的「+」唤起。
 */
export function AddResourceModal({ onClose }: AddResourceModalProps): React.ReactElement {
  const state = useAppState();
  const actions = useAppActions();

  const [manualPath, setManualPath] = useState('');
  const [picking, setPicking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const pickBtnRef = useRef<HTMLButtonElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      if (e.key === 'Escape' && !picking) onClose();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [onClose, picking]);

  const pickProjectDir = useCallback(async (): Promise<void> => {
    setError(null);
    setPicking(true);
    try {
      const anchor = computeButtonAnchor(pickBtnRef.current);
      const result = await api.pickDirectory('选择工程目录', undefined, anchor);
      if (result.error) {
        setError(result.error);
        inputRef.current?.focus();
        return;
      }
      if (result.cancelled || !result.path) return;
      await actions.addProject(result.path);
      actions.reportError(null);
      onClose();
    } catch (e) {
      setError((e as Error).message);
      inputRef.current?.focus();
    } finally {
      setPicking(false);
    }
  }, [actions, onClose]);

  const submitManualPath = useCallback(async (): Promise<void> => {
    const target = manualPath.trim();
    if (!target || picking) return;
    setError(null);
    setPicking(true);
    try {
      await actions.addProject(target);
      actions.reportError(null);
      onClose();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setPicking(false);
    }
  }, [manualPath, picking, actions, onClose]);

  const openDatabaseModal = (): void => {
    onClose();
    actions.openModal({ kind: 'connection' });
  };

  return (
    <div
      className="modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="add-resource-title"
      onClick={(e) => {
        if (e.target === e.currentTarget && !picking) onClose();
      }}
    >
      <div className="modal-box add-resource-modal">
        <header>
          <h3 id="add-resource-title">添加工程或资源</h3>
          <button
            type="button"
            className="btn-icon sm"
            title="关闭"
            disabled={picking}
            onClick={onClose}
          >
            ×
          </button>
        </header>

        {error && <div className="error-box">{error}</div>}

        <div className="add-resource-body">
          <section className="add-resource-section">
            <div className="add-resource-head">
              <h4>添加工程目录</h4>
              <span className="add-resource-hint">选择本地代码仓库目录，自动识别技术栈并扫描</span>
            </div>
            <div className="add-resource-row">
              <button
                ref={pickBtnRef}
                type="button"
                className="btn primary"
                disabled={picking || state.scanning}
                onClick={() => void pickProjectDir()}
              >
                {picking ? '正在添加…' : '选择本地目录…'}
              </button>
            </div>
            <div className="add-resource-divider">或手动输入 / 粘贴工程路径</div>
            <div className="add-resource-row">
              <input
                ref={inputRef}
                className="add-resource-input"
                value={manualPath}
                onChange={(e) => setManualPath(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') void submitManualPath();
                }}
                placeholder="例如 D:\work\order-service"
                disabled={picking || state.scanning}
              />
              <button
                type="button"
                className="btn"
                disabled={picking || state.scanning || !manualPath.trim()}
                onClick={() => void submitManualPath()}
              >
                添加
              </button>
            </div>
          </section>

          <section className="add-resource-section">
            <div className="add-resource-head">
              <h4>添加数据库连接</h4>
              <span className="add-resource-hint">配置数据库连接以生成表结构快照并关联代码</span>
            </div>
            <div className="add-resource-row">
              <button
                type="button"
                className="btn"
                disabled={picking}
                onClick={openDatabaseModal}
              >
                ⛁ 配置数据库连接…
              </button>
            </div>
          </section>
        </div>

        <footer>
          <div className="modal-actions">
            <button type="button" className="btn" disabled={picking} onClick={onClose}>
              取消
            </button>
          </div>
        </footer>
      </div>
    </div>
  );
}
