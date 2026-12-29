use detect::{Encoding, Kind, Level, Links, Reason, View};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};

use crate::write::short;
use crate::{Db, Handles, Id};

const SEARCH_BATCH: usize = 500;
/// Most matches looked at for one page, so a rare filter cannot keep a search running.
const MAX_BATCHES: usize = 20;

#[derive(Clone, Debug)]
pub struct Filter {
    pub view: View,
    pub levels: Vec<Level>,
    pub kinds: Vec<Kind>,
    pub query: Option<String>,
    pub from: Option<u32>,
    pub to: Option<u32>,
    pub cursor: Option<i64>,
    pub newest_first: bool,
    pub limit: usize,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub id: Id,
    pub txid: [u8; 32],
    pub view: View,
    pub level: Level,
    pub auto_level: Level,
    pub corrected: bool,
    pub kind: Kind,
    pub mime: Option<String>,
    pub source: String,
    pub start: u32,
    pub len: u32,
    pub encoding: Encoding,
    pub reason: String,
    /// Whether the end of the content is missing.
    pub partial: bool,
    pub preview: String,
    pub links: Links,
}

#[derive(Clone, Debug)]
pub struct Page {
    pub rows: Vec<Row>,
    pub next: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DensitySection {
    pub section: u32,
    pub count: i64,
}

/// Turns what someone typed into a search where every word must match, the last one as a prefix.
fn match_expression(query: &str) -> Option<String> {
    let words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(12)
        .map(|w| format!("\"{w}\""))
        .collect();
    (!words.is_empty()).then(|| words.join(" ") + "*")
}

fn bounds(filter: &Filter) -> (i64, i64) {
    let mut low = Id::first_in(filter.from.unwrap_or(0)).0 - 1;
    let mut high = filter.to.map_or(i64::MAX, |to| Id::first_in(to.saturating_add(1)).0);
    match filter.cursor {
        Some(c) if filter.newest_first => high = high.min(c),
        Some(c) => low = low.max(c),
        None => {}
    }
    (low, high)
}

fn listed_ids(conn: &Connection, filter: &Filter) -> rusqlite::Result<Vec<i64>> {
    let (low, high) = bounds(filter);
    let order = if filter.newest_first { "DESC" } else { "ASC" };
    // One ordered lookup per level and kind keeps every filter as fast as the plain list.
    let mut sql = conn.prepare_cached(&format!(
        "SELECT id FROM findings INDEXED BY findings_list
         WHERE view = ? AND level = ? AND kind = ? AND id > ? AND id < ? ORDER BY id {order} LIMIT ?"
    ))?;
    let mut ids = Vec::new();
    for &level in &filter.levels {
        for &kind in &filter.kinds {
            let args = params![filter.view as u8, level as u8, kind as u8, low, high, filter.limit + 1];
            for id in sql.query_map(args, |r| r.get::<_, i64>(0))? {
                ids.push(id?);
            }
        }
    }
    ids.sort_unstable();
    if filter.newest_first {
        ids.reverse();
    }
    ids.truncate(filter.limit + 1);
    Ok(ids)
}

fn matching_ids(conn: &Connection, table: &str, expression: &str, filter: &Filter) -> rusqlite::Result<Vec<i64>> {
    let (low, high) = bounds(filter);
    let order = if filter.newest_first { "DESC" } else { "ASC" };
    let mut sql = conn.prepare_cached(&format!(
        "SELECT rowid FROM {table} WHERE {table} MATCH ? AND rowid > ? AND rowid < ? ORDER BY rowid {order} LIMIT ?"
    ))?;
    sql.query_map(params![expression, low, high, SEARCH_BATCH], |r| r.get(0))?.collect()
}

fn preview(handles: &Handles, id: i64) -> rusqlite::Result<Option<String>> {
    let Some(previews) = &handles.previews else { return Ok(None) };
    for table in ["main", "routine"] {
        let mut sql = previews.prepare_cached(&format!("SELECT text FROM {table} WHERE rowid = ?"))?;
        if let Some(text) = sql.query_row([id], |r| r.get(0)).optional()? {
            return Ok(Some(text));
        }
    }
    Ok(None)
}

fn row(handles: &Handles, id: i64) -> rusqlite::Result<Option<Row>> {
    let mut sql = handles.index.prepare_cached(
        "SELECT txid, view, level, auto_level, corrected, kind, name, source, start, len, encoding, reason, count,
                preview, link
         FROM findings LEFT JOIN mimes ON mimes.id = mime WHERE findings.id = ?",
    )?;
    let found = sql
        .query_row([id], |r| {
            let level = |i| r.get(i).map(|c| Level::from_code(c).unwrap_or(Level::Raw));
            let reason = Reason::from_code(r.get(11)?);
            Ok(Row {
                id: Id(id),
                txid: r.get(0)?,
                view: View::from_code(r.get(1)?).unwrap_or(View::Discoveries),
                level: level(2)?,
                auto_level: level(3)?,
                corrected: r.get(4)?,
                kind: Kind::from_code(r.get(5)?).unwrap_or(Kind::Data),
                mime: r.get(6)?,
                source: r.get(7)?,
                start: r.get(8)?,
                len: r.get(9)?,
                encoding: Encoding::from_code(r.get(10)?).unwrap_or(Encoding::Plain),
                partial: matches!(reason, Some(Reason::FilePartial | Reason::ChecksumPartial)),
                reason: reason.map(|x| r.get(12).map(|n| x.describe(n))).transpose()?.unwrap_or_default(),
                preview: r.get::<_, Option<String>>(13)?.unwrap_or_default(),
                links: r.get::<_, Option<String>>(14)?.as_deref().map(Links::decode).unwrap_or_default(),
            })
        })
        .optional()?;
    let Some(mut found) = found else { return Ok(None) };
    if found.view != View::Discoveries {
        found.preview = preview(handles, id)?.unwrap_or_default();
    }
    Ok(Some(found))
}

fn search(handles: &Handles, filter: &Filter, query: &str) -> rusqlite::Result<Page> {
    let mut page = Page { rows: Vec::new(), next: None };
    let Some(expression) = match_expression(query) else { return Ok(page) };
    let tables: Vec<(&Connection, &str)> = match (filter.view, &handles.previews) {
        (View::Discoveries, _) => vec![(&handles.index, "search")],
        (_, Some(previews)) => vec![(previews, "main"), (previews, "routine")],
        (_, None) => return Ok(page),
    };
    let mut at = filter.clone();
    for _ in 0..MAX_BATCHES {
        let mut ids = Vec::new();
        for (conn, table) in &tables {
            ids.extend(matching_ids(conn, table, &expression, &at)?);
        }
        ids.sort_unstable();
        if filter.newest_first {
            ids.reverse();
        }
        ids.truncate(SEARCH_BATCH);
        let more = ids.len() == SEARCH_BATCH;
        for id in ids {
            let Some(row) = row(handles, id)? else { continue };
            let wanted =
                row.view == filter.view && filter.levels.contains(&row.level) && filter.kinds.contains(&row.kind);
            if wanted {
                if page.rows.len() == filter.limit {
                    page.next = page.rows.last().map(|r| r.id.0);
                    return Ok(page);
                }
                page.rows.push(row);
            }
            at.cursor = Some(id);
        }
        if !more {
            return Ok(page);
        }
    }
    page.next = at.cursor;
    Ok(page)
}

impl Db {
    pub fn findings(&self, filter: &Filter) -> rusqlite::Result<Page> {
        self.read(|h| {
            if let Some(query) = &filter.query {
                return search(h, filter, query);
            }
            let mut ids = listed_ids(&h.index, filter)?;
            let more = ids.len() > filter.limit;
            ids.truncate(filter.limit);
            let next = ids.last().copied().filter(|_| more);
            let rows = ids.into_iter().map(|id| row(h, id)).collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(Page { rows: rows.into_iter().flatten().collect(), next })
        })
    }

