import { memo, useMemo } from 'react';
import { reveal } from '@/lib/text';

/** Text from the blockchain, as plain text only. Characters that cannot be seen are named. */
export const ChainText = memo(function ChainText({ text }: { text: string }) {
  const parts = useMemo(() => reveal(text), [text]);
  return (
    <bdi className="chain">
      {parts.map((part, i) =>
        'text' in part ? (
          part.text
        ) : (
          // biome-ignore lint/suspicious/noArrayIndexKey: the parts of a text never move
          <span key={i} title={part.name} className="mx-0.5 rounded-xs border border-edge px-1 font-mono text-[0.75em] text-faint">
            <span className="sr-only">[{part.name}]</span>
            <span aria-hidden="true">{part.mark}</span>
          </span>
        ),
      )}
    </bdi>
  );
});
