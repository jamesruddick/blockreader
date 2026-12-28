import { describe, expect, it } from 'vitest';
import { looksLikeMarkdown, parseInline, parseMarkdown } from './markdown';

describe('markdown', () => {
  it('reads headings, lists, quotes, code, and rules', () => {
    const blocks = parseMarkdown(
      [
        'An h1 header',
        '============',
        '',
        '### Three ###',
        '',
        '  * one',
        '  * two',
        '',
        '> quoted',
        '> text',
        '',
        '    code here',
        '',
        '~~~python',
        'x = 1',
        '~~~',
        '',
        '***',
      ].join('\n'),
    );
    expect(blocks.map(b => b.type)).toEqual(['heading', 'heading', 'list', 'quote', 'code', 'code', 'rule']);
    expect(blocks[0]).toEqual({ type: 'heading', level: 1, text: 'An h1 header' });
    expect(blocks[1]).toEqual({ type: 'heading', level: 3, text: 'Three' });
    expect(blocks[4]).toEqual({ type: 'code', text: 'code here' });
    expect(blocks[5]).toEqual({ type: 'code', text: 'x = 1' });
  });

  it('nests lists and keeps code inside items', () => {
    const [list] = parseMarkdown([' 1. First:', '', '      * carrots', '      * celery', '', ' 2. Then:', '', '        stir', '', '    Done.'].join('\n'));
    expect(list).toMatchObject({ type: 'list', ordered: true, start: 1 });
    if (list?.type !== 'list') throw new Error('not a list');
    expect(list.items).toHaveLength(2);
    expect(list.items[0]![1]).toMatchObject({ type: 'list', ordered: false });
    expect(list.items[1]!.map(b => b.type)).toEqual(['paragraph', 'code', 'paragraph']);
  });

  it('keeps tables drawn with spaces as written', () => {
    const blocks = parseMarkdown(
      [
        'size  material',
        '----  --------',
        '9     leather',
        '',
        '--------  ----',
        'keyword   text',
        '--------  ----',
        'red       Sunsets',
        '',
        'green     Leaves',
        '--------  ----',
        '',
        'After.',
      ].join('\n'),
    );
    expect(blocks.map(b => b.type)).toEqual(['preformatted', 'preformatted', 'paragraph']);
  });

  it('reads pipe tables', () => {
    const [table] = parseMarkdown('| a | b |\n|---|:-:|\n| 1 | 2 |');
    expect(table).toEqual({ type: 'table', head: ['a', 'b'], rows: [['1', '2']] });
  });

  it('reads emphasis, code, and links, without following links', () => {
    expect(parseInline('*Italic*, **bold**, and `mono`')).toEqual([
      { type: 'em', children: [{ type: 'text', text: 'Italic' }] },
      { type: 'text', text: ', ' },
      { type: 'strong', children: [{ type: 'text', text: 'bold' }] },
      { type: 'text', text: ', and ' },
      { type: 'code', text: 'mono' },
    ]);
    expect(parseInline('a [local\ndoc](x.html) ![pic](p.jpg "t")')).toEqual([
      { type: 'text', text: 'a ' },
      { type: 'link', children: [{ type: 'text', text: 'local doc' }], url: 'x.html' },
      { type: 'text', text: ' ' },
      { type: 'image', alt: 'pic', url: 'p.jpg' },
    ]);
    expect(parseInline('snake_case_name, 5 * 3, \\*bar\\*, <b>x</b>')).toEqual([{ type: 'text', text: 'snake_case_name, 5 * 3, *bar*, <b>x</b>' }]);
    expect(parseInline('one  \ntwo')).toEqual([{ type: 'text', text: 'one' }, { type: 'break' }, { type: 'text', text: 'two' }]);
  });

  it('stays quick on text built to slow it down', () => {
    const started = performance.now();
    parseInline('*a _b [c `d '.repeat(8000));
    parseMarkdown(`${'>'.repeat(5000)}\n${'  * x\n'.repeat(5000)}${'\n'.repeat(5000)}`);
    looksLikeMarkdown('__a'.repeat(7000));
    expect(performance.now() - started).toBeLessThan(1500);
  });

  it('recognizes Markdown, and leaves plain messages alone', () => {
    expect(looksLikeMarkdown('Title\n=====\n\nSome **bold** text.')).toBe(true);
    expect(looksLikeMarkdown('# Notes\n\n- one\n- two')).toBe(true);
    expect(looksLikeMarkdown('The Times 03/Jan/2009 Chancellor on brink of second bailout for banks')).toBe(false);
    expect(looksLikeMarkdown('Hello world! I love you Anna. *hug*')).toBe(false);
  });
});
