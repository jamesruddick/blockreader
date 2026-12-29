import { useStatus } from '@/api/status';
import { count, duration } from '@/lib/format';

/** How far the scan is. Gone once everything has been read. */
export function ScanProgress() {
  const stage = useStatus(s => s.stage);
  const height = useStatus(s => s.height);
  const last = useStatus(s => s.last) ?? 0;
  const done = useStatus(s => s.bytesDone) ?? 0;
  const all = useStatus(s => s.bytesTotal) ?? 0;
  const left = useStatus(s => s.secondsLeft);
  const speed = useStatus(s => s.blocksPerSecond) ?? 0;

  if (stage === 'starting' || stage === 'reading-headers') {
    return <p className="mb-6 text-faint">Finding the blocks on your disk. This can take a few minutes the first time.</p>;
  }
  if (stage !== 'scanning' || last - (height ?? 0) < 3) return null;
  const share = all > 0 ? done / all : 0;
  return (
    <section aria-label="Scan Progress" className="mb-6">
      <div className="mb-1.5 flex flex-wrap justify-between gap-x-4 text-sm tabular-nums">
        <p className="font-medium">
          Scanned to block {count(height ?? 0)} of {count(last)}
          {/* Newer blocks are far larger, so the bar follows the data rather than the block count. */}
          <span className="font-normal text-faint"> ({Math.floor(share * 100)}% of the data)</span>
        </p>
        <p className="text-faint">
          {count(Math.round(speed))} blocks per second{left !== null && `, ${duration(left)} left`}
        </p>
      </div>
      <progress className="scan" value={share} max={1} aria-label="Chain Scanned">
        {Math.round(share * 100)}%
      </progress>
    </section>
  );
}
