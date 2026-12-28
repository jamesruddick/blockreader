import { type ReactNode, useState } from 'react';
import { setBookmark } from '@/api/notes';
import type { Entry, Place } from '@/api/types';
import { moment } from '@/lib/format';
import { Button } from './button';
import { Icon } from './icon';
import { NoteEditor } from './note-editor';
import { ErrorNote } from './state';
import { say } from './toast';
import { useAction } from './use-action';

interface Props {
  place: Place;
  entry: Entry | null;
  onChange: (entry: Entry) => void;
  /** More buttons for the same row. */
  children?: ReactNode;
}

/** Bookmark and note for one thing. */
export function EntryTools({ place, entry, onChange, children }: Props) {
  const [editing, setEditing] = useState(false);
  const { busy, error, run } = useAction();
  const bookmarked = entry?.bookmarked ?? false;
  const toggle = () =>
    run(async () => {
      onChange(await setBookmark(place, !bookmarked));
      say(bookmarked ? 'Bookmark Removed' : 'Bookmarked');
    });
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap gap-2">
        <Button aria-pressed={bookmarked} disabled={busy} onClick={toggle}>
          <Icon name="bookmark" filled={bookmarked} />
          Bookmark
        </Button>
        {!editing && (
          <Button onClick={() => setEditing(true)}>
            <Icon name="note" />
            {entry?.body ? 'Edit Note' : 'Add Note'}
          </Button>
        )}
        {children}
      </div>
      {error && <ErrorNote message={error} />}
      {editing ? (
        <NoteEditor entry={entry?.deleted ? null : entry} place={place} onSaved={onChange} onClose={() => setEditing(false)} />
      ) : (
        entry?.body && (
          <div className="max-w-2xl rounded-md bg-shade px-4 py-3">
            <p className="whitespace-pre-wrap [overflow-wrap:anywhere]">{entry.body}</p>
            <p className="mt-1 text-xs text-faint">Changed {moment(entry.updated)}</p>
          </div>
        )
      )}
    </div>
  );
}
