import type { Span } from '@/api/types';

export const ROW = 16;

export interface Range {
  start: number;
  end: number;
}

/** The parts of a field that findings cover, merged and in order. */
export function marksIn(spans: Span[], field: string): Range[] {
  const sorted = spans
    .filter(s => s.field === field && s.len > 0)
    .map(s => ({ start: s.start, end: s.start + s.len }))
    .sort((a, b) => a.start - b.start);
  const merged: Range[] = [];
  for (const range of sorted) {
    const last = merged.at(-1);
    if (last && range.start <= last.end) last.end = Math.max(last.end, range.end);
    else merged.push(range);
  }
  return merged;
}

export function bytesOf(hex: string): number[] {
  return Array.from({ length: hex.length / 2 }, (_, i) => Number.parseInt(hex.slice(i * 2, i * 2 + 2), 16));
}

export interface Run {
  marked: boolean;
  from: number;
  hex: string;
  text: string;
}

const visible = (byte: number) => (byte >= 0x20 && byte < 0x7f ? String.fromCharCode(byte) : '·');

/** Lays bytes out in rows of 16 as hex and text, split only where a mark starts or ends. */
export function runs(bytes: number[], offset: number, marks: Range[]): Run[] {
  const all: Run[] = [];
  let mark = 0;
  for (let i = 0; i < bytes.length; i++) {
    const at = offset + i;
    while (mark < marks.length && marks[mark]!.end <= at) mark++;
    const marked = mark < marks.length && marks[mark]!.start <= at;
    const lineEnds = i % ROW === ROW - 1 || i === bytes.length - 1;
    const pair = bytes[i]!.toString(16).padStart(2, '0');
    let run = all.at(-1);
    if (!run || run.marked !== marked) {
      run = { marked, from: at, hex: '', text: '' };
      all.push(run);
    }
    run.hex += pair + (lineEnds ? '\n' : i % 8 === 7 ? '  ' : ' ');
    run.text += visible(bytes[i]!) + (lineEnds ? '\n' : '');
  }
  return all;
}

export function offsets(length: number, offset: number): string {
  const rows = Math.ceil(length / ROW);
  return Array.from({ length: rows }, (_, i) => (offset + i * ROW).toString(16).padStart(5, '0')).join('\n');
}
