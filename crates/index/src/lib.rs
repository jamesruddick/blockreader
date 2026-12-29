//! The searchable index of findings. It can always be rebuilt from the block files.

mod id;
mod joins;
mod query;
mod schema;
mod write;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

pub use id::Id;
pub use joins::{Join, JoinDraft, Method, OpenJoin, Piece, Session, Status};
pub use query::{DensitySection, Filter, Page, Row};
pub use rusqlite::Error as SqlError;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use schema::{INDEX, INDEX_ADDED, INDEX_VERSION, PREVIEWS, PREVIEWS_VERSION};
pub use write::{BlockEntry, TxEntry};

pub const SECTION: u32 = 1000;
/// Text found in this many blocks is routine.
pub const COMMON_BLOCKS: i64 = 25;

const INDEX_FILE: &str = "index.db";
const PREVIEWS_FILE: &str = "previews.db";
const MAX_IDLE_READERS: usize = 8;

/// Bytes used by the databases, not counting space inside them that is free to reuse.
#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    pub index: u64,
    pub previews: u64,
}

struct Handles {
    index: Connection,
    previews: Option<Connection>,
}

pub struct Db {
    dir: PathBuf,
    writer: Mutex<Handles>,
    readers: Mutex<Vec<Handles>>,
    /// Held while reading, and taken alone to delete `previews.db`.
    gate: RwLock<()>,
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn remove_database(path: &Path) -> rusqlite::Result<()> {
    for suffix in ["", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        match fs::remove_file(&name) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                return Err(SqlError::ToSqlConversionFailure(Box::new(e)));
            }
            _ => {}
        }
    }
    Ok(())
}

fn open_writer(path: &Path, version: i64, tables: &str) -> rusqlite::Result<Connection> {
    let open = || -> rusqlite::Result<Connection> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(30))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // Everything here can be scanned again, and progress is saved with each batch. A power cut
        // can only undo the last batches, which the scan then repeats, so skip a flush per commit.
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "journal_size_limit", 64 * 1024 * 1024)?;
        conn.pragma_update(None, "cache_size", -128 * 1024)?;
        Ok(conn)
    };
    let mut conn = open()?;
    let found: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if found != version && found != 0 {
        drop(conn);
        remove_database(path)?;
        conn = open()?;
    }
    if found != version {
        let tx = conn.transaction()?;
        tx.execute_batch(tables)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
    }
    Ok(conn)
}

fn open_index(dir: &Path) -> rusqlite::Result<Connection> {
    let index = open_writer(&dir.join(INDEX_FILE), INDEX_VERSION, INDEX)?;
    index.execute_batch(INDEX_ADDED)?;
    Ok(index)
}

fn open_reader(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.busy_timeout(Duration::from_secs(30))?;
    conn.pragma_update(None, "query_only", true)?;
    conn.pragma_update(None, "cache_size", -16 * 1024)?;
    Ok(conn)
}

fn used_bytes(conn: &Connection) -> rusqlite::Result<u64> {
    let read = |name| conn.pragma_query_value(None, name, |r| r.get::<_, u64>(0));
    Ok((read("page_count")? - read("freelist_count")?) * read("page_size")?)
}

impl Db {
    /// Opens or creates the index. Previews are left out when `previews` is false.
    pub fn open(dir: &Path, previews: bool) -> rusqlite::Result<Self> {
        let index = open_index(dir)?;
        let previews = match previews {
            true => Some(open_writer(&dir.join(PREVIEWS_FILE), PREVIEWS_VERSION, PREVIEWS)?),
            false => {
                remove_database(&dir.join(PREVIEWS_FILE))?;
                None
            }
        };
        let db = Self {
            dir: dir.to_owned(),
            writer: Mutex::new(Handles { index, previews }),
            readers: Mutex::new(Vec::new()),
            gate: RwLock::new(()),
        };
        db.drop_stray_previews()?;
        Ok(db)
    }

    /// Previews are saved just before the findings they belong to, so a crash can leave extra ones.
    fn drop_stray_previews(&self) -> rusqlite::Result<()> {
        let next = self.tip()?.map_or(0, |(height, _)| height + 1);
        let writer = lock(&self.writer);
        if let Some(previews) = &writer.previews {
            for table in ["main", "routine"] {
                previews.execute(&format!("DELETE FROM {table} WHERE rowid >= ?"), [Id::first_in(next).0])?;
            }
        }
        Ok(())
    }

