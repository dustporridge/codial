import { useEffect, useRef, useState } from 'react';
import { type SetupTask } from '@/api/acp';
import { active } from './SetupProgress';

interface UseAcpSetupTasksOptions {
  onCompleted: () => void;
  onOtherFinished: () => void;
  onPendingLoginDone: () => void;
}

export function useAcpSetupTasks({
  onCompleted,
  onOtherFinished,
  onPendingLoginDone,
}: UseAcpSetupTasksOptions) {
  const [tasks, setTasks] = useState<Record<string, SetupTask>>({});
  const pendingLoginRef = useRef<string | undefined>(undefined);
  const callbacksRef = useRef({ onCompleted, onOtherFinished, onPendingLoginDone });
  callbacksRef.current = { onCompleted, onOtherFinished, onPendingLoginDone };

  useEffect(() => {
    const events = new EventSource('/api/acp/tasks/events');
    const finished = new Set<number>();
    events.onmessage = ({ data }) => {
      const snapshot = JSON.parse(data) as Record<string, SetupTask>;
      setTasks(snapshot);
      for (const task of Object.values(snapshot)) {
        if (active(task) || finished.has(task.id)) continue;
        finished.add(task.id);
        if (task.status === 'completed') {
          callbacksRef.current.onCompleted();
          if (task.result?.ok && pendingLoginRef.current === task.agentId) {
            pendingLoginRef.current = undefined;
            callbacksRef.current.onPendingLoginDone();
          }
        } else {
          callbacksRef.current.onOtherFinished();
        }
      }
    };
    return () => events.close();
  }, []);

  return { tasks, pendingLoginRef };
}
