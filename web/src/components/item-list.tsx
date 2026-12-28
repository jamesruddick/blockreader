import type { ReactNode } from 'react';
import type { usePages } from '@/api/use-pages';
import { Button } from './button';
import { ErrorNote, Loading } from './state';

interface Props<T extends object> {
  pages: ReturnType<typeof usePages<T>>;
  row: (item: T) => ReactNode;
  empty: ReactNode;
}

/** A list that loads one page at a time. */
export function ItemList<T extends object>({ pages, row, empty }: Props<T>) {
  const { items, hasMore, loading, error, more, reload } = pages;
  if (!items) return error ? <ErrorNote message={error} onRetry={reload} /> : <Loading />;
  return (
    <>
      {items.length === 0 ? empty : <ul className="border-t border-line">{items.map(row)}</ul>}
      {error && <ErrorNote message={error} onRetry={hasMore ? more : reload} />}
      {hasMore && !error && (
        <div className="mt-6 flex justify-center">
          <Button onClick={more} disabled={loading}>
            {loading ? 'Loading' : 'Load More'}
          </Button>
        </div>
      )}
    </>
  );
}
