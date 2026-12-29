import type { JoinStatus, Level } from '@/api/types';
import { levelHint, levelName, statusHint, statusName } from '@/lib/format';

const BASE = 'inline-flex shrink-0 items-center gap-1.5 rounded-full px-2.5 text-xs font-semibold leading-6 whitespace-nowrap';
const FULL = 'bg-marker text-marker-ink';
const HALF = 'border border-edge text-ink leading-[1.375rem]';
const DIM = 'bg-shade-strong text-ink';

/** Each level has its own shape as well as its own name, so color is never the only sign. */
const SHAPES = {
  full: <circle cx="6" cy="6" r="4.5" fill="currentColor" />,
  half: (
    <>
      <circle cx="6" cy="6" r="4" fill="none" stroke="currentColor" strokeWidth="1.5" />
      <path d="M6 2a4 4 0 0 1 0 8Z" fill="currentColor" />
    </>
  ),
  lines: <path d="M2 3.5h8M2 6h8M2 8.5h8" stroke="currentColor" strokeWidth="1.5" />,
  empty: <circle cx="6" cy="6" r="4" fill="none" stroke="currentColor" strokeWidth="1.5" />,
};

function Badge({ look, shape, name, hint }: { look: string; shape: keyof typeof SHAPES; name: string; hint: string }) {
  return (
    <span className={`${BASE} ${look}`} title={hint}>
      <svg viewBox="0 0 12 12" className="size-3" aria-hidden="true">
        {SHAPES[shape]}
      </svg>
      {name}
    </span>
  );
}

const LEVEL = { clear: [FULL, 'full'], possible: [HALF, 'half'], repeated: [DIM, 'lines'], raw: [DIM, 'empty'] } as const;
const STATUS = { verified: [FULL, 'full'], likely: [HALF, 'half'], incomplete: [DIM, 'empty'] } as const;

export function LevelBadge({ level }: { level: Level }) {
  const [look, shape] = LEVEL[level];
  return <Badge look={look} shape={shape} name={levelName[level]} hint={levelHint[level]} />;
}

export function StatusBadge({ status }: { status: JoinStatus }) {
  const [look, shape] = STATUS[status];
  return <Badge look={look} shape={shape} name={statusName[status]} hint={statusHint[status]} />;
}
