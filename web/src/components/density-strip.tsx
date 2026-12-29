import { memo, useEffect, useMemo, useRef, useState } from 'react';
import { url } from '@/api/client';
import { useStatus } from '@/api/status';
import type { Density, View } from '@/api/types';
import { useData } from '@/api/use-data';
import { type Bin, binsOf } from '@/lib/bins';
import { count, plural } from '@/lib/format';

const BARS = 120;
const HEIGHT = 40;

const Bars = memo(function Bars({ bins, from, to, at }: { bins: Bin[]; from: number | null; to: number | null; at: number }) {
  const most = Math.max(1, ...bins.map(b => b.count));
  // A square root keeps small groups visible next to very large ones.
  const gap = Math.min(0.1, bins.length / 1000);
  const bar = (i: number) => {
    const n = bins[i]?.count ?? 0;
    if (n === 0) return '';
    const tall = Math.max(3, Math.sqrt(n / most) * HEIGHT);
    return `M${i + gap} ${HEIGHT}v-${tall.toFixed(1)}h${1 - 2 * gap}V${HEIGHT}Z`;
  };
  const path = bins.map((_, i) => (i === at ? '' : bar(i))).join('');
  const inside = (b: Bin) => b.to >= (from ?? 0) && b.from <= (to ?? Number.POSITIVE_INFINITY);
  const first = bins.findIndex(inside);
  const length = bins.filter(inside).length;
  return (
    <svg viewBox={`0 0 ${bins.length} ${HEIGHT}`} preserveAspectRatio="none" className="absolute inset-0 size-full" aria-hidden="true">
      {(from !== null || to !== null) && first >= 0 && <rect x={first} width={length} height={HEIGHT} fill="var(--marker)" opacity="0.25" />}
      <path d={path} fill="var(--bar)" />
      <path d={bar(at)} fill="var(--ink)" />
    </svg>
  );
});

interface Props {
  view: View;
  level: string | null;
  from: number | null;
  to: number | null;
  onJump: (bin: Bin) => void;
}

/** Shows where in the chain findings cluster. Choosing a place jumps there. */
export function DensityStrip({ view, level, from, to, onJump }: Props) {
  const last = useStatus(s => s.last) ?? 0;
  const { data } = useData<Density>(url('/density', { view, level }));
  const bins = useMemo(() => (data ? binsOf(data, last, BARS) : []), [data, last]);
  const start = Math.max(
    0,
    bins.findIndex(b => b.to >= (from ?? 0)),
  );
  const [at, setAt] = useState<number | null>(null);
  const slider = useRef<HTMLInputElement>(null);
  const jump = useRef(onJump);
  jump.current = onJump;

  // "change" fires once a choice is made. React only offers the one that fires while dragging.
  useEffect(() => {
    const input = slider.current;
    if (!input) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const choose = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        const bin = bins[Number(input.value)];
        if (bin) jump.current(bin);
        setAt(null);
      }, 250);
    };
    input.addEventListener('change', choose);
    return () => {
      clearTimeout(timer);
      input.removeEventListener('change', choose);
    };
  }, [bins]);

  if (!data || bins.length < 2) return <div className="mb-6 h-[calc(4.375rem+1px)]" />;
  const index = Math.min(at ?? start, bins.length - 1);
  const bin = bins[index]!;
  const label = `Blocks ${count(bin.from)} to ${count(bin.to)}, ${plural(bin.count, 'finding')}`;
  return (
    <div className="mb-6">
      <div className="relative box-content h-11 border-b border-line-strong">
        <Bars bins={bins} from={from} to={to} at={index} />
        <input
          ref={slider}
          type="range"
          className="strip-slider"
          min={0}
          max={bins.length - 1}
          value={index}
          onChange={e => setAt(Number(e.target.value))}
          aria-label="Jump to a Part of the Chain"
          aria-valuetext={label}
        />
      </div>
      <div className="mt-1.5 flex justify-between gap-3 text-xs text-faint tabular-nums" aria-hidden="true">
        <span className="max-sm:hidden">Block 0</span>
        <span className="text-ink">{label}</span>
        <span className="max-sm:hidden">Block {count(last)}</span>
      </div>
    </div>
  );
}
