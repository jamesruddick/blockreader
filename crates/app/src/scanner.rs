//! Reads blocks in order, saves what is found, and keeps following the chain.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use bitcoin::{Block, Txid};
use chain::{BlockSource, ChainError};
use detect::{DETECTOR_VERSION, Source, scan_tx, stream};
use index::{BlockEntry, Id, JoinDraft, TxEntry};
use rayon::prelude::*;

use crate::config::ScanTo;
use crate::content::as_bytes;
use crate::joiner::{Joiner, input_text, same_transaction};
use crate::log;
use crate::state::{App, Search, Stage, lock};
use crate::storage::{Previews, Verdict};

/// Blocks read together. Bounded by size, so memory use does not depend on block size.
const BATCH_BYTES: u64 = 48 * 1024 * 1024;
const BATCH_BLOCKS: usize = 2000;
const LOG_EVERY: Duration = Duration::from_secs(30);
const BACKUP_CHECK: Duration = Duration::from_secs(3600);
/// Unreadable blocks tried again together.
const RETRY_BLOCKS: usize = 100;

/// Saved in the index: the last block of the first full scan.
pub const FIRST_SCAN: &str = "first_scan";

type Lost = HashMap<String, Vec<i64>>;

struct Scanned {
    entry: BlockEntry,
    joins: Vec<JoinDraft>,
    /// Notes whose transaction turned up in this block: note ID and position.
    returned: Vec<(i64, u32)>,
    /// Kept until the block is saved, so joining reads its transactions from memory.
    block: Option<Arc<Block>>,
}

enum Pause {
    /// Everything available has been scanned.
    CaughtUp,
    /// The newest block is not fully written yet.
    Waiting,
    Limit(Verdict),
    Interrupted,
}

fn scan_block(height: u32, hash: String, block: &Block, txids: &[Txid], lost: &Lost) -> Scanned {
    let mut txs = Vec::new();
    let mut joins = Vec::new();
    let mut returned = Vec::new();
    for (n, (tx, id)) in block.txdata.iter().zip(txids).enumerate() {
        let index = n as u32;
        if !lost.is_empty()
            && let Some(ids) = lost.get(&id.to_string())
        {
            returned.extend(ids.iter().map(|id| (*id, index)));
        }
        let scan = scan_tx(tx);
        if scan.findings.is_empty() && scan.candidate.is_none() {
            continue;
        }
        let txid = as_bytes(id);
        for finding in scan.findings.iter().filter(|f| f.parts >= 2) {
            let data = stream(tx, finding.source).map(|s| s.data).unwrap_or_default();
            joins.extend(same_transaction(Id::new(height, index, 0), txid, finding, &data));
        }
        if scan.findings.iter().filter(|f| f.source == Source::Inputs).nth(1).is_some() {
            let data = stream(tx, Source::Inputs).map(|s| s.data).unwrap_or_default();
            joins.extend(input_text(Id::new(height, index, 0), txid, &scan.findings, &data));
        }
        txs.push(TxEntry {
            index,
            txid,
            findings: scan.findings,
            candidate: scan.candidate,
            spends: scan.spends.iter().map(as_bytes).collect(),
        });
    }
    Scanned { entry: BlockEntry { height, hash, error: None, txs }, joins, returned, block: None }
}

fn read_and_scan(source: &BlockSource, lost: &Lost) -> Result<Scanned, ChainError> {
    let (height, hash) = (source.block.height, source.block.hash.to_string());
    match source.read_with_txids() {
        Ok((block, txids)) => {
            let scanned = scan_block(height, hash, &block, &txids, lost);
            Ok(Scanned { block: Some(Arc::new(block)), ..scanned })
        }
        Err(error @ ChainError::Damaged { .. }) => {
            let error = Some(error.to_string());
            Ok(Scanned {
                entry: BlockEntry { height, hash, error, txs: Vec::new() },
                joins: Vec::new(),
                returned: Vec::new(),
                block: None,
            })
        }
        Err(error) => Err(error),
    }
}

/// Runs until the program stops.
pub fn run(app: &Arc<App>) {
    let mut last_problem = String::new();
    let mut retried = false;
    let mut backed_up: Option<Instant> = None;
    while !app.is_stopping() {
        if backed_up.is_none_or(|t| t.elapsed() > BACKUP_CHECK) {
            backed_up = Some(Instant::now());
            match app.notes.back_up_daily() {
                Ok(Some(path)) => log!("Backed up notes to {}", path.display()),
                Ok(None) => {}
                Err(e) => log!("Notes were not backed up. {e}"),
            }
        }
        let result = cycle(app, &mut retried);
        match result {
            Ok(()) => last_problem.clear(),
            Err(problem) => {
                app.set_stage(Stage::Failed);
                lock(&app.progress).error = Some(problem.clone());
                if problem != last_problem {
                    log!("{problem}");
                    last_problem = problem;
                }
            }
        }
        if !app.is_stopping() {
            app.rest(Duration::from_secs(app.config.poll));
        }
    }
}

