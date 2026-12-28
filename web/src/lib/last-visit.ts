import { recall, remember } from './settings';
import { createStore } from './store';

const saved = Number(recall('last-seen'));
const seen = createStore(Number.isSafeInteger(saved) && saved > 0 ? saved : 0);

/** The newest block this browser has already been shown news up to. */
export const useLastSeen = () => seen.use(v => v);
export const lastSeen = seen.get;

export function markSeen(height: number) {
  if (height <= seen.get()) return;
  remember('last-seen', String(height));
  seen.set(height);
}
