import { useEffect, useRef } from 'react';
import type React from 'react';
import { acpApi, type SetupTask } from '@/api/acp';
import { active } from './SetupProgress';

interface AgentLoginModalProps {
  agentId: string;
  agentName: string;
  task?: SetupTask;
  onClose: () => void;
  onFetchMethods: (id: string) => void;
  onAuthenticate: (id: string, methodId: string) => void;
  onError: (message: string) => void;
}

function describeAuthMethod(agentId: string, methodId: string, fallbackName: string, terminal: boolean) {
  if (agentId === 'gemini') {
    if (methodId === 'oauth-personal') {
      return {
        title: '使用 Google 账号登录',
        desc: '打开浏览器完成 Google OAuth 授权，成功后自动设为 Gemini CLI 默认认证方式。',
      };
    }
    if (methodId === 'gemini-api-key') {
      return {
        title: '使用 Gemini API Key',
        desc: '通过本机 GEMINI_API_KEY 环境变量认证。',
      };
    }
    if (methodId === 'vertex-ai') {
      return {
        title: 'Vertex AI',
        desc: '面向已开通 Google Cloud 项目与计费的企业账号。',
      };
    }
  }
  return {
    title: fallbackName,
    desc: terminal ? '将打开本机官方登录终端完成授权。' : '通过该平台官方授权流程登录。',
  };
}

export function AgentLoginModal({
  agentId,
  agentName,
  task,
  onClose,
  onFetchMethods,
  onAuthenticate,
  onError,
}: AgentLoginModalProps): React.ReactElement {
  const requestedRef = useRef<string | null>(null);
  const initialTaskIdRef = useRef<number | undefined>(task?.id);

  useEffect(() => {
    if (requestedRef.current === agentId) return;
    requestedRef.current = agentId;
    if (!active(task)) {
      onFetchMethods(agentId);
    }
  }, [agentId, onFetchMethods, task]);

  // 仅当本次弹窗打开后新完成的验证任务成功时，自动关闭弹窗
  useEffect(() => {
    if (
      task &&
      task.id !== initialTaskIdRef.current &&
      task.status === 'completed' &&
      task.result?.ok
    ) {
      onClose();
    }
  }, [task, onClose]);

  const busy = active(task);
  const methods = task?.result?.authMethods ?? [];
  const launchableMethods = methods.filter((m) => !m.terminal || m.launchable);
  const hasUnlaunchableTerminal = methods.some((m) => m.terminal && !m.launchable);

  return (
    <div
      className="acp-login-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={`登录 ${agentName}`}
      onClick={(e) => {
        if (e.target === e.currentTarget && !busy) onClose();
      }}
    >
      <div className="acp-login-modal">
        <div className="acp-login-modal-head">
          <div>
            <h4>登录 {agentName}</h4>
            <span className="acp-modal-sub">
              {agentId === 'antigravity'
                ? '将调用官方授权流程；若需更换本机已登录账号，请先在登出时勾选「同时登出本机 CLI」。'
                : '使用 Codial 独立账号空间，可登录与本机 CLI 不同的账号，互不干扰。'}
            </span>
          </div>
          <button
            type="button"
            className="btn-icon sm"
            title="关闭"
            onClick={onClose}
          >
            ×
          </button>
        </div>

        <div className="acp-login-modal-body">
          {task?.result?.error && !busy && (
            <div className="error-box" role="alert" style={{ whiteSpace: 'pre-wrap' }}>
              {task.result.error}
            </div>
          )}

          {launchableMethods.length > 0 ? (
            <div className="acp-login-methods">
              {launchableMethods.map((m) => {
                const copy = describeAuthMethod(agentId, m.id, m.name, m.terminal);
                return (
                  <button
                    key={m.id}
                    type="button"
                    className="acp-login-method-item"
                    disabled={busy}
                    onClick={() => onAuthenticate(agentId, m.id)}
                  >
                    <div className="acp-login-method-text">
                      <strong>{copy.title}</strong>
                      <span>{copy.desc}</span>
                    </div>
                    <span className="acp-login-method-action">
                      {m.terminal ? '打开终端 →' : '登录 →'}
                    </span>
                  </button>
                );
              })}
            </div>
          ) : busy ? (
            <div className="acp-empty">正在读取 {agentName} 支持的登录方式…</div>
          ) : hasUnlaunchableTerminal || task?.result?.authRequired ? (
            <div className="acp-login-banner">
              当前平台仅支持在服务端终端完成官方 CLI 登录，完成后可回到列表点击「一键登录」。
            </div>
          ) : (
            <div className="acp-empty">
              {task?.status === 'failed'
                ? '读取登录方式失败，可检查上方过程记录或网络代理后重试。'
                : '暂未获取到可用登录方式。'}
            </div>
          )}
        </div>

        <div className="acp-login-modal-foot">
          <button
            type="button"
            className="btn sm"
            disabled={busy}
            onClick={() => onFetchMethods(agentId)}
          >
            ↻ 重新获取方式
          </button>
          <div style={{ display: 'inline-flex', gap: 6 }}>
            {busy && task && (
              <button
                type="button"
                className="btn sm"
                onClick={() =>
                  void acpApi.cancelSetup(task.id).catch((e) => onError((e as Error).message))
                }
              >
                取消
              </button>
            )}
            <button type="button" className="btn sm" onClick={onClose}>
              关闭
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
