import { copy } from '@/lib/clipboard';
import { Button } from './button';
import { Icon } from './icon';
import { say } from './toast';

export function CopyButton({ text, label, compact = false }: { text: string; label: string; compact?: boolean }) {
  const run = async () => say((await copy(text)) ? 'Copied' : 'Copying is blocked here. Select the text and copy it instead.');
  return (
    <Button look={compact ? 'quiet' : 'plain'} onClick={run} aria-label={compact ? label : undefined} title={compact ? label : undefined}>
      <Icon name="copy" />
      {!compact && label}
    </Button>
  );
}