pub fn cycle(app: &Arc<App>, retried: &mut bool) -> Result<(), String> {
    let text = |e: index::SqlError| describe_sql(&e);
    if app.rescan.swap(false, Ordering::Relaxed) {
        log!("Starting the scan again from the first block");
        app.db.reset(app.storage.keeps_previews()).map_err(text)?;
    }
    if app.chain().is_none() {
        app.set_stage(Stage::ReadingHeaders);
        log!("Reading block headers in {}", app.config.blocks.display());
    }
    let first = app.chain().is_none();
    app.refresh_chain().map_err(|e| e.to_string())?;
    if first {
        let unconnected = lock(&app.progress).unconnected;
        log!("The best chain on disk ends at block {}", app.tip.load(Ordering::Relaxed));
        if unconnected > 0 {
            log!(
                "{unconnected} blocks do not connect yet. The node is still syncing, so only the connected part is scanned"
            );
        }
    }
    follow_reorg(app)?;
    if app.storage.is_stopped() {
        measure(app)?;
        app.set_stage(Stage::Stopped);
        return Ok(());
    }
    if !*retried {
        *retried = retry_unread(app)?;
    }
    match scan(app)? {
        Pause::CaughtUp => {
            let tip = app.db.tip().map_err(text)?;
            if let Some((height, _)) = tip
                && app.db.meta(FIRST_SCAN).map_err(text)?.is_none()
                && lock(&app.progress).unconnected == 0
            {
                app.db.set_meta(FIRST_SCAN, i64::from(height)).map_err(text)?;
                log!("The first scan is finished at block {height}");
            }
            app.set_stage(Stage::UpToDate);
        }
        Pause::Waiting => app.set_stage(Stage::UpToDate),
        Pause::Limit(Verdict::DiskFull) => {
            if lock(&app.progress).stage != Stage::DiskFull {
                log!("Paused: the disk has less than {} GB free", app.config.min_free_gb);
            }
            app.set_stage(Stage::DiskFull);
        }
        Pause::Limit(_) => {
            if lock(&app.progress).stage != Stage::LimitReached {
                log!("Paused at the storage limit. Open the page to choose what to do");
            }
            app.set_stage(Stage::LimitReached);
        }
        Pause::Interrupted => {}
    }
    Ok(())
}

pub fn describe_sql(error: &index::SqlError) -> String {
    let text = error.to_string();
    if text.contains("full") {
        "The disk is full, so nothing more can be saved. Free up some space.".into()
    } else if text.contains("readonly") || text.contains("unable to open") {
        "The data folder cannot be written to. Check its permissions.".into()
    } else {
        format!("The index could not be used: {text}.")
    }
}

/// Goes back to the last block both the index and the best chain agree on.
fn follow_reorg(app: &App) -> Result<(), String> {
    let text = |e: index::SqlError| describe_sql(&e);
    let Some((tip, _)) = app.db.tip().map_err(text)? else { return Ok(()) };
    let mut height = tip.min(app.tip.load(Ordering::Relaxed));
    let start = height;
    loop {
        let on_disk = app.block_ref(height).map(|b| b.hash.to_string());
        if on_disk.is_some() && on_disk == app.db.block_hash(height).map_err(text)? {
            break;
        }
        if height == 0 {
            return Err(
                "The index belongs to a different chain than these block files. Use a separate data folder.".into()
            );
        }
        height -= 1;
    }
    if height == start {
        return Ok(());
    }
    log!("The chain was reorganized. Going back to block {height}");
    app.db
        .rollback(height + 1, |session, damaged| Joiner { app, session, recent: &HashMap::new() }.repair(damaged))
        .map_err(text)
}

