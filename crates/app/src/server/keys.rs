//! Every private key and mnemonic phrase found so far, one per line.

use std::collections::HashSet;
use std::hash::BuildHasher;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use bitcoin::Block;
use chain::BlockSource;
use detect::{Kind, Level, View, keys, text};
use index::{Filter, Row};
use rayon::prelude::*;
use tokio::sync::mpsc::{Sender, channel};
use tokio_stream::wrappers::ReceiverStream;

use super::Server;
use crate::content::content_in;
use crate::state::App;

const BATCH: usize = 500;

/// The keys in a finding, read from its whole content, as a preview can cut a key short or leave
/// out one further in. Posts often wrap their words in JSON.
fn keys_in(block: Option<&Block>, row: &Row) -> Vec<String> {
    let content = block.and_then(|b| b.txdata.get(row.id.tx() as usize)).and_then(|tx| content_in(tx, row));
    let text = content.as_deref().map_or_else(|| row.preview.clone().into(), String::from_utf8_lossy);
    let text = text::json_text(&text).unwrap_or_else(|| text.into_owned());
    keys::written(&text)
}

/// The keys in a page of findings, in order. Each block is read once, and blocks in parallel.
/// Where each block is stored is looked up first, so no read waits on the chain while the chain,
/// being refreshed, waits on the same threads.
fn page_keys(app: &App, rows: &[Row]) -> Vec<String> {
    let groups: Vec<&[Row]> = rows.chunk_by(|a, b| a.id.height() == b.id.height()).collect();
    let sources: Vec<Option<BlockSource>> = {
        let chain = app.chain();
        groups.iter().map(|group| chain.as_ref().and_then(|c| c.source(group[0].id.height()))).collect()
    };
    let found: Vec<Vec<String>> = groups
        .par_iter()
        .zip(&sources)
        .map(|(group, source)| {
            let block = source.as_ref().and_then(|s| s.read().ok());
            group.iter().flat_map(|row| keys_in(block.as_ref(), row)).collect()
        })
        .collect();
    found.into_iter().flatten().collect()
}

/// A finding's text can hold more than its key, such as a whole inscription, so the key is taken
/// out of it. The same key can turn up in many blocks; each is listed once.
fn write(app: &App, out: &Sender<std::io::Result<Bytes>>) -> Result<(), Box<dyn std::error::Error>> {
    let hasher = std::collections::hash_map::RandomState::new();
    let mut seen = HashSet::new();
    for &view in View::ALL {
        let mut filter = Filter {
            view,
            levels: Level::ALL.to_vec(),
            kinds: vec![Kind::Key, Kind::Mnemonic],
            query: None,
            from: None,
            to: None,
            cursor: None,
            newest_first: false,
            limit: BATCH,
        };
        loop {
            let page = app.db.findings(&filter)?;
            let mut text = String::new();
            for key in page_keys(app, &page.rows) {
                if seen.insert(hasher.hash_one(&key)) {
                    text += &key;
                    text.push('\n');
                }
            }
            let gone = !text.is_empty() && out.blocking_send(Ok(text.into())).is_err();
            if gone || app.is_stopping() {
                return Ok(());
            }
            match page.next {
                Some(next) => filter.cursor = Some(next),
                None => break,
            }
        }
    }
    Ok(())
}

pub async fn list(State(server): State<Server>) -> Response {
    let (out, parts) = channel(4);
    let app: Arc<App> = server.app.clone();
    tokio::task::spawn_blocking(move || {
        if write(&app, &out).is_err() {
            let _ = out.blocking_send(Err(std::io::Error::other("the list stopped early")));
        }
    });
    let head =
        [(CONTENT_TYPE, "text/plain; charset=utf-8"), (CONTENT_DISPOSITION, "attachment; filename=\"keys.txt\"")];
    (head, Body::from_stream(ReceiverStream::new(parts))).into_response()
}
