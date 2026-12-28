//! The local web server: API and page.

mod blocks;
mod error;
mod export;
mod files;
mod findings;
mod guard;
mod keys;
mod notes;
mod page;
mod status;
mod view;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, patch, post, put};
use axum::{Router, middleware};
use error::{ApiError, Result};
use tokio::sync::Semaphore;

use crate::state::App;

/// Requests that read blocks or decode images at the same time.
const MAX_WORK: usize = 8;
const MAX_BODY: usize = 64 * 1024;

#[derive(Clone)]
pub struct Server {
    pub app: Arc<App>,
    work: Arc<Semaphore>,
    guard: Arc<guard::Guard>,
}

impl Server {
    /// Runs blocking work off the async threads, a few at a time.
    async fn run<T: Send + 'static>(&self, work: impl FnOnce(&Arc<App>) -> Result<T> + Send + 'static) -> Result<T> {
        let _permit = self.work.acquire().await.map_err(|_| ApiError::internal("The server is stopping."))?;
        let app = self.app.clone();
        tokio::task::spawn_blocking(move || work(&app))
            .await
            .map_err(|_| ApiError::internal("Something went wrong while reading that."))?
    }
}

pub fn router(app: Arc<App>) -> Router {
    let guard = Arc::new(guard::Guard::new(&app.config.allowed_hosts));
    let server = Server { app, work: Arc::new(Semaphore::new(MAX_WORK)), guard };
    let api = Router::new()
        .route("/health", get(status::health))
        .route("/status", get(status::status))
        .route("/storage/decision", post(status::decide))
        .route("/rescan", post(status::rescan))
        .route("/findings", get(findings::list))
        .route("/findings/{id}", get(findings::one))
        .route("/density", get(findings::density))
        .route("/new", get(findings::new))
        .route("/lookup", get(findings::lookup))
        .route("/text/{id}", get(files::text))
        .route("/files/{id}", get(files::download))
        .route("/images/{id}", get(files::image))
        .route("/images/{id}/preview", get(files::preview))
        .route("/blocks/{id}", get(blocks::block))
        .route("/blocks/{hash}/tx/{n}", get(blocks::transaction))
        .route("/blocks/{hash}/tx/{n}/raw", get(blocks::raw))
        .route("/blocks/{hash}/tx/{n}/fields/{field}", get(blocks::field))
        .route("/joined", get(findings::joined_list))
        .route("/joined/{hash}", get(findings::joined))
        .route("/joined/{hash}/search", post(findings::search_missing))
        .route("/notes", get(notes::list).post(notes::create))
        .route("/notes/{id}", patch(notes::update).delete(notes::delete))
        .route("/corrections", put(notes::correct))
        .route("/history", get(notes::history))
        .route("/history/{id}/undo", post(notes::undo))
        .route("/export", get(export::export))
        .route("/keys", get(keys::list))
        .fallback(|| async { ApiError::not_found("There is nothing at this address.") });
    Router::new()
        .nest("/api", api)
        .fallback(page::serve)
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn_with_state(server.clone(), guard::check))
        .with_state(server)
}

pub async fn serve(app: Arc<App>, listener: tokio::net::TcpListener) -> std::io::Result<()> {
    let stopped = app.clone();
    let service = router(app).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, service)
        .with_graceful_shutdown(async move {
            crate::wait_for_signal().await;
            crate::log!("Stopping");
            stopped.stop();
            // A download that never ends must not keep the program open.
            tokio::spawn(async {
                tokio::time::sleep(std::time::Duration::from_secs(8)).await;
                std::process::exit(0);
            });
        })
        .await
}

#[cfg(test)]
pub mod testing {
    pub use super::blocks::hex;
    pub use super::view::txid_text;

    pub fn attached(app: &crate::state::App, entry: notes::Entry) -> bool {
        super::notes::resolve(app, entry).unwrap().attached
    }
}
