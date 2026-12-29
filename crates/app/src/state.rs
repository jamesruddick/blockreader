use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard};
use std::time::Duration;

use bitcoin::{Block, BlockHash, Transaction};
use chain::{BlockRef, BlockSource, Chain, ChainError};
use detect::{Level, Source};
use index::{Db, Id};
use notes::{Entry, Notes, NotesError, Verdict};
use serde::Serialize;

use crate::config::Config;
use crate::storage::Storage;

const CACHED_BLOCKS: usize = 6;
const LOCK_FILE: &str = "blockreader.lock";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    #[default]
    Starting,
    ReadingHeaders,
    Scanning,
    UpToDate,
    /// The storage limit was reached and someone has to choose what to do.
    LimitReached,
    /// The disk itself is nearly full.
    DiskFull,
    Stopped,
    Failed,
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub stage: Stage,
    pub error: Option<String>,
    /// Blocks on disk that do not connect to the chain yet.
    pub unconnected: usize,
    pub blocks_per_second: f64,
    pub seconds_left: Option<u64>,
    pub search: Option<Search>,
}

/// A targeted search for transactions that a joined item is missing.
#[derive(Clone, Debug, Serialize)]
pub struct Search {
    pub hash: String,
    pub done: u32,
    pub total: u32,
    pub found: usize,
    pub finished: bool,
}

struct Chosen {
    field: String,
    start: u32,
    len: u32,
    level: Level,
}

pub struct App {
    pub config: Config,
    pub db: Db,
    pub notes: Notes,
    pub storage: Storage,
    pub progress: Mutex<Progress>,
    chain: RwLock<Option<Chain>>,
    blocks: Mutex<VecDeque<(BlockHash, Arc<Block>)>>,
    corrections: RwLock<HashMap<(String, u32), Vec<Chosen>>>,
    wake: (Mutex<bool>, Condvar),
    pub stopping: AtomicBool,
    pub rescan: AtomicBool,
    pub tip: AtomicU32,
    _lock: File,
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn level_of(verdict: Verdict) -> Level {
    match verdict {
        Verdict::Real => Level::Clear,
        Verdict::Not => Level::Raw,
    }
}

/// Makes sure only one copy of the program uses a data folder.
pub fn claim(data: &std::path::Path) -> Result<File, String> {
    std::fs::create_dir_all(data).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => {
            format!("No permission to write to the data folder {}. Check who owns it.", data.display())
        }
        _ => format!("The data folder {} could not be created: {e}.", data.display()),
    })?;
    let file = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(data.join(LOCK_FILE))
        .map_err(|e| format!("No permission to write to the data folder {}: {e}.", data.display()))?;
    file.try_lock()
        .map_err(|_| format!("Another copy of BlockReader is already using {}. Stop it first.", data.display()))?;
    Ok(file)
}

impl App {
    pub fn open(config: Config) -> Result<Arc<Self>, String> {
        let lock = claim(&config.data)?;
        // SQLite does not create the folder it is told to use for temporary files.
        if let Some(folder) = std::env::var_os("SQLITE_TMPDIR").filter(|f| !f.is_empty()) {
            std::fs::create_dir_all(&folder)
                .map_err(|e| format!("The temporary folder {} could not be created: {e}.", folder.display()))?;
        }
        let failed = |what: &str, e: &dyn std::fmt::Display| format!("{what} could not be opened: {e}.");
        let notes = Notes::open(&config.data, &config.backups()).map_err(|e| e.to_string())?;
        let storage = Storage::load(&config, &notes).map_err(|e| e.to_string())?;
        let db = Db::open(&config.data, storage.keeps_previews()).map_err(|e| failed("The index", &e))?;
        let app = Self {
            config,
            db,
            notes,
            storage,
            progress: Mutex::default(),
            chain: RwLock::new(None),
            blocks: Mutex::default(),
            corrections: RwLock::default(),
            wake: (Mutex::new(false), Condvar::new()),
            stopping: AtomicBool::new(false),
            rescan: AtomicBool::new(false),
            tip: AtomicU32::new(0),
            _lock: lock,
        };
        app.reload_corrections().map_err(|e| e.to_string())?;
        Ok(Arc::new(app))
    }

