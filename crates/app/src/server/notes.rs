use axum::Json;
use axum::extract::{Path, Query, State};
use detect::source::Field;
use index::Id;
use notes::{Change, Entry, HistoryItem, Show, Target, Verdict};
use serde::{Deserialize, Serialize};

use super::Server;
use super::error::{ApiError, Result};
use super::findings::{Cursor, List};
use super::view::txid_text;
use crate::state::App;

const PAGE: usize = 40;

/// What the page wants to attach something to.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// A finding, by its number in the index.
    finding: Option<i64>,
    /// A joined item, by content hash.
    joined: Option<String>,
    /// A block, and optionally one of its transactions and fields.
    block: Option<String>,
    tx: Option<u32>,
    field: Option<String>,
}

impl Place {
    /// Looks the place up, so entries are only ever attached to something real.
    fn target(self, app: &App) -> Result<Target> {
        if let Some(id) = self.finding {
            let row =
                app.db.finding(Id(id))?.ok_or_else(|| ApiError::not_found("That finding is not in the index."))?;
            let height = row.id.height();
            return Ok(Target {
                block_hash: app.block_ref(height).map(|b| b.hash.to_string()).or(app.db.block_hash(height)?),
                height: Some(height),
                tx: Some(row.id.tx()),
                txid: Some(txid_text(&row.txid)),
                field: Some(row.source),
                start: Some(row.start),
                len: Some(row.len),
                join_hash: None,
                on_finding: true,
            });
        }
        if let Some(hash) = self.joined {
            let join = super::findings::find_join(app, &hash)?;
            return Ok(Target { join_hash: Some(join.item.hash), ..Target::default() });
        }
        let hash = self.block.ok_or_else(|| ApiError::invalid("Choose what to attach this to."))?;
        let height = app.height_of(&hash).ok_or_else(|| ApiError::not_found("That block is not on this chain."))?;
        let mut target = Target { block_hash: Some(hash), height: Some(height), ..Target::default() };
        if let Some(n) = self.tx {
            let missing = || ApiError::not_found("That transaction or field does not exist.");
            let block = app.block(height)?;
            let tx = block.txdata.get(n as usize).ok_or_else(missing)?;
            target.tx = Some(n);
            target.txid = Some(tx.compute_txid().to_string());
            if let Some(field) = self.field {
                let len = field.parse::<Field>().ok().and_then(|f| f.bytes(tx)).ok_or_else(missing)?.len();
                (target.field, target.start, target.len) = (Some(field), Some(0), Some(len as u32));
            }
        }
        Ok(target)
    }
}

#[derive(Deserialize)]
pub struct Create {
    place: Place,
    bookmarked: Option<bool>,
    body: Option<String>,
}

pub async fn create(State(server): State<Server>, Json(input): Json<Create>) -> Result<Json<Entry>> {
    server
        .run(move |app| {
            let target = input.place.target(app)?;
            let change = Change { bookmarked: input.bookmarked, body: input.body, verdict: None };
            Ok(Json(app.notes.save(&target, change, None)?))
        })
        .await
}

#[derive(Deserialize)]
pub struct Update {
    version: i64,
    bookmarked: Option<bool>,
    body: Option<String>,
}

pub async fn update(
    State(server): State<Server>,
    Path(id): Path<i64>,
    Json(input): Json<Update>,
) -> Result<Json<Entry>> {
    server
        .run(move |app| {
            let entry = app.notes.get(id)?.ok_or(notes::NotesError::NotFound)?;
            let change = Change { bookmarked: input.bookmarked, body: input.body, verdict: None };
            Ok(Json(app.notes.save(&entry.target, change, Some(input.version))?))
        })
        .await
}

#[derive(Deserialize)]
pub struct Version {
    version: i64,
}

pub async fn delete(
    State(server): State<Server>,
    Path(id): Path<i64>,
    Json(input): Json<Version>,
) -> Result<Json<Entry>> {
    server
        .run(move |app| {
            let entry = app.notes.delete(id, input.version)?;
            app.apply_correction(&entry).map_err(|e| ApiError::internal(&e))?;
            Ok(Json(entry))
        })
        .await
}

