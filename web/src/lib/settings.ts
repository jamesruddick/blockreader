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

/** Blurred previews, none, or whole images at once. Null until someone has read the warning and chosen. */
type Choice = 'on' | 'off' | 'images';

const saved = recall('previews');
const previews = createStore<Choice | null>(saved === 'on' || saved === 'off' || saved === 'images' ? saved : null);

export const usePreviewChoice = () => previews.use(v => v);

export function choosePreviews(choice: Choice) {
  remember('previews', choice);
  previews.set(choice);
}
