import { type FormEvent, useId, useState } from 'react';
import { send } from '@/api/client';
import { refreshStatus, useStatus } from '@/api/status';
import type { Decision } from '@/api/types';
import { size } from '@/lib/format';
import { Button } from './button';
import { ErrorNote } from './state';
import { useAction } from './use-action';

const GB = 1e9;

/** The answers to a scan that ran out of room. */
export function StorageChoice({ canStop }: { canStop: boolean }) {
  const limit = useStatus(s => s.storage.limit) ?? 0;
  const previews = useStatus(s => s.previews);
  const { busy, error, run } = useAction();
  const current = limit / GB;
  const [wanted, setWanted] = useState('');
  const field = useId();
  const decide = (decision: Decision) =>
    run(async () => {
      await send('POST', '/storage/decision', decision);
      await refreshStatus();
    });
  const raise = (e: FormEvent) => {
    e.preventDefault();
    decide({ choice: 'raise', limitGb: Number(wanted) });
  };

  return (
    <div className="flex flex-col gap-6">
      {error && <ErrorNote message={error} />}
      <form onSubmit={raise} className="flex flex-wrap items-end gap-2">
        <label htmlFor={field} className="flex flex-col gap-1 text-sm font-medium">
          New Limit in GB
          <input
            id={field}
            className="field max-w-40 font-normal"
            type="number"
            required
            min={Math.floor(current) + 1}
            max={100000}
            step="any"
            placeholder={String(Math.round(current * 10) / 10)}
            value={wanted}
            onChange={e => setWanted(e.target.value)}
          />
        </label>
        <Button type="submit" look="primary" disabled={busy}>
          Raise the Limit
        </Button>
        <span className="basis-full text-sm text-faint">The limit is {size(limit)} now.</span>
      </form>
      {previews !== 'none' && (
        <div className="flex flex-col gap-3">
          <p className="max-w-prose text-sm text-faint">
            You can also free space by removing text previews. That text can no longer be searched for, but it can still be read from the block files.
          </p>
          <div className="flex flex-wrap gap-2">
            {previews === 'all' && (
              <Button disabled={busy} onClick={() => decide({ choice: 'drop-routine' })}>
                Remove Routine Token Previews
              </Button>
            )}
            <Button disabled={busy} onClick={() => decide({ choice: 'drop-previews' })}>
              Remove All Ordinals and Stamps Previews
            </Button>
          </div>
        </div>
      )}
      {canStop && (
        <div>
          <Button disabled={busy} onClick={() => decide({ choice: 'stop' })}>
            Stop Here and Keep the Results
          </Button>
        </div>
      )}
    </div>
  );
}
