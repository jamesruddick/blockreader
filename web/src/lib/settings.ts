import { createStore } from './store';

/** Reads and writes this browser's storage, which can be turned off. */
export function remember(key: string, value: string) {
  try {
    localStorage.setItem(`blockreader.${key}`, value);
  } catch {
    // The choice then lasts until the page is closed.
  }
}

export function recall(key: string): string | null {
  try {
    return localStorage.getItem(`blockreader.${key}`);
  } catch {
    return null;
  }
}

/** Whether to show blurred previews. Null until someone has read the warning and chosen. */
export type PreviewChoice = 'on' | 'off' | null;

const saved = recall('previews');
const previews = createStore<PreviewChoice>(saved === 'on' || saved === 'off' ? saved : null);

export const usePreviewChoice = () => previews.use(v => v);

export function choosePreviews(choice: 'on' | 'off') {
  remember('previews', choice);
  previews.set(choice);
}
