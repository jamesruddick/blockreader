//! Every private key and mnemonic phrase found so far that its checksum proves, one per line.

use std::collections::HashSet;
use std::hash::BuildHasher;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use detect::{Kind, Level, View, keys};
use index::Filter;
use tokio::sync::mpsc::{Sender, channel};
use tokio_stream::wrappers::ReceiverStream;

use super::Server;
use crate::state::App;

const BATCH: usize = 500;

/// Hex keys have no checksum and are mostly transaction IDs, so only Clear findings are read.
/// A finding's text can hold more than its key, such as a whole inscription, so the key is taken
/// out of it. The same key can turn up in many blocks; each is listed once.
fn write(app: &App, out: &Sender<std::io::Result<Bytes>>) -> Result<(), Box<dyn std::error::Error>> {
    let hasher = std::collections::hash_map::RandomState::new();
    let mut seen = HashSet::new();
    for &view in View::ALL {
        let mut filter = Filter {
            view,
            levels: vec![Level::Clear],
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
            for key in page.rows.iter().flat_map(|row| keys::proven(&row.preview)) {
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
