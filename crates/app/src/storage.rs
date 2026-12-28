use std::path::Path;
use std::sync::Mutex;

use index::Db;
use notes::{Notes, NotesError};
use serde::Serialize;

use crate::config::{Config, GB};
use crate::state::lock;

const WARN: f64 = 0.8;
const PAUSE: f64 = 0.95;
/// Growth is measured over at least this much of the chain.
const WINDOW: u64 = 2_000_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Previews {
    #[default]
    All,
    /// Without routine tokens such as BRC-20.
    Main,
    None,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub index: u64,
    pub previews: u64,
    pub notes: u64,
    pub backups: u64,
    pub other: u64,
    pub total: u64,
    pub limit: u64,
    pub disk_free: Option<u64>,
    pub projected: Option<u64>,
    /// Bytes per million inscriptions indexed so far.
    pub per_million_inscriptions: Option<u64>,
    pub warning: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Fine,
    LimitReached,
    DiskFull,
}

struct Inner {
    limit: u64,
    previews: Previews,
    stopped: bool,
    report: Report,
    /// Chain bytes scanned and space used at the start of the current window.
    mark: Option<(u64, u64)>,
    rate: Option<f64>,
    /// Space used before the first inscription, to work out what each million adds.
    before_inscriptions: Option<u64>,
}

pub struct Storage {
    min_free: u64,
    inner: Mutex<Inner>,
}

fn folder_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else { return 0 };
    entries
        .flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => folder_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |m| m.len())
}

impl Storage {
    pub fn load(config: &Config, notes: &Notes) -> Result<Self, NotesError> {
        let saved: Option<f64> = notes.setting("limit_gb")?.and_then(|v| v.parse().ok());
        // A limit raised on the page wins over the setting, unless the setting is higher.
        let limit = saved.unwrap_or(0.0).max(config.index_limit_gb);
        let previews = match notes.setting("previews")?.as_deref() {
            Some("main") => Previews::Main,
            Some("none") => Previews::None,
            _ => Previews::All,
        };
        let stopped = notes.setting("stopped")?.as_deref() == Some("1");
        let inner = Inner {
            limit: (limit * GB) as u64,
            previews,
            stopped,
            report: Report::default(),
            mark: None,
            rate: None,
            before_inscriptions: None,
        };
        Ok(Self { min_free: (config.min_free_gb * GB) as u64, inner: Mutex::new(inner) })
    }

    pub fn keeps_previews(&self) -> bool {
        lock(&self.inner).previews != Previews::None
    }

    pub fn previews(&self) -> Previews {
        lock(&self.inner).previews
    }

    pub fn is_stopped(&self) -> bool {
        lock(&self.inner).stopped
    }

    pub fn report(&self) -> Report {
        lock(&self.inner).report.clone()
    }

    /// Measures everything the app stores. `done` and `total` are bytes of the chain.
    pub fn measure(
        &self,
        config: &Config,
        db: &Db,
        notes: &Notes,
        done: u64,
        total: u64,
        inscriptions: u64,
    ) -> Result<Verdict, String> {
        let usage = db.usage().map_err(|e| e.to_string())?;
        let data = &config.data;
        let logs =
            ["index.db-wal", "previews.db-wal", "notes.db-wal"].iter().map(|f| file_size(&data.join(f))).sum::<u64>();
        let mut report = Report {
            index: usage.index,
            previews: usage.previews,
            notes: notes.used_bytes().map_err(|e| e.to_string())?,
            backups: folder_size(&config.backups()),
            other: logs + folder_size(&data.join("tmp")),
            disk_free: fs4::available_space(data).ok(),
            ..Report::default()
        };
        report.total = report.index + report.previews + report.notes + report.backups + report.other;

        let mut inner = lock(&self.inner);
        report.limit = inner.limit;
        let findings = report.index + report.previews;
        match inner.mark {
            Some((at, used)) if done >= at + WINDOW => {
                inner.rate = Some(findings.saturating_sub(used) as f64 / (done - at) as f64);
                inner.mark = Some((done, findings));
            }
            Some((at, _)) if done >= at => {}
            _ => inner.mark = Some((done, findings)),
        }
        // Until a full window has passed, the average so far is the best guess there is.
        let rate = inner.rate.or((done > 0).then_some(findings as f64 / done as f64));
        report.projected = rate.map(|r| report.total + (r * total.saturating_sub(done) as f64) as u64);
        if inscriptions == 0 {
            inner.before_inscriptions = Some(findings);
        } else if inscriptions >= 100_000 {
            let added = findings.saturating_sub(inner.before_inscriptions.unwrap_or(0));
            report.per_million_inscriptions = Some((added as f64 / inscriptions as f64 * 1e6) as u64);
        }
        report.warning = report.total as f64 >= WARN * inner.limit as f64;
        let verdict = if report.disk_free.is_some_and(|free| free < self.min_free) {
            Verdict::DiskFull
        } else if report.total as f64 >= PAUSE * inner.limit as f64 {
            Verdict::LimitReached
        } else {
            Verdict::Fine
        };
        inner.report = report;
        Ok(verdict)
    }

    pub fn raise_limit(&self, notes: &Notes, gb: f64) -> Result<(), NotesError> {
        notes.set_setting("limit_gb", &gb.to_string())?;
        lock(&self.inner).limit = (gb * GB) as u64;
        self.set_stopped(notes, false)
    }

    pub fn limit_gb(&self) -> f64 {
        lock(&self.inner).limit as f64 / GB
    }

    pub fn set_previews(&self, notes: &Notes, previews: Previews) -> Result<(), NotesError> {
        let name = match previews {
            Previews::All => "all",
            Previews::Main => "main",
            Previews::None => "none",
        };
        notes.set_setting("previews", name)?;
        lock(&self.inner).previews = previews;
        Ok(())
    }

    pub fn set_stopped(&self, notes: &Notes, stopped: bool) -> Result<(), NotesError> {
        notes.set_setting("stopped", if stopped { "1" } else { "0" })?;
        lock(&self.inner).stopped = stopped;
        Ok(())
    }
}
