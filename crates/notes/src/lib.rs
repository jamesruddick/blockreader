//! Bookmarks, notes and corrections, with a history that can be undone.

mod backup;
mod date;
mod schema;

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub use backup::{list as list_backups, restore};
pub use date::{day, now};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use schema::MIGRATIONS;
use serde::{Deserialize, Serialize};

pub const MAX_BODY: usize = 10_000;
const MAX_ENTRIES: i64 = 200_000;
const MAX_HISTORY: i64 = 50_000;
pub(crate) const FILE: &str = "notes.db";

#[derive(Debug)]
pub enum NotesError {
    /// Someone else changed it first. Holds the newer version.
    Conflict(Box<Entry>),
    NotFound,
    TooLong,
    Full,
    CannotUndo(&'static str),
    Newer,
    Backup(String),
    Sql(rusqlite::Error),
}

impl From<rusqlite::Error> for NotesError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sql(error)
    }
}

impl fmt::Display for NotesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conflict(_) => f.write_str("Someone else changed this first. Review the newer version."),
            Self::NotFound => f.write_str("That note no longer exists."),
            Self::TooLong => write!(f, "Notes can hold up to {MAX_BODY} characters."),
            Self::Full => f.write_str("The notes file has reached its limit of 200,000 entries."),
            Self::CannotUndo(why) => f.write_str(why),
            Self::Newer => f.write_str("notes.db was made by a newer version of BlockReader. Update the program."),
            Self::Backup(why) => write!(f, "The backup did not finish: {why}."),
            Self::Sql(e) => write!(f, "The notes file could not be used: {e}."),
        }
    }
}

impl std::error::Error for NotesError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// Really something.
    Real,
    /// Not a message.
    Not,
}

/// What an entry is attached to. Never an index row, so it survives a rebuild.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Target {
    pub block_hash: Option<String>,
    pub height: Option<u32>,
    pub tx: Option<u32>,
    pub txid: Option<String>,
    pub field: Option<String>,
    pub start: Option<u32>,
    pub len: Option<u32>,
    pub join_hash: Option<String>,
    /// Whether it was made on a finding rather than on raw data.
    pub on_finding: bool,
}

impl Target {
    pub fn overlaps(&self, field: &str, start: u32, len: u32) -> bool {
        match (&self.field, self.start, self.len) {
            (Some(f), Some(s), Some(l)) => f == field && s < start.saturating_add(len) && start < s.saturating_add(l),
            _ => false,
        }
    }

    fn same_place(&self, other: &Self) -> bool {
        self.block_hash == other.block_hash
            && self.join_hash == other.join_hash
            && self.tx == other.tx
            && match (&other.field, other.start, other.len) {
                (Some(field), Some(start), Some(len)) => {
                    self.field.as_ref() == Some(field) && self.start == Some(start) && self.len == Some(len)
                        || self.overlaps(field, start, len)
                }
                _ => self.field.is_none(),
            }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: i64,
    pub target: Target,
    pub bookmarked: bool,
    pub body: String,
    pub verdict: Option<Verdict>,
    pub deleted: bool,
    pub version: i64,
    pub created: i64,
    pub updated: i64,
}

/// Fields to change. `None` leaves a field as it is.
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub bookmarked: Option<bool>,
    pub body: Option<String>,
    pub verdict: Option<Option<Verdict>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: i64,
    pub at: i64,
    pub action: String,
    pub before: Option<Entry>,
    pub after: Option<Entry>,
    pub undone: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    All,
    Bookmarks,
    Notes,
    Corrections,
}

pub struct Notes {
    conn: Mutex<Connection>,
    backups: PathBuf,
}

const COLUMNS: &str = "id, block_hash, height, tx, txid, field, start, len, join_hash, on_finding, bookmarked, body,
    verdict, deleted, version, created, updated";
const IN_USE: &str = "deleted = 0 AND (bookmarked = 1 OR body <> '' OR verdict IS NOT NULL)";

fn read(row: &Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: row.get(0)?,
        target: Target {
            block_hash: row.get(1)?,
            height: row.get(2)?,
            tx: row.get(3)?,
            txid: row.get(4)?,
            field: row.get(5)?,
            start: row.get(6)?,
            len: row.get(7)?,
            join_hash: row.get(8)?,
            on_finding: row.get(9)?,
        },
        bookmarked: row.get(10)?,
        body: row.get(11)?,
        verdict: match row.get::<_, Option<String>>(12)?.as_deref() {
            Some("real") => Some(Verdict::Real),
            Some("not") => Some(Verdict::Not),
            _ => None,
        },
        deleted: row.get(13)?,
        version: row.get(14)?,
        created: row.get(15)?,
        updated: row.get(16)?,
    })
}

