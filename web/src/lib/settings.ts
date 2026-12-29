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
