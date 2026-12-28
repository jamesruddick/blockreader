import { useSyncExternalStore } from 'react';

/** A shared value that only re-renders what reads it. */
export function createStore<T>(initial: T) {
  let value = initial;
  const listeners = new Set<() => void>();
  const subscribe = (listener: () => void) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  };
  return {
    get: () => value,
    set(next: T) {
      if (Object.is(value, next)) return;
      value = next;
      for (const listener of listeners) listener();
    },
    /** `select` must return the same value while nothing changed. */
    use: <S>(select: (value: T) => S): S => useSyncExternalStore(subscribe, () => select(value)),
  };
}
