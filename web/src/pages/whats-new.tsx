import { useEffect, useState } from 'react';
import { url } from '@/api/client';
import { useStatus } from '@/api/status';
import type { Finding } from '@/api/types';
import { usePages } from '@/api/use-pages';
import { Button } from '@/components/button';
import { FindingRow } from '@/components/finding-row';
import { ItemList } from '@/components/item-list';
import { PageTitle } from '@/components/page';
import { PreviewNotice } from '@/components/picture';
import { Empty } from '@/components/state';
import { count } from '@/lib/format';
import { lastSeen, markSeen } from '@/lib/last-visit';

const idOf = (f: Finding) => f.id;

export function WhatsNewPage() {
  const [visit] = useState(lastSeen);
  const [all, setAll] = useState(visit === 0);
  const [ordinals, setOrdinals] = useState(false);
  const [repeated, setRepeated] = useState(false);
  const height = useStatus(s => s.height);
  const first = useStatus(s => s.firstScan);
  const pages = usePages<Finding>(url('/new', { since: all ? '0' : visit, ordinals, repeated }), idOf);
  const loaded = pages.items !== undefined;
  const [at] = useState(() => ({ height: null as number | null }));

  // Only what was on screen counts as seen. Later arrivals wait behind the button.
  if (loaded && at.height === null) at.height = height;
  useEffect(() => {
    if (loaded && first !== null && at.height !== null) markSeen(at.height);
  }, [loaded, first, at.height]);
  const newer = at.height !== null && height !== null && height > at.height;

  return (
    <>
      <PageTitle title="What's New" />
      <p className="mb-5 max-w-prose text-faint">
        Clear findings from blocks that arrived after the first scan finished{first !== null && ` at block ${count(first)}`}. Each browser remembers its own
        last visit.
      </p>
      <PreviewNotice />
      <div className="mb-5 flex flex-wrap gap-2">
        <Button aria-pressed={!all} onClick={() => setAll(false)}>
          Since Your Last Visit
        </Button>
        <Button aria-pressed={all} onClick={() => setAll(true)}>
          Everything New
        </Button>
        <span className="mx-1 hidden w-px bg-line sm:block" />
        <Button aria-pressed={ordinals} onClick={() => setOrdinals(o => !o)}>
          Include Ordinals and Stamps
        </Button>
        <Button aria-pressed={repeated} onClick={() => setRepeated(r => !r)}>
          Include Repeated
        </Button>
      </div>
      {newer && (
        <Button
          className="mb-4 w-full"
          onClick={() => {
            at.height = height;
            markSeen(height);
            pages.reload();
          }}>
          Check the Latest Blocks
        </Button>
      )}
      <ItemList
        pages={pages}
        row={f => <FindingRow key={f.id} finding={f} />}
        empty={
          first === null ? (
            <Empty title="The First Scan Is Still Running">News starts once it has finished. Until then, everything is in Discoveries.</Empty>
          ) : (
            <Empty title={all ? 'No New Findings Yet' : 'Nothing New Since Your Last Visit'}>New blocks are checked every 30 seconds.</Empty>
          )
        }
      />
    </>
  );
}
