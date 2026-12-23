import type React from 'react';
import { useAppState } from '@/state/context';

export function ModalHost(): React.ReactElement | null {
  const state = useAppState();
  if (!state.modal) return null;
  return null;
}
