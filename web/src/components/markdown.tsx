import { createElement, Fragment, memo, useMemo } from 'react';
import { type Block, type Inline, parseInline, parseMarkdown } from '@/lib/markdown';
import { ChainText } from './chain-text';

/** Headings in chain text sit below the page's own headings. */
const HEADINGS = ['h3', 'h4', 'h5', 'h6', 'h6', 'h6'];

function Inlines({ text }: { text: string }) {
  return <InlineParts parts={useMemo(() => parseInline(text), [text])} />;
}

function InlineParts({ parts }: { parts: Inline[] }) {
  return parts.map((part, i) => (
    // biome-ignore lint/suspicious/noArrayIndexKey: the parts of a text never move
    <Fragment key={i}>
      <InlinePart part={part} />
    </Fragment>
  ));
}

function InlinePart({ part }: { part: Inline }) {
  switch (part.type) {
    case 'text':
      return <ChainText text={part.text} />;
    case 'code':
      return (
        <code className="rounded-xs bg-shade-strong px-1 font-mono text-[0.875em]">
          <ChainText text={part.text} />
        </code>
      );
    case 'em':
      return (
        <em>
          <InlineParts parts={part.children} />
        </em>
      );
    case 'strong':
      return (
        <strong className="font-semibold">
          <InlineParts parts={part.children} />
        </strong>
      );
    case 'link':
      return (
        <>
          <InlineParts parts={part.children} />
          {part.url && <Address url={part.url} />}
        </>
      );
    case 'image':
      return (
        <span className="text-faint">
          [Image: <ChainText text={part.alt} />]{part.url && <Address url={part.url} />}
        </span>
      );
    default:
      return <br />;
  }
}

/** Where a link points, shown as text. Links in chain text are never followed. */
function Address({ url }: { url: string }) {
  return (
    <span className="text-faint">
      {' ('}
      <span className="font-mono text-[0.875em] break-all">
        <ChainText text={url} />
      </span>
      {')'}
    </span>
  );
}

function Blocks({ blocks }: { blocks: Block[] }) {
  return blocks.map((block, i) => (
    // biome-ignore lint/suspicious/noArrayIndexKey: the blocks of a text never move
    <BlockPart key={i} block={block} />
  ));
}

const BlockPart = memo(function BlockPart({ block }: { block: Block }) {
  switch (block.type) {
    case 'heading':
      return createElement(
        HEADINGS[block.level - 1]!,
        { className: block.level <= 2 ? 'text-lg font-semibold' : 'font-semibold' },
        <Inlines text={block.text} />,
      );
    case 'paragraph':
      return (
        <p>
          <Inlines text={block.text} />
        </p>
      );
    case 'code':
    case 'preformatted':
      return (
        <pre className="w-fit min-w-full rounded-lg bg-shade-strong px-3 py-2.5 font-mono text-sm leading-snug">
          <ChainText text={block.text} />
        </pre>
      );
    case 'quote':
      return (
        <blockquote className="flex flex-col gap-3 border-l-2 border-edge pl-4 text-faint">
          <Blocks blocks={block.blocks} />
        </blockquote>
      );
    case 'list': {
      const items = block.items.map((item, n) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: the items of a text never move
        <li key={n} className="pl-1 [&>*+*]:mt-2">
          <Blocks blocks={item} />
        </li>
      ));
      return block.ordered ? (
        <ol start={block.start} className="flex list-decimal flex-col gap-1.5 pl-6">
          {items}
        </ol>
      ) : (
        <ul className="flex list-disc flex-col gap-1.5 pl-6">{items}</ul>
      );
    }
    case 'table':
      return (
        <table className="text-sm">
          <thead>
            <tr>
              {block.head.map((cell, n) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: the cells of a text never move
                <th key={n} className="border-b border-edge px-3 py-1.5 text-left font-semibold first:pl-0">
                  <Inlines text={cell} />
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {block.rows.map((row, r) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: the rows of a text never move
              <tr key={r}>
                {row.map((cell, n) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: the cells of a text never move
                  <td key={n} className="border-b border-line px-3 py-1.5 first:pl-0">
                    <Inlines text={cell} />
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      );
    default:
      return <hr className="border-line" />;
  }
});

/** Chain text written in Markdown, shown with its formatting. It is still only ever text. */
export function Markdown({ text }: { text: string }) {
  const blocks = useMemo(() => parseMarkdown(text), [text]);
  return (
    <div className="flex max-w-prose flex-col gap-4 leading-relaxed">
      <Blocks blocks={blocks} />
    </div>
  );
}
