import { cache } from '@/api/cache';
import { undo } from '@/api/notes';
import type { HistoryItem } from '@/api/types';
import { usePages } from '@/api/use-pages';
import { Button } from '@/components/button';
import { ItemList } from '@/components/item-list';
import { PageTitle } from '@/components/page';
import { Empty, ErrorNote } from '@/components/state';
import { say } from '@/components/toast';
import { useAction } from '@/components/use-action';
import { moment, targetName } from '@/lib/format';

const idOf = (h: HistoryItem) => h.id;

function Row({ item, onUndone }: { item: HistoryItem; onUndone: () => void }) {
  const { busy, error, run } = useAction();
  const entry = item.after ?? item.before;
  const changed = item.before?.body !== item.after?.body;
  const run_undo = () =>
    run(async () => {
      await undo(item.id);
      cache.clear();
      say('Change Undone');
      onUndone();
    });
  return (
    <li className="flex flex-wrap items-start gap-x-4 gap-y-2 border-b border-line py-4">
      <div className="min-w-0 flex-1 basis-60">
        <p className="font-medium">{item.action}</p>
        <p className="text-sm text-faint">
          {moment(item.at)}
          {entry && `, ${targetName(entry.target)}`}
        </p>
        {changed && (
          <div className="mt-2 flex max-w-prose flex-col gap-1 text-sm [overflow-wrap:anywhere]">
            {item.before?.body && (
              <p className="line-clamp-4 whitespace-pre-line">
                <span className="text-faint">Before: </span>
                {item.before.body}
              </p>
            )}
            {item.after?.body && (
              <p className="line-clamp-4 whitespace-pre-line">
                <span className="text-faint">After: </span>
                {item.after.body}
              </p>
            )}
          </div>
        )}
        {error && (
          <div className="mt-2">
            <ErrorNote message={error} />
          </div>
        )}
      </div>
      {item.undone ? (
        <span className="py-2.5 text-sm text-faint">Undone</span>
      ) : (
        entry && (
          <Button disabled={busy} onClick={run_undo} aria-label={`Undo, ${item.action}, ${moment(item.at)}`}>
            Undo
          </Button>
        )
      )}
    </li>
  );
}

export function HistoryPage() {
  const pages = usePages<HistoryItem>('/api/history', idOf);
  return (
    <>
      <PageTitle title="History" />
      <p className="mb-5 max-w-prose text-faint">Every change to bookmarks, notes, corrections, and storage, newest first.</p>
      <ItemList
        pages={pages}
        row={item => <Row key={item.id} item={item} onUndone={pages.reload} />}
        empty={<Empty title="No Changes Yet">Bookmarks, notes, and corrections are listed here once someone makes them.</Empty>}
      />
    </>
  );
}
