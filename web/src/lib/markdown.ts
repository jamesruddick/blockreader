/** Reads Markdown into plain parts to show. Nothing here becomes HTML, and links stay text. */

export type Inline =
  | { type: 'text'; text: string }
  | { type: 'code'; text: string }
  | { type: 'em' | 'strong'; children: Inline[] }
  | { type: 'link'; children: Inline[]; url: string }
  | { type: 'image'; alt: string; url: string }
  | { type: 'break' };

export type Block =
  | { type: 'heading'; level: number; text: string }
  | { type: 'paragraph'; text: string }
  | { type: 'code'; text: string }
  | { type: 'preformatted'; text: string }
  | { type: 'quote'; blocks: Block[] }
  | { type: 'list'; ordered: boolean; start: number; items: Block[][] }
  | { type: 'table'; head: string[]; rows: string[][] }
  | { type: 'rule' };

const MAX_DEPTH = 8;
/** How far ahead a closing mark is looked for, so unmatched marks cannot make reading slow. */
const REACH = 2000;
const MAX_TABLE_LINES = 200;

const FENCE = /^ {0,3}(`{3,}|~{3,})/;
const HEADING = /^ {0,3}(#{1,6})(?:[ \t]|$)/;
const RULE = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/;
const QUOTE = /^ {0,3}> ?/;
const ITEM = /^( {0,3})([*+-]|\d{1,9}[.)])( {1,4}|$)/;
const SETEXT = /^ {0,3}(=+|-+)[ \t]*$/;
const TABLE_RULE = /^ *\|? *:?-+:? *(\| *:?-+:? *)*\|? *$/;
/** Column rules of a table drawn with spaces, as Pandoc writes them. */
const SPACED_TABLE = /^ *-{2,}( +-{2,})+ *$/;
const DASHES = /^ *-{3,} *$/;
const PUNCTUATION = /[!-/:-@[-`{-~]/;
const WORD = /[\p{L}\p{N}]/u;

const indent = (line: string) => line.length - line.trimStart().length;
const blank = (line: string | undefined) => line === undefined || line.trim() === '';
const dedent = (line: string, n: number) => line.slice(Math.min(n, indent(line)));

function filled(lines: string[], from: number) {
  let i = from;
  while (i < lines.length && blank(lines[i])) i++;
  return i;
}

function isRule(line: string) {
  return RULE.test(line) && !SPACED_TABLE.test(line);
}

function startsBlock(line: string) {
  return FENCE.test(line) || HEADING.test(line) || isRule(line) || QUOTE.test(line) || /^ {0,3}([*+-]|1[.)]) +\S/.test(line);
}

function cells(line: string) {
  return line
    .trim()
    .replace(/^\|/, '')
    .replace(/(?<!\\)\|$/, '')
    .split(/(?<!\\)\|/)
    .map(cell => cell.trim());
}