    fn read<T>(&self, run: impl FnOnce(&Handles) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        let _open = self.gate.read().unwrap_or_else(PoisonError::into_inner);
        let idle = lock(&self.readers).pop();
        let handles = match idle {
            Some(handles) => handles,
            None => {
                let previews = self.dir.join(PREVIEWS_FILE);
                Handles {
                    index: open_reader(&self.dir.join(INDEX_FILE))?,
                    previews: previews.exists().then(|| open_reader(&previews)).transpose()?,
                }
            }
        };
        let result = run(&handles);
        let mut readers = lock(&self.readers);
        if readers.len() < MAX_IDLE_READERS {
            readers.push(handles);
        }
        result
    }

    /// The last scanned block.
    pub fn tip(&self) -> rusqlite::Result<Option<(u32, String)>> {
        self.read(|h| {
            h.index
                .query_row("SELECT height, hash FROM blocks ORDER BY height DESC LIMIT 1", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()
        })
    }

    pub fn block_hash(&self, height: u32) -> rusqlite::Result<Option<String>> {
        self.read(|h| h.index.query_row("SELECT hash FROM blocks WHERE height = ?", [height], |r| r.get(0)).optional())
    }

    pub fn meta(&self, key: &str) -> rusqlite::Result<Option<i64>> {
        self.read(|h| h.index.query_row("SELECT value FROM meta WHERE key = ?", [key], |r| r.get(0)).optional())
    }

    pub fn set_meta(&self, key: &str, value: i64) -> rusqlite::Result<()> {
        lock(&self.writer).index.execute("INSERT OR REPLACE INTO meta VALUES (?, ?)", (key, value)).map(drop)
    }

    pub fn usage(&self) -> rusqlite::Result<Usage> {
        self.read(|h| {
            Ok(Usage {
                index: used_bytes(&h.index)?,
                previews: h.previews.as_ref().map(used_bytes).transpose()?.unwrap_or(0),
            })
        })
    }

    /// Whether any block was scanned with rules other than `version`.
    pub fn has_other_version(&self, version: u32) -> rusqlite::Result<bool> {
        self.read(|h| {
            let sql = "SELECT EXISTS (SELECT 1 FROM blocks WHERE version < ?1) OR EXISTS (SELECT 1 FROM blocks WHERE version > ?1)";
            h.index.query_row(sql, [version], |r| r.get(0))
        })
    }

    /// Forgets previews of routine tokens. The space is reused for later previews.
    pub fn drop_routine_previews(&self) -> rusqlite::Result<()> {
        let _alone = self.gate.write().unwrap_or_else(PoisonError::into_inner);
        lock(&self.readers).clear();
        let mut writer = lock(&self.writer);
        let Some(previews) = &mut writer.previews else { return Ok(()) };
        let tx = previews.transaction()?;
        tx.execute_batch("DROP TABLE routine; CREATE VIRTUAL TABLE routine USING fts5 (text, detail = none);")?;
        tx.commit()
    }

    /// Deletes `previews.db`, which returns its space to the disk at once.
    pub fn drop_previews(&self) -> rusqlite::Result<()> {
        let _alone = self.gate.write().unwrap_or_else(PoisonError::into_inner);
        lock(&self.readers).clear();
        lock(&self.writer).previews = None;
        remove_database(&self.dir.join(PREVIEWS_FILE))
    }

    /// Empties everything so the chain can be scanned again.
    pub fn reset(&self, previews: bool) -> rusqlite::Result<()> {
        let _alone = self.gate.write().unwrap_or_else(PoisonError::into_inner);
        lock(&self.readers).clear();
        let mut writer = lock(&self.writer);
        writer.previews = None;
        writer.index = Connection::open_in_memory()?;
        remove_database(&self.dir.join(INDEX_FILE))?;
        remove_database(&self.dir.join(PREVIEWS_FILE))?;
        writer.index = open_index(&self.dir)?;
        if previews {
            writer.previews = Some(open_writer(&self.dir.join(PREVIEWS_FILE), PREVIEWS_VERSION, PREVIEWS)?);
        }
        Ok(())
    }
}
