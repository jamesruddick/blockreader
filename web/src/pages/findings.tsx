import { useCallback, useEffect, useId, useRef } from 'react';
import { useSearchParams } from 'react-router';
import { url } from '@/api/client';
import { useStatus } from '@/api/status';
import type { Finding, View } from '@/api/types';
import { usePages } from '@/api/use-pages';
import { Button } from '@/components/button';
import { DensityStrip } from '@/components/density-strip';
import { ExportLinks } from '@/components/export-links';
import { Filters, levelsOf } from '@/components/filters';
import { FindingRow } from '@/components/finding-row';
import { ItemList } from '@/components/item-list';
import { PageTitle } from '@/components/page';
import { PreviewNotice } from '@/components/picture';
import { ScanProgress } from '@/components/scan-progress';
import { Select } from '@/components/select';
import { Empty } from '@/components/state';
import { count, LEVELS, viewName } from '@/lib/format';

const NAMES = ['q', 'level', 'kind', 'from', 'to', 'order'];
const idOf = (f: Finding) => f.id;
const ORDERS = [
  { value: '', label: 'Oldest First' },
  { value: 'newest', label: 'Newest First' },
];

const numberIn = (params: URLSearchParams, name: string) => {
  const value = params.get(name);
  return value && Number.isFinite(Number(value)) ? Number(value) : null;
};

/** The Discoveries, Inscriptions and Stamps lists. */
export function FindingsPage({ view }: { view: View }) {
  const [params, setParams] = useSearchParams();
  const filters = Object.fromEntries(NAMES.map(name => [name, params.get(name)]));
  const pages = usePages<Finding>(url('/findings', { view, ...filters }), idOf);
  const levels = levelsOf(params);
  const total = useStatus(s => LEVELS.reduce((sum, level, i) => sum + (levels.includes(level) ? s.totals[view][i]! : 0), 0));
  const scanning = useStatus(s => s.stage !== 'up-to-date') ?? true;
  const previews = useStatus(s => s.previews);
  const newest = params.get('order') === 'newest';
  const order = useId();

  const change = useCallback(
    (changes: Record<string, string>) =>
      setParams(old => {
        const next = new URLSearchParams(old);
        for (const [name, value] of Object.entries(changes)) {
          if (value.trim()) next.set(name, value.trim());
          else next.delete(name);
        }
        return next;
      }),
    [setParams],
  );

  // New results join the end of the list by themselves. At the top they would move what is being read.
  const seen = useRef(total);
  const { extend, reload } = pages;
  // biome-ignore lint/correctness/useExhaustiveDependencies: only a new total means new results
  useEffect(() => {
    if (total === null || total === seen.current) return;
    if (seen.current === null) seen.current = total;
    else if (!newest) {
      seen.current = total;
      extend();
    }
  }, [total]);
  const waiting = newest && total !== null && seen.current !== null && total > seen.current;
  const filtered = ['q', 'kind', 'from', 'to'].some(name => params.get(name));

  return (
    <>
      <PageTitle title={viewName[view]}>
        <ExportLinks label="Export List" query={{ view, ...filters }} />
      </PageTitle>
      <ScanProgress />
      <PreviewNotice />
      <DensityStrip
        view={view}
        level={params.get('level')}
        from={numberIn(params, 'from')}
        to={numberIn(params, 'to')}
        onJump={bin => change(newest ? { from: '', to: String(bin.to) } : { from: String(bin.from), to: '' })}
      />
      <Filters params={params} onChange={change} />
      {filters.q && view !== 'discoveries' && previews !== 'all' && (
        <p className="mb-4 max-w-prose text-sm text-faint">Some text previews were removed to save space, so this search may miss results.</p>
      )}
      <div className="mb-3 flex flex-wrap items-center justify-between gap-x-6 gap-y-2">
        <p className="text-sm text-faint tabular-nums" aria-live="off">
          {total === null
            ? '\u00a0'
            : `${count(total)} ${levels.length === 4 ? 'findings' : 'findings at this level'} in the whole chain${scanning ? ' so far' : ''}`}
        </p>
        <div className="flex items-center gap-2">
          <span id={order} className="text-sm font-medium">
            Order
          </span>
          <Select labelledBy={order} value={params.get('order') ?? ''} choices={ORDERS} onChange={value => change({ order: value })} />
        </div>
      </div>
      {waiting && (
        <Button
          look="primary"
          className="mb-4 w-full"
          onClick={() => {
            seen.current = total;
            reload();
          }}>
          Show New Findings
        </Button>
      )}
      <ItemList
        pages={pages}
        row={f => <FindingRow key={f.id} finding={f} />}
        empty={
          <Empty title={filtered ? 'Nothing Matches These Filters' : 'Nothing Found Yet'}>
            {filtered ? 'Try another level or a wider range of blocks.' : scanning ? 'Results appear here as the scan goes on.' : 'Try another level.'}
          </Empty>
        }
      />
    </>
  );
}
