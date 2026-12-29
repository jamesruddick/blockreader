export type Level = 'clear' | 'possible' | 'repeated' | 'raw';
export type View = 'discoveries' | 'inscriptions' | 'stamps';
export type Kind = 'text' | 'image' | 'document' | 'archive' | 'media' | 'web' | 'token' | 'data' | 'key' | 'mnemonic';
export type JoinStatus = 'verified' | 'likely' | 'incomplete';
export type JoinMethod = 'same-transaction' | 'checksum' | 'list' | 'spending' | 'linked-text' | 'thread' | 'series' | 'siblings';
export type Encoding = 'plain' | 'gzip' | 'brotli' | 'base64' | 'yenc';
export type Verdict = 'real' | 'not';

export interface Page<T> {
  items: T[];
  next: number | null;
}

export interface Target {
  blockHash: string | null;
  height: number | null;
  tx: number | null;
  txid: string | null;
  field: string | null;
  start: number | null;
  len: number | null;
  joinHash: string | null;
  onFinding: boolean;
}

export interface Entry {
  id: number;
  target: Target;
  bookmarked: boolean;
  body: string;
  verdict: Verdict | null;
  deleted: boolean;
  version: number;
  created: number;
  updated: number;
}

export interface ListedEntry extends Entry {
  attached: boolean;
  finding: number | null;
  preview: string;
}

export interface HistoryItem {
  id: number;
  at: number;
  action: string;
  before: Entry | null;
  after: Entry | null;
  undone: boolean;
}

export interface Span {
  field: string;
  start: number;
  len: number;
}

export interface Joined {
  hash: string;
  status: JoinStatus;
  method: JoinMethod;
  kind: Kind;
  mime: string | null;
  len: number;
  height: number;
  preview: string;
  picture: boolean;
}

export interface Piece {
  tx: number | null;
  height: number | null;
  blockHash: string | null;
  txid: string;
  source: string | null;
  start: number;
  len: number;
}

export interface JoinedDetail extends Joined {
  pieces: Piece[];
  spans: Span[];
  note: Entry | null;
}

export interface Finding {
  id: number;
  height: number;
  blockHash: string;
  tx: number;
  txid: string;
  view: View;
  level: Level;
  autoLevel: Level;
  corrected: boolean;
  kind: Kind;
  mime: string | null;
  source: string;
  start: number;
  len: number;
  reason: string;
  preview: string;
  encoding: Encoding;
  /** The inscription whose content this one shows. */
  link: string | null;
  parents: string[];
  /** Inscriptions this one loads. */
  uses: string[];
  picture: boolean;
  time: number | null;
  joined: Joined | null;
  note: Entry | null;
}

export interface FindingDetail extends Finding {
  spans: Span[];
}

export interface TxSummary {
  index: number;
  txid: string;
  inputs: number;
  outputs: number;
  size: number;
  findings: number;
  level: Level;
}

export interface Block {
  height: number;
  hash: string;
  time: number;
  size: number;
  txCount: number;
  previous: number | null;
  next: number | null;
  previousInteresting: number | null;
  nextInteresting: number | null;
  scanned: boolean;
  levels: [number, number, number, number];
  highlights: Finding[];
  joined: Joined[];
  notes: Entry[];
  txs: TxSummary[];
  nextCursor: number | null;
}

export interface TxField {
  field: string;
  part: 'input' | 'witness' | 'output';
  len: number;
  peek: string;
  value: number | null;
}

export interface TxDetail {
  height: number;
  index: number;
  txid: string;
  fields: TxField[];
  findings: FindingDetail[];
  nextCursor: number | null;
}

export interface FieldPart {
  field: string;
  len: number;
  offset: number;
  hex: string;
  next: number | null;
}

export interface TextPart {
  text: string;
  offset: number;
  next: number | null;
  total: number;
}

export interface Density {
  size: number;
  sections: Record<string, number>;
}

export interface Lookup {
  block: number | null;
  tx?: number;
  finding?: number | null;
  unknownTx?: string;
}

type Stage = 'starting' | 'reading-headers' | 'scanning' | 'up-to-date' | 'limit-reached' | 'disk-full' | 'stopped' | 'failed';
export type Counts = [number, number, number, number];

export interface Storage {
  index: number;
  previews: number;
  notes: number;
  backups: number;
  other: number;
  total: number;
  limit: number;
  diskFree: number | null;
  projected: number | null;
  perMillionInscriptions: number | null;
  warning: boolean;
}

export interface Status {
  version: string;
  stage: Stage;
  error: string | null;
  height: number | null;
  last: number;
  tip: number;
  bytesDone: number;
  bytesTotal: number;
  blocksPerSecond: number;
  secondsLeft: number | null;
  unconnected: number;
  firstScan: number | null;
  rescanOffered: boolean;
  totals: Record<View, Counts>;
  damaged: { height: number; reason: string }[];
  storage: Storage;
  previews: 'all' | 'main' | 'none';
  search: { hash: string; done: number; total: number; found: number; finished: boolean } | null;
}

export type Decision = { choice: 'raise'; limitGb: number } | { choice: 'drop-routine' | 'drop-previews' | 'stop' | 'resume' };

/** What a new bookmark or note is attached to. */
export type Place = { finding: number } | { joined: string } | { block: string; tx?: number; field?: string };
