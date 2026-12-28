import type { ReactNode } from 'react';
import { Button } from './button';
import { Icon } from './icon';

export function ErrorNote({ message, onRetry }: { message: string; onRetry?: () => void }) {
  return (
    <div role="alert" className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-md border border-danger px-4 py-3">
      <Icon name="warning" className="size-5 text-danger" />
      <p className="min-w-0 flex-1 basis-52">{message}</p>
      {onRetry && <Button onClick={onRetry}>Try Again</Button>}
    </div>
  );
}

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="max-w-prose py-10">
      <p className="text-lg font-semibold">{title}</p>
      {children && <div className="mt-1 text-faint">{children}</div>}
    </div>
  );
}

/** Holds the place of rows that are loading. It only appears if loading takes a moment. */
export function Loading({ rows = 6 }: { rows?: number }) {
  return (
    <div className="animate-[appear_200ms_300ms_both]" role="status">
      <span className="sr-only">Loading</span>
      {Array.from({ length: rows }, (_, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: identical placeholders
        <div key={i} className="border-b border-line py-5" aria-hidden="true">
          <div className="h-5 w-3/5 rounded-sm bg-shade-strong" />
          <div className="mt-3 h-4 w-2/5 rounded-sm bg-shade" />
        </div>
      ))}
    </div>
  );
}
