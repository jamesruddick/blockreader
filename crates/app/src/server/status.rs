use std::sync::atomic::Ordering;

use axum::Json;
use axum::extract::State;
use detect::DETECTOR_VERSION;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Server;
use super::error::{ApiError, Result};
use crate::scanner::{FIRST_SCAN, last_height};
use crate::state::{Search, Stage, lock};
use crate::storage::{Previews, Report};

const MAX_LIMIT_GB: f64 = 100_000.0;

pub async fn health(State(server): State<Server>) -> Result<Json<Value>> {
    server
        .run(|app| {
            app.db.tip()?;
            Ok(Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })))
        })
        .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    version: &'static str,
    stage: Stage,
    error: Option<String>,
    /// The last scanned block, if any.
    height: Option<u32>,
    last: u32,
    tip: u32,
    bytes_done: u64,
    bytes_total: u64,
    blocks_per_second: f64,
    seconds_left: Option<u64>,
    unconnected: usize,
    first_scan: Option<i64>,
    rescan_offered: bool,
    totals: Totals,
    damaged: Vec<Damaged>,
    storage: Report,
    previews: Previews,
    search: Option<Search>,
}

#[derive(Serialize)]
struct Totals {
    discoveries: [i64; 4],
    inscriptions: [i64; 4],
    stamps: [i64; 4],
}

#[derive(Serialize)]
struct Damaged {
    height: u32,
    reason: String,
}

pub async fn status(State(server): State<Server>) -> Result<Json<Status>> {
    server
        .run(|app| {
            let progress = lock(&app.progress).clone();
            let height = app.db.tip()?.map(|(h, _)| h);
            let last = last_height(app);
            let [discoveries, inscriptions, stamps] = app.db.totals()?;
            let (bytes_done, bytes_total) = match app.chain().as_ref() {
                Some(c) => (c.bytes_before(height.map_or(0, |h| h + 1)), c.bytes_before(last + 1)),
                None => (0, 0),
            };
            Ok(Json(Status {
                version: env!("CARGO_PKG_VERSION"),
                stage: progress.stage,
                error: progress.error,
                height,
                last,
                tip: app.tip.load(Ordering::Relaxed),
                bytes_done,
                bytes_total,
                blocks_per_second: progress.blocks_per_second,
                seconds_left: progress.seconds_left.filter(|_| progress.stage == Stage::Scanning),
                unconnected: progress.unconnected,
                first_scan: app.db.meta(FIRST_SCAN)?,
                rescan_offered: app.db.has_other_version(DETECTOR_VERSION)?,
                totals: Totals { discoveries, inscriptions, stamps },
                damaged: app
                    .db
                    .block_errors(20)?
                    .into_iter()
                    .map(|(height, reason)| Damaged { height, reason })
                    .collect(),
                storage: app.storage.report(),
                previews: app.storage.previews(),
                search: progress.search,
            }))
        })
        .await
}

#[derive(Deserialize)]
#[serde(tag = "choice", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum Decision {
    /// Raise the limit and go on.
    Raise { limit_gb: f64 },
    /// Forget text previews of routine tokens and go on.
    DropRoutine,
    /// Forget all Ordinals and Stamps previews and go on.
    DropPreviews,
    /// Stop here and keep what has been scanned.
    Stop,
    /// Go on after stopping.
    Resume,
}

pub async fn decide(State(server): State<Server>, Json(decision): Json<Decision>) -> Result<Json<Value>> {
    server
        .run(move |app| {
            let (storage, notes) = (&app.storage, &app.notes);
            let action = match decision {
                Decision::Raise { limit_gb } => {
                    let current = storage.limit_gb();
                    if !limit_gb.is_finite() || limit_gb <= current || limit_gb > MAX_LIMIT_GB {
                        return Err(ApiError::invalid(format!("Choose a limit above {current} GB.")));
                    }
                    storage.raise_limit(notes, limit_gb)?;
                    format!("Raised the Storage Limit to {limit_gb} GB")
                }
                Decision::DropRoutine => {
                    storage.set_previews(notes, storage.previews().max(Previews::Main))?;
                    app.db.drop_routine_previews()?;
                    storage.set_stopped(notes, false)?;
                    "Removed Previews of Routine Tokens".into()
                }
                Decision::DropPreviews => {
                    storage.set_previews(notes, Previews::None)?;
                    app.db.drop_previews()?;
                    storage.set_stopped(notes, false)?;
                    "Removed All Ordinals and Stamps Previews".into()
                }
                Decision::Stop => {
                    storage.set_stopped(notes, true)?;
                    "Stopped the Scan".into()
                }
                Decision::Resume => {
                    storage.set_stopped(notes, false)?;
                    "Resumed the Scan".into()
                }
            };
            notes.log(&action)?;
            crate::log!("{action}");
            app.wake();
            Ok(Json(json!({ "ok": true })))
        })
        .await
}

pub async fn rescan(State(server): State<Server>) -> Result<Json<Value>> {
    server
        .run(|app| {
            app.notes.log("Started a New Scan")?;
            app.rescan.store(true, Ordering::Relaxed);
            app.storage.set_stopped(&app.notes, false)?;
            app.wake();
            Ok(Json(json!({ "ok": true })))
        })
        .await
}