function heading(line: string, level: number): Block {
  const text = line.trim().slice(level).trim();
  return { type: 'heading', level, text: text.replace(/(^|[ \t])#+[ \t]*$/, '').trim() };
}

/** A table drawn with spaces. It ends at a rule followed by a blank line, or at a blank line if it has none. */
function spacedTable(lines: string[], i: number) {
  for (let end = i + 2; end < Math.min(lines.length, i + MAX_TABLE_LINES); end++) {
    if ((SPACED_TABLE.test(lines[end]!) || DASHES.test(lines[end]!)) && blank(lines[end + 1])) return end + 1;
  }
  let end = i + 1;
  while (end < lines.length && !blank(lines[end])) end++;
  return end;
}

function parseBlocks(lines: string[], depth: number): Block[] {
  const blocks: Block[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i]!;
    if (blank(line)) {
      i++;
      continue;
    }
    if (depth >= MAX_DEPTH) {
      blocks.push({ type: 'preformatted', text: lines.slice(i).join('\n') });
      break;
    }
    const fence = FENCE.exec(line);
    if (fence) {
      const mark = fence[1]!;
      const close = new RegExp(`^ {0,3}${mark[0] === '`' ? '`' : '~'}{${mark.length},}[ \\t]*$`);
      let end = i + 1;
      while (end < lines.length && !close.test(lines[end]!)) end++;
      blocks.push({
        type: 'code',
        text: lines
          .slice(i + 1, end)
          .map(l => dedent(l, indent(line)))
          .join('\n'),
      });
      i = end + 1;
      continue;
    }
    if (indent(line) >= 4) {
      let end = i;
      while (end < lines.length && (blank(lines[end]) || indent(lines[end]!) >= 4)) end++;
      while (blank(lines[end - 1])) end--;
      blocks.push({
        type: 'code',
        text: lines
          .slice(i, end)
          .map(l => dedent(l, 4))
          .join('\n'),
      });
      i = end;
      continue;
    }
    const atx = HEADING.exec(line);
    if (atx) {
      blocks.push(heading(line, atx[1]!.length));
      i++;
      continue;
    }
    if ((SPACED_TABLE.test(line) || DASHES.test(line)) && !blank(lines[i + 1])) {
      const end = spacedTable(lines, i);
      blocks.push({ type: 'preformatted', text: lines.slice(i, end).join('\n') });
      i = end;
      continue;
    }
    if (isRule(line)) {
      blocks.push({ type: 'rule' });
      i++;
      continue;
    }
    if (QUOTE.test(line)) {
      const inner: string[] = [];
      while (i < lines.length && QUOTE.test(lines[i]!)) inner.push(lines[i++]!.replace(QUOTE, ''));
      blocks.push({ type: 'quote', blocks: parseBlocks(inner, depth + 1) });
      continue;
    }
    if (ITEM.test(line)) {
      i = parseList(lines, i, depth, blocks);
      continue;
    }
    const next = lines[i + 1] ?? '';
    if (line.includes('|') && next.includes('-') && next.includes('|') && TABLE_RULE.test(next)) {
      const head = cells(line);
      const rows: string[][] = [];
      i += 2;
      while (i < lines.length && !blank(lines[i]) && lines[i]!.includes('|')) rows.push(cells(lines[i++]!));
      blocks.push({ type: 'table', head, rows });
      continue;
    }
    i = parseParagraph(lines, i, blocks);
  }
  return blocks;
}

/** Reads text up to the next blank line or block, and returns the line after it. */
function parseParagraph(lines: string[], i: number, blocks: Block[]) {
  const text = [lines[i]!];
  let level = 0;
  i++;
  while (i < lines.length && !blank(lines[i])) {
    const line = lines[i]!;
    const setext = SETEXT.exec(line);
    if (setext) {
      level = setext[1]![0] === '=' ? 1 : 2;
      i++;
      break;
    }
    if (startsBlock(line)) break;
    text.push(line);
    i++;
  }
  if (level > 0) {
    blocks.push({ type: 'heading', level, text: text.map(l => l.trim()).join(' ') });
  } else if (text.some(l => SPACED_TABLE.test(l)) || text.every(l => /^ *\|( |$)/.test(l))) {
    blocks.push({ type: 'preformatted', text: text.join('\n') });
  } else {
    blocks.push({ type: 'paragraph', text: text.map(l => l.trimStart()).join('\n') });
  }
  return i;
}

/** Reads a list starting at line `i`, and returns the line after it. */
function parseList(lines: string[], i: number, depth: number, blocks: Block[]) {
  const first = ITEM.exec(lines[i]!)!;
  const kind = (marker: string) => (/\d/.test(marker) ? marker.at(-1) : marker);
  const ordered = /\d/.test(first[2]!);
  const items: Block[][] = [];
  while (i < lines.length) {
    const item = ITEM.exec(lines[i]!);
    if (!item || kind(item[2]!) !== kind(first[2]!)) break;
    const width = item[1]!.length + item[2]!.length + Math.max(1, item[3]!.length);
    const content = [lines[i]!.slice(width)];
    i++;
    while (i < lines.length) {
      const line = lines[i]!;
      if (blank(line)) {
        const after = filled(lines, i);
        if (after === lines.length || indent(lines[after]!) < width) break;
        for (; i < after; i++) content.push('');
        continue;
      }
      if (indent(line) >= width) content.push(line.slice(width));
      else if (!blank(lines[i - 1]) && !startsBlock(line) && !ITEM.test(line)) content.push(line.trim());
      else break;
      i++;
    }
    items.push(parseBlocks(content, depth + 1));
    const after = filled(lines, i);
    if (after === lines.length || !ITEM.test(lines[after]!)) break;
    i = after;
  }
  blocks.push({ type: 'list', ordered, start: ordered ? Number.parseInt(first[2]!, 10) : 1, items });
  return i;
}

export function parseMarkdown(text: string): Block[] {
  return parseBlocks(text.replace(/\r\n?/g, '\n').replace(/\t/g, '    ').split('\n'), 0);
}

/** Finds `what` within reach of `origin`, without reading the rest of the text. */
function seek(text: string, what: string, from: number, origin: number) {
  const at = text.slice(origin, origin + REACH).indexOf(what, from - origin);
  return at === -1 ? -1 : origin + at;
}

/** Finds the `]` that closes the `[` at `open`. */
function closing(text: string, open: number) {
  let level = 0;
  for (let i = open; i < Math.min(text.length, open + REACH); i++) {
    const c = text[i];
    if (c === '\\') i++;
    else if (c === '[') level++;
    else if (c === ']' && --level === 0) return i;
  }
  return -1;
}

/** The link target in brackets right after `]`. */
function target(text: string, at: number) {
  if (text[at] !== '(') return null;
  const end = seek(text, ')', at, at);
  if (end === -1) return null;
  const url =
    text
      .slice(at + 1, end)
      .trim()
      .split(/\s+/)[0] ?? '';
  return { url: url.replace(/^<(.*)>$/, '$1'), end: end + 1 };
}

/** Where emphasis that opens at `i` with `mark` closes. */
function emphasisEnd(text: string, i: number, mark: string) {
  const c = mark[0]!;
  const after = text[i + mark.length];
  const opens = after !== undefined && !/\s/.test(after) && after !== c && (c === '*' || !WORD.test(text[i - 1] ?? ' '));
  if (!opens) return -1;
  let end = seek(text, mark, i + mark.length, i);
  while (end !== -1) {
    const beyond = text[end + mark.length] ?? ' ';
    if (!/\s/.test(text[end - 1]!) && beyond !== c && (c === '*' || !WORD.test(beyond))) return end;
    end = seek(text, mark, end + 1, i);
  }
  return -1;
}

export function parseInline(text: string, depth = 0): Inline[] {
  const out: Inline[] = [];
  let plain = '';
  const flush = () => {
    if (plain) out.push({ type: 'text', text: plain });
    plain = '';
  };
  let i = 0;
  while (i < text.length) {
    const c = text[i]!;
    const next = text[i + 1];
    if (c === '\\' && next === '\n') {
      flush();
      out.push({ type: 'break' });
      i += 2;
    } else if (c === '\\' && next !== undefined && PUNCTUATION.test(next)) {
      plain += next;
      i += 2;
    } else if (c === '\n') {
      const hard = plain.endsWith('  ');
      plain = plain.trimEnd();
      if (hard) {
        flush();
        out.push({ type: 'break' });
      } else {
        plain += ' ';
      }
      i++;
    } else if (c === '`') {
      let run = 1;
      while (text[i + run] === '`') run++;
      const fence = '`'.repeat(run);
      let end = seek(text, fence, i + run, i);
      while (end !== -1 && text[end + run] === '`') end = seek(text, fence, end + run + 1, i);
      if (end === -1) {
        plain += fence;
        i += run;
        continue;
      }
      flush();
      const code = text.slice(i + run, end).replace(/\n/g, ' ');
      out.push({ type: 'code', text: /^ .*\S.* $/.test(code) ? code.slice(1, -1) : code });
      i = end + run;
    } else if (depth < MAX_DEPTH && (c === '[' || (c === '!' && next === '['))) {
      const open = c === '!' ? i + 1 : i;
      const close = closing(text, open);
      const link = close === -1 ? null : target(text, close + 1);
      if (!link) {
        plain += text.slice(i, open + 1);
        i = open + 1;
        continue;
      }
      flush();
      const label = text.slice(open + 1, close);
      out.push(c === '!' ? { type: 'image', alt: label, url: link.url } : { type: 'link', children: parseInline(label, depth + 1), url: link.url });
      i = link.end;
    } else if (depth < MAX_DEPTH && (c === '*' || c === '_')) {
      const mark = next === c ? c + c : c;
      const end = emphasisEnd(text, i, mark);
      if (end === -1) {
        plain += mark;
        i += mark.length;
        continue;
      }
      flush();
      out.push({ type: mark.length === 2 ? 'strong' : 'em', children: parseInline(text.slice(i + mark.length, end), depth + 1) });
      i = end + mark.length;
    } else {
      plain += c;
      i++;
    }
  }
  flush();
  return out;
}

const SIGNS = [
  /^ {0,3}#{1,6} \S/m,
  /^\S.*\n {0,3}(={3,}|-{3,}) *$/m,
  /^ {0,3}(```|~~~)/m,
  /^ {0,3}([*+-]|\d{1,3}\.) \S.*\n {0,3}([*+-]|\d{1,3}\.) \S/m,
  /\[[^\]\n]{1,200}\]\([^)\s]{1,200}\)/,
  /\*\*[^\s*][^*\n]{0,200}\*\*/,
  /`[^`\n]{1,200}`/,
  /^ {0,3}> \S/m,
];

/** Whether text was written in Markdown, judged by how many of its signs it shows. */
export function looksLikeMarkdown(text: string) {
  const sample = text.slice(0, 20_000);
  return SIGNS.filter(sign => sign.test(sample)).length >= 2;
}
