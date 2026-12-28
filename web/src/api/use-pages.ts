import { useCallback, useEffect, useRef, useState } from 'react';
import { cache } from './cache';
import { get, messageOf } from './client';
import type { Page } from './types';

interface State<T> {
  key: string;
  data?: Page<T>;
  error?: string;
  loading: boolean;
}

const withCursor = (address: string, cursor: number) => `${address}${address.includes('?') ? '&' : '?'}cursor=${cursor}`;

/** Loads a list one page at a time. */
export function usePages<T extends object>(address: string, idOf: (item: T) => number | string) {
  const key = `pages:${address}`;
  const fresh = (): State<T> => ({ key, data: cache.get<Page<T>>(key), loading: false });
  const [state, setState] = useState<State<T>>(fresh);
  const [round, setRound] = useState(0);
  const shown = state.key === key ? state : fresh();
  const busy = useRef<AbortController | null>(null);
  const id = useRef(idOf);
  id.current = idOf;

  const save = useCallback(
    (data: Page<T>) => {
      cache.set(key, data);
      setState({ key, data, loading: false });
    },
    [key],
  );

  const load = useCallback(
    (cursor: number | null, before: T[]) => {
      busy.current?.abort();
      const abort = new AbortController();
      busy.current = abort;
      setState(s => ({ key, data: s.key === key ? s.data : cache.get(key), loading: true }));
      get<Page<T>>(cursor === null ? address : withCursor(address, cursor), abort.signal)
        .then(page => {
          const known = new Set(before.map(id.current));
          save({ items: [...before, ...page.items.filter(i => !known.has(id.current(i)))], next: page.next });
        })
        .catch(error => {
          if (!abort.signal.aborted) setState({ key, data: cache.get(key), error: messageOf(error), loading: false });
        });
      return abort;
    },
    [address, key, save],
  );

  useEffect(() => {
    if (round === 0 && cache.get(key)) return;
    load(null, []);
    return () => busy.current?.abort();
  }, [key, load, round]);

  const data = shown.data;
  const more = useCallback(() => {
    if (data && data.next !== null) load(data.next, data.items);
  }, [data, load]);
  /** Adds what was found since the end of the list was reached. */
  const extend = useCallback(() => {
    if (!data || data.next !== null) return;
    const last = data.items.at(-1);
    load(last ? Number(id.current(last)) : null, data.items);
  }, [data, load]);
  const reload = useCallback(() => setRound(n => n + 1), []);
  const change = useCallback(
    (update: (items: T[]) => T[]) => {
      const current = cache.get<Page<T>>(key);
      if (current) save({ ...current, items: update(current.items) });
    },
    [key, save],
  );

  return {
    items: data?.items,
    hasMore: data ? data.next !== null : false,
    loading: shown.loading,
    error: shown.error,
    more,
    extend,
    reload,
    change,
  };
}
