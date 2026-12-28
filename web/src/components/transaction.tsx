import { useMemo, useState } from 'react';
import { get, messageOf, url } from '@/api/client';
import type { Entry, Span, TxDetail, TxField, TxSummary } from '@/api/types';
import { useData } from '@/api/use-data';
import { bitcoin, count, fieldName, plural, short, size } from '@/lib/format';
import { marksIn } from '@/lib/hex';
import { LevelBadge } from './badge';
import { Button, buttonClass } from './button';
import { CopyButton } from './copy-button';
import { Disclosure } from './disclosure';
import { EntryTools } from './entry-tools';
import { FindingRow } from './finding-row';
import { HexView } from './hex-view';
import { Icon } from './icon';
import { ErrorNote, Loading } from './state';

function FieldRow({ block, tx, field, spans }: { block: string; tx: number; field: TxField; spans: Span[] }) {
  const marks = useMemo(() => marksIn(spans, field.field), [spans, field.field]);
  const title = (
    <>
      <span className="font-medium">{fieldName(field.field)}</span>
      <span className="text-sm text-faint">
        {size(field.len)}
        {field.value !== null && `, ${bitcoin(field.value)}`}
      </span>
      {marks.length > 0 && <mark className="rounded-xs px-1.5 text-xs leading-6 font-semibold">Part of a Finding</mark>}
      <span className="basis-full truncate font-mono text-xs text-faint">{field.peek || 'Empty'}</span>
    </>
  );
  return <Disclosure title={title}>{() => <HexView block={block} tx={tx} field={field.field} marks={marks} />}</Disclosure>;
}

function Details({ block, summary, note, onNote }: { block: string; summary: TxSummary; note: Entry | null; onNote: (entry: Entry) => void }) {
  const path = `/blocks/${block}/tx/${summary.index}`;
  const { data, error, reload } = useData<TxDetail>(url(path));
  const [more, setMore] = useState<TxDetail[]>([]);
  const [failed, setFailed] = useState<string | null>(null);
  const spans = useMemo(() => data?.findings.flatMap(f => f.spans) ?? [], [data]);
  if (!data) return error ? <ErrorNote message={error} onRetry={reload} /> : <Loading rows={2} />;
  const pages = [data, ...more];
  const next = pages.at(-1)!.nextCursor;
  const load = () => {
    setFailed(null);
    get<TxDetail>(url(path, { cursor: next }))
      .then(page => setMore(m => [...m, page]))
      .catch(e => setFailed(messageOf(e)));
  };
  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-1 text-sm">
        <span className="min-w-0 font-mono text-xs break-all text-faint">{data.txid}</span>
        <CopyButton text={data.txid} label="Copy Transaction ID" compact />
      </div>
      <EntryTools place={{ block, tx: summary.index }} entry={note} onChange={onNote}>
        <a href={url(`${path}/raw`)} download className={buttonClass()}>
          <Icon name="download" />
          Download Raw
        </a>
      </EntryTools>
      {data.findings.length > 0 && (
        <ul className="border-t border-line" aria-label="Findings">
          {data.findings.map(f => (
            <FindingRow key={f.id} finding={f} />
          ))}
        </ul>
      )}
      <div>
        <h3 className="font-semibold">Fields</h3>
        {pages
          .flatMap(page => page.fields)
          .map(field => (
            <FieldRow key={field.field} block={block} tx={summary.index} field={field} spans={spans} />
          ))}
        {failed && <ErrorNote message={failed} />}
        {next !== null && (
          <Button className="mt-3" onClick={load}>
            Load More Fields
          </Button>
        )}
      </div>
    </div>
  );
}

interface Props {
  block: string;
  tx: TxSummary;
  note: Entry | null;
  onNote: (entry: Entry) => void;
  startOpen?: boolean;
}

export function Transaction({ block, tx, note, onNote, startOpen }: Props) {
  const title = (
    <>
      <span className={`min-w-28 tabular-nums ${tx.findings ? 'font-medium' : 'text-faint'}`}>
        {tx.index === 0 ? 'Coinbase' : `Transaction ${count(tx.index)}`}
      </span>
      <span className="font-mono text-xs text-faint">{short(tx.txid)}</span>
      <span className="text-sm text-faint">
        {plural(tx.inputs, 'input')}, {plural(tx.outputs, 'output')}, {size(tx.size)}
      </span>
      {tx.findings > 0 && (
        <span className="flex items-center gap-2 text-sm">
          <LevelBadge level={tx.level} />
          {plural(tx.findings, 'finding')}
        </span>
      )}
      {note && (note.bookmarked || note.body) && <Icon name={note.bookmarked ? 'bookmark' : 'note'} className="size-4" />}
    </>
  );
  return (
    <Disclosure title={title} startOpen={startOpen}>
      {() => <Details block={block} summary={tx} note={note} onNote={onNote} />}
    </Disclosure>
  );
}
