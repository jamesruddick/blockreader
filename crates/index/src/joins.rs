use detect::{Encoding, Kind};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::write::short;
use crate::{Db, Id};

/// Most data and items kept while waiting for files to be finished.
const MAX_OPEN_BYTES: i64 = 512 * 1024 * 1024;
const MAX_OPEN: i64 = 20_000;
/// Blocks a finished file's earlier steps are kept, in case the chain is reorganized.
const KEEP_CLOSED: u32 = 200;

macro_rules! codes {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $code:literal => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
        #[serde(rename_all = "kebab-case")]
        #[repr(u8)]
        pub enum $name { $($variant = $code),+ }

        impl $name {
            fn from_code(code: u8) -> Self {
                match code { $($code => Self::$variant,)+ _ => unreachable!("unknown code {code}") }
            }

            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }
        }
    };
}

codes! {
    Status { Verified = 0 => "verified", Likely = 1 => "likely", Incomplete = 2 => "incomplete" }
}

codes! {
    /// How the pieces were put together. Linked text is split mid-sentence, a thread holds separate
    /// messages, a series holds one pool's coinbase messages, and siblings spend the same transaction.
    Method {
        SameTransaction = 0 => "same-transaction",
        Checksum = 1 => "checksum",
        List = 2 => "list",
        Spending = 3 => "spending",
        LinkedText = 4 => "linked-text",
        Thread = 5 => "thread",
        Series = 6 => "series",
        Siblings = 7 => "siblings",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    /// Missing until the transaction has been found.
    pub tx: Option<Id>,
    pub txid: [u8; 32],
    pub source: Option<String>,
    pub start: u32,
    pub len: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinDraft {
    /// The transaction the item starts from.
    pub root: Id,
    pub hash: String,
    /// The newest block with a piece in it.
    pub height: u32,
    pub status: Status,
    pub method: Method,
    pub kind: Kind,
    pub mime: Option<String>,
    /// Where the content is inside the joined pieces, and how it is stored there.
    pub start: u32,
    pub len: u32,
    pub encoding: Encoding,
    pub preview: String,
    pub pieces: Vec<Piece>,
}

#[derive(Clone, Debug)]
pub struct Join {
    pub id: i64,
    pub item: JoinDraft,
}

/// A file that has started but not ended.
#[derive(Clone, Debug)]
pub struct OpenJoin {
    pub root: Id,
    pub tail: [u8; 32],
    pub height: u32,
    pub pieces: Vec<Piece>,
    pub data: Vec<u8>,
}

const COLUMNS: &str = "id, root, hash, height, status, method, kind, mime, start, len, encoding, preview";

fn load(conn: &Connection, sql: &str, args: impl rusqlite::Params, pieces: bool) -> rusqlite::Result<Vec<Join>> {
    let mut query = conn.prepare_cached(&format!("SELECT {COLUMNS} FROM joins {sql}"))?;
    let rows = query.query_map(args, |r| {
        Ok(Join {
            id: r.get(0)?,
            item: JoinDraft {
                root: Id(r.get(1)?),
                hash: r.get(2)?,
                height: r.get(3)?,
                status: Status::from_code(r.get(4)?),
                method: Method::from_code(r.get(5)?),
                kind: Kind::from_code(r.get(6)?).unwrap_or(Kind::Data),
                mime: r.get(7)?,
                start: r.get(8)?,
                len: r.get(9)?,
                encoding: Encoding::from_code(r.get(10)?).unwrap_or(Encoding::Plain),
                preview: r.get(11)?,
                pieces: Vec::new(),
            },
        })
    })?;
    let mut joins = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    if pieces {
        let mut query =
            conn.prepare_cached("SELECT tx, txid, source, start, len FROM join_pieces WHERE join_id = ? ORDER BY seq")?;
        for join in &mut joins {
            let rows = query.query_map([join.id], |r| {
                Ok(Piece {
                    tx: r.get::<_, Option<i64>>(0)?.map(Id),
                    txid: r.get(1)?,
                    source: r.get(2)?,
                    start: r.get(3)?,
                    len: r.get(4)?,
                })
            })?;
            join.item.pieces = rows.collect::<rusqlite::Result<_>>()?;
        }
    }
    Ok(joins)
}

/// Changes to joined items inside one database transaction.
pub struct Session<'a>(pub(crate) &'a Transaction<'a>);

impl Session<'_> {
    /// Saves a joined item, replacing the one with the same `id` if given.
    pub fn put_join(&self, id: Option<i64>, item: &JoinDraft) -> rusqlite::Result<()> {
        if let Some(id) = id {
            self.delete_join(id)?;
        }
        let new =
            self.0.prepare_cached("INSERT INTO joins VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")?.insert(params![
                id,
                item.root.0,
                item.hash,
                item.height,
                item.status as u8,
                item.method as u8,
                item.kind as u8,
                item.mime,
                item.start,
                item.len,
                item.encoding as u8,
                item.preview,
            ])?;
        let mut insert = self.0.prepare_cached("INSERT INTO join_pieces VALUES (?, ?, ?, ?, ?, ?, ?)")?;
        for (seq, p) in item.pieces.iter().enumerate() {
            insert.execute(params![new, seq, p.tx.map(|t| t.0), p.txid, p.source, p.start, p.len])?;
        }
        Ok(())
    }

    pub fn delete_join(&self, id: i64) -> rusqlite::Result<()> {
        self.0.prepare_cached("DELETE FROM join_pieces WHERE join_id = ?")?.execute([id])?;
        self.0.prepare_cached("DELETE FROM joins WHERE id = ?")?.execute([id])?;
        Ok(())
    }

    /// The item that starts from `root` and was made one of these ways.
    pub fn join_from(&self, root: Id, methods: &[Method]) -> rusqlite::Result<Option<Join>> {
        let codes: Vec<String> = methods.iter().map(|m| (*m as u8).to_string()).collect();
        let sql = format!("WHERE root = ? AND method IN ({}) ORDER BY id LIMIT 1", codes.join(", "));
        Ok(load(self.0, &sql, [root.0], true)?.pop())
    }

    /// The newest item made one of these ways that already includes a transaction.
    pub fn join_through(&self, tx: Id, methods: &[Method]) -> rusqlite::Result<Option<Join>> {
        let codes: Vec<String> = methods.iter().map(|m| (*m as u8).to_string()).collect();
        let sql = format!(
            "WHERE method IN ({}) AND id IN (SELECT join_id FROM join_pieces WHERE tx = ?) ORDER BY id DESC LIMIT 1",
            codes.join(", ")
        );
        Ok(load(self.0, &sql, [tx.0], true)?.pop())
    }

    /// Candidates that spend any of the same transactions, other than `not`.
    pub fn siblings(&self, parents: &[[u8; 32]], not: Id) -> rusqlite::Result<Vec<Id>> {
        let mut sql = self
            .0
            .prepare_cached("SELECT DISTINCT id FROM siblings WHERE parent8 = ? AND id <> ? ORDER BY id LIMIT 8")?;
        let mut found = Vec::new();
        for parent in parents.iter().take(4) {
            for id in sql.query_map(params![short(parent), not.0], |r| r.get(0).map(Id))? {
                let id = id?;
                if !found.contains(&id) {
                    found.push(id);
                }
            }
        }
        Ok(found)
    }

    /// Remembers a coinbase message beside a pool tag.
    pub fn put_series(&self, tag: i64, tx: Id) -> rusqlite::Result<()> {
        self.0.prepare_cached("INSERT INTO series VALUES (?, ?)")?.execute(params![tag, tx.0])?;
        Ok(())
    }

    /// The pool's last coinbase message between `after` and `before`.
    pub fn last_in_series(&self, tag: i64, after: Id, before: Id) -> rusqlite::Result<Option<Id>> {
        self.0
            .prepare_cached("SELECT id FROM series WHERE tag = ? AND id >= ? AND id < ? ORDER BY id DESC LIMIT 1")?
            .query_row(params![tag, after.0, before.0], |r| r.get(0).map(Id))
            .optional()
    }

    /// The clear message in a transaction known by its place.
    pub fn clear_text_in(&self, tx: Id) -> rusqlite::Result<Option<Piece>> {
        self.0
            .prepare_cached(
                "SELECT txid, source, start, len FROM findings
                 WHERE id >= ?1 AND id < ?2 AND view = 0 AND auto_level = 0 AND kind = 0
                 ORDER BY len DESC LIMIT 1",
            )?
            .query_row(params![tx.0, tx.0 + Id::MAX_N as i64 + 1], |r| {
                Ok(Piece { tx: Some(tx), txid: r.get(0)?, source: r.get(1)?, start: r.get(2)?, len: r.get(3)? })
            })
            .optional()
    }

    /// Items that list this transaction but have not found it yet.
    pub fn waiting_for(&self, txid: &[u8; 32]) -> rusqlite::Result<Vec<Join>> {
        load(
            self.0,
            "WHERE id IN (SELECT join_id FROM join_pieces WHERE txid = ? AND tx IS NULL) LIMIT 16",
            [txid],
            true,
        )
    }

    /// A clear message in this transaction, for linking text together.
    pub fn clear_text(&self, txid: &[u8; 32], before: Id) -> rusqlite::Result<Option<(Id, Piece)>> {
        self.0
            .prepare_cached(
                "SELECT id, source, start, len FROM findings
                 WHERE substr(txid, 1, 8) = substr(?1, 1, 8) AND txid = ?1 AND view = 0 AND auto_level = 0 AND kind = 0
                     AND id < ?2
                 ORDER BY id DESC LIMIT 1",
            )?
            .query_row(params![txid, before.0], |r| {
                let id = Id(r.get(0)?);
                let piece =
                    Piece { tx: Some(id.whole_tx()), txid: *txid, source: r.get(1)?, start: r.get(2)?, len: r.get(3)? };
                Ok((id, piece))
            })
            .optional()
    }

    /// Candidates that could be this transaction. Only part of the ID is stored, so check each one.
    pub fn candidates(&self, txid: &[u8; 32]) -> rusqlite::Result<Vec<Id>> {
        let mut sql = self.0.prepare_cached("SELECT id FROM candidates WHERE txid8 = ? ORDER BY id LIMIT 8")?;
        sql.query_map([short(txid)], |r| r.get(0).map(Id))?.collect()
    }

    pub fn put_open(&self, open: &OpenJoin) -> rusqlite::Result<()> {
        let pieces = serde_json::to_string(&open.pieces).expect("pieces are plain data");
        self.0
            .prepare_cached("INSERT INTO open_joins (tail, root, height, pieces, data) VALUES (?, ?, ?, ?, ?)")?
            .execute(params![open.tail, open.root.0, open.height, pieces, open.data])?;
        Ok(())
    }

    pub fn open_count(&self, root: Id) -> rusqlite::Result<usize> {
        self.0.prepare_cached("SELECT COUNT(*) FROM open_joins WHERE root = ?")?.query_row([root.0], |r| r.get(0))
    }

    pub fn open_at(&self, tail: &[u8; 32]) -> rusqlite::Result<Vec<OpenJoin>> {
        self.read_open("WHERE tail = ? AND closed IS NULL ORDER BY length(data) DESC LIMIT 8", params![tail])
    }

    /// Unfinished files whose last piece is one of these candidates. The candidates are matched by
    /// their short transaction ID, so no block has to be read to find them.
    pub fn open_beside(&self, candidates: &[Id]) -> rusqlite::Result<Vec<OpenJoin>> {
        let mut short_id = self.0.prepare_cached("SELECT txid8 FROM candidates WHERE id = ?")?;
        let mut found = Vec::new();
        for id in candidates {
            let Some(txid8) = short_id.query_row([id.0], |r| r.get::<_, i64>(0)).optional()? else { continue };
            let tail = txid8.to_le_bytes();
            let sql = "WHERE substr(tail, 1, 8) = ? AND closed IS NULL ORDER BY length(data) DESC LIMIT 8";
            found.extend(self.read_open(sql, params![&tail[..]])?);
        }
        Ok(found)
    }

    /// The furthest any unfinished version of a file has come.
    pub fn longest_open(&self, root: Id) -> rusqlite::Result<Option<OpenJoin>> {
        Ok(self.read_open("WHERE root = ? ORDER BY length(data) DESC LIMIT 1", params![root.0])?.pop())
    }

    fn read_open(&self, sql: &str, args: impl rusqlite::Params) -> rusqlite::Result<Vec<OpenJoin>> {
        let mut query =
            self.0.prepare_cached(&format!("SELECT root, tail, height, pieces, data FROM open_joins {sql}"))?;
        query
            .query_map(args, |r| {
                Ok(OpenJoin {
                    root: Id(r.get(0)?),
                    tail: r.get(1)?,
                    height: r.get(2)?,
                    pieces: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
                    data: r.get(4)?,
                })
            })?
            .collect()
    }

    /// Stops extending a file that is whole.
    pub fn close_open(&self, root: Id, height: u32) -> rusqlite::Result<()> {
        self.0.prepare_cached("UPDATE open_joins SET closed = ? WHERE root = ?")?.execute(params![height, root.0])?;
        Ok(())
    }

    /// Keeps the waiting list within its limits, dropping the oldest first.
    pub fn prune_open(&self, height: u32) -> rusqlite::Result<()> {
        self.0.execute("DELETE FROM open_joins WHERE closed < ?", [height.saturating_sub(KEEP_CLOSED)])?;
        self.0.execute(
            "DELETE FROM open_joins WHERE id IN (
                 SELECT id FROM (
                     SELECT id, ROW_NUMBER() OVER newest AS n, SUM(length(data)) OVER newest AS bytes
                     FROM open_joins WINDOW newest AS (ORDER BY id DESC)
                 ) WHERE n > ? OR bytes > ?
             )",
            [MAX_OPEN, MAX_OPEN_BYTES],
        )?;
        Ok(())
    }

    /// Takes pieces from `height` up out of joined items, and returns the items that remain.
    pub(crate) fn cut_joins(&self, height: u32) -> rusqlite::Result<Vec<Join>> {
        let from = Id::first_in(height).0;
        self.0.execute("DELETE FROM open_joins WHERE height >= ?", [height])?;
        self.0.execute("UPDATE open_joins SET closed = NULL WHERE closed >= ?", [height])?;
        self.0.execute("DELETE FROM join_pieces WHERE join_id IN (SELECT id FROM joins WHERE root >= ?)", [from])?;
        self.0.execute("DELETE FROM joins WHERE root >= ?", [from])?;
        let damaged = load(self.0, "WHERE id IN (SELECT join_id FROM join_pieces WHERE tx >= ?)", [from], true)?;
        for join in &damaged {
            match join.item.method {
                Method::List => self.0.execute(
                    "UPDATE join_pieces SET tx = NULL, source = NULL, start = 0, len = 0 WHERE join_id = ? AND tx >= ?",
                    [join.id, from],
                )?,
                _ => self.0.execute("DELETE FROM join_pieces WHERE join_id = ? AND tx >= ?", [join.id, from])?,
            };
        }
        let mut left = Vec::new();
        for join in damaged {
            left.extend(load(self.0, "WHERE id = ?", [join.id], true)?);
        }
        Ok(left)
    }
}

