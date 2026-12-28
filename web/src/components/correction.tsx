import { correct } from '@/api/notes';
import type { Finding, Verdict } from '@/api/types';
import { levelName } from '@/lib/format';
import { Button } from './button';
import { ErrorNote } from './state';
import { say } from './toast';
import { useAction } from './use-action';

const CHOICES: [Verdict | null, string][] = [
  [null, 'Automatic'],
  ['real', 'Really Something'],
  ['not', 'Not a Message'],
];

/** Lets people overrule the automatic level. */
export function Correction({ finding, onChange }: { finding: Finding; onChange: () => void }) {
  const { busy, error, run } = useAction();
  const verdict = finding.note?.verdict ?? null;
  const choose = (next: Verdict | null) =>
    run(async () => {
      await correct(finding.id, next);
      say(next ? 'Correction Saved' : 'Correction Removed');
      onChange();
    });
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="mb-1 text-sm font-medium">Is This a Message?</legend>
      <div className="flex flex-wrap gap-2">
        {CHOICES.map(([value, name]) => (
          <Button key={name} aria-pressed={verdict === value} disabled={busy} onClick={() => verdict !== value && choose(value)}>
            {name}
          </Button>
        ))}
      </div>
      {error && <ErrorNote message={error} />}
      <p className="text-sm text-faint">The automatic level is {levelName[finding.autoLevel]}.</p>
    </fieldset>
  );
}
