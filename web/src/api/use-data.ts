import { useCallback, useEffect, useState } from 'react';
import { cache } from './cache';
import { get, messageOf } from './client';

interface State<T> {
  key: string | null;
  data?: T;
  error?: string;
}

/** Loads one address. A cached answer is shown at once while a fresh one loads. */
export function useData<T>(address: string | null) {
  const [state, setState] = useState<State<T>>(() => ({ key: address, data: address ? cache.get<T>(address) : undefined }));
  const [round, setRound] = useState(0);
  // A different address must never show the previous one's answer.
  const shown: State<T> = state.key === address ? state : { key: address, data: address ? cache.get<T>(address) : undefined };

  // biome-ignore lint/correctness/useExhaustiveDependencies: a new round asks again
  useEffect(() => {
    if (!address) return;
    const abort = new AbortController();
    get<T>(address, abort.signal)
      .then(data => {
        cache.set(address, data);
        setState({ key: address, data });
      })
      .catch(error => {
        if (!abort.signal.aborted) setState({ key: address, data: cache.get<T>(address), error: messageOf(error) });
      });
    return () => abort.abort();
  }, [address, round]);

  const reload = useCallback(() => setRound(n => n + 1), []);
  const change = useCallback(
    (update: (data: T) => T) => {
      const current = address ? cache.get<T>(address) : undefined;
      if (!address || current === undefined) return;
      const data = update(current);
      cache.set(address, data);
      setState({ key: address, data });
    },
    [address],
  );
  return { data: shown.data, error: shown.error, reload, change };
}
