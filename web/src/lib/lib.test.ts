import { describe, expect, it } from 'vitest';
import { url } from '@/api/client';
import { binsOf } from './bins';
import { bitcoin, duration, fileType, size, sourceName, targetName } from './format';
import { bytesOf, marksIn, offsets, runs } from './hex';
import { reveal } from './text';

const visible = (text: string) =>
  reveal(text)
    .map(p => ('text' in p ? p.text : `[${p.mark}]`))
    .join('');

describe('reveal', () => {
  it('leaves ordinary text alone', () => {
    for (const text of ['', 'Hello\n\tthere', 'שלום', 'Привет', '写给未来的人们', '👩‍👩‍👧 ❤️‍🔥']) expect(visible(text)).toBe(text);
  });
  it('names direction marks and invisible characters', () => {
    expect(visible('a\u200bb\u202ec')).toBe('a[U+200B]b[U+202E]c');
    expect(visible('\u0000\u0000\u0000x')).toBe('[U+0000 ×3]x');
    expect(visible('\u{e0041}')).toBe('[U+E0041]');
    expect(visible('a\ufffd')).toBe('a[U+FFFD]');
  });
  it('never lets a direction control through', () => {
    expect(visible('\u061c\u200e\u200f\u202a\u202b\u202c\u202d\u202e\u2066\u2067\u2068\u2069')).not.toMatch(/[\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/);
  });
});

describe('hex', () => {
  it('merges the marks of one field', () => {
    const spans = [
      { field: 'out.1', start: 10, len: 5 },
      { field: 'out.1', start: 2, len: 8 },
      { field: 'out.0', start: 0, len: 4 },
      { field: 'out.1', start: 40, len: 1 },
    ];
    expect(marksIn(spans, 'out.1')).toEqual([
      { start: 2, end: 15 },
      { start: 40, end: 41 },
    ]);
  });
  it('splits rows only at marks', () => {
    const bytes = bytesOf('48656c6c6f'.repeat(4));
    const all = runs(bytes, 0, [{ start: 5, end: 10 }]);
    expect(all.map(r => r.marked)).toEqual([false, true, false]);
    expect(all.map(r => r.text).join('')).toBe('HelloHelloHelloH\nello\n');
    expect(
      all
        .map(r => r.hex)
        .join('')
        .split('\n')[0],
    ).toBe('48 65 6c 6c 6f 48 65 6c  6c 6f 48 65 6c 6c 6f 48');
    expect(offsets(20, 4096)).toBe('01000\n01010');
  });
  it('continues marks into later parts', () => {
    expect(runs([1, 2], 4096, [{ start: 0, end: 4097 }]).map(r => r.marked)).toEqual([true, false]);
  });
});

describe('format', () => {
  it('writes sizes', () => {
    expect([0, 1, 999, 1000, 184_292, 999_999, 2_581_082, 1e11].map(size)).toEqual([
      '0 bytes',
      '1 byte',
      '999 bytes',
      '1.0 KB',
      '184 KB',
      '1.0 MB',
      '2.6 MB',
      '100 GB',
    ]);
  });
  it('writes amounts and times', () => {
    expect([0, 546, 1e8, 1.5e9].map(bitcoin)).toEqual(['0 BTC', '0.00000546 BTC', '1 BTC', '15 BTC']);
    expect([10, 60, 5400, 400_000].map(duration)).toEqual(['less than a minute', '1 minute', '2 hours', '5 days']);
  });
  it('names places', () => {
    expect(sourceName('push:in.0')).toBe('Input 0 Script');
    expect(sourceName('outs:hashes=')).toBe('Fake Addresses');
    const target = { blockHash: 'a', height: 1234, tx: 2, txid: 'b', field: 'wit.1.0', start: 0, len: 9, joinHash: null, onFinding: false };
    expect(targetName(target)).toBe('Block 1,234 · Transaction 2 · Input 1 Witness 0');
    expect(fileType('image/PNG; x=1', 'image')).toBe('PNG Image');
    expect(fileType('audio/mpeg', 'media')).toBe('audio/mpeg');
  });
});

it('groups the chain into a limited number of bars', () => {
  const bins = binsOf({ size: 1000, sections: { 0: 2, 1: 3, 930: 7 } }, 930_123, 120);
  expect(bins.length).toBeLessThanOrEqual(120);
  expect(bins[0]).toEqual({ from: 0, to: 7999, count: 5 });
  expect(bins.at(-1)).toEqual({ from: 928_000, to: 930_123, count: 7 });
});

it('leaves empty filters out of addresses', () => {
  expect(url('/findings', { q: '', level: null, from: 0, to: undefined, count: false, kind: 'text' })).toBe('/api/findings?from=0&kind=text');
});
