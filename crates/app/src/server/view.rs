//! Shapes sent to the page.

use bitcoin::Txid;
use bitcoin::hashes::Hash;
use detect::source::Span;
use detect::{Encoding, Kind, Level, View};
use index::{Join, JoinDraft, Method, Row, Status};
use notes::Entry;
use serde::Serialize;

use super::error::Result;
use crate::state::App;

/// Largest image the page may ask for.
pub const MAX_IMAGE: u32 = 16 * 1024 * 1024;

pub fn txid_text(txid: &[u8; 32]) -> String {
    Txid::from_byte_array(*txid).to_string()
}

fn is_picture(mime: Option<&str>, len: u32) -> bool {
    let base = mime.and_then(|m| m.split(';').next()).unwrap_or("").trim();
    len <= MAX_IMAGE
        && matches!(
            base,
            "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp" | "image/avif" | "image/svg+xml"
        )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FindingView {
    pub id: i64,
    pub height: u32,
    pub block_hash: String,
    pub tx: u32,
    pub txid: String,
    pub view: View,
    pub level: Level,
    pub auto_level: Level,
    pub corrected: bool,
    pub kind: Kind,
    pub mime: Option<String>,
    pub source: String,
    pub start: u32,
    pub len: u32,
    pub reason: String,
    pub preview: String,
    /// How the content was stored, when it had to be decompressed or decoded.
    pub encoding: Encoding,
    /// The inscription whose content this one shows.
    pub link: Option<String>,
    pub parents: Vec<String>,
    /// Inscriptions this one loads.
    pub uses: Vec<String>,
    pub picture: bool,
    pub time: Option<u32>,
    pub joined: Option<JoinLink>,
    pub note: Option<Entry>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinLink {
    pub hash: String,
    pub status: Status,
    pub method: Method,
    pub kind: Kind,
    pub mime: Option<String>,
    pub len: u32,
    pub height: u32,
    pub preview: String,
    pub picture: bool,
}

impl From<&Join> for JoinLink {
    fn from(join: &Join) -> Self {
        let i = &join.item;
        Self {
            hash: i.hash.clone(),
            status: i.status,
            method: i.method,
            kind: i.kind,
            mime: i.mime.clone(),
            len: i.len,
            height: i.height,
            preview: i.preview.clone(),
            picture: can_preview(i),
        }
    }
}

pub fn can_preview(item: &JoinDraft) -> bool {
    item.status != Status::Incomplete && is_picture(item.mime.as_deref(), item.len)
}

#[derive(Serialize)]
pub struct SpanView {
    pub field: String,
    pub start: u32,
    pub len: u32,
}

impl From<Span> for SpanView {
    fn from(s: Span) -> Self {
        Self { field: s.field.to_string(), start: s.start, len: s.len }
    }
}

/// Adds what the index alone does not know: the block, joined items and notes.
pub fn finding(app: &App, row: Row) -> Result<FindingView> {
    let block = app.block_ref(row.id.height());
    let block_hash = match &block {
        Some(b) => b.hash.to_string(),
        None => app.db.block_hash(row.id.height())?.unwrap_or_default(),
    };
    let from = row.id.whole_tx();
    let joined = match row.view {
        View::Discoveries => {
            let to = index::Id(from.0 + 1);
            app.db.joins_between(from, to, 4)?.iter().map(JoinLink::from).next()
        }
        _ => None,
    };
    let notes = app.notes.in_tx(&block_hash, row.id.tx())?;
    let note = notes.into_iter().find(|n| n.target.overlaps(&row.source, row.start, row.len));
    Ok(FindingView {
        id: row.id.0,
        height: row.id.height(),
        block_hash,
        tx: row.id.tx(),
        txid: txid_text(&row.txid),
        view: row.view,
        level: row.level,
        auto_level: row.auto_level,
        corrected: row.corrected,
        kind: row.kind,
        picture: !row.partial && is_picture(row.mime.as_deref(), row.len),
        mime: row.mime,
        source: row.source,
        start: row.start,
        len: row.len,
        reason: row.reason,
        preview: row.preview,
        encoding: row.encoding,
        link: row.links.delegate,
        parents: row.links.parents,
        uses: row.links.uses,
        time: block.map(|b| b.time),
        joined,
        note,
    })
}

pub fn findings(app: &App, rows: Vec<Row>) -> Result<Vec<FindingView>> {
    rows.into_iter().map(|row| finding(app, row)).collect()
}
