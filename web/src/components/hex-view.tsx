import { memo, useMemo, useState } from 'react';
import { get, messageOf, url } from '@/api/client';
import type { FieldPart } from '@/api/types';
import { useData } from '@/api/use-data';
import { count, fieldName, size } from '@/lib/format';
import { bytesOf, offsets, type Range, runs } from '@/lib/hex';
import { Button } from './button';
import { CopyButton } from './copy-button';
import { ErrorNote, Loading } from './state';

const PANE = 'overflow-x-auto rounded-md bg-shade px-3 py-3 font-mono text-[0.8125rem] leading-5';

const Part = memo(function Part({ part, marks }: { part: FieldPart; marks: Range[] }) {
  const [all, rows] = useMemo(() => {
    const bytes = bytesOf(part.hex);
    return [runs(bytes, part.offset, marks), offsets(bytes.length, part.offset)];
  }, [part, marks]);
  const show = (name: 'hex' | 'text') => all.map(run => (run.marked ? <mark key={run.from}>{run[name]}</mark> : <span key={run.from}>{run[name]}</span>));
  return (
    <div className="grid gap-2 xl:grid-cols-[minmax(0,1fr)_max-content]">
      {/* biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling box has to be reachable by keyboard */}
      <section className={`${PANE} flex gap-4`} tabIndex={0} aria-label={`Hex From Byte ${count(part.offset)}`}>
        <pre className="text-faint select-none" aria-hidden="true">
          {rows}
        </pre>
        <pre>{show('hex')}</pre>
      </section>
      {/* biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling box has to be reachable by keyboard */}
      <section className={PANE} tabIndex={0} aria-label={`Text From Byte ${count(part.offset)}`}>
        <pre>{show('text')}</pre>
      </section>
    </div>
  );
});

/** One field of a transaction as hex and text, with the bytes of findings marked. */
export function HexView({ block, tx, field, marks }: { block: string; tx: number; field: string; marks: Range[] }) {
  const path = `/blocks/${block}/tx/${tx}/fields/${field}`;
  // Large fields start where the first finding does.
  const [start] = useState(() => Math.floor((marks[0]?.start ?? 0) / 4096) * 4096);
  const first = useData<FieldPart>(url(path, { offset: start || null }));
  const [rest, setRest] = useState<FieldPart[]>([]);
  const [error, setError] = useState<string | null>(null);
  if (!first.data) return first.error ? <ErrorNote message={first.error} onRetry={first.reload} /> : <Loading rows={1} />;

  const parts = [first.data, ...rest].sort((a, b) => a.offset - b.offset);
  const before = parts[0]!.offset;
  const next = parts.at(-1)!.next;
  const load = (offset: number) => {
    setError(null);
    get<FieldPart>(url(path, { offset }))
      .then(part => setRest(r => (r.some(p => p.offset === part.offset) ? r : [...r, part])))
      .catch(e => setError(messageOf(e)));
  };
  return (
    <div className="flex flex-col gap-3">
      {before > 0 && (
        <div>
          <Button onClick={() => load(Math.max(0, before - 4096))}>Load Earlier Bytes</Button>
        </div>
      )}
      {parts.map(part => (
        <Part key={part.offset} part={part} marks={marks} />
      ))}
      {error && <ErrorNote message={error} />}
      <div className="flex flex-wrap gap-2">
        {next !== null && (
          <Button look="primary" onClick={() => load(next)}>
            Load More ({size(next)} of {size(first.data.len)})
          </Button>
        )}
        <CopyButton text={parts.map(p => p.hex).join('')} label={first.data.next === null && before === 0 ? 'Copy Hex' : 'Copy Loaded Hex'} />
      </div>
      <p className="sr-only">{fieldName(field)}</p>
    </div>
  );
}
