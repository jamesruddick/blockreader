import type { Counts, Encoding, JoinMethod, JoinStatus, Kind, Level, Target, View } from '@/api/types';

const number = new Intl.NumberFormat('en-US');
const date = new Intl.DateTimeFormat('en-US', { dateStyle: 'medium' });
const dateTime = new Intl.DateTimeFormat('en-US', { dateStyle: 'medium', timeStyle: 'short' });

export const count = (n: number) => number.format(n);
export const day = (seconds: number) => date.format(seconds * 1000);
export const moment = (seconds: number) => dateTime.format(seconds * 1000);
export const plural = (n: number, one: string, many = `${one}s`) => `${count(n)} ${n === 1 ? one : many}`;
export const short = (id: string) => `${id.slice(0, 8)}…${id.slice(-8)}`;

export function size(bytes: number): string {
  const units = ['bytes', 'KB', 'MB', 'GB', 'TB'];
  let value = bytes;
  let unit = 0;
  while (value >= 999.5 && unit < units.length - 1) {
    value /= 1000;
    unit++;
  }
  if (unit === 0) return plural(bytes, 'byte');
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${units[unit]}`;
}

export function duration(seconds: number): string {
  const minutes = Math.round(seconds / 60);
  if (minutes < 1) return 'less than a minute';
  if (minutes < 60) return plural(minutes, 'minute');
  const hours = Math.round(minutes / 60);
  return hours < 48 ? plural(hours, 'hour') : plural(Math.round(hours / 24), 'day');
}

export function bitcoin(sats: number): string {
  return `${(sats / 1e8).toFixed(8).replace(/\.?0+$/, '')} BTC`;
}

export const LEVELS: Level[] = ['clear', 'possible', 'repeated', 'raw'];
export const KINDS: Kind[] = ['text', 'image', 'document', 'archive', 'media', 'web', 'token', 'data', 'key', 'mnemonic'];

export const levelName: Record<Level, string> = { clear: 'Clear', possible: 'Possible', repeated: 'Repeated', raw: 'Raw' };
export const levelHint: Record<Level, string> = {
  clear: 'Almost certainly deliberate',
  possible: 'Needs a human look',
  repeated: 'Readable but routine',
  raw: 'No sign of a message',
};
export const kindName: Record<Kind, string> = {
  text: 'Text',
  image: 'Image',
  document: 'Document',
  archive: 'Archive',
  media: 'Audio or Video',
  web: 'Web Page',
  token: 'Token Record',
  data: 'Data',
  key: 'Private Key',
  mnemonic: 'Mnemonic Phrase',
};
export const viewName: Record<View, string> = { discoveries: 'Discoveries', inscriptions: 'Inscriptions', stamps: 'Stamps' };
export const statusName: Record<JoinStatus, string> = { verified: 'Verified', likely: 'Likely', incomplete: 'Incomplete' };
export const statusHint: Record<JoinStatus, string> = {
  verified: "A checksum or the file's own structure confirms that the pieces belong together.",
  likely: 'The pieces are linked and fit together, but nothing proves it.',
  incomplete: 'The start was found, but pieces are missing.',
};
export const methodName: Record<JoinMethod, string> = {
  'same-transaction': 'Pieces in the Same Transaction',
  checksum: 'Stored Length and Checksum',
  list: 'List of Transactions',
  spending: 'Transactions That Spend From One Another',
  'linked-text': 'Text Split Across Transactions',
  thread: 'Messages From the Same Sender',
  series: 'Coinbase Messages From One Mining Pool',
  siblings: 'Transactions Sent Side by Side',
};

/** Threads and series gather separate messages, where other methods rebuild one item. */
export const isGathered = (method: JoinMethod) => method === 'thread' || method === 'series';
export const joinLabel = (method: JoinMethod) => (method === 'thread' ? 'Thread' : method === 'series' ? 'Series' : 'Joined Item');

export const encodingName: Record<Encoding, string> = {
  plain: 'As It Is',
  gzip: 'Gzip',
  brotli: 'Brotli',
  base64: 'Base64',
  yenc: 'yEnc',
};

export const total = (counts: Counts) => counts.reduce((a, b) => a + b, 0);

export function fieldName(field: string): string {
  const [name, a, b] = field.split('.');
  if (name === 'in') return `Input ${a} Script`;
  if (name === 'wit') return `Input ${a} Witness ${b}`;
  if (name === 'out') return `Output ${a} Script`;
  return field;
}

const GROUPS: Record<string, string> = {
  hashes: 'Fake Addresses',
  keyhashes: 'Fake Addresses',
  wkeyhashes: 'Fake SegWit Addresses',
  scripthashes: 'Fake Script Addresses',
  taproot: 'Fake Taproot Addresses',
  keys: 'Fake Public Keys',
  keystail: 'Fake Public Keys',
  keysmid: 'Fake Public Keys',
  pushes: 'Output Scripts',
  returns: 'OP_RETURN Outputs',
};

/** Says where a finding was stored, from the source name the server uses. */
export function sourceName(source: string): string {
  const [name, rest = ''] = source.split(':');
  switch (name) {
    case 'raw':
    case 'push':
      return fieldName(rest);
    case 'outs':
      return GROUPS[rest.replace('=', '')] ?? 'Outputs';
    case 'ins':
      return 'Input Scripts';
    case 'redeem':
      return 'Redeem Scripts';
    case 'insc':
      return `Inscription in Input ${rest.split('.')[0]}`;
    case 'cp':
      return 'Counterparty Data';
    case 'stamp':
    case 'olga':
    case 'srec':
      return 'Bitcoin Stamp';
    default:
      return source;
  }
}

export function targetName(target: Target): string {
  if (target.joinHash) return 'Joined Item';
  if (target.height === null) return 'Unknown Place';
  const parts = [`Block ${count(target.height)}`];
  if (target.tx !== null) parts.push(`Transaction ${count(target.tx)}`);
  if (target.field) parts.push(sourceName(target.field.includes(':') ? target.field : `raw:${target.field}`));
  return parts.join(' · ');
}

const TYPES: Record<string, string> = {
  'image/png': 'PNG Image',
  'image/jpeg': 'JPEG Image',
  'image/jpg': 'JPEG Image',
  'image/gif': 'GIF Image',
  'image/webp': 'WebP Image',
  'image/avif': 'AVIF Image',
  'image/svg+xml': 'SVG Image',
  'application/pdf': 'PDF Document',
  'application/zip': 'ZIP Archive',
  'application/gzip': 'Gzip Archive',
  'application/x-7z-compressed': '7-Zip Archive',
  'application/json': 'JSON',
  'text/plain': 'Text',
  'text/html': 'Web Page',
};

/** A familiar name for a file type, or the type itself when it has none. */
export function fileType(mime: string | null, kind: Kind): string {
  const base = mime?.split(';')[0]?.trim().toLowerCase();
  return base ? (TYPES[base] ?? base) : kindName[kind];
}
