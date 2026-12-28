//! Every private key and mnemonic phrase found so far, as a plain list, one per line.

use axum::extract::State;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use detect::{Kind, Level, View};
use index::Filter;

use super::Server;
use super::error::Result;

const BATCH: usize = 500;

/// The same key can turn up in more than one block; each distinct one is listed once.
pub async fn list(State(server): State<Server>) -> Result<Response> {
    server
        .run(move |app| {
            let mut seen = std::collections::HashSet::new();
            let mut text = String::new();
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
                    for row in &page.rows {
                        if !row.preview.is_empty() && seen.insert(row.preview.clone()) {
                            text.push_str(&row.preview);
                            text.push('\n');
                        }
                    }
                    match page.next {
                        Some(next) => filter.cursor = Some(next),
                        None => break,
                    }
                }
            }
            Ok((
                [(CONTENT_TYPE, "text/plain; charset=utf-8"), (CONTENT_DISPOSITION, "attachment; filename=\"keys.txt\"")],
                text,
            )
                .into_response())
        })
        .await
}
