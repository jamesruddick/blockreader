import { url } from '@/api/client';
import { buttonClass } from './button';
import { Icon } from './icon';

/** Downloads a list in either format. */
export function ExportLinks({ query, label }: { query: Record<string, string | null>; label: string }) {
  return (
    <div className="flex items-center gap-1 text-sm">
      <span className="mr-1 text-faint">{label}</span>
      {(['csv', 'json'] as const).map(format => (
        <a key={format} href={url('/export', { ...query, format })} download className={buttonClass('quiet')}>
          <Icon name="download" className="size-4" />
          {format.toUpperCase()}
        </a>
      ))}
    </div>
  );
}
