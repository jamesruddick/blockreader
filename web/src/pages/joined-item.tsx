import { useState } from 'react';
import { Link, useParams } from 'react-router';
import { send } from '@/api/client';
import { refreshStatus, useStatus } from '@/api/status';
import type { JoinedDetail, Piece } from '@/api/types';
import { useData } from '@/api/use-data';
import { StatusBadge } from '@/components/badge';
import { Button } from '@/components/button';
import { Content, DownloadLink } from '@/components/content';
import { CopyButton } from '@/components/copy-button';
import { EntryTools } from '@/components/entry-tools';
import { Icon } from '@/components/icon';
import { Facts, PageTitle, Section } from '@/components/page';
import { ErrorNote, Loading } from '@/components/state';
import { useAction } from '@/components/use-action';
import { count, fieldName, fileType, isGathered, joinLabel, methodName, plural, short, size, sourceName, statusHint } from '@/lib/format';

const PAGE = 50;

function PieceRow({ piece, n }: { piece: Piece; n: number }) {
  return (
    <li className="flex flex-wrap items-center gap-x-4 gap-y-1 border-b border-line py-3">
      <span className="w-8 text-faint tabular-nums">{n}</span>
      {piece.height === null ? (
        <span className="inline-flex items-center gap-2 font-medium">
          <Icon name="warning" className="size-4" />
          Missing
        </span>
      ) : (
        <Link to={`/block/${piece.height}?tx=${piece.tx}`} className="tap font-medium tabular-nums">
          Block {count(piece.height)}, {piece.tx === 0 ? 'Coinbase' : `Transaction ${count(piece.tx ?? 0)}`}
        </Link>
      )}
      <span className="font-mono text-xs text-faint">{short(piece.txid)}</span>
      {piece.source && (
        <span className="text-sm text-faint">
          {sourceName(piece.source)}, {size(piece.len)}
        </span>
      )}
      <span className="ml-auto">
        <CopyButton text={piece.txid} label="Copy Transaction ID" compact />
      </span>
    </li>
  );
}

function MissingPieces({ hash, missing, onFound }: { hash: string; missing: number; onFound: () => void }) {
  const search = useStatus(s => s.search);
  const { busy, error, run } = useAction();
  const mine = search?.hash === hash ? search : null;
  const start = () =>
    run(async () => {
      await send('POST', `/joined/${hash}/search`);
      await refreshStatus();
    });
  return (
    <div className="mb-4 rounded-md bg-shade px-4 py-4">
      <p className="font-semibold">{plural(missing, 'piece')} missing</p>
      <p className="mt-1 max-w-prose text-sm">
        Some transactions do not look like stored data during the scan. A search reads every block again to look for them, which can take hours on a full chain.
      </p>
      {error && <p className="mt-2 text-danger">{error}</p>}
      {mine && !mine.finished ? (
        <div className="mt-3">
          <p className="mb-1.5 text-sm tabular-nums">
            Searched {count(mine.done)} of {count(mine.total)} blocks, {count(mine.found)} found
          </p>
          <progress className="scan" value={mine.done} max={Math.max(1, mine.total)} aria-label="Blocks Searched" />
        </div>
      ) : (
        <div className="mt-3 flex flex-wrap items-center gap-3">
          <Button look="primary" disabled={busy || (search !== null && !search.finished)} onClick={start}>
            Search for Missing Pieces
          </Button>
          {mine?.finished && (
            <>
              <span className="text-sm">The search is done. {plural(mine.found, 'piece')} found.</span>
              {mine.found > 0 && <Button onClick={onFound}>Show the Result</Button>}
            </>
          )}
        </div>
      )}
    </div>
  );
}

export function JoinedItemPage() {
  const { hash = '' } = useParams();
  const { data, error, reload, change } = useData<JoinedDetail>(`/api/joined/${hash}`);
  const [shown, setShown] = useState(PAGE);
  if (!data) {
    return (
      <>
        <PageTitle title="Joined Item" />
        {error ? <ErrorNote message={error} onRetry={reload} /> : <Loading />}
      </>
    );
  }
  const missing = data.pieces.filter(p => p.height === null).length;
  const fields = [...new Set(data.spans.map(s => s.field))];
  return (
    <>
      <PageTitle title={joinLabel(data.method)} />
      <div className="mb-6 flex flex-wrap items-center gap-3">
        {isGathered(data.method) ? (
          <p className="max-w-prose text-sm">Separate messages that are linked on the chain, shown together in order.</p>
        ) : (
          <>
            <StatusBadge status={data.status} />
            <p className="max-w-prose text-sm">{statusHint[data.status]}</p>
          </>
        )}
      </div>
      <Content id={hash} item={data} />
      <div className="mt-6">
        <EntryTools place={{ joined: hash }} entry={data.note} onChange={note => change(d => ({ ...d, note }))}>
          <DownloadLink id={hash} label={data.status === 'incomplete' ? 'Download What Was Found' : 'Download'} />
        </EntryTools>
      </div>
      <Section title="Details">
        <Facts
          items={[
            ['Type', fileType(data.mime, data.kind)],
            ['Size', size(data.len)],
            ['Joined By', methodName[data.method]],
            ['Newest Piece', `Block ${count(data.height)}`],
            [
              'Content Hash',
              <span key="hash" className="font-mono text-xs break-all">
                {data.hash}
              </span>,
            ],
          ]}
        />
      </Section>
      <Section title={isGathered(data.method) ? 'Messages' : 'Pieces'}>
        {data.method === 'list' && data.status === 'incomplete' && <MissingPieces hash={hash} missing={missing} onFound={reload} />}
        <ol className="border-t border-line">
          {data.pieces.slice(0, shown).map((piece, i) => (
            <PieceRow key={`${piece.txid}-${piece.source}-${piece.start}`} piece={piece} n={i + 1} />
          ))}
        </ol>
        {data.pieces.length > shown && (
          <Button className="mt-4" onClick={() => setShown(n => n + PAGE)}>
            Show More Pieces
          </Button>
        )}
        {fields.length > 1 && (
          <p className="mt-3 max-w-prose text-sm text-faint">
            Joined from {plural(fields.length, 'field')} of one transaction: {fields.slice(0, 8).map(fieldName).join(', ')}
            {fields.length > 8 && ' and more'}.
          </p>
        )}
      </Section>
    </>
  );
}
