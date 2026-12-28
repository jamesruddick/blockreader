const MAX_ENTRIES = 60;
const entries = new Map<string, unknown>();

/** Recent answers, so going back shows a page at once and in the same place. */
export const cache = {
  get: <T>(key: string) => entries.get(key) as T | undefined,
  set(key: string, value: unknown) {
    entries.delete(key);
    entries.set(key, value);
    const oldest = entries.keys().next().value;
    if (entries.size > MAX_ENTRIES && oldest !== undefined) entries.delete(oldest);
  },
  clear: () => entries.clear(),
};
