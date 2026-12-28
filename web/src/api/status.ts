import { createStore } from '@/lib/store';
import { cache } from './cache';
import { get, messageOf } from './client';
import type { Status } from './types';

const BUSY = 3000;
const CALM = 15_000;

interface State {
  status: Status | null;
  error: string | null;
}

const store = createStore<State>({ status: null, error: null });
let timer: ReturnType<typeof setTimeout> | undefined;

async function check() {
  clearTimeout(timer);
  try {
    const status = await get<Status>('/api/status');
    const before = store.get().status;
    // Findings are numbered anew after the index is rebuilt.
    if (before?.height != null && (status.height ?? -1) < before.height) cache.clear();
    const same = JSON.stringify(before) === JSON.stringify(status);
    store.set({ status: same ? before : status, error: null });
  } catch (error) {
    store.set({ ...store.get(), error: messageOf(error) });
  }
  schedule();
}

function schedule() {
  clearTimeout(timer);
  if (document.hidden) return;
  const { status, error } = store.get();
  const calm = !error && status?.stage === 'up-to-date' && !(status.search && !status.search.finished);
  timer = setTimeout(check, calm ? CALM : BUSY);
}

export function watchStatus() {
  check();
  document.addEventListener('visibilitychange', () => (document.hidden ? clearTimeout(timer) : check()));
}

export const refreshStatus = check;
/** Picks a value out of the status. It must be a plain value, or a part of the status itself. */
export const useStatus = <S>(select: (status: Status) => S): S | null => store.use(s => (s.status ? select(s.status) : null));
export const useStatusError = () => store.use(s => s.error);
