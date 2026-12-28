use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use detect::Level;
use index::Row;
use notes::{Entry, Show, Verdict};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc::{Sender, channel};
use tokio_stream::wrappers::ReceiverStream;

use super::Server;
use super::error::{ApiError, Result};
use super::findings::ListQuery;
use super::view::txid_text;
use crate::state::App;

const BATCH: usize = 500;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Csv,
    Json,
}

#[derive(Deserialize)]
pub struct ExportQuery {
    format: Format,
    /// "notes" exports bookmarks and notes instead of findings.
    what: Option<String>,
    view: Option<String>,
    level: Option<String>,
    kind: Option<String>,
    q: Option<String>,
    from: Option<u32>,
    to: Option<u32>,
    order: Option<String>,
}

/// Quotes a cell, and stops spreadsheets from running text as a formula.
fn cell(text: &str) -> String {
    let risky = text.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let guard = if risky { "'" } else { "" };
    if risky || text.contains([',', '"', '\n', '\r']) {
        format!("\"{guard}{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// One record as column names and values, so both formats stay in step.
type Record = Vec<(&'static str, Value)>;

fn finding_record(row: &Row) -> Record {
    vec![
        ("block", json!(row.id.height())),
        ("transaction", json!(row.id.tx())),
        ("txid", json!(txid_text(&row.txid))),
        ("list", json!(row.view)),
        ("level", json!(row.level)),
        ("automaticLevel", json!(row.auto_level)),
        ("kind", json!(row.kind)),
        ("type", json!(row.mime)),
        ("size", json!(row.len)),
        ("source", json!(row.source)),
        ("start", json!(row.start)),
        ("reason", json!(row.reason)),
        ("text", json!(row.preview)),
    ]
}

fn note_record(entry: &Entry) -> Record {
    let t = &entry.target;
    let correction = entry.verdict.map(|v| if v == Verdict::Real { "Really something" } else { "Not a message" });
    vec![
        ("block", json!(t.height)),
        ("blockHash", json!(t.block_hash)),
        ("transaction", json!(t.tx)),
        ("txid", json!(t.txid)),
        ("source", json!(t.field)),
        ("start", json!(t.start)),
        ("length", json!(t.len)),
        ("joinedItem", json!(t.join_hash)),
        ("bookmarked", json!(entry.bookmarked)),
        ("correction", json!(correction)),
        ("note", json!(entry.body)),
        ("created", json!(entry.created)),
        ("updated", json!(entry.updated)),
    ]
}

struct Writer {
    format: Format,
    out: Sender<std::io::Result<Bytes>>,
    first: bool,
}

impl Writer {
    /// Returns false once nobody is listening any more.
    fn write(&mut self, records: Vec<Record>) -> bool {
        let mut text = String::new();
        for record in records {
            match self.format {
                Format::Csv => {
                    if self.first {
                        text += &record.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(",");
                        text += "\r\n";
                    }
                    let cells: Vec<String> = record
                        .iter()
                        .map(|(_, value)| match value {
                            Value::Null => String::new(),
                            Value::String(s) => cell(s),
                            other => other.to_string(),
                        })
                        .collect();
                    text += &cells.join(",");
                    text += "\r\n";
                }
                Format::Json => {
                    text += if self.first { "[\n" } else { ",\n" };
                    let object: serde_json::Map<_, _> = record.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
                    text += &Value::Object(object).to_string();
                }
            }
            self.first = false;
        }
        self.send(text)
    }

    fn finish(mut self) {
        if self.format == Format::Json {
            let end = if self.first { "[]\n" } else { "\n]\n" };
            self.send(end.to_owned());
        }
    }

    fn send(&mut self, text: String) -> bool {
        text.is_empty() || self.out.blocking_send(Ok(text.into())).is_ok()
    }

    fn fail(self) {
        let _ = self.out.blocking_send(Err(std::io::Error::other("the export stopped early")));
    }
}

fn export_findings(app: &App, query: &ListQuery, writer: &mut Writer) -> Result<()> {
    let mut filter = query.filter(&[Level::Clear])?;
    filter.limit = BATCH;
    loop {
        let page = app.db.findings(&filter)?;
        if !writer.write(page.rows.iter().map(finding_record).collect()) || app.is_stopping() {
            return Ok(());
        }
        match page.next {
            Some(next) => filter.cursor = Some(next),
            None => return Ok(()),
        }
    }
}

fn export_notes(app: &App, writer: &mut Writer) -> Result<()> {
    let mut cursor = None;
    loop {
        let entries = app.notes.list(Show::All, cursor, BATCH)?;
        let Some(last) = entries.last() else { return Ok(()) };
        cursor = Some(last.id);
        if !writer.write(entries.iter().map(note_record).collect()) {
            return Ok(());
        }
    }
}

/// Streams an export. Images and files are left out: only their type and size are listed.
pub async fn export(State(server): State<Server>, Query(query): Query<ExportQuery>) -> Result<Response> {
    let list = ListQuery {
        view: query.view,
        level: query.level,
        kind: query.kind,
        q: query.q,
        from: query.from,
        to: query.to,
        order: query.order,
        ..ListQuery::default()
    };
    // Reject a bad filter now, while there is still a way to say so.
    list.filter(&[Level::Clear])?;
    let notes = match query.what.as_deref() {
        None | Some("findings") => false,
        Some("notes") => true,
        Some(_) => return Err(ApiError::invalid("That cannot be exported.")),
    };
    let (out, parts) = channel(4);
    let app: Arc<App> = server.app.clone();
    let format = query.format;
    tokio::task::spawn_blocking(move || {
        let mut writer = Writer { format, out, first: true };
        let result = if notes { export_notes(&app, &mut writer) } else { export_findings(&app, &list, &mut writer) };
        match result {
            Ok(()) => writer.finish(),
            Err(_) => writer.fail(),
        }
    });
    let body = Body::from_stream(ReceiverStream::new(parts));
    let (kind, extension) = match format {
        Format::Csv => ("text/csv; charset=utf-8", "csv"),
        Format::Json => ("application/json", "json"),
    };
    let what = if notes { "notes" } else { "findings" };
    let name = format!("attachment; filename=\"blockreader-{what}-{}.{extension}\"", notes::day(notes::now()));
    Ok(([(CONTENT_TYPE, kind.to_owned()), (CONTENT_DISPOSITION, name)], body).into_response())
}

#[cfg(test)]
mod tests {
    use super::cell;

    #[test]
    fn formulas_are_neutralized() {
        assert_eq!(cell("=1+1"), "\"'=1+1\"");
        assert_eq!(cell("@SUM(A1)"), "\"'@SUM(A1)\"");
        assert_eq!(cell("-1"), "\"'-1\"");
        assert_eq!(cell("\tx"), "\"'\tx\"");
        assert_eq!(cell("a,\"b\"\n"), "\"a,\"\"b\"\"\n\"");
        assert_eq!(cell("plain"), "plain");
    }
}