    pub fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }

    /// Makes the scan look at the world again now instead of at the next check.
    pub fn wake(&self) {
        *lock(&self.wake.0) = true;
        self.wake.1.notify_all();
    }

    pub fn rest(&self, time: Duration) {
        let awake = lock(&self.wake.0);
        let (mut awake, _) =
            self.wake.1.wait_timeout_while(awake, time, |a| !*a).unwrap_or_else(PoisonError::into_inner);
        *awake = false;
    }

    pub fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
        self.wake();
    }

    pub fn set_stage(&self, stage: Stage) {
        let mut progress = lock(&self.progress);
        progress.stage = stage;
        if stage != Stage::Failed {
            progress.error = None;
        }
    }

    pub fn chain(&self) -> RwLockReadGuard<'_, Option<Chain>> {
        self.chain.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Loads the chain, or picks up blocks added since the last time.
    pub fn refresh_chain(&self) -> Result<usize, ChainError> {
        let first = self.chain().is_none();
        let refresh = if first {
            // Reading every header takes a while, so the page stays usable without the lock.
            let mut chain = Chain::open(&self.config.blocks, self.config.network)?;
            let refresh = chain.refresh()?;
            *self.chain.write().unwrap_or_else(PoisonError::into_inner) = Some(chain);
            refresh
        } else {
            let mut chain = self.chain.write().unwrap_or_else(PoisonError::into_inner);
            chain.as_mut().map(Chain::refresh).transpose()?.unwrap_or_default()
        };
        lock(&self.progress).unconnected = refresh.unconnected;
        let tip = self.chain().as_ref().and_then(Chain::tip).unwrap_or(0);
        self.tip.store(tip, Ordering::Relaxed);
        Ok(refresh.new_headers)
    }

    pub fn block_ref(&self, height: u32) -> Option<BlockRef> {
        self.chain().as_ref()?.at(height)
    }

    pub fn height_of(&self, hash: &str) -> Option<u32> {
        self.chain().as_ref()?.height_of(&hash.parse().ok()?)
    }

    fn source(&self, height: u32) -> Result<BlockSource, ChainError> {
        self.chain().as_ref().and_then(|c| c.source(height)).ok_or(ChainError::Incomplete { height })
    }

    /// Reads a block without keeping it, for work that passes over many blocks once.
    pub fn read_block(&self, height: u32) -> Result<Block, ChainError> {
        self.source(height)?.read()
    }

    /// Reads a block, keeping the last few in memory.
    pub fn block(&self, height: u32) -> Result<Arc<Block>, ChainError> {
        let source = self.source(height)?;
        let hash = source.block.hash;
        if let Some((_, block)) = lock(&self.blocks).iter().find(|(h, _)| *h == hash) {
            return Ok(block.clone());
        }
        let block = Arc::new(source.read()?);
        let mut cached = lock(&self.blocks);
        if !cached.iter().any(|(h, _)| *h == hash) {
            cached.push_front((hash, block.clone()));
            cached.truncate(CACHED_BLOCKS);
        }
        Ok(block)
    }

    pub fn tx(&self, id: Id) -> Option<Transaction> {
        self.block(id.height()).ok()?.txdata.get(id.tx() as usize).cloned()
    }

    pub fn reload_corrections(&self) -> Result<(), NotesError> {
        let mut map: HashMap<_, Vec<Chosen>> = HashMap::new();
        for entry in self.notes.placed()? {
            let (Some(verdict), false) = (entry.verdict, entry.deleted) else { continue };
            let t = entry.target;
            let (Some(hash), Some(tx), Some(field), Some(start), Some(len)) =
                (t.block_hash, t.tx, t.field, t.start, t.len)
            else {
                continue;
            };
            map.entry((hash, tx)).or_default().push(Chosen { field, start, len, level: level_of(verdict) });
        }
        *self.corrections.write().unwrap_or_else(PoisonError::into_inner) = map;
        Ok(())
    }

    pub fn corrected(&self, hash: &str, tx: u32, source: Source, start: u32, len: u32) -> Option<Level> {
        let map = self.corrections.read().unwrap_or_else(PoisonError::into_inner);
        if map.is_empty() {
            return None;
        }
        let chosen = map.get(&(hash.to_owned(), tx))?;
        let field = source.to_string();
        let overlaps = |c: &&Chosen| c.field == field && c.start < start + len && start < c.start + c.len;
        chosen.iter().find(overlaps).map(|c| c.level)
    }

    /// Brings the index in line with an entry whose correction may have changed.
    pub fn apply_correction(&self, entry: &Entry) -> Result<(), String> {
        self.reload_corrections().map_err(|e| e.to_string())?;
        let t = &entry.target;
        let (Some(hash), Some(tx)) = (&t.block_hash, t.tx) else { return Ok(()) };
        let Some(height) = self.height_of(hash) else { return Ok(()) };
        let from = Id::new(height, tx, 0);
        let rows = self.db.findings_between(from, Id(from.0 + 0x1_0000), 5000).map_err(|e| e.to_string())?;
        for row in rows.iter().filter(|r| t.overlaps(&r.source, r.start, r.len)) {
            let level = entry.verdict.filter(|_| !entry.deleted).map(level_of);
            if row.corrected != level.is_some() || level.is_some_and(|l| l != row.level) {
                self.db.correct(row.id, level).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    /// Entries whose block is no longer part of the chain, by transaction ID.
    pub fn lost_entries(&self) -> Result<HashMap<String, Vec<i64>>, NotesError> {
        let chain = self.chain();
        let Some(chain) = chain.as_ref() else { return Ok(HashMap::new()) };
        let mut lost: HashMap<String, Vec<i64>> = HashMap::new();
        let mut known: HashSet<String> = HashSet::new();
        for entry in self.notes.placed()? {
            let (Some(hash), Some(txid)) = (entry.target.block_hash, entry.target.txid) else { continue };
            if known.contains(&hash) {
                continue;
            }
            if hash.parse().is_ok_and(|h| chain.height_of(&h).is_some()) {
                known.insert(hash);
            } else {
                lost.entry(txid).or_default().push(entry.id);
            }
        }
        Ok(lost)
    }
}
