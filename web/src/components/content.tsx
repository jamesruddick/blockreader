import { useEffect, useMemo, useState } from 'react';
import { get, messageOf } from '@/api/client';
import type { TextPart } from '@/api/types';
import { useData } from '@/api/use-data';
import { count, size } from '@/lib/format';
import { looksLikeMarkdown } from '@/lib/markdown';
import { Button, buttonClass } from './button';
import { ChainText } from './chain-text';
import { CopyButton } from './copy-button';
import { Icon } from './icon';
import { Markdown } from './markdown';
import { Picture } from './picture';
import { ErrorNote, Loading } from './state';

/** The whole text of an item, one part at a time. */
function TextContent({ id, wide }: { id: number | string; wide: boolean }) {
  const first = useData<TextPart>(`/api/text/${id}`);
  const [rest, setRest] = useState<{ id: number | string; parts: TextPart[] }>({ id, parts: [] });
  const [error, setError] = useState<string | null>(null);
  const [wrap, setWrap] = useState(!wide);
  const [plain, setPlain] = useState(false);
  // biome-ignore lint/correctness/useExhaustiveDependencies: starts over for another item
  useEffect(() => {
    setWrap(!wide);
    setPlain(false);
  }, [id, wide]);
  const parts = first.data ? [first.data, ...(rest.id === id ? rest.parts : [])] : [];
  const text = parts.map(p => p.text).join('');
  const markdown = useMemo(() => looksLikeMarkdown(first.data?.text ?? ''), [first.data]);

  if (!first.data) return first.error ? <ErrorNote message={first.error} onRetry={first.reload} /> : <Loading rows={2} />;
  const formatted = markdown && !plain;
  const next = parts.at(-1)!.next;
  const more = () => {
    setError(null);
    get<TextPart>(`/api/text/${id}?offset=${next}`)
      .then(part => setRest(r => ({ id, parts: r.id === id ? [...r.parts, part] : [part] })))
      .catch(e => setError(messageOf(e)));
  };
  return (
    <div>
      <section
        // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling box has to be reachable by keyboard
        tabIndex={0}
        aria-label="Text"
        className={`max-h-[70vh] overflow-auto rounded-lg bg-shade px-4 py-4 ${formatted ? '' : wrap ? 'whitespace-pre-wrap' : 'font-mono text-sm leading-tight whitespace-pre'}`}>
        {formatted ? <Markdown text={text} /> : parts.map(part => <ChainText key={part.offset} text={part.text} />)}
      </section>
      {error && <ErrorNote message={error} />}
      <div className="mt-3 flex flex-wrap gap-2">
        {next !== null && (
          <Button look="primary" onClick={more}>
            Load More ({size(next)} of {size(first.data.total)})
          </Button>
        )}
        {markdown && (
          <Button aria-pressed={formatted} onClick={() => setPlain(p => !p)}>
            Show Formatting
          </Button>
        )}
        {!formatted && (
          <Button aria-pressed={!wrap} onClick={() => setWrap(w => !w)}>
            Keep Lines As Written
          </Button>
        )}
        <CopyButton text={text} label={next === null ? 'Copy Text' : 'Copy Loaded Text'} />
      </div>
    </div>
  );
}

interface Props {
  id: number | string;
  item: { kind: string; mime: string | null; len: number; preview: string; picture: boolean; height: number };
  wide?: boolean;
}

/** Shows an item as an image or as plain text. Everything else can only be downloaded. */
export function Content({ id, item, wide = false }: Props) {
  if (item.len === 0) return <p className="text-faint">There is no content.</p>;
  if (item.picture) return <Picture key={id} id={id} where={`Block ${count(item.height)}`} large />;
  const readable = ['text', 'web', 'token'].includes(item.kind) || (item.preview !== '' && !item.mime);
  if (readable) return <TextContent id={id} wide={wide} />;
  return (
    <p className="flex max-w-2xl items-center gap-3 rounded-lg bg-shade px-4 py-5">
      <Icon name="file" className="size-6" />
      This can be downloaded, but not shown here. Files from the blockchain can be harmful, so open them with care.
    </p>
  );
}

export function DownloadLink({ id, label = 'Download' }: { id: number | string; label?: string }) {
  return (
    <a href={`/api/files/${id}`} download className={buttonClass()}>
      <Icon name="download" />
      {label}
    </a>
  );
}
