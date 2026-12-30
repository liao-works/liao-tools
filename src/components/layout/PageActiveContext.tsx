import { createContext, useContext, useRef } from 'react';
import type { MutableRefObject } from 'react';

export const PageActiveContext = createContext<boolean>(true);

/**
 * Returns whether the current kept-alive page (or tab) is actively visible.
 * Non-kept-alive pages always receive true.
 */
export function useIsPageActive(): boolean {
  return useContext(PageActiveContext);
}

/**
 * Ref mirror of useIsPageActive(), safe to read inside async callbacks
 * after awaits so completion handlers check live visibility.
 */
export function useIsPageActiveRef(): MutableRefObject<boolean> {
  const isActive = useIsPageActive();
  const ref = useRef(isActive);
  ref.current = isActive;
  return ref;
}
