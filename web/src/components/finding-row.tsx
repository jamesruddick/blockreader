import { memo } from 'react';
import { Link } from 'react-router';
import type { Finding, Joined } from '@/api/types';
import { count, day, fileType, isGathered, joinLabel, kindName, methodName, size, sourceName } from '@/lib/format';
import { LevelBadge, StatusBadge } from './badge';
import { ChainText } from './chain-text';
import { Icon } from './icon';
import { Picture } from './picture';

/** Rows reach a little past the column, so their hover background lines up with the text. */
const ROW =
  'relative flex gap-4 py-4 transition-colors duration-150 after:absolute after:inset-x-0 after:bottom-0 after:h-px after:bg-line sm:-mx-3 sm:rounded-lg sm:px-3 sm:after:inset-x-3 sm:hover:bg-shade/70';

const isArt = (finding: Finding) => finding.reason.includes('drawing');

/** What something is, for items that have no text to show. */
const describe = (item: { mime: string | null; kind: Finding['kind']; len: number }) => `${fileType(item.mime, item.kind)}, ${size(item.len)}`;

/** A piece of a rebuilt file says what it belongs to, since it means little alone. */
const pieceOf = (f: Finding) =>
  f.joined && f.kind === 'data' && !isGathered(f.joined.method) ? `Piece of a ${fileType(f.joined.mime, f.joined.kind)}, ${size(f.len)}` : null;

export const FindingRow = memo(function FindingRow({ finding: f }: { finding: Finding }) {
  const dim = f.level === 'repeated' || f.level === 'raw';
  const place = `Block ${count(f.height)}`;
  return (
    <li className={ROW}>
      <article className="min-w-0 flex-1">
        <Link to={`/finding/${f.id}`} className={`group -my-2 flex min-h-11 flex-col justify-center py-2 no-underline ${dim ? 'text-faint' : ''}`}>
          {f.preview ? (
            <p
              className={
                isArt(f)
                  ? 'line-clamp-12 overflow-hidden font-mono text-xs leading-tight whitespace-pre'
                  : 'line-clamp-4 text-lg font-medium tracking-[-0.005em] whitespace-pre-line decoration-edge underline-offset-4 group-hover:underline'
              }>
              <ChainText text={f.preview} />
            </p>
          ) : (
            <p className="text-lg font-medium group-hover:underline">{pieceOf(f) ?? describe(f)}</p>
          )}
        </Link>
        <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1.5 text-sm text-faint">
          <LevelBadge level={f.level} />
          <Link to={`/block/${f.height}?tx=${f.tx}`} className="tap text-ink tabular-nums">
            {place}
          </Link>
          {f.time !== null && <span>{day(f.time)}</span>}
          <span>{f.preview ? kindName[f.kind] : sourceName(f.source)}</span>
          {f.joined && (
            <Link to={`/joined/${f.joined.hash}`} className="tap gap-1 text-ink">
              <Icon name="link" className="size-4" />
              {joinLabel(f.joined.method)}
            </Link>
          )}
          {f.note?.bookmarked && (
            <span className="inline-flex items-center gap-1">
              <Icon name="bookmark" className="size-4" filled />
              Bookmarked
            </span>
          )}
          {f.note?.body && (
            <span className="inline-flex items-center gap-1">
              <Icon name="note" className="size-4" />
              Has a Note
            </span>
          )}
        </div>
        <p className="mt-1 text-sm text-faint">
          {f.corrected ? 'Set by hand. ' : ''}
          {f.reason}
        </p>
      </article>
      {f.picture && <Picture id={f.id} where={place} />}
    </li>
  );
});

export const JoinedRow = memo(function JoinedRow({ item }: { item: Joined }) {
  return (
    <li className={ROW}>
      <article className="min-w-0 flex-1">
        <Link to={`/joined/${item.hash}`} className="group -my-2 flex min-h-11 flex-col justify-center py-2 no-underline">
          <p className="line-clamp-4 text-lg font-medium tracking-[-0.005em] whitespace-pre-line decoration-edge underline-offset-4 group-hover:underline">
            {item.preview ? <ChainText text={item.preview} /> : describe(item)}
          </p>
        </Link>
        <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1.5 text-sm text-faint">
          <StatusBadge status={item.status} />
          <span className="tabular-nums">Block {count(item.height)}</span>
          <span>{size(item.len)}</span>
        </div>
        <p className="mt-1 text-sm text-faint">{methodName[item.method]}</p>
      </article>
      {item.picture && <Picture id={item.hash} where={`Joined Item in Block ${count(item.height)}`} />}
    </li>
  );
});