    /// How many findings match, counting no further than `filter.limit`.
    pub fn count_up_to(&self, filter: &Filter) -> rusqlite::Result<usize> {
        self.read(|h| listed_ids(&h.index, filter).map(|ids| ids.len().min(filter.limit)))
    }

    pub fn finding(&self, id: Id) -> rusqlite::Result<Option<Row>> {
        self.read(|h| row(h, id.0))
    }

    /// Findings in blocks `from..=to` or in one transaction, in chain order.
    pub fn findings_between(&self, from: Id, to: Id, limit: usize) -> rusqlite::Result<Vec<Row>> {
        self.read(|h| {
            let mut sql =
                h.index.prepare_cached("SELECT id FROM findings WHERE id >= ? AND id < ? ORDER BY id LIMIT ?")?;
            let ids: Vec<i64> = sql.query_map(params![from.0, to.0, limit], |r| r.get(0))?.collect::<Result<_, _>>()?;
            Ok(ids
                .into_iter()
                .map(|id| row(h, id))
                .collect::<rusqlite::Result<Vec<_>>>()?
                .into_iter()
                .flatten()
                .collect())
        })
    }

    /// The best findings of a block, clearest first.
    pub fn block_highlights(&self, height: u32, limit: usize) -> rusqlite::Result<Vec<Row>> {
        self.read(|h| {
            let mut sql = h
                .index
                .prepare_cached("SELECT id FROM findings WHERE id >= ? AND id < ? ORDER BY level, view, id LIMIT ?")?;
            let range = params![Id::first_in(height).0, Id::first_in(height + 1).0, limit];
            let ids: Vec<i64> = sql.query_map(range, |r| r.get(0))?.collect::<Result<_, _>>()?;
            Ok(ids
                .into_iter()
                .map(|id| row(h, id))
                .collect::<rusqlite::Result<Vec<_>>>()?
                .into_iter()
                .flatten()
                .collect())
        })
    }

