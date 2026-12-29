import { type FormEvent, useId, useState } from 'react';
import { ApiError } from '@/api/client';
import { addNote, changeEntry } from '@/api/notes';
import type { Entry, Place } from '@/api/types';
import { count } from '@/lib/format';
import { Button } from './button';
import { ErrorNote } from './state';
import { say } from './toast';
import { useAction } from './use-action';

const MAX = 10_000;

interface Props {
  entry: Entry | null;
  /** What a first note is attached to. */
  place: Place | null;
  onSaved: (entry: Entry) => void;
  onClose: () => void;
}

export function NoteEditor({ entry, place, onSaved, onClose }: Props) {
  const [base, setBase] = useState(entry);
  const [body, setBody] = useState(entry?.body ?? '');
  const [newer, setNewer] = useState<Entry | null>(null);
  const { busy, error, run } = useAction();
  const field = useId();
  const length = [...body].length;

  const save = (over: Entry | null) =>
    run(async () => {
      try {
        const saved = over ? await changeEntry(over, { body }) : await addNote(place!, body);
        say(body.trim() ? 'Note Saved' : 'Note Removed');
        onSaved(saved);
        onClose();
      } catch (e) {
        if (!(e instanceof ApiError && e.code === 'conflict' && e.current)) throw e;
        setNewer(e.current);
      }
    });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    save(base);
  };

  return (
    <form onSubmit={submit} className="flex max-w-2xl flex-col gap-3">
      <div>
        <label htmlFor={field} className="mb-1 block text-sm font-medium">
          Note
        </label>
        {/* biome-ignore lint/a11y/noAutofocus: opened by a button just pressed */}
        <textarea id={field} autoFocus rows={5} className="field" value={body} onChange={e => setBody(e.target.value)} aria-describedby={`${field}-count`} />
        <p id={`${field}-count`} className={`text-xs tabular-nums ${length > MAX ? 'font-semibold text-danger' : 'text-faint'}`}>
          {count(length)} of {count(MAX)} characters. Anyone on this network can read and change it.
        </p>
      </div>
      {newer && (
        <div role="alert" className="rounded-lg border border-edge bg-shade px-4 py-3">
          <p className="font-semibold">Someone else changed this note first</p>
          <p className="mt-2 max-h-60 overflow-y-auto text-sm whitespace-pre-wrap [overflow-wrap:anywhere]">{newer.body || 'The newer version is empty.'}</p>
          <div className="mt-3 flex flex-wrap gap-2">
            <Button
              onClick={() => {
                setBase(newer);
                setBody(newer.body);
                setNewer(null);
              }}>
              Use the Newer Version
            </Button>
            <Button
              disabled={busy}
              onClick={() => {
                setBase(newer);
                setNewer(null);
                save(newer);
              }}>
              Replace It With Mine
            </Button>
          </div>
        </div>
      )}
      {error && <ErrorNote message={error} />}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" look="primary" disabled={busy || length > MAX || newer !== null || body === (base?.body ?? '')}>
          Save Note
        </Button>
        <Button onClick={onClose}>Cancel</Button>
      </div>
    </form>
  );
}
