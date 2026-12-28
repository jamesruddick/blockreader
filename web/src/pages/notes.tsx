import { type ReactNode, useState } from 'react';
import { Link, useSearchParams } from 'react-router';
import { url } from '@/api/client';
import { changeEntry, deleteEntry } from '@/api/notes';
import type { Entry, ListedEntry } from '@/api/types';
import { usePages } from '@/api/use-pages';
import { Button, buttonClass } from '@/components/button';
import { ChainText } from '@/components/chain-text';
import { ExportLinks } from '@/components/export-links';
import { Icon } from '@/components/icon';
import { ItemList } from '@/components/item-list';
import { NoteEditor } from '@/components/note-editor';
import { PageTitle } from '@/components/page';
import { Empty, ErrorNote } from '@/components/state';
import { say } from '@/components/toast';
import { useAction } from '@/components/use-action';
import { moment, targetName } from '@/lib/format';

const SHOW = [
  ['', 'All'],
  ['bookmarks', 'Bookmarks'],
  ['notes', 'Notes'],
  ['corrections', 'Corrections'],
] as const;

const idOf = (e: ListedEntry) => e.id;

function placeOf(e: ListedEntry): string | null {
  if (!e.attached) return null;
  if (e.target.joinHash) return `/joined/${e.target.joinHash}`;
  if (e.finding !== null) return `/finding/${e.finding}`;
  return `/block/${e.target.blockHash}${e.target.tx === null ? '' : `?tx=${e.target.tx}`}`;
}

const Tag = ({ children }: { children: ReactNode }) => <span className="inline-flex items-center gap-1.5 text-sm font-medium">{children}</span>;

function EntryRow({ entry, onChange }: { entry: ListedEntry; onChange: (id: number, next: Entry | null) => void }) {
  const [editing, setEditing] = useState(false);
  const { busy, error, run } = useAction();
  const place = placeOf(entry);
  const name = targetName(entry.target);
  const remove = () =>
    run(async () => {
      await deleteEntry(entry);
      say('Deleted. You can undo this in History.');
      onChange(entry.id, null);
    });
  const toggle = () => run(async () => onChange(entry.id, await changeEntry(entry, { bookmarked: !entry.bookmarked })));
  return (
    <li className="flex flex-col gap-3 border-b border-line py-5">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
        {place ? (
          <Link to={place} className="tap font-semibold">
            {name}
          </Link>
        ) : (
          <span className="font-semibold">{name}</span>
        )}
        {entry.bookmarked && (
          <Tag>
            <Icon name="bookmark" className="size-4" filled />
            Bookmark
          </Tag>
        )}
        {entry.verdict && (
          <Tag>
            <Icon name="check" className="size-4" />
            {entry.verdict === 'real' ? 'Really Something' : 'Not a Message'}
          </Tag>
        )}
        {!entry.attached && (
          <Tag>
            <Icon name="warning" className="size-4" />
            Unattached
          </Tag>
        )}
        <span className="text-sm text-faint">{moment(entry.updated)}</span>
      </div>
      {!entry.attached && <p className="max-w-prose text-sm text-faint">What this was attached to is no longer in the index. The note is kept.</p>}
      {entry.preview && (
        <p className="line-clamp-2 text-faint">
          <ChainText text={entry.preview} />
        </p>
      )}
      {editing ? (
        <NoteEditor entry={entry} place={null} onSaved={next => onChange(entry.id, next)} onClose={() => setEditing(false)} />
      ) : (
        <>
          {entry.body && <p className="max-w-prose whitespace-pre-wrap [overflow-wrap:anywhere]">{entry.body}</p>}
          <div className="flex flex-wrap gap-2">
            <Button onClick={() => setEditing(true)} aria-label={`${entry.body ? 'Edit Note' : 'Add Note'}, ${name}`}>
              {entry.body ? 'Edit Note' : 'Add Note'}
            </Button>
            <Button disabled={busy} onClick={toggle} aria-label={`${entry.bookmarked ? 'Remove Bookmark' : 'Bookmark'}, ${name}`}>
              {entry.bookmarked ? 'Remove Bookmark' : 'Bookmark'}
            </Button>
            <Button disabled={busy} onClick={remove} aria-label={`Delete, ${name}`}>
              Delete
            </Button>
          </div>
        </>
      )}
      {error && <ErrorNote message={error} />}
    </li>
  );
}

export function NotesPage() {
  const [params] = useSearchParams();
  const show = params.get('show') ?? '';
  const pages = usePages<ListedEntry>(url('/notes', { show }), idOf);
  const change = (id: number, next: Entry | null) => {
    const kept = next && (next.bookmarked || next.body || next.verdict);
    pages.change(items => (kept ? items.map(e => (e.id === id ? { ...e, ...next } : e)) : items.filter(e => e.id !== id)));
  };
  return (
    <>
      <PageTitle title="Notes">
        <ExportLinks label="Export All" query={{ what: 'notes' }} />
      </PageTitle>
      <p className="mb-5 max-w-prose text-faint">
        There are no accounts. Anyone on this network can read and change everything here, and every change can be undone in History.
      </p>
      <nav aria-label="Filter Notes" className="mb-4 flex flex-wrap gap-2">
        {SHOW.map(([value, name]) => (
          <Link
            key={name}
            to={value ? `/notes?show=${value}` : '/notes'}
            aria-current={show === value ? 'page' : undefined}
            className={`${buttonClass()} aria-[current=page]:border-ink aria-[current=page]:bg-ink aria-[current=page]:text-paper`}>
            {name}
          </Link>
        ))}
      </nav>
      <ItemList
        pages={pages}
        row={e => <EntryRow key={e.id} entry={e} onChange={change} />}
        empty={<Empty title="Nothing Here Yet">Open any finding, block, or joined item to bookmark it or add a note.</Empty>}
      />
    </>
  );
}
