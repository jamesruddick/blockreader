import { type ReactNode, useState } from 'react';
import { Link, useParams, useSearchParams } from 'react-router';
import { get, messageOf, url } from '@/api/client';
import { useStatus } from '@/api/status';
import type { Block, Entry, TxSummary } from '@/api/types';
import { useData } from '@/api/use-data';
import { Button, buttonClass } from '@/components/button';
import { CopyButton } from '@/components/copy-button';
import { EntryTools } from '@/components/entry-tools';
import { FindingRow, JoinedRow } from '@/components/finding-row';
import { Icon } from '@/components/icon';
import { Facts, PageTitle, Section } from '@/components/page';
import { PreviewNotice } from '@/components/picture';
import { ErrorNote, Loading } from '@/components/state';
import { Transaction } from '@/components/transaction';
import { count, moment, size } from '@/lib/format';

function Step({ to, children, back = false }: { to: number | null; children: ReactNode; back?: boolean }) {
  const inside = (
    <>
      {back && <Icon name="back" className="size-4" />}
      {children}
      {!back && <Icon name="chevron" className="size-4" />}
    </>
  );
  if (to === null) {
    return (
      <span aria-disabled="true" className={`${buttonClass('quiet')} text-faint`}>
        {inside}
      </span>
    );
  }
  return (
    <Link to={`/block/${to}`} className={buttonClass()}>
      {inside}
    </Link>
  );
}

const onBlock = (note: Entry) => note.target.tx === null;
const onTx = (n: number) => (note: Entry) => note.target.tx === n && note.target.field === null;

function Transactions({ block, notes, onNote }: { block: Block; notes: Entry[]; onNote: (entry: Entry) => void }) {
  const [more, setMore] = useState<Block[]>([]);
  const [error, setError] = useState<string | null>(null);
  const pages = [block, ...more];
  const next = pages.at(-1)!.nextCursor;
  const load = () => {
    setError(null);
    get<Block>(url(`/blocks/${block.hash}`, { cursor: next }))
      .then(page => setMore(m => [...m, page]))
      .catch(e => setError(messageOf(e)));
  };
  return (
    <Section title={`${count(block.txCount)} ${block.txCount === 1 ? 'Transaction' : 'Transactions'}`}>
      <div className="border-t border-line">
        {pages
          .flatMap(page => page.txs)
          .map(tx => (
            <Transaction key={tx.index} block={block.hash} tx={tx} note={notes.find(onTx(tx.index)) ?? null} onNote={onNote} />
          ))}
      </div>
      {error && <ErrorNote message={error} onRetry={load} />}
      {next !== null && !error && (
        <div className="mt-6 flex justify-center">
          <Button onClick={load}>Load More</Button>
        </div>
      )}
    </Section>
  );
}

/** The transaction a link pointed to, which may be far down the list. */
function Chosen({ block, n, notes, onNote }: { block: Block; n: number; notes: Entry[]; onNote: (entry: Entry) => void }) {
  const listed: TxSummary | undefined = block.txs.find(tx => tx.index === n);
  const { data, error } = useData<Block>(listed ? null : url(`/blocks/${block.hash}`, { cursor: n }));
  const tx = listed ?? data?.txs[0];
  return (
    <Section title="Selected Transaction">
      <div className="border-t border-line">
        {tx ? (
          <Transaction block={block.hash} tx={tx} note={notes.find(onTx(n)) ?? null} onNote={onNote} startOpen />
        ) : error || data ? (
          <ErrorNote message={error ?? 'That block has no such transaction.'} />
        ) : (
          <Loading rows={1} />
        )}
      </div>
    </Section>
  );
}

function BlockView({ block, change }: { block: Block; change: (update: (block: Block) => Block) => void }) {
  const [params] = useSearchParams();
  const stopped = useStatus(s => s.stage === 'stopped');
  const chosen = params.get('tx');
  const save = (entry: Entry) => change(b => ({ ...b, notes: [...b.notes.filter(n => n.id !== entry.id), entry] }));
  return (
    <>
      <PageTitle title={`Block ${count(block.height)}`} />
      <nav aria-label="Blocks" className="mb-6 grid grid-cols-2 gap-2 sm:flex sm:flex-wrap">
        <Step to={block.previous} back>
          Previous
        </Step>
        <Step to={block.next}>Next</Step>
        <Step to={block.previousInteresting} back>
          Previous With Findings
        </Step>
        <Step to={block.nextInteresting}>Next With Findings</Step>
      </nav>
      <Facts
        items={[
          ['Time', moment(block.time)],
          ['Size', size(block.size)],
          [
            'Hash',
            <span key="hash" className="flex items-center gap-1">
              <span className="font-mono text-xs break-all">{block.hash}</span>
              <CopyButton text={block.hash} label="Copy Block Hash" compact />
            </span>,
          ],
        ]}
      />
      <div className="mt-6">
        <EntryTools place={{ block: block.hash }} entry={block.notes.find(onBlock) ?? null} onChange={save} />
      </div>
      {!block.scanned && (
        <p className="mt-6 rounded-md bg-shade px-4 py-3">
          {stopped ? 'This block was not scanned' : 'This block has not been scanned yet'}, so findings are not marked. You can still read its transactions.
        </p>
      )}
      {chosen !== null && /^\d{1,7}$/.test(chosen) && <Chosen key={chosen} block={block} n={Number(chosen)} notes={block.notes} onNote={save} />}
      {block.highlights.length > 0 && (
        <Section title="Highlights">
          <PreviewNotice />
          <ul className="border-t border-line">
            {block.highlights.map(f => (
              <FindingRow key={f.id} finding={f} />
            ))}
          </ul>
        </Section>
      )}
      {block.joined.length > 0 && (
        <Section title="Joined Items">
          <ul className="border-t border-line">
            {block.joined.map(item => (
              <JoinedRow key={item.hash} item={item} />
            ))}
          </ul>
        </Section>
      )}
      <Transactions block={block} notes={block.notes} onNote={save} />
    </>
  );
}

export function BlockPage() {
  const { id = '' } = useParams();
  const { data, error, reload, change } = useData<Block>(`/api/blocks/${encodeURIComponent(id)}`);
  if (data) return <BlockView key={data.hash} block={data} change={change} />;
  return (
    <>
      <PageTitle title="Block" />
      {error ? <ErrorNote message={error} onRetry={reload} /> : <Loading />}
    </>
  );
}
