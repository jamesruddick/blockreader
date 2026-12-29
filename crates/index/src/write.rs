use std::collections::{HashMap, HashSet};

use detect::{Candidate, Finding, Level, Reason, View};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::{COMMON_BLOCKS, Db, Handles, Id, Join, SECTION, Session, lock};

pub struct TxEntry {
    pub index: u32,
    pub txid: [u8; 32],
    pub findings: Vec<Finding>,
    pub candidate: Option<Candidate>,
    /// Transactions this one spends from, when that could matter for joining.
    pub spends: Vec<[u8; 32]>,
}

pub struct BlockEntry {
    pub height: u32,
    pub hash: String,
    /// Set when the block could not be read, so it is recorded but has no findings.
    pub error: Option<String>,
    pub txs: Vec<TxEntry>,
}

type Counts = HashMap<(u8, u8, u32), i64>;

/// Transactions spent by one candidate that are kept for finding its siblings.
const MAX_PARENTS: usize = 4;

pub(crate) fn short(txid: &[u8]) -> i64 {
    i64::from_le_bytes(txid[..8].try_into().unwrap())
}

/// A few dozen types cover nearly every inscription, so each is looked up once per commit.
fn mime_id<'a>(tx: &Transaction, known: &mut HashMap<&'a str, i64>, name: &'a str) -> rusqlite::Result<i64> {
    if let Some(&id) = known.get(name) {
        return Ok(id);
    }
    let found = tx.prepare_cached("SELECT id FROM mimes WHERE name = ?")?.query_row([name], |r| r.get(0)).optional()?;
    let id = match found {
        Some(id) => id,
        None => tx.prepare_cached("INSERT INTO mimes (name) VALUES (?)")?.insert([name])?,
    };
    known.insert(name, id);
    Ok(id)
}

fn add_density(tx: &Transaction, counts: Counts) -> rusqlite::Result<()> {
    let mut sql =
        tx.prepare_cached("INSERT INTO density VALUES (?, ?, ?, ?) ON CONFLICT DO UPDATE SET n = n + excluded.n")?;
    for ((view, level, section), n) in counts {
        if n != 0 {
            sql.execute(params![view, level, section, n])?;
        }
    }
    Ok(())
}

/// Counts text once per block and says which keys are common enough to be routine.
fn count_text(tx: &Transaction, block: &BlockEntry, counts: &mut Counts) -> rusqlite::Result<HashSet<i64>> {
    let countable = |f: &&Finding| f.level != Level::Repeated;
    let keys: HashSet<i64> =
        block.txs.iter().flat_map(|t| &t.findings).filter(countable).filter_map(|f| f.text_key).collect();
    let mut common = HashSet::new();
    let mut add = tx.prepare_cached(
        "INSERT INTO text_counts VALUES (?, 1) ON CONFLICT DO UPDATE SET blocks = blocks + 1 RETURNING blocks",
    )?;
    for key in keys {
        let blocks: i64 = add.query_row([key], |r| r.get(0))?;
        if blocks >= COMMON_BLOCKS {
            common.insert(key);
        }
        if blocks == COMMON_BLOCKS {
            demote(tx, key, counts)?;
        }
    }
    Ok(common)
}