/// Blocks that could not be read may be readable now. Returns whether all of them were tried.
fn retry_unread(app: &App) -> Result<bool, String> {
    let text = |e: index::SqlError| describe_sql(&e);
    let mut heights = app.db.unread_blocks(0, RETRY_BLOCKS).map_err(text)?;
    if heights.is_empty() {
        return Ok(true);
    }
    app.set_stage(Stage::Scanning);
    let lost = app.lost_entries().map_err(|e| e.to_string())?;
    let mut fixed = 0;
    while let Some(&last) = heights.last() {
        if app.is_stopping() || app.rescan.load(Ordering::Relaxed) || measure(app)? != Verdict::Fine {
            return Ok(false);
        }
        let sources: Vec<_> = heights.iter().filter_map(|h| app.chain().as_ref().and_then(|c| c.source(*h))).collect();
        let readable: Vec<_> = sources
            .par_iter()
            .filter_map(|source| read_and_scan(source, &lost).ok())
            .filter(|scanned| scanned.entry.error.is_none())
            .collect();
        save(app, &readable)?;
        fixed += readable.len();
        heights = app.db.unread_blocks(last + 1, RETRY_BLOCKS).map_err(text)?;
    }
    if fixed > 0 {
        log!("{fixed} blocks that were skipped before can be read now");
    }
    Ok(true)
}

fn measure(app: &App) -> Result<Verdict, String> {
    let done = app.db.tip().map_err(|e| describe_sql(&e))?.map_or(0, |(h, _)| h + 1);
    let totals = app.db.totals().map_err(|e| describe_sql(&e))?;
    let inscriptions = totals[1].iter().sum::<i64>().max(0) as u64;
    let (scanned, total) = match app.chain().as_ref() {
        Some(c) => (c.bytes_before(done), c.bytes_before(last_height(app) + 1)),
        None => (0, 0),
    };
    app.storage.measure(&app.config, &app.db, &app.notes, scanned, total, inscriptions)
}

pub fn last_height(app: &App) -> u32 {
    let tip = app.tip.load(Ordering::Relaxed);
    match app.config.scan_to {
        ScanTo::Tip => tip,
        ScanTo::Height(h) => h.min(tip),
    }
}

/// The next blocks to read, as many as fit in one batch.
fn next_batch(app: &App, from: u32, last: u32) -> Vec<BlockSource> {
    let chain = app.chain();
    let Some(chain) = chain.as_ref() else { return Vec::new() };
    let mut bytes = 0;
    let mut batch = Vec::new();
    for height in from..=last {
        let Some(source) = chain.source(height) else { break };
        bytes += u64::from(source.block.location.size);
        if !batch.is_empty() && (bytes > BATCH_BYTES || batch.len() == BATCH_BLOCKS) {
            break;
        }
        batch.push(source);
    }
    batch
}

fn scan(app: &Arc<App>) -> Result<Pause, String> {
    let mut next = app.db.tip().map_err(|e| describe_sql(&e))?.map_or(0, |(h, _)| h + 1);
    let last = last_height(app);
    match measure(app)? {
        Verdict::Fine => {}
        full => return Ok(Pause::Limit(full)),
    }
    if next > last {
        return Ok(Pause::CaughtUp);
    }
    app.set_stage(Stage::Scanning);
    let lost = app.lost_entries().map_err(|e| e.to_string())?;
    let halt = AtomicBool::new(false);
    let (send, receive) = sync_channel::<Vec<Result<Scanned, ChainError>>>(1);

    std::thread::scope(|scope| {
        // One thread reads ahead while this one saves.
        scope.spawn({
            let (lost, halt) = (&lost, &halt);
            move || {
                let mut from = next;
                while from <= last && !halt.load(Ordering::Relaxed) {
                    let batch = next_batch(app, from, last);
                    if batch.is_empty() {
                        break;
                    }
                    from += batch.len() as u32;
                    let scanned: Vec<_> = batch.par_iter().map(|source| read_and_scan(source, lost)).collect();
                    let failed = scanned.iter().any(Result::is_err);
                    if send.send(scanned).is_err() || failed {
                        break;
                    }
                }
            }
        });

        let started = Instant::now();
        let first = next;
        let bytes = |height| app.chain().as_ref().map_or(0, |c| c.bytes_before(height));
        let (first_bytes, last_bytes) = (bytes(next), bytes(last + 1));
        let mut logged = Instant::now();
        let mut outcome = Ok(Pause::CaughtUp);
        while let Ok(batch) = receive.recv() {
            let mut ready = Vec::with_capacity(batch.len());
            let mut problem = None;
            for block in batch {
                match block {
                    Ok(block) => ready.push(block),
                    Err(e) => {
                        problem = Some(e);
                        break;
                    }
                }
            }
            for damaged in ready.iter().filter_map(|b| b.entry.error.as_ref()) {
                log!("Skipped: {damaged}");
            }
            if !ready.is_empty() {
                if let Err(e) = save(app, &ready) {
                    outcome = Err(e);
                    break;
                }
                next += ready.len() as u32;
            }
            update_speed(app, started, next - first, bytes(next) - first_bytes, last_bytes - bytes(next));
            if logged.elapsed() > LOG_EVERY {
                logged = Instant::now();
                log!("Scanned to block {} of {last}", next - 1);
            }
            match problem {
                Some(ChainError::Incomplete { .. }) => {
                    outcome = Ok(Pause::Waiting);
                    break;
                }
                Some(e) => {
                    outcome = Err(e.to_string());
                    break;
                }
                None => {}
            }
            match measure(app) {
                Ok(Verdict::Fine) => {}
                Ok(full) => {
                    outcome = Ok(Pause::Limit(full));
                    break;
                }
                Err(e) => {
                    outcome = Err(e);
                    break;
                }
            }
            if app.is_stopping() || app.rescan.load(Ordering::Relaxed) || app.storage.is_stopped() {
                app.wake();
                outcome = Ok(Pause::Interrupted);
                break;
            }
        }
        halt.store(true, Ordering::Relaxed);
        drop(receive);
        outcome
    })
}

