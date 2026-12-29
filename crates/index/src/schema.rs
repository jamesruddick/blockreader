/// Raise when the tables change. An older index is rebuilt, since it can always be scanned again.
pub const INDEX_VERSION: i64 = 2;
pub const PREVIEWS_VERSION: i64 = 2;

/// Indexes added since the first release. An existing index gets them without being rebuilt.
pub const INDEX_ADDED: &str = "
CREATE INDEX IF NOT EXISTS blocks_unread ON blocks (height) WHERE error IS NOT NULL;
CREATE INDEX IF NOT EXISTS blocks_version ON blocks (version);
CREATE INDEX IF NOT EXISTS open_joins_tail8 ON open_joins (substr(tail, 1, 8)) WHERE closed IS NULL;
";

pub const INDEX: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value) WITHOUT ROWID;

CREATE TABLE blocks (
    height INTEGER PRIMARY KEY,
    hash TEXT NOT NULL,
    version INTEGER NOT NULL,
    error TEXT
);

-- The id packs the block height, the position in the block and a counter, so ids sort in chain order.
CREATE TABLE findings (
    id INTEGER PRIMARY KEY,
    txid BLOB NOT NULL,
    view INTEGER NOT NULL,
    level INTEGER NOT NULL,
    auto_level INTEGER NOT NULL,
    corrected INTEGER NOT NULL,
    kind INTEGER NOT NULL,
    mime INTEGER,
    source TEXT NOT NULL,
    start INTEGER NOT NULL,
    len INTEGER NOT NULL,
    encoding INTEGER NOT NULL,
    reason INTEGER NOT NULL,
    count INTEGER NOT NULL,
    preview TEXT,
    text_key INTEGER,
    link TEXT
);
CREATE INDEX findings_list ON findings (view, level, kind);
CREATE INDEX findings_txid ON findings (substr(txid, 1, 8));
CREATE INDEX findings_text ON findings (text_key) WHERE text_key IS NOT NULL;

CREATE TABLE mimes (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
CREATE TABLE text_counts (key INTEGER PRIMARY KEY, blocks INTEGER NOT NULL);
CREATE TABLE density (
    view INTEGER NOT NULL,
    level INTEGER NOT NULL,
    section INTEGER NOT NULL,
    n INTEGER NOT NULL,
    PRIMARY KEY (view, level, section)
) WITHOUT ROWID;
CREATE VIRTUAL TABLE search USING fts5 (preview, content = 'findings', content_rowid = 'id', detail = none);

CREATE TABLE candidates (id INTEGER PRIMARY KEY, txid8 INTEGER NOT NULL, flags INTEGER NOT NULL);
CREATE INDEX candidates_txid ON candidates (txid8);

CREATE TABLE joins (
    id INTEGER PRIMARY KEY,
    root INTEGER NOT NULL,
    hash TEXT NOT NULL,
    height INTEGER NOT NULL,
    status INTEGER NOT NULL,
    method INTEGER NOT NULL,
    kind INTEGER NOT NULL,
    mime TEXT,
    start INTEGER NOT NULL,
    len INTEGER NOT NULL,
    encoding INTEGER NOT NULL,
    preview TEXT NOT NULL
);
CREATE INDEX joins_hash ON joins (hash);
CREATE INDEX joins_root ON joins (root);
CREATE TABLE join_pieces (
    join_id INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    tx INTEGER,
    txid BLOB NOT NULL,
    source TEXT,
    start INTEGER NOT NULL,
    len INTEGER NOT NULL,
    PRIMARY KEY (join_id, seq)
) WITHOUT ROWID;
CREATE INDEX join_pieces_tx ON join_pieces (tx);
CREATE INDEX join_pieces_missing ON join_pieces (txid) WHERE tx IS NULL;

-- Files that started but have not ended yet.
CREATE TABLE open_joins (
    id INTEGER PRIMARY KEY,
    tail BLOB NOT NULL,
    root INTEGER NOT NULL,
    height INTEGER NOT NULL,
    closed INTEGER,
    pieces TEXT NOT NULL,
    data BLOB NOT NULL
);
CREATE INDEX open_joins_tail ON open_joins (tail);
CREATE INDEX open_joins_root ON open_joins (root);

-- Candidates by the transactions they spend, so pieces sent side by side can find each other.
CREATE TABLE siblings (parent8 INTEGER NOT NULL, id INTEGER NOT NULL);
CREATE INDEX siblings_parent ON siblings (parent8);

-- Coinbase messages by the pool tag beside them, to follow a pool's messages from block to block.
CREATE TABLE series (tag INTEGER NOT NULL, id INTEGER NOT NULL);
CREATE INDEX series_tag ON series (tag, id);
";

pub const PREVIEWS: &str = "
CREATE VIRTUAL TABLE main USING fts5 (text, detail = none);
CREATE VIRTUAL TABLE routine USING fts5 (text, detail = none);
";