/// Moves earlier copies of a text to Repeated once it turns out to be common.
fn demote(tx: &Transaction, key: i64, counts: &mut Counts) -> rusqlite::Result<()> {
    let repeated = Level::Repeated as u8;
    let mut find =
        tx.prepare_cached("SELECT id, view, level FROM findings WHERE text_key = ? AND corrected = 0 AND level <> ?")?;
    let rows = find.query_map(params![key, repeated], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    for row in rows {
        let (id, view, level): (i64, u8, u8) = row?;
        let section = Id(id).height() / SECTION;
        *counts.entry((view, level, section)).or_default() -= 1;
        *counts.entry((view, repeated, section)).or_default() += 1;
    }
    tx.prepare_cached(
        "UPDATE findings SET level = iif(corrected, level, ?1), auto_level = ?1, reason = ?2 WHERE text_key = ?3",
    )?
    .execute(params![repeated, Reason::Common as u8, key])?;
    Ok(())
}

fn add_previews(previews: &mut Connection, blocks: &[&BlockEntry], routine: bool) -> rusqlite::Result<()> {
    let tx = previews.transaction()?;
    {
        // A save that failed after its previews were kept leaves them behind. Clearing each block
        // once is far cheaper than asking the search index to replace every row.
        for table in ["main", "routine"] {
            let mut clear = tx.prepare_cached(&format!("DELETE FROM {table} WHERE rowid >= ? AND rowid < ?"))?;
            for block in blocks {
                clear.execute([Id::first_in(block.height).0, Id::first_in(block.height + 1).0])?;
            }
        }
        let mut main = tx.prepare_cached("INSERT INTO main (rowid, text) VALUES (?, ?)")?;
        let mut rest = tx.prepare_cached("INSERT INTO routine (rowid, text) VALUES (?, ?)")?;
        for (block, entry) in blocks.iter().flat_map(|b| b.txs.iter().map(move |t| (b, t))) {
            for (n, finding) in entry.findings.iter().enumerate() {
                if finding.view == View::Discoveries || finding.preview.is_empty() {
                    continue;
                }
                let id = Id::new(block.height, entry.index, n as u32).0;
                match finding.level {
                    Level::Repeated if routine => drop(rest.execute(params![id, finding.preview])?),
                    Level::Repeated => {}
                    _ => drop(main.execute(params![id, finding.preview])?),
                }
            }
        }
    }
    tx.commit()
}

/// Saves the findings, progress and counts of each block.
fn add_blocks(
    tx: &Transaction,
    blocks: &[&BlockEntry],
    version: u32,
    corrected: &impl Fn(&BlockEntry, &TxEntry, &Finding) -> Option<Level>,
) -> rusqlite::Result<()> {
    let mut mimes = HashMap::new();
    for block in blocks {
        let mut counts = Counts::new();
        let common = count_text(tx, block, &mut counts)?;
        let mut insert =
            tx.prepare_cached("INSERT INTO findings VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")?;
        let mut search = tx.prepare_cached("INSERT INTO search (rowid, preview) VALUES (?, ?)")?;
        let mut candidate = tx.prepare_cached("INSERT INTO candidates VALUES (?, ?, ?)")?;
        let mut sibling = tx.prepare_cached("INSERT INTO siblings VALUES (?, ?)")?;
        for entry in &block.txs {
            for (n, finding) in entry.findings.iter().enumerate().take(Id::MAX_N) {
                let id = Id::new(block.height, entry.index, n as u32).0;
                let text_key = finding.text_key.filter(|_| finding.level != Level::Repeated);
                let is_common = text_key.is_some_and(|k| common.contains(&k));
                let auto = if is_common { Level::Repeated } else { finding.level };
                let reason = if is_common { Reason::Common } else { finding.reason };
                let chosen = corrected(block, entry, finding);
                let level = chosen.unwrap_or(auto);
                let listed = finding.view == View::Discoveries && !finding.preview.is_empty();
                insert.execute(params![
                    id,
                    entry.txid,
                    finding.view as u8,
                    level as u8,
                    auto as u8,
                    chosen.is_some(),
                    finding.kind as u8,
                    finding.mime.as_deref().map(|m| mime_id(tx, &mut mimes, m)).transpose()?,
                    finding.source.to_string(),
                    finding.start,
                    finding.len,
                    finding.encoding as u8,
                    reason as u8,
                    finding.count,
                    listed.then_some(&finding.preview),
                    text_key,
                    finding.links.encode(),
                ])?;
                if listed {
                    search.execute(params![id, finding.preview])?;
                }
                *counts.entry((finding.view as u8, level as u8, block.height / SECTION)).or_default() += 1;
            }
            if let Some(c) = &entry.candidate {
                let id = Id::new(block.height, entry.index, 0).0;
                candidate.execute(params![id, short(&entry.txid), c.flags])?;
                for parent in entry.spends.iter().take(MAX_PARENTS) {
                    sibling.execute(params![short(parent), id])?;
                }
            }
        }
        // A block that could not be read before is replaced.
        tx.prepare_cached("DELETE FROM blocks WHERE height = ? AND error IS NOT NULL")?.execute([block.height])?;
        tx.prepare_cached("INSERT INTO blocks VALUES (?, ?, ?, ?)")?.execute(params![
            block.height,
            block.hash,
            version,
            block.error
        ])?;
        add_density(tx, counts)?;
    }
    Ok(())
}

impl Db {
    /// Saves findings and progress together, so stopping at any point loses and repeats nothing.
    ///
    /// `corrected` returns the level a person chose for a finding, if any.
    pub fn commit(
        &self,
        blocks: &[&BlockEntry],
        version: u32,
        routine_previews: bool,
        corrected: impl Fn(&BlockEntry, &TxEntry, &Finding) -> Option<Level>,
        join: impl FnOnce(&Session) -> rusqlite::Result<()>,
    ) -> rusqlite::Result<()> {
        let mut writer = lock(&self.writer);
        let Handles { index, previews } = &mut *writer;
        std::thread::scope(|scope| {
            // Previews have their own file, so they are saved alongside. They are kept before the
            // findings that list them: extra ones are harmless and are cleared on the next start.
            let previews = previews.as_mut().map(|p| scope.spawn(move || add_previews(p, blocks, routine_previews)));
            let tx = index.transaction()?;
            add_blocks(&tx, blocks, version, &corrected)?;
            join(&Session(&tx))?;
            if let Some(saving) = previews {
                saving.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
            }
            tx.commit()
        })
    }

    /// Runs changes to joined items as one unit.
    pub fn session<T>(&self, run: impl FnOnce(&Session) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        let mut writer = lock(&self.writer);
        let tx = writer.index.transaction()?;
        let result = run(&Session(&tx))?;
        tx.commit()?;
        Ok(result)
    }

    /// Forgets every block from `height` up, after the best chain has changed.
    ///
    /// Joined items that lost some of their pieces are passed to `repair`.
    pub fn rollback(
        &self,
        height: u32,
        repair: impl FnOnce(&Session, Vec<Join>) -> rusqlite::Result<()>,
    ) -> rusqlite::Result<()> {
        let mut writer = lock(&self.writer);
        let from = Id::first_in(height).0;
        let tx = writer.index.transaction()?;
        tx.execute(
            "UPDATE text_counts SET blocks = blocks - gone.n FROM (
                 SELECT text_key, COUNT(DISTINCT id >> 32) AS n FROM findings
                 WHERE id >= ? AND text_key IS NOT NULL GROUP BY text_key
             ) AS gone WHERE key = gone.text_key",
            [from],
        )?;
        tx.execute(
            "INSERT INTO density SELECT view, level, (id >> 32) / ?, -COUNT(*) FROM findings WHERE id >= ? GROUP BY 1, 2, 3
             ON CONFLICT DO UPDATE SET n = n + excluded.n",
            params![SECTION, from],
        )?;
        tx.execute(
            "INSERT INTO search (search, rowid, preview)
             SELECT 'delete', id, preview FROM findings WHERE id >= ? AND preview IS NOT NULL",
            [from],
        )?;
        for table in ["findings", "candidates", "siblings", "series"] {
            let sql = format!("DELETE FROM {table} WHERE id >= ?");
            tx.execute(&sql, [from])?;
        }
        tx.execute("DELETE FROM blocks WHERE height >= ?", [height])?;
        let session = Session(&tx);
        let damaged = session.cut_joins(height)?;
        repair(&session, damaged)?;
        tx.commit()?;
        if let Some(previews) = &writer.previews {
            for table in ["main", "routine"] {
                previews.execute(&format!("DELETE FROM {table} WHERE rowid >= ?"), [from])?;
            }
        }
        Ok(())
    }

    /// Applies a person's choice to a finding, or goes back to the automatic level.
    pub fn correct(&self, id: Id, chosen: Option<Level>) -> rusqlite::Result<bool> {
        let mut writer = lock(&self.writer);
        let tx = writer.index.transaction()?;
        let row: Option<(u8, u8, u8)> = tx
            .query_row("SELECT view, level, auto_level FROM findings WHERE id = ?", [id.0], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let Some((view, level, auto)) = row else { return Ok(false) };
        let next = chosen.map_or(auto, |l| l as u8);
        let section = id.height() / SECTION;
        tx.execute("UPDATE findings SET level = ?, corrected = ? WHERE id = ?", params![next, chosen.is_some(), id.0])?;
        let mut counts = Counts::new();
        *counts.entry((view, level, section)).or_default() -= 1;
        *counts.entry((view, next, section)).or_default() += 1;
        add_density(&tx, counts)?;
        tx.commit()?;
        Ok(true)
    }
}
