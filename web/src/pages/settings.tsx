import { Link } from 'react-router';
import { send } from '@/api/client';
import { refreshStatus, useStatus } from '@/api/status';
import type { Status } from '@/api/types';
import { Button } from '@/components/button';
import { ExportLinks } from '@/components/export-links';
import { Facts, PageTitle, Section } from '@/components/page';
import { ErrorNote, Loading } from '@/components/state';
import { StorageChoice } from '@/components/storage-choice';
import { say } from '@/components/toast';
import { useAction } from '@/components/use-action';
import { count, size } from '@/lib/format';
import { choosePreviews, usePreviewChoice } from '@/lib/settings';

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

function Previews() {
  const choice = usePreviewChoice();
  return (
    <Section title="Image Previews">
      <p className="max-w-prose">
        Images are always blurred until you tap them. A blurred image can still be recognizable, so previews can be turned off for this browser.
      </p>
      <div className="mt-3 flex flex-wrap gap-2">
        <Button aria-pressed={choice === 'on'} onClick={() => choosePreviews('on')}>
          Blurred Previews
        </Button>
        <Button aria-pressed={choice === 'off'} onClick={() => choosePreviews('off')}>
          No Previews
        </Button>
      </div>
    </Section>
  );
}

function Storage({ status }: { status: Status }) {
  const s = status.storage;
  return (
    <Section title="Storage">
      <p className="mb-1.5 text-sm tabular-nums">
        {size(s.total)} of {size(s.limit)} in use{s.warning && ', which is more than 80%'}
      </p>
      <progress className="scan mb-5 max-w-2xl" value={s.total} max={s.limit} aria-label="Storage in Use" />
      <Facts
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
        <div className="mt-6">
          <StorageChoice canStop={status.stage === 'scanning'} />
        </div>
      )}
    </Section>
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
    <Section title="Scan">
      <Facts
        items={[
          ['State', STAGES[status.stage]],
          ['Scanned To', status.height === null ? 'Not started' : `Block ${count(status.height)}`],
          ['Newest Block on Disk', `Block ${count(status.tip)}`],
          ['Version', status.version],
        ]}
      />
      {status.damaged.length > 0 && (
        <div className="mt-5">
          <h3 className="font-semibold">Blocks That Could Not Be Read</h3>
          <ul className="mt-1 text-sm">
            {status.damaged.map(d => (
              <li key={d.height}>
                Block {count(d.height)}: {d.reason}
              </li>
            ))}
          </ul>
        </div>
      )}
      <div className="mt-5 max-w-prose">
        <p>
          {status.rescanOffered
            ? 'The rules for finding messages have improved since these blocks were scanned. Scan again to use them everywhere.'
            : 'You can build the index again from the block files if something looks wrong.'}{' '}
          Notes, bookmarks, and corrections are kept. On a full chain this takes many hours.
        </p>
        {error && <ErrorNote message={error} />}
        <Button className="mt-3" look={status.rescanOffered ? 'primary' : 'plain'} disabled={busy} onClick={rescan}>
          Scan Everything Again
        </Button>
      </div>
    </Section>
  );
}

export function SettingsPage() {
  const status = useStatus(s => s);
  return (
    <>
      <PageTitle title="Settings" />
      <section className="rounded-md bg-shade px-4 py-4">
        <h2 className="text-lg">Open to Your Whole Network</h2>
        <p className="mt-1 max-w-prose">
          There is no password. Anyone on your Wi-Fi, including guests, can see everything here and change notes and settings. Never forward this port to the
          internet.
        </p>
      </section>
      <Previews />
      {status ? (
        <>
          <Scan status={status} />
          <Storage status={status} />
        </>
      ) : (
        <Loading />
      )}
      <Section title="Export">
        <p className="mb-2 max-w-prose">
          Save all bookmarks and notes here. To export findings, use the links above any list. See <Link to="/history">History</Link> to undo changes.
        </p>
        <ExportLinks label="Bookmarks and Notes" query={{ what: 'notes' }} />
      </Section>
    </>
  );
}