fn write(conn: &Connection, e: &Entry) -> rusqlite::Result<()> {
    let t = &e.target;
    let verdict = e.verdict.map(|v| if v == Verdict::Real { "real" } else { "not" });
    conn.prepare_cached(&format!(
        "INSERT OR REPLACE INTO entries ({COLUMNS}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    ))?
    .execute(params![
        e.id,
        t.block_hash,
        t.height,
        t.tx,
        t.txid,
        t.field,
        t.start,
        t.len,
        t.join_hash,
        t.on_finding,
        e.bookmarked,
        e.body,
        verdict,
        e.deleted,
        e.version,
        e.created,
        e.updated,
    ])?;
    Ok(())
}

fn entry(conn: &Connection, id: i64) -> rusqlite::Result<Option<Entry>> {
    conn.prepare_cached(&format!("SELECT {COLUMNS} FROM entries WHERE id = ?"))?.query_row([id], read).optional()
}

fn select(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> rusqlite::Result<Vec<Entry>> {
    conn.prepare_cached(&format!("SELECT {COLUMNS} FROM entries {sql}"))?.query_map(args, read)?.collect()
}

fn find(conn: &Connection, target: &Target) -> rusqlite::Result<Option<Entry>> {
    let found = match &target.join_hash {
        Some(hash) => select(conn, "WHERE join_hash = ? ORDER BY deleted, id", [hash])?,
        None => select(
            conn,
            "WHERE block_hash = ? AND tx IS ? ORDER BY deleted, id",
            params![target.block_hash, target.tx],
        )?,
    };
    Ok(found.into_iter().find(|e| e.target.same_place(target)))
}

fn record(tx: &Transaction, action: &str, before: Option<&Entry>, after: Option<&Entry>) -> Result<i64, NotesError> {
    let json = |e: Option<&Entry>| e.map(|e| serde_json::to_string(e).expect("entries are plain data"));
    let entry = after.or(before).map(|e| e.id);
    tx.execute(
        "INSERT INTO history (at, entry, action, before, after) VALUES (?, ?, ?, ?, ?)",
        params![now(), entry, action, json(before), json(after)],
    )?;
    let id = tx.last_insert_rowid();
    tx.execute("DELETE FROM history WHERE id <= ?", [id - MAX_HISTORY])?;
    Ok(id)
}

fn describe(before: Option<&Entry>, after: &Entry) -> &'static str {
    let old = before.filter(|b| !b.deleted);
    let had_body = old.is_some_and(|b| !b.body.is_empty());
    if old.map_or("", |b| b.body.as_str()) != after.body {
        return match (had_body, after.body.is_empty()) {
            (false, _) => "Added Note",
            (true, false) => "Edited Note",
            (true, true) => "Cleared Note",
        };
    }
    if old.and_then(|b| b.verdict) != after.verdict {
        return match after.verdict {
            Some(Verdict::Real) => "Marked as Really Something",
            Some(Verdict::Not) => "Marked as Not a Message",
            None => "Cleared Correction",
        };
    }
    if after.bookmarked { "Added Bookmark" } else { "Removed Bookmark" }
}

impl Notes {
    /// Opens `notes.db`, upgrading it if needed after making a backup.
    pub fn open(data: &Path, backups: &Path) -> Result<Self, NotesError> {
        Self::open_with(data, backups, MIGRATIONS)
    }

    fn open_with(data: &Path, backups: &Path, migrations: &[&str]) -> Result<Self, NotesError> {
        let mut conn = Connection::open(data.join(FILE))?;
        conn.busy_timeout(Duration::from_secs(30))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        let version: usize = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > migrations.len() {
            return Err(NotesError::Newer);
        }
        if version > 0 && version < migrations.len() {
            std::fs::create_dir_all(backups).map_err(|e| NotesError::Backup(e.to_string()))?;
            let name = format!("notes-before-v{}-{}.db", migrations.len(), now());
            backup::copy(&conn, &backups.join(name))?;
        }
        for (i, step) in migrations.iter().enumerate().skip(version) {
            let tx = conn.transaction()?;
            tx.execute_batch(step)?;
            tx.pragma_update(None, "user_version", i as i64 + 1)?;
            tx.commit()?;
        }
        Ok(Self { conn: Mutex::new(conn), backups: backups.to_owned() })
    }

    pub(crate) fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn backups(&self) -> &Path {
        &self.backups
    }

    /// Creates or changes the entry for a target.
    ///
    /// `version` is the version the person was looking at. A newer one is never overwritten.
    pub fn save(&self, target: &Target, change: Change, version: Option<i64>) -> Result<Entry, NotesError> {
        if change.body.as_ref().is_some_and(|b| b.chars().count() > MAX_BODY) {
            return Err(NotesError::TooLong);
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let before = find(&tx, target)?;
        let current = before.as_ref().filter(|b| !b.deleted);
        if let Some(current) = current.filter(|b| version != Some(b.version)) {
            // Setting a bookmark or a correction does not depend on what the note says.
            if change.body.as_ref().is_some_and(|b| *b != current.body) && !current.body.is_empty() {
                return Err(NotesError::Conflict(Box::new(current.clone())));
            }
        }
        if change.body.is_some() && version.is_some() && current.is_none() {
            return Err(NotesError::NotFound);
        }
        let time = now();
        let mut after = match (&before, current) {
            (_, Some(e)) => e.clone(),
            (Some(gone), None) => {
                Entry { bookmarked: false, body: String::new(), verdict: None, deleted: false, ..gone.clone() }
            }
            (None, None) => {
                let total: i64 = tx.query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))?;
                if total >= MAX_ENTRIES {
                    return Err(NotesError::Full);
                }
                let id = tx.query_row("SELECT COALESCE(MAX(id), 0) + 1 FROM entries", [], |r| r.get(0))?;
                Entry {
                    id,
                    target: target.clone(),
                    bookmarked: false,
                    body: String::new(),
                    verdict: None,
                    deleted: false,
                    version: 0,
                    created: time,
                    updated: time,
                }
            }
        };
        after.bookmarked = change.bookmarked.unwrap_or(after.bookmarked);
        after.body = change.body.unwrap_or(after.body);
        after.verdict = change.verdict.unwrap_or(after.verdict);
        if current.is_some_and(|c| *c == after) {
            return Ok(after);
        }
        after.version += 1;
        after.updated = time;
        write(&tx, &after)?;
        record(&tx, describe(before.as_ref(), &after), before.as_ref(), Some(&after))?;
        tx.commit()?;
        Ok(after)
    }

    /// Hides an entry. The history can bring it back.
    pub fn delete(&self, id: i64, version: i64) -> Result<Entry, NotesError> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let before = entry(&tx, id)?.filter(|e| !e.deleted).ok_or(NotesError::NotFound)?;
        if before.version != version {
            return Err(NotesError::Conflict(Box::new(before)));
        }
        let after = Entry { deleted: true, version: version + 1, updated: now(), ..before.clone() };
        write(&tx, &after)?;
        record(&tx, "Deleted", Some(&before), Some(&after))?;
        tx.commit()?;
        Ok(after)
    }

    /// Puts an entry back to how it was before a change. The undo is itself a change.
    pub fn undo(&self, history: i64) -> Result<Entry, NotesError> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let item = tx
            .query_row(&format!("{HISTORY} WHERE id = ?"), [history], read_history)
            .optional()?
            .ok_or(NotesError::NotFound)?;
        let Some(after) = item.after else {
            return Err(NotesError::CannotUndo("This change cannot be undone here."));
        };
        if item.undone {
            return Err(NotesError::CannotUndo("This change was already undone."));
        }
        let current = entry(&tx, after.id)?.ok_or(NotesError::NotFound)?;
        if current.version != after.version {
            return Err(NotesError::CannotUndo("There is a newer change to this item. Undo that one first."));
        }
        // Keep the current target: it may have moved to a new block since.
        let restored = Entry {
            target: current.target.clone(),
            version: current.version + 1,
            updated: now(),
            ..item.before.unwrap_or(Entry { deleted: true, ..current.clone() })
        };
        write(&tx, &restored)?;
        tx.execute("UPDATE history SET undone = 1 WHERE id = ?", [history])?;
        record(&tx, &format!("Undid: {}", item.action), Some(&current), Some(&restored))?;
        tx.commit()?;
        Ok(restored)
    }

    /// Notes a choice that affects everyone, such as an answer to the storage question.
    pub fn log(&self, action: &str) -> Result<(), NotesError> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        record(&tx, action, None, None)?;
        Ok(tx.commit()?)
    }

    pub fn history(&self, cursor: Option<i64>, limit: usize) -> Result<Vec<HistoryItem>, NotesError> {
        let conn = self.conn();
        let mut sql = conn.prepare_cached(&format!("{HISTORY} WHERE id < ? ORDER BY id DESC LIMIT ?"))?;
        let rows = sql.query_map(params![cursor.unwrap_or(i64::MAX), limit], read_history)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get(&self, id: i64) -> Result<Option<Entry>, NotesError> {
        Ok(entry(&self.conn(), id)?.filter(|e| !e.deleted))
    }

    /// Entries in use, newest first.
    pub fn list(&self, show: Show, cursor: Option<i64>, limit: usize) -> Result<Vec<Entry>, NotesError> {
        let only = match show {
            Show::All => "1",
            Show::Bookmarks => "bookmarked = 1",
            Show::Notes => "body <> ''",
            Show::Corrections => "verdict IS NOT NULL",
        };
        let sql = format!("WHERE id < ? AND {IN_USE} AND {only} ORDER BY id DESC LIMIT ?");
        Ok(select(&self.conn(), &sql, params![cursor.unwrap_or(i64::MAX), limit])?)
    }

    pub fn in_block(&self, block_hash: &str, limit: usize) -> Result<Vec<Entry>, NotesError> {
        let sql = format!("WHERE block_hash = ? AND {IN_USE} ORDER BY id LIMIT ?");
        Ok(select(&self.conn(), &sql, params![block_hash, limit])?)
    }

    pub fn in_tx(&self, block_hash: &str, tx: u32) -> Result<Vec<Entry>, NotesError> {
        let sql = format!("WHERE block_hash = ? AND tx = ? AND {IN_USE} ORDER BY id LIMIT 500");
        Ok(select(&self.conn(), &sql, params![block_hash, tx])?)
    }

    pub fn on_join(&self, hash: &str) -> Result<Option<Entry>, NotesError> {
        let sql = format!("WHERE join_hash = ? AND {IN_USE} ORDER BY id LIMIT 1");
        Ok(select(&self.conn(), &sql, [hash])?.pop())
    }

    /// Every transaction with an entry, deleted ones included so an undo still finds its place.
    pub fn placed(&self) -> Result<Vec<Entry>, NotesError> {
        Ok(select(&self.conn(), "WHERE txid IS NOT NULL", [])?)
    }

    /// Follows a transaction to the block that replaced the one it was in.
    pub fn move_tx(&self, id: i64, block_hash: &str, height: u32, tx: u32) -> Result<(), NotesError> {
        self.conn().execute(
            "UPDATE entries SET block_hash = ?, height = ?, tx = ? WHERE id = ?",
            params![block_hash, height, tx, id],
        )?;
        Ok(())
    }

    /// Follows a joined item whose content grew.
    pub fn move_join(&self, from: &str, to: &str) -> Result<(), NotesError> {
        self.conn().execute("UPDATE entries SET join_hash = ? WHERE join_hash = ?", [to, from])?;
        Ok(())
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>, NotesError> {
        let conn = self.conn();
        Ok(conn.query_row("SELECT value FROM settings WHERE key = ?", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), NotesError> {
        self.conn().execute("INSERT OR REPLACE INTO settings VALUES (?, ?)", [key, value])?;
        Ok(())
    }

    pub fn used_bytes(&self) -> Result<u64, NotesError> {
        let conn = self.conn();
        let read = |name| conn.pragma_query_value(None, name, |r| r.get::<_, u64>(0));
        Ok((read("page_count")? - read("freelist_count")?) * read("page_size")?)
    }
}

const HISTORY: &str = "SELECT id, at, action, before, after, undone FROM history";

fn read_history(row: &Row) -> rusqlite::Result<HistoryItem> {
    let parse = |text: Option<String>| text.and_then(|t| serde_json::from_str(&t).ok());
    Ok(HistoryItem {
        id: row.get(0)?,
        at: row.get(1)?,
        action: row.get(2)?,
        before: parse(row.get(3)?),
        after: parse(row.get(4)?),
        undone: row.get(5)?,
    })
}

#[cfg(test)]
mod tests;
