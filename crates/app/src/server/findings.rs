use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use detect::{Kind, Level, Source, View, stream};
use index::{Filter, Id, Join, Method, Piece, SECTION, Status};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Server;
use super::error::{ApiError, Result};
use super::view::{self, FindingView, JoinLink, SpanView, txid_text};
use crate::content::as_bytes;
use crate::scanner;
use crate::state::App;

const PAGE: usize = 40;
const MAX_PAGE: usize = 100;
const MAX_SPANS: usize = 500;
const MAX_QUERY: usize = 200;
const MAX_NEW: usize = 100;

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct ListQuery {
    pub view: Option<String>,
    /// Comma-separated.
    pub level: Option<String>,
    pub kind: Option<String>,
    pub q: Option<String>,
    pub from: Option<u32>,
    pub to: Option<u32>,
    pub cursor: Option<i64>,
    pub order: Option<String>,
    pub limit: Option<usize>,
}

fn codes<T: Copy>(text: Option<&str>, all: &[T], parse: impl Fn(&str) -> Option<T>) -> Result<Vec<T>> {
    match text.filter(|t| !t.is_empty()) {
        None => Ok(all.to_vec()),
        Some(text) => text
            .split(',')
            .take(all.len())
            .map(|name| parse(name).ok_or_else(|| ApiError::invalid(format!("\"{name}\" is not a known filter."))))
            .collect(),
    }
}

