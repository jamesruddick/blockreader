import type { ReactNode } from 'react';
import { Link } from 'react-router';
import { send, url } from '@/api/client';
import { refreshStatus, useStatus } from '@/api/status';
import type { Status } from '@/api/types';
import { Button, buttonClass } from '@/components/button';
import { Disclosure } from '@/components/disclosure';
import { ExportLinks } from '@/components/export-links';
import { Icon } from '@/components/icon';
import { PageTitle } from '@/components/page';
import { ErrorNote, Loading } from '@/components/state';
import { StorageChoice } from '@/components/storage-choice';
import { say } from '@/components/toast';
import { useAction } from '@/components/use-action';
import { count, size } from '@/lib/format';

const STAGES: Record<Status['stage'], string> = {
  starting: 'Starting',
  'reading-headers': 'Reading Block Headers',
  scanning: 'Scanning',
  'up-to-date': 'Up to Date',
  'limit-reached': 'Paused at the Storage Limit',
  'disk-full': 'Paused, Disk Nearly Full',
  stopped: 'Stopped',
  failed: 'Failed',
};

/** One topic: what it is on the left, and what to do about it on the right. */
function Topic({ title, intro, children }: { title: string; intro?: ReactNode; children: ReactNode }) {
  return (
    <section className="grid gap-x-12 gap-y-5 border-t border-line py-8 xl:grid-cols-[17rem_minmax(0,1fr)]">
      <div>
        <h2 className="text-lg">{title}</h2>
        {intro && <p className="mt-1.5 max-w-prose text-sm text-faint">{intro}</p>}
      </div>
      <div className="min-w-0">{children}</div>
    </section>
  );
}

function Rows({ items }: { items: [string, string][] }) {
  return (
    <dl className="grid gap-x-12 text-sm md:grid-cols-2">
      {items.map(([name, value]) => (
        <div key={name} className="flex items-baseline justify-between gap-4 border-b border-line py-2.5">
          <dt className="text-faint">{name}</dt>
          <dd className="min-w-0 text-right font-medium tabular-nums">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

function Storage({ status }: { status: Status }) {
  const s = status.storage;
  return (
    <Topic title="Storage">
      <p className="mb-2.5 text-sm text-faint tabular-nums">
        <span className="text-xl font-semibold text-ink">{size(s.total)}</span> of {size(s.limit)} in use{s.warning && ', which is more than 80%'}
      </p>
      <progress className="scan mb-3" value={s.total} max={s.limit} aria-label="Storage in Use" />
      <Rows
        items={[
          ['Index', size(s.index)],
          ['Text Previews', `${size(s.previews)}${status.previews === 'all' ? '' : status.previews === 'main' ? ', without routine tokens' : ', turned off'}`],
          ['Notes', size(s.notes)],
          ['Backups', size(s.backups)],
          ['Other Files', size(s.other)],
          ['Expected in the End', s.projected === null ? 'Not known yet' : size(s.projected)],
          ['For Each Million Inscriptions', s.perMillionInscriptions === null ? 'Not known yet' : size(s.perMillionInscriptions)],
          ['Free on the Disk', s.diskFree === null ? 'Unknown' : size(s.diskFree)],
        ]}
      />
      {status.stage !== 'limit-reached' && (
        <div className="mt-7">
          <StorageChoice canStop={status.stage === 'scanning'} />
        </div>
      )}
    </Topic>
  );
}

function Scan({ status }: { status: Status }) {
  const { busy, error, run } = useAction();
  const rescan = () =>
    run(async () => {
      await send('POST', '/rescan');
      say('A New Scan Has Started');
      await refreshStatus();
    });
  return (
    <Topic title="Scan">
      <Rows
        items={[
          ['State', STAGES[status.stage]],
          ['Scanned To', status.height === null ? 'Not started' : `Block ${count(status.height)}`],
          ['Newest Block on Disk', `Block ${count(status.tip)}`],
          ['Version', status.version],
        ]}
      />
      {status.damaged.length > 0 && (
        <Disclosure title={<span className="text-sm font-medium">Blocks That Could Not Be Read</span>}>
          {() => (
            <ul className="flex flex-col gap-1.5 text-sm text-faint">
              {status.damaged.map(d => (
                <li key={d.height}>{d.reason}</li>
              ))}
            </ul>
          )}
        </Disclosure>
      )}
      <p className="mt-6 max-w-prose text-sm text-faint">
        {status.rescanOffered
          ? 'The rules for finding messages have improved since these blocks were scanned. Scan again to use them everywhere.'
          : 'You can build the index again from the block files if something looks wrong.'}{' '}
        Notes, bookmarks, and corrections are kept. On a full chain this takes many hours.
      </p>
      {error && <ErrorNote message={error} />}
      <Button className="mt-3" look={status.rescanOffered ? 'primary' : 'plain'} disabled={busy} onClick={rescan}>
        Scan Everything Again
      </Button>
    </Topic>
  );
}

export function SettingsPage() {
  const status = useStatus(s => s);
  return (
    <>
      <PageTitle title="Settings" />
      <section className="mb-8 flex gap-3 rounded-lg bg-shade p-4">
        <Icon name="warning" className="mt-0.5 size-5" />
        <div>
          <h2>Open to Your Whole Network</h2>
          <p className="mt-0.5 max-w-prose text-sm text-faint">
            There is no password. Anyone on your Wi-Fi, including guests, can see everything here and change notes and settings. Never forward this port to the
            internet.
          </p>
        </div>
      </section>
      {status ? (
        <>
          <Scan status={status} />
          <Storage status={status} />
        </>
      ) : (
        <Loading />
      )}
      <Topic
        title="Export"
        intro={
          <>
            Save all bookmarks and notes here. To export findings, use the links above any list. See <Link to="/history">History</Link> to undo changes.
          </>
        }>
        <ExportLinks label="Bookmarks and Notes" query={{ what: 'notes' }} />
      </Topic>
      <Topic
        title="Private Keys and Phrases"
        intro="Every private key and mnemonic phrase found so far, at any level, in one text file. Each is listed once, one per line.">
        <a href={url('/keys')} download className={buttonClass()}>
          <Icon name="download" className="size-4" />
          Download keys.txt
        </a>
      </Topic>
    </>
  );
}