fn update_speed(app: &App, started: Instant, blocks: u32, bytes: u64, left: u64) {
    let seconds = started.elapsed().as_secs_f64().max(0.001);
    let mut progress = lock(&app.progress);
    progress.blocks_per_second = f64::from(blocks) / seconds;
    progress.seconds_left = (bytes > 0).then_some((left as f64 / (bytes as f64 / seconds)) as u64);
}

fn save(app: &App, blocks: &[Scanned]) -> Result<(), String> {
    let mut moved = false;
    for block in blocks {
        for &(note, tx) in &block.returned {
            app.notes.move_tx(note, &block.entry.hash, block.entry.height, tx).map_err(|e| e.to_string())?;
            moved = true;
        }
    }
    if moved {
        app.reload_corrections().map_err(|e| e.to_string())?;
    }
    let (entries, joins): (Vec<&BlockEntry>, Vec<&Vec<JoinDraft>>) =
        blocks.iter().map(|b| (&b.entry, &b.joins)).unzip();
    let recent: HashMap<u32, Arc<Block>> =
        blocks.iter().filter_map(|b| Some((b.entry.height, b.block.clone()?))).collect();
    let routine = app.storage.previews() == Previews::All;
    let corrected = |block: &BlockEntry, tx: &TxEntry, f: &detect::Finding| {
        app.corrected(&block.hash, tx.index, f.source, f.start, f.len)
    };
    app.db
        .commit(&entries, DETECTOR_VERSION, routine, corrected, |session| {
            let joiner = Joiner { app, session, recent: &recent };
            entries.iter().zip(&joins).try_for_each(|(block, same)| joiner.block(block, same))?;
            session.prune_open(entries.last().map_or(0, |b| b.height))
        })
        .map_err(|e| describe_sql(&e))
}

/// Looks through the whole chain for transactions a joined item is missing.
pub fn search_missing(app: &Arc<App>, hash: String) -> Result<(), String> {
    let join = app.db.join(&hash).map_err(|e| describe_sql(&e))?.ok_or("That joined item no longer exists.")?;
    let wanted: Vec<[u8; 32]> = join.item.pieces.iter().filter(|p| p.tx.is_none()).map(|p| p.txid).collect();
    let last = app.tip.load(Ordering::Relaxed);
    {
        let mut progress = lock(&app.progress);
        if progress.search.as_ref().is_some_and(|s| !s.finished) {
            return Err("Another search is still running.".into());
        }
        progress.search = Some(Search { hash, done: 0, total: last + 1, found: 0, finished: false });
    }
    let mut found: Vec<(Id, [u8; 32])> = Vec::new();
    let mut from = 0;
    while from <= last && found.len() < wanted.len() && !app.is_stopping() {
        let batch = next_batch(app, from, last);
        if batch.is_empty() {
            break;
        }
        from += batch.len() as u32;
        let hits = batch.par_iter().filter_map(|source| {
            let (_, txids) = source.read_with_txids().ok()?;
            let hits = txids.iter().enumerate().filter_map(|(n, txid)| {
                let txid = as_bytes(txid);
                wanted.contains(&txid).then(|| (Id::new(source.block.height, n as u32, 0), txid))
            });
            Some(hits.collect::<Vec<_>>())
        });
        found.extend(hits.flatten().collect::<Vec<_>>());
        if let Some(search) = &mut lock(&app.progress).search {
            (search.done, search.found) = (from, found.len());
        }
    }
    let result = if found.is_empty() {
        Ok(())
    } else {
        app.db
            .session(|session| Joiner { app, session, recent: &HashMap::new() }.fill(join, &found))
            .map_err(|e| describe_sql(&e))
    };
    if let Some(search) = &mut lock(&app.progress).search {
        search.finished = true;
    }
    result
}