impl Db {
    pub fn join(&self, hash: &str) -> rusqlite::Result<Option<Join>> {
        self.read(|h| Ok(load(&h.index, "WHERE hash = ? ORDER BY status, id LIMIT 1", [hash], true)?.pop()))
    }

    /// Joined items with a piece in one transaction or block, without their pieces.
    pub fn joins_between(&self, from: Id, to: Id, limit: usize) -> rusqlite::Result<Vec<Join>> {
        self.read(|h| {
            let sql =
                "WHERE id IN (SELECT join_id FROM join_pieces WHERE tx >= ? AND tx < ?) ORDER BY status, id LIMIT ?";
            load(&h.index, sql, params![from.0, to.0, limit], false)
        })
    }

    /// A page of joined items, newest first.
    pub fn joins(&self, cursor: Option<i64>, limit: usize) -> rusqlite::Result<(Vec<Join>, Option<i64>)> {
        self.read(|h| {
            let sql = "WHERE id < ? ORDER BY id DESC LIMIT ?";
            let mut joins = load(&h.index, sql, params![cursor.unwrap_or(i64::MAX), limit + 1], false)?;
            let more = joins.len() > limit;
            joins.truncate(limit);
            let next = joins.last().map(|j| j.id).filter(|_| more);
            Ok((joins, next))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finished_files_are_dropped_once_past_reorganization_depth() {
        let dir = std::env::temp_dir().join(format!("blockreader-index-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open(&dir, false).unwrap();
        let (done, waiting) = (Id::new(1, 1, 0), Id::new(2, 1, 0));
        db.session(|s| {
            for root in [done, waiting] {
                let open = OpenJoin {
                    root,
                    tail: [root.height() as u8; 32],
                    height: root.height(),
                    pieces: vec![],
                    data: vec![1],
                };
                s.put_open(&open)?;
            }
            s.close_open(done, 10)?;
            s.prune_open(10 + KEEP_CLOSED)?;
            assert_eq!(s.open_count(done)?, 1);
            s.prune_open(11 + KEEP_CLOSED)?;
            assert_eq!((s.open_count(done)?, s.open_count(waiting)?), (0, 1));
            Ok(())
        })
        .unwrap();
        drop(db);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
