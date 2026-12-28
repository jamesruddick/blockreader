use axum::Json;
use axum::extract::{Path, Query, State};
use axum::response::Response;
use bitcoin::consensus::serialize;
use detect::source::Field;
use detect::{Level, Source, stream};
use index::Id;
use notes::Entry;
use serde::{Deserialize, Serialize};

use super::Server;
use super::error::{ApiError, Result};
use super::files::attachment;
use super::view::{self, FindingView, JoinLink, SpanView};
use crate::state::App;

const TX_PAGE: usize = 25;
const FIELD_PAGE: usize = 50;
const HIGHLIGHTS: usize = 30;
const JOINS: usize = 20;
const TX_FINDINGS: usize = 100;
const TX_SPANS: usize = 200;
const PEEK: usize = 64;
const FIELD_PART: usize = 4096;

fn height_of(app: &App, id: &str) -> Result<u32> {
    if app.chain().is_none() {
        return Err(ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "loading",
            "The block files are still being read. Try again in a moment.",
        ));
    }
    let height = match id.parse::<u32>() {
        Ok(height) => app.block_ref(height).map(|b| b.height),
        Err(_) => app.height_of(id),
    };
    height.ok_or_else(|| ApiError::not_found("That block is not part of the chain on this computer."))
}

#[derive(Default, Deserialize)]
pub struct Cursor {
    #[serde(default)]
    cursor: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockView {
    height: u32,
    hash: String,
    time: u32,
    size: u32,
    tx_count: usize,
    previous: Option<u32>,
    next: Option<u32>,
    previous_interesting: Option<u32>,
    next_interesting: Option<u32>,
    scanned: bool,
    /// Findings by level: clear, possible, repeated, raw.
    levels: [i64; 4],
    highlights: Vec<FindingView>,
    joined: Vec<JoinLink>,
    notes: Vec<Entry>,
    txs: Vec<TxSummary>,
    next_cursor: Option<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TxSummary {
    index: usize,
    txid: String,
    inputs: usize,
    outputs: usize,
    size: usize,
    findings: usize,
    /// The clearest level of anything found in it.
    level: Level,
}

pub async fn block(
    State(server): State<Server>,
    Path(id): Path<String>,
    Query(query): Query<Cursor>,
) -> Result<Json<BlockView>> {
    server
        .run(move |app| {
            let height = height_of(app, &id)?;
            let reference = app.block_ref(height).ok_or_else(|| ApiError::not_found("That block is gone."))?;
            let block = app.block(height)?;
            let hash = reference.hash.to_string();
            let (previous_interesting, next_interesting) = app.db.interesting_neighbors(height)?;
            let first = query.cursor == 0;
            let mut txs = Vec::new();
            for (index, tx) in block.txdata.iter().enumerate().skip(query.cursor).take(TX_PAGE) {
                let from = Id::new(height, index as u32, 0);
                let found = app.db.findings_between(from, Id(from.0 + 0x1_0000), TX_FINDINGS)?;
                txs.push(TxSummary {
                    index,
                    txid: tx.compute_txid().to_string(),
                    inputs: tx.input.len(),
                    outputs: tx.output.len(),
                    size: tx.total_size(),
                    findings: found.len(),
                    level: found.iter().map(|f| f.level).min().unwrap_or(Level::Raw),
                });
            }
            let end = query.cursor.saturating_add(TX_PAGE);
            Ok(Json(BlockView {
                height,
                time: reference.time,
                size: reference.location.size,
                tx_count: block.txdata.len(),
                previous: height.checked_sub(1),
                next: app.block_ref(height + 1).map(|b| b.height),
                previous_interesting,
                next_interesting,
                scanned: app.db.block_hash(height)?.is_some(),
                levels: app.db.block_levels(height)?,
                highlights: if first {
                    view::findings(app, app.db.block_highlights(height, HIGHLIGHTS)?)?
                } else {
                    Vec::new()
                },
                joined: if first {
                    let joins = app.db.joins_between(Id::first_in(height), Id::first_in(height + 1), JOINS)?;
                    joins.iter().map(JoinLink::from).collect()
                } else {
                    Vec::new()
                },
                notes: if first { app.notes.in_block(&hash, 100)? } else { Vec::new() },
                hash,
                txs,
                next_cursor: (end < block.txdata.len()).then_some(end),
            }))
        })
        .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldView {
    field: String,
    /// What the field is: input, witness or output.
    part: &'static str,
    len: usize,
    /// The first bytes, as hex.
    peek: String,
    value: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TxView {
    height: u32,
    index: usize,
    txid: String,
    fields: Vec<FieldView>,
    findings: Vec<TxFinding>,
    next_cursor: Option<usize>,
}

#[derive(Serialize)]
pub struct TxFinding {
    #[serde(flatten)]
    finding: FindingView,
    spans: Vec<SpanView>,
}

pub fn hex(data: &[u8]) -> String {
    use std::fmt::Write;
    data.iter().fold(String::with_capacity(data.len() * 2), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

pub async fn transaction(
    State(server): State<Server>,
    Path((id, n)): Path<(String, usize)>,
    Query(query): Query<Cursor>,
) -> Result<Json<TxView>> {
    server
        .run(move |app| {
            let height = height_of(app, &id)?;
            let block = app.block(height)?;
            let tx = block.txdata.get(n).ok_or_else(|| ApiError::not_found("That block has no such transaction."))?;
            let inputs = tx.input.iter().enumerate().flat_map(|(i, input)| {
                let script = (!input.script_sig.is_empty()).then_some((Field::Input(i as u32), "input", None));
                let witness =
                    (0..input.witness.len()).map(move |w| (Field::Witness(i as u32, w as u32), "witness", None));
                script.into_iter().chain(witness)
            });
            let outputs = tx
                .output
                .iter()
                .enumerate()
                .map(|(i, output)| (Field::Output(i as u32), "output", Some(output.value.to_sat())));
            let mut fields: Vec<FieldView> = inputs
                .chain(outputs)
                .skip(query.cursor)
                .take(FIELD_PAGE + 1)
                .map(|(field, part, value)| {
                    let bytes = field.bytes(tx).unwrap_or_default();
                    FieldView {
                        field: field.to_string(),
                        part,
                        len: bytes.len(),
                        peek: hex(&bytes[..bytes.len().min(PEEK)]),
                        value,
                    }
                })
                .collect();
            let more = fields.len() > FIELD_PAGE;
            fields.truncate(FIELD_PAGE);
            let mut findings = Vec::new();
            if query.cursor == 0 {
                let from = Id::new(height, n as u32, 0);
                for row in app.db.findings_between(from, Id(from.0 + 0x1_0000), TX_FINDINGS)? {
                    let source = row.source.parse::<Source>().ok();
                    let located =
                        source.and_then(|s| Some(stream(tx, s)?.locate(row.start, row.len))).unwrap_or_default();
                    let spans = located.into_iter().take(TX_SPANS).map(SpanView::from).collect();
                    findings.push(TxFinding { finding: view::finding(app, row)?, spans });
                }
            }
            Ok(Json(TxView {
                height,
                index: n,
                txid: tx.compute_txid().to_string(),
                fields,
                findings,
                next_cursor: more.then_some(query.cursor + FIELD_PAGE),
            }))
        })
        .await
}

pub async fn raw(State(server): State<Server>, Path((id, n)): Path<(String, usize)>) -> Result<Response> {
    server
        .run(move |app| {
            let height = height_of(app, &id)?;
            let block = app.block(height)?;
            let tx = block.txdata.get(n).ok_or_else(|| ApiError::not_found("That block has no such transaction."))?;
            let name = format!("attachment; filename=\"block-{height}-tx-{n}.bin\"");
            Ok(attachment(serialize(tx), &name))
        })
        .await
}

#[derive(Deserialize)]
pub struct Offset {
    #[serde(default)]
    offset: usize,
}

#[derive(Serialize)]
pub struct FieldPart {
    field: String,
    len: usize,
    offset: usize,
    hex: String,
    next: Option<usize>,
}

pub async fn field(
    State(server): State<Server>,
    Path((id, n, field)): Path<(String, usize, String)>,
    Query(query): Query<Offset>,
) -> Result<Json<FieldPart>> {
    server
        .run(move |app| {
            let block = app.block(height_of(app, &id)?)?;
            let missing = || ApiError::not_found("That transaction has no such field.");
            let tx = block.txdata.get(n).ok_or_else(missing)?;
            let bytes = field.parse::<Field>().ok().and_then(|f| f.bytes(tx)).ok_or_else(missing)?;
            let from = query.offset.min(bytes.len());
            let to = (from + FIELD_PART).min(bytes.len());
            Ok(Json(FieldPart {
                field,
                len: bytes.len(),
                offset: from,
                hex: hex(&bytes[from..to]),
                next: (to < bytes.len()).then_some(to),
            }))
        })
        .await
}
