import { useEffect, useState } from 'react';
import type { SetupTask } from '@/api/acp';

export function active(task?: SetupTask) {
  return !!task && ['running', 'saving', 'cancelling'].includes(task.status);
}

export function SetupProgress({ task, cancel }: { task: SetupTask; cancel: () => void }) {
  const [now, setNow] = useState(Date.now);
  const running = active(task);
  useEffect(() => {
    if (!running) return;
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [running, task.id]);
  const elapsed = Math.max(0, Math.floor((now - task.startedAt) / 1000));
  const percent = task.total
    ? Math.min(100, Math.floor((task.bytes * 100) / task.total))
    : undefined;
  return (
    <div className="setup-feedback" data-status={task.status}>
      <div role="status">
        {task.status === 'cancelling'
          ? '正在停止…'
          : task.status === 'saving' && task.stage !== 'uninstall'
            ? '保存配置…'
            : task.message}
        {running && <span> · {elapsed}s</span>}
      </div>
      {running && (
        <>
          <progress max={100} value={percent} aria-label="接入进度" />
          {task.bytes > 0 && (
            <small>
              {(task.bytes / 1048576).toFixed(1)} MB
              {percent !== undefined && (
                <>
                  {' '}
                  / {((task.total ?? 0) / 1048576).toFixed(1)} MB · {percent}%
                </>
              )}
            </small>
          )}
        </>
      )}
      <details>
        <summary>过程记录</summary>
        {task.log.map((line, i) => (
          <div key={i}>{line}</div>
        ))}
      </details>
      {task.status === 'running' && (
        <button type="button" className="btn sm" onClick={cancel}>
          取消
        </button>
      )}
    </div>
  );
}
