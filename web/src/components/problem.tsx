import type { ReactNode } from 'react';
import { send } from '@/api/client';
import { refreshStatus, useStatus, useStatusError } from '@/api/status';
import { count, plural, size } from '@/lib/format';
import { Button } from './button';
import { Icon } from './icon';
import { StorageChoice } from './storage-choice';
import { useAction } from './use-action';

function Panel({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="mb-8 rounded-lg border border-edge bg-shade px-4 py-4">
      <h2 className="flex items-center gap-2 text-lg">
        <Icon name="warning" />
        {title}
      </h2>
      <div className="mt-2">{children}</div>
    </section>
  );
}

function Stopped() {
  const height = useStatus(s => s.height);
  const { busy, error, run } = useAction();
  const resume = () =>
    run(async () => {
      await send('POST', '/storage/decision', { choice: 'resume' });
      await refreshStatus();
    });
  return (
    <Panel title="The Scan Is Stopped">
      <p className="max-w-prose">Everything up to block {count(height ?? 0)} is kept. New blocks are not being scanned.</p>
      {error && <p className="mt-2 text-danger">{error}</p>}
      <Button className="mt-3" disabled={busy} onClick={resume}>
        Resume the Scan
      </Button>
    </Panel>
  );
}

/** Anything that keeps the scan from going on, shown on every page. */
export function Problem() {
  const offline = useStatusError();
  const stage = useStatus(s => s.stage);
  const error = useStatus(s => s.error);
  const height = useStatus(s => s.height);
  const total = useStatus(s => s.storage.total) ?? 0;
  const free = useStatus(s => s.storage.diskFree);
  const unconnected = useStatus(s => s.unconnected) ?? 0;

  if (offline) return <Panel title="No Connection">{offline}</Panel>;
  switch (stage) {
    case 'failed':
      return (
        <Panel title="The Scan Cannot Continue">
          <p className="max-w-prose">{error}</p>
        </Panel>
      );
    case 'limit-reached':
      return (
        <Panel title="The Storage Limit Is Reached">
          <p className="mb-4 max-w-prose">
            The scan is paused at block {count(height ?? 0)} with {size(total)} in use. You can keep browsing and taking notes. Choose how to go on.
          </p>
          <StorageChoice canStop />
        </Panel>
      );
    case 'disk-full':
      return (
        <Panel title="The Disk Is Nearly Full">
          <p className="max-w-prose">
            {free === null ? 'There is little space left' : `Only ${size(free)} is free`}, so the scan is paused. It goes on by itself once there is more room.
          </p>
        </Panel>
      );
    case 'stopped':
      return <Stopped />;
    default:
      if (error) return <Panel title="Something Needs Attention">{error}</Panel>;
      if (unconnected > 0 && stage === 'up-to-date') {
        return (
          <p className="mb-6 max-w-prose text-sm text-faint">
            Your node is still syncing. {plural(unconnected, 'block')} on disk will be scanned once the ones before them arrive.
          </p>
        );
      }
      return null;
  }
}
