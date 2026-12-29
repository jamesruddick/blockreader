import { useEffect } from 'react';
import { createStore } from '@/lib/store';

const message = createStore<{ text: string } | null>(null);

/** Shows a short message and reads it out. */
export const say = (text: string) => message.set({ text });

export function Toast() {
  const current = message.use(m => m);
  useEffect(() => {
    if (!current) return;
    const timer = setTimeout(() => message.set(null), 5000);
    return () => clearTimeout(timer);
  }, [current]);
  return (
    <div role="status" className="pointer-events-none fixed inset-x-4 top-4 z-30 flex justify-center">
      {current && <p className="max-w-md rounded-lg bg-ink px-4 py-2.5 text-sm font-medium text-paper shadow-md">{current.text}</p>}
    </div>
  );
}
