import { type FormEvent, useEffect, useState } from 'react';
import { Link, useSearchParams } from 'react-router';
import { url } from '@/api/client';
import { useStatus } from '@/api/status';
import type { Finding, Lookup, Page, View } from '@/api/types';
import { useData } from '@/api/use-data';
import { Button, buttonClass } from '@/components/button';
import { FindingRow } from '@/components/finding-row';
import { PageTitle, Section } from '@/components/page';
import { PreviewNotice } from '@/components/picture';
import { Empty, ErrorNote, Loading } from '@/components/state';
import { count, viewName } from '@/lib/format';

const PATHS: Record<View, string> = { discoveries: '/', inscriptions: '/inscriptions', stamps: '/stamps' };
const EVERY = 'clear,possible,repeated,raw';
const FEW = 10;

function Match({ found }: { found: Lookup }) {
  if (found.block === null) {
    if (!found.unknownTx) return null;
    return (
      <Section title="Transaction Not Indexed">
        <p className="max-w-prose">
          Only transactions that hold something are indexed. If you know the block it is in, search for that block instead and open the transaction there.
        </p>
      </Section>
    );
  }
  return (
    <Section title="Exact Match">
      <div className="flex flex-wrap gap-2">
        {found.finding != null && (
          <Link to={`/finding/${found.finding}`} className={buttonClass('primary')}>
            Open Inscription
          </Link>
        )}
        {found.tx !== undefined ? (
          <Link to={`/block/${found.block}?tx=${found.tx}`} className={buttonClass(found.finding == null ? 'primary' : 'plain')}>
            Open Transaction in Block {count(found.block)}
          </Link>
        ) : (
          <Link to={`/block/${found.block}`} className={buttonClass('primary')}>
            Open Block {count(found.block)}
          </Link>
        )}
      </div>
    </Section>
  );
}

function Results({ q, view }: { q: string; view: View }) {
  const { data, error, reload } = useData<Page<Finding>>(url('/findings', { q, view, level: EVERY, limit: FEW }));
  return (
    <Section title={viewName[view]}>
      {!data && (error ? <ErrorNote message={error} onRetry={reload} /> : <Loading rows={2} />)}
      {data?.items.length === 0 && <p className="text-faint">No matching text.</p>}
      {data && data.items.length > 0 && (
        <ul className="border-t border-line">
          {data.items.map(f => (
            <FindingRow key={f.id} finding={f} />
          ))}
        </ul>
      )}
      {data?.next != null && (
        <Link to={`${PATHS[view]}?${new URLSearchParams({ q, level: EVERY })}`} className={`${buttonClass()} mt-4`}>
          Show All in {viewName[view]}
        </Link>
      )}
    </Section>
  );
}

export function SearchPage() {
  const [params, setParams] = useSearchParams();
  const q = params.get('q')?.trim() ?? '';
  const [typed, setTyped] = useState(q);
  useEffect(() => setTyped(q), [q]);
  const lookup = useData<Lookup>(q ? url('/lookup', { q }) : null);
  const previews = useStatus(s => s.previews);
  const isId = /^[0-9a-f]{64}(i\d+)?$/i.test(q);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (typed.trim()) setParams({ q: typed.trim() });
  };
  return (
    <>
      <PageTitle title="Search" />
      <search>
        <form onSubmit={submit} className="flex max-w-2xl flex-wrap gap-2">
          <label className="min-w-0 flex-1 basis-56">
            <span className="sr-only">Search For</span>
            <input
              className="field"
              type="search"
              maxLength={200}
              placeholder="Words, Block, or Transaction ID"
              value={typed}
              onChange={e => setTyped(e.target.value)}
              aria-describedby="search-help"
            />
          </label>
          <Button type="submit" look="primary">
            Search
          </Button>
        </form>
      </search>
      <p id="search-help" className="mt-2 max-w-prose text-sm text-faint">
        Enter words, a block height or hash, a transaction ID, or an inscription ID. Word searches cover the first 200 characters of each finding.
      </p>
      {q === '' && <Empty title="What Are You Looking For?">Try a name, a greeting, or a block that means something to you.</Empty>}
      {lookup.data && <Match found={lookup.data} />}
      {q !== '' && lookup.error && (
        <div className="mt-6">
          <ErrorNote message={lookup.error} onRetry={lookup.reload} />
        </div>
      )}
      {isId && lookup.data?.block === null && !lookup.data.unknownTx && <Empty title="Not Found">No block or transaction here has that ID.</Empty>}
      {q !== '' && !isId && (
        <>
          <div className="mt-8">
            <PreviewNotice />
          </div>
          {previews !== null && previews !== 'all' && (
            <p className="text-sm text-faint">Some Ordinals and Stamps text was removed to save space and cannot be searched.</p>
          )}
          {(['discoveries', 'inscriptions', 'stamps'] as const).map(view => (
            <Results key={view} q={q} view={view} />
          ))}
        </>
      )}
    </>
  );
}
