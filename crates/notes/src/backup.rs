use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::date::{day, now};
use crate::{Notes, NotesError};

const KEEP: usize = 14;

fn io_error(error: io::Error) -> NotesError {
    NotesError::Backup(error.to_string())
}

/// Copies a live database safely, then checks the copy before giving it its final name.
pub fn copy(conn: &Connection, to: &Path) -> Result<(), NotesError> {
    let partial = to.with_extension("partial");
    let _ = fs::remove_file(&partial);
    conn.backup("main", &partial, None::<fn(rusqlite::backup::Progress)>)?;
    let copy = Connection::open(&partial)?;
    copy.pragma_update(None, "journal_mode", "DELETE")?;
    let state: String = copy.pragma_query_value(None, "quick_check", |r| r.get(0))?;
    drop(copy);
    if state != "ok" {
        return Err(NotesError::Backup("the copy did not pass its check".into()));
    }
    fs::rename(&partial, to).map_err(io_error)
}

/// Daily backups, oldest first.
pub fn list(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.len() == 19 && name.starts_with("notes-2") && name.ends_with(".db")
        })
        .collect();
    files.sort();
    files
}

impl Notes {
    /// Makes today's backup if there is none yet, and removes the oldest ones.
    pub fn back_up_daily(&self) -> Result<Option<PathBuf>, NotesError> {
        fs::create_dir_all(self.backups()).map_err(io_error)?;
        let path = self.backups().join(format!("notes-{}.db", day(now())));
        if path.exists() {
            return Ok(None);
        }
        copy(&self.conn(), &path)?;
        let files = list(self.backups());
        for old in &files[..files.len().saturating_sub(KEEP)] {
            fs::remove_file(old).map_err(io_error)?;
        }
        Ok(Some(path))
    }
}

/// Replaces `notes.db` in `data` with a backup, keeping a copy of what was there.
pub fn restore(from: &Path, data: &Path, backups: &Path) -> Result<Option<PathBuf>, NotesError> {
    let source = Connection::open_with_flags(from, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| NotesError::Backup(format!("{} could not be opened", from.display())))?;
    let valid =
        source.pragma_query_value(None, "quick_check", |r| r.get::<_, String>(0)).is_ok_and(|state| state == "ok")
            && source.prepare("SELECT id, block_hash, body FROM entries LIMIT 1").is_ok();
    if !valid {
        return Err(NotesError::Backup(format!("{} is not a BlockReader notes backup", from.display())));
    }
    fs::create_dir_all(data).map_err(io_error)?;
    let target = data.join(crate::FILE);
    let saved = if target.exists() {
        fs::create_dir_all(backups).map_err(io_error)?;
        let kept = backups.join(format!("notes-before-restore-{}.db", now()));
        copy(&Connection::open(&target)?, &kept)?;
        Some(kept)
    } else {
        None
    };
    let mut live = Connection::open(&target)?;
    rusqlite::backup::Backup::new(&source, &mut live)?.run_to_completion(256, std::time::Duration::ZERO, None)?;
    live.pragma_update(None, "journal_mode", "WAL")?;
    Ok(saved)
}