    pub fn block_levels(&self, height: u32) -> rusqlite::Result<[i64; 4]> {
        self.read(|h| {
            let mut counts = [0; 4];
            let mut sql = h
                .index
                .prepare_cached("SELECT level, COUNT(*) FROM findings WHERE id >= ? AND id < ? GROUP BY level")?;
            let range = [Id::first_in(height).0, Id::first_in(height + 1).0];
            for row in sql.query_map(range, |r| Ok((r.get::<_, usize>(0)?, r.get(1)?)))? {
                let (level, n) = row?;
                counts[level.min(3)] = n;
            }
            Ok(counts)
        })
    }

    /// The nearest blocks before and after with a clear discovery.
    pub fn interesting_neighbors(&self, height: u32) -> rusqlite::Result<(Option<u32>, Option<u32>)> {
        self.read(|h| {
            let find = |newest_first, from, to| {
                let filter = Filter {
                    view: View::Discoveries,
                    levels: vec![Level::Clear],
                    kinds: Kind::ALL.to_vec(),
                    query: None,
                    from,
                    to,
                    cursor: None,
                    newest_first,
                    limit: 1,
                };
                listed_ids(&h.index, &filter).map(|ids| ids.first().map(|id| Id(*id).height()))
            };
            let before = match height.checked_sub(1) {
                Some(to) => find(true, None, Some(to))?,
                None => None,
            };
            Ok((before, find(false, Some(height + 1), None)?))
        })
    }

    pub fn density(&self, view: View, levels: &[Level]) -> rusqlite::Result<Vec<DensitySection>> {
        self.read(|h| {
            let marks = vec!["?"; levels.len()].join(", ");
            let mut sql = h.index.prepare(&format!(
                "SELECT section, SUM(n) FROM density WHERE view = ? AND level IN ({marks})
                 GROUP BY section HAVING SUM(n) > 0 ORDER BY section"
            ))?;
            let args =
                std::iter::once(view as u8).chain(levels.iter().map(|l| *l as u8)).map(|n| Value::from(i64::from(n)));
            sql.query_map(params_from_iter(args), |r| Ok(DensitySection { section: r.get(0)?, count: r.get(1)? }))?
                .collect()
        })
    }

    /// Totals as `[view][level]`.
    pub fn totals(&self) -> rusqlite::Result<[[i64; 4]; 3]> {
        self.read(|h| {
            let mut totals = [[0; 4]; 3];
            let mut sql = h.index.prepare_cached("SELECT view, level, SUM(n) FROM density GROUP BY view, level")?;
            for row in sql.query_map([], |r| Ok((r.get::<_, usize>(0)?, r.get::<_, usize>(1)?, r.get(2)?)))? {
                let (view, level, n) = row?;
                totals[view.min(2)][level.min(3)] = n;
            }
            Ok(totals)
        })
    }

    pub fn block_errors(&self, limit: usize) -> rusqlite::Result<Vec<(u32, String)>> {
        self.read(|h| {
            let mut sql = h.index.prepare_cached(
                "SELECT height, error FROM blocks WHERE error IS NOT NULL ORDER BY height DESC LIMIT ?",
            )?;
            sql.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
        })
    }

    /// Heights of blocks that could not be read, from `from` up.
    pub fn unread_blocks(&self, from: u32, limit: usize) -> rusqlite::Result<Vec<u32>> {
        self.read(|h| {
            let mut sql = h.index.prepare_cached(
                "SELECT height FROM blocks WHERE height >= ? AND error IS NOT NULL ORDER BY height LIMIT ?",
            )?;
            sql.query_map(params![from, limit], |r| r.get(0))?.collect()
        })
    }

    /// Places where a transaction ID was noted during the scan. The caller must confirm each one,
    /// since candidates keep only part of the ID.
    pub fn places_of(&self, txid: &[u8; 32]) -> rusqlite::Result<Vec<Id>> {
        self.read(|h| {
            let mut places = Vec::new();
            let mut sql = h.index.prepare_cached(
                "SELECT id FROM findings WHERE substr(txid, 1, 8) = substr(?1, 1, 8) AND txid = ?1 LIMIT 64",
            )?;
            for id in sql.query_map([txid], |r| r.get(0))? {
                places.push(Id(id?).whole_tx());
            }
            let mut sql = h.index.prepare_cached("SELECT id FROM candidates WHERE txid8 = ? LIMIT 64")?;
            for id in sql.query_map([short(txid)], |r| r.get(0))? {
                places.push(Id(id?));
            }
            places.sort_unstable();
            places.dedup();
            Ok(places)
        })
    }
}
