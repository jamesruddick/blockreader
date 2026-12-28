/// Each step upgrades the file by one version. Never edit a step that has shipped; add a new one.
pub const MIGRATIONS: &[&str] = &["
CREATE TABLE entries (
    id INTEGER PRIMARY KEY,
    block_hash TEXT,
    height INTEGER,
    tx INTEGER,
    txid TEXT,
    field TEXT,
    start INTEGER,
    len INTEGER,
    join_hash TEXT,
    on_finding INTEGER NOT NULL,
    bookmarked INTEGER NOT NULL,
    body TEXT NOT NULL,
    verdict TEXT,
    deleted INTEGER NOT NULL,
    version INTEGER NOT NULL,
    created INTEGER NOT NULL,
    updated INTEGER NOT NULL
);
CREATE INDEX entries_place ON entries (block_hash, tx);
CREATE INDEX entries_txid ON entries (txid);
CREATE INDEX entries_join ON entries (join_hash);

CREATE TABLE history (
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    entry INTEGER,
    action TEXT NOT NULL,
    before TEXT,
    after TEXT,
    undone INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
"];
