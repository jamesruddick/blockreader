use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use index::{Id, Status};
use serde::{Deserialize, Serialize};

use super::Server;
use super::error::{ApiError, Result};
use super::findings::find_join;
use super::view::MAX_IMAGE;
use crate::state::App;

const TEXT_PART: usize = 64 * 1024;
/// Nothing from the chain may load or run anything, even if opened on its own.
const LOCKED: &str = "default-src 'none'; sandbox";
/// An SVG may use its own styles and embedded pictures, and nothing else.
const PICTURE: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox";

struct Content {
    data: Vec<u8>,
    name: String,
    mime: Option<String>,
    whole: bool,
}

/// Reads a finding by number, or a joined item by content hash.
fn read(app: &Arc<App>, id: &str) -> Result<Content> {
    let gone = || ApiError::not_found("The content could not be read from the block files.");
    if id.len() == 64 {
        let join = find_join(app, id)?;
        let data = app.join_content(&join.item).ok_or_else(gone)?;
        let whole = join.item.status != Status::Incomplete;
        return Ok(Content { data, name: format!("joined-{}", &id[..12]), mime: join.item.mime, whole });
    }
    let id = id.parse().map_err(|_| ApiError::not_found("There is no such file."))?;
    let row = app.db.finding(Id(id))?.ok_or_else(|| ApiError::not_found("That finding is not in the index."))?;
    let data = app.finding_content(&row).ok_or_else(gone)?;
    let name = format!("block-{}-tx-{}-{}", row.id.height(), row.id.tx(), row.id.0 & 0xFFFF);
    Ok(Content { data, name, mime: row.mime, whole: true })
}

fn extension(mime: Option<&str>, data: &[u8]) -> &'static str {
    let sniffed = detect::file::FileType::identify(data).map(|f| f.mime());
    match sniffed.or(mime).and_then(|m| m.split(';').next()).map(str::trim) {
        Some("image/png") => "png",
        Some("image/jpeg") => "jpg",
        Some("image/gif") => "gif",
        Some("image/webp") => "webp",
        Some("image/avif") => "avif",
        Some("application/pdf") => "pdf",
        Some("application/zip") => "zip",
        Some("application/gzip") => "gz",
        Some("application/x-7z-compressed") => "7z",
        Some("application/json") => "json",
        // Active formats are saved as text, so opening one does not run it.
        _ if std::str::from_utf8(data).is_ok() => "txt",
        _ => "bin",
    }
}

pub async fn download(State(server): State<Server>, Path(id): Path<String>) -> Result<Response> {
    let content = server.run(move |app| read(app, &id)).await?;
    let extension = extension(content.mime.as_deref(), &content.data);
    let partial = if content.whole { "" } else { "-incomplete" };
    let name = format!("attachment; filename=\"{}{partial}.{extension}\"", content.name);
    Ok(attachment(content.data, &name))
}

pub fn attachment(data: Vec<u8>, disposition: &str) -> Response {
    let headers = [
        (CONTENT_TYPE, "application/octet-stream".to_owned()),
        (CONTENT_DISPOSITION, disposition.to_owned()),
        (CONTENT_SECURITY_POLICY, LOCKED.to_owned()),
        (CONTENT_LENGTH, data.len().to_string()),
    ];
    (headers, Body::from(data)).into_response()
}

/// The type an image is sent as: what its bytes say, or SVG when its type says so and it reads as text.
fn picture_type(mime: Option<&str>, data: &[u8]) -> Option<&'static str> {
    if let Some(file) = detect::file::FileType::identify(data).filter(|f| f.kind() == detect::Kind::Image) {
        return Some(file.mime());
    }
    let svg = mime.and_then(|m| m.split(';').next()).is_some_and(|m| m.trim().eq_ignore_ascii_case("image/svg+xml"));
    (svg && std::str::from_utf8(data).is_ok()).then_some("image/svg+xml")
}

pub async fn image(State(server): State<Server>, Path(id): Path<String>) -> Result<Response> {
    let (data, mime) = server
        .run(move |app| {
            let content = read(app, &id)?;
            if content.data.len() > MAX_IMAGE as usize {
                return Err(ApiError::invalid("This image is too large to show. You can still download it."));
            }
            let mime = picture_type(content.mime.as_deref(), &content.data)
                .ok_or_else(|| ApiError::invalid("This image cannot be shown. You can still download it."))?;
            Ok((content.data, mime))
        })
        .await?;
    let headers = [(CONTENT_TYPE, mime), (CONTENT_SECURITY_POLICY, PICTURE), (CACHE_CONTROL, "private, max-age=3600")];
    Ok((headers, Body::from(data)).into_response())
}

#[derive(Deserialize)]
pub struct Part {
    #[serde(default)]
    offset: usize,
}

#[derive(Serialize)]
pub struct TextPart {
    text: String,
    offset: usize,
    next: Option<usize>,
    total: usize,
}

/// Moves back to the start of a character, so no letter is cut in half.
fn boundary(data: &[u8], mut at: usize) -> usize {
    for _ in 0..3 {
        if at < data.len() && at > 0 && data[at] & 0xC0 == 0x80 {
            at -= 1;
        }
    }
    at
}

pub async fn text(
    State(server): State<Server>,
    Path(id): Path<String>,
    Query(part): Query<Part>,
) -> Result<Json<TextPart>> {
    server
        .run(move |app| {
            let data = read(app, &id)?.data;
            let from = boundary(&data, part.offset.min(data.len()));
            let to = boundary(&data, (from + TEXT_PART).min(data.len()));
            Ok(Json(TextPart {
                text: String::from_utf8_lossy(&data[from..to]).into_owned(),
                offset: from,
                next: (to < data.len()).then_some(to),
                total: data.len(),
            }))
        })
        .await
}