impl ListQuery {
    pub fn filter(&self, default_levels: &[Level]) -> Result<Filter> {
        let query = self.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
        if query.is_some_and(|q| q.chars().count() > MAX_QUERY) {
            return Err(ApiError::invalid("Search for something shorter."));
        }
        let mut levels = codes(self.level.as_deref(), Level::ALL, Level::parse)?;
        if self.level.is_none() {
            levels = default_levels.to_vec();
        }
        let view = self.view.as_deref().unwrap_or("discoveries");
        Ok(Filter {
            view: View::parse(view).ok_or_else(|| ApiError::invalid("That list does not exist."))?,
            levels,
            kinds: codes(self.kind.as_deref(), Kind::ALL, Kind::parse)?,
            query: query.map(str::to_owned),
            from: self.from,
            to: self.to,
            cursor: self.cursor,
            newest_first: self.order.as_deref() == Some("newest"),
            limit: self.limit.unwrap_or(PAGE).clamp(1, MAX_PAGE),
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct List<T> {
    pub items: Vec<T>,
    pub next: Option<i64>,
}

pub async fn list(State(server): State<Server>, Query(query): Query<ListQuery>) -> Result<Json<List<FindingView>>> {
    let filter = query.filter(&[Level::Clear])?;
    server
        .run(move |app| {
            let page = app.db.findings(&filter)?;
            Ok(Json(List { items: view::findings(app, page.rows)?, next: page.next }))
        })
        .await
}

#[derive(Serialize)]
pub struct Detail {
    #[serde(flatten)]
    finding: FindingView,
    spans: Vec<SpanView>,
}

pub async fn one(State(server): State<Server>, Path(id): Path<i64>) -> Result<Json<Detail>> {
    server
        .run(move |app| {
            let row =
                app.db.finding(Id(id))?.ok_or_else(|| ApiError::not_found("That finding is not in the index."))?;
            let spans = spans(app, row.id, &row.source, row.start, row.len);
            Ok(Json(Detail { finding: view::finding(app, row)?, spans }))
        })
        .await
}

pub fn spans(app: &App, id: Id, source: &str, start: u32, len: u32) -> Vec<SpanView> {
    let located = source.parse::<Source>().ok().and_then(|s| Some(stream(&app.tx(id)?, s)?.locate(start, len)));
    located.unwrap_or_default().into_iter().take(MAX_SPANS).map(SpanView::from).collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Density {
    /// Blocks in each section.
    size: u32,
    sections: BTreeMap<u32, i64>,
}

pub async fn density(State(server): State<Server>, Query(query): Query<ListQuery>) -> Result<Json<Density>> {
    let filter = query.filter(&[Level::Clear])?;
    server
        .run(move |app| {
            let sections = app.db.density(filter.view, &filter.levels)?;
            Ok(Json(Density { size: SECTION, sections: sections.iter().map(|s| (s.section, s.count)).collect() }))
        })
        .await
}

#[derive(Deserialize)]
pub struct NewQuery {
    since: u32,
    cursor: Option<i64>,
    #[serde(default)]
    ordinals: bool,
    #[serde(default)]
    repeated: bool,
    #[serde(default)]
    count: bool,
}

/// New findings from blocks that arrived after `since` and after the first scan.
pub async fn new(State(server): State<Server>, Query(query): Query<NewQuery>) -> Result<Json<Value>> {
    server
        .run(move |app| {
            let Some(first) = app.db.meta(scanner::FIRST_SCAN)? else {
                return Ok(Json(json!({ "items": [], "next": null, "count": 0, "ready": false })));
            };
            let from = query.since.max(first as u32) + 1;
            let mut levels = vec![Level::Clear];
            if query.repeated {
                levels.push(Level::Repeated);
            }
            let mut views = vec![View::Discoveries];
            if query.ordinals {
                views.extend([View::Inscriptions, View::Stamps]);
            }
            let filter = |view, limit| Filter {
                view,
                levels: levels.clone(),
                kinds: Kind::ALL.to_vec(),
                query: None,
                from: Some(from),
                to: None,
                cursor: query.cursor,
                newest_first: true,
                limit,
            };
            if query.count {
                let mut count = 0;
                for view in views {
                    count += app.db.count_up_to(&filter(view, MAX_NEW))?;
                }
                return Ok(Json(json!({ "count": count.min(MAX_NEW), "ready": true })));
            }
            let mut rows = Vec::new();
            for view in views {
                rows.extend(app.db.findings(&filter(view, PAGE + 1))?.rows);
            }
            rows.sort_by_key(|r| std::cmp::Reverse(r.id));
            let more = rows.len() > PAGE;
            rows.truncate(PAGE);
            let next = rows.last().map(|r| r.id.0).filter(|_| more);
            Ok(Json(json!({ "items": view::findings(app, rows)?, "next": next, "ready": true })))
        })
        .await
}

#[derive(Deserialize)]
pub struct LookupQuery {
    q: String,
}

/// Recognizes a block height, block hash, transaction ID or inscription ID.
pub async fn lookup(State(server): State<Server>, Query(query): Query<LookupQuery>) -> Result<Json<Value>> {
    server
        .run(move |app| {
            let text = query.q.trim().replace([',', '_'], "").to_lowercase();
            let height =
                text.parse::<u32>().ok().filter(|h| app.block_ref(*h).is_some()).or_else(|| app.height_of(&text));
            if let Some(height) = height {
                return Ok(Json(json!({ "block": height })));
            }
            let Some(txid) = text.get(..64).and_then(|t| t.parse::<bitcoin::Txid>().ok()) else {
                return Ok(Json(json!({ "block": null })));
            };
            let number = text[64..].strip_prefix('i').and_then(|n| n.parse::<usize>().ok());
            let Some(place) = app.locate(&as_bytes(&txid)) else {
                return Ok(Json(json!({ "block": null, "unknownTx": txid.to_string() })));
            };
            let finding = match number {
                Some(n) => app
                    .db
                    .findings_between(place, Id(place.0 + 0x1_0000), 5000)?
                    .into_iter()
                    .filter(|r| r.view == View::Inscriptions)
                    .nth(n)
                    .map(|r| r.id.0),
                None => None,
            };
            Ok(Json(json!({ "block": place.height(), "tx": place.tx(), "finding": finding })))
        })
        .await
}

#[derive(Deserialize)]
pub struct Cursor {
    pub cursor: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceView {
    tx: Option<u32>,
    height: Option<u32>,
    block_hash: Option<String>,
    txid: String,
    source: Option<String>,
    start: u32,
    len: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinDetail {
    #[serde(flatten)]
    link: JoinLink,
    pieces: Vec<PieceView>,
    /// The fields involved, when everything is in one transaction.
    spans: Vec<SpanView>,
    note: Option<notes::Entry>,
}

fn piece(app: &App, p: &Piece) -> PieceView {
    let block = p.tx.and_then(|t| app.block_ref(t.height()));
    PieceView {
        tx: p.tx.map(Id::tx),
        height: p.tx.map(Id::height),
        block_hash: block.map(|b| b.hash.to_string()),
        txid: txid_text(&p.txid),
        source: p.source.clone(),
        start: p.start,
        len: p.len,
    }
}

pub fn find_join(app: &App, hash: &str) -> Result<Join> {
    app.db.join(hash)?.ok_or_else(|| ApiError::not_found("That joined item is not in the index."))
}

pub async fn joined(State(server): State<Server>, Path(hash): Path<String>) -> Result<Json<JoinDetail>> {
    server
        .run(move |app| {
            let join = find_join(app, &hash)?;
            let spans = match join.item.pieces.as_slice() {
                [Piece { tx: Some(tx), source: Some(source), start, len, .. }] => spans(app, *tx, source, *start, *len),
                _ => Vec::new(),
            };
            let pieces = join.item.pieces.iter().map(|p| piece(app, p)).collect();
            Ok(Json(JoinDetail { link: JoinLink::from(&join), pieces, spans, note: app.notes.on_join(&hash)? }))
        })
        .await
}

pub async fn joined_list(State(server): State<Server>, Query(query): Query<Cursor>) -> Result<Json<List<JoinLink>>> {
    server
        .run(move |app| {
            let (joins, next) = app.db.joins(query.cursor, PAGE)?;
            Ok(Json(List { items: joins.iter().map(JoinLink::from).collect(), next }))
        })
        .await
}

/// Starts looking through the whole chain for a joined item's missing pieces.
pub async fn search_missing(State(server): State<Server>, Path(hash): Path<String>) -> Result<Json<Value>> {
    server
        .run(move |app| {
            let join = find_join(app, &hash)?;
            if join.item.method != Method::List || join.item.status != Status::Incomplete {
                return Err(ApiError::invalid("Only lists with missing transactions can be searched for."));
            }
            let app = app.clone();
            std::thread::spawn(move || {
                if let Err(e) = scanner::search_missing(&app, hash) {
                    crate::log!("The search stopped: {e}");
                }
            });
            Ok(Json(json!({ "ok": true })))
        })
        .await
}