#[derive(Deserialize)]
pub struct Correction {
    finding: i64,
    verdict: Option<Verdict>,
}

pub async fn correct(State(server): State<Server>, Json(input): Json<Correction>) -> Result<Json<Entry>> {
    server
        .run(move |app| {
            let place = Place { finding: Some(input.finding), joined: None, block: None, tx: None, field: None };
            let target = place.target(app)?;
            let change = Change { verdict: Some(input.verdict), ..Change::default() };
            let entry = app.notes.save(&target, change, None)?;
            app.apply_correction(&entry).map_err(|e| ApiError::internal(&e))?;
            Ok(Json(entry))
        })
        .await
}

#[derive(Serialize)]
pub struct ListedEntry {
    #[serde(flatten)]
    entry: Entry,
    /// Whether what it was made on can still be found.
    pub attached: bool,
    /// The matching finding, if any.
    finding: Option<i64>,
    preview: String,
}

/// Finds what an entry belongs to now. The index may have been rebuilt since it was made.
pub fn resolve(app: &App, entry: Entry) -> Result<ListedEntry> {
    let t = &entry.target;
    let mut listed = ListedEntry { attached: false, finding: None, preview: String::new(), entry: entry.clone() };
    if let Some(hash) = &t.join_hash {
        if let Some(join) = app.db.join(hash)? {
            (listed.attached, listed.preview) = (true, join.item.preview);
        }
        return Ok(listed);
    }
    let Some(height) = t.block_hash.as_deref().and_then(|h| app.height_of(h)) else { return Ok(listed) };
    let (Some(tx), Some(field), Some(start), Some(len)) = (t.tx, &t.field, t.start, t.len) else {
        listed.attached = true;
        return Ok(listed);
    };
    if !t.on_finding {
        listed.attached = true;
        return Ok(listed);
    }
    let from = Id::new(height, tx, 0);
    let rows = app.db.findings_between(from, Id(from.0 + 0x1_0000), 5000)?;
    if let Some(row) = rows.into_iter().find(|r| r.source == *field && t.overlaps(field, r.start, r.len)) {
        (listed.attached, listed.finding, listed.preview) = (true, Some(row.id.0), row.preview);
    } else {
        // Until the scan gets there, the finding cannot be expected to exist.
        listed.attached = len > 0 && start < u32::MAX && app.db.block_hash(height)?.is_none();
    }
    Ok(listed)
}

#[derive(Deserialize)]
pub struct NotesQuery {
    show: Option<String>,
    cursor: Option<i64>,
}

pub async fn list(State(server): State<Server>, Query(query): Query<NotesQuery>) -> Result<Json<List<ListedEntry>>> {
    let show = match query.show.as_deref() {
        None | Some("all") => Show::All,
        Some("bookmarks") => Show::Bookmarks,
        Some("notes") => Show::Notes,
        Some("corrections") => Show::Corrections,
        Some(_) => return Err(ApiError::invalid("That list does not exist.")),
    };
    server
        .run(move |app| {
            let mut entries = app.notes.list(show, query.cursor, PAGE + 1)?;
            let more = entries.len() > PAGE;
            entries.truncate(PAGE);
            let next = entries.last().map(|e| e.id).filter(|_| more);
            let items = entries.into_iter().map(|e| resolve(app, e)).collect::<Result<_>>()?;
            Ok(Json(List { items, next }))
        })
        .await
}

pub async fn history(State(server): State<Server>, Query(query): Query<Cursor>) -> Result<Json<List<HistoryItem>>> {
    server
        .run(move |app| {
            let mut items = app.notes.history(query.cursor, PAGE + 1)?;
            let more = items.len() > PAGE;
            items.truncate(PAGE);
            let next = items.last().map(|i| i.id).filter(|_| more);
            Ok(Json(List { items, next }))
        })
        .await
}

pub async fn undo(State(server): State<Server>, Path(id): Path<i64>) -> Result<Json<Entry>> {
    server
        .run(move |app| {
            let entry = app.notes.undo(id)?;
            app.apply_correction(&entry).map_err(|e| ApiError::internal(&e))?;
            Ok(Json(entry))
        })
        .await
}
