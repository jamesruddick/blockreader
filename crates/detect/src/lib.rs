//! Decides what in a transaction is a message or a file, and why.

pub mod arc4;
mod counterparty;
pub mod decode;
pub mod file;
pub mod finding;
pub mod join;
pub mod keys;
mod markers;
mod ordinals;
mod scan;
mod signed;
pub mod source;
#[cfg(feature = "testing")]
pub mod testing;
pub mod text;
mod words;

pub use finding::{Encoding, Finding, Kind, Level, Links, Reason, View};
pub use scan::{Candidate, TxScan, scan_tx};
pub use source::{Field, Group, Source, Stream, stream};

/// Raise this whenever a change to the rules can change results, so the page can offer a rescan.
pub const DETECTOR_VERSION: u32 = 10;

/// Longest text kept in the index for one finding.
pub const PREVIEW_CHARS: usize = 200;

/// Nothing taken from the chain may grow past this once decompressed or joined.
pub const MAX_CONTENT: usize = 32 * 1024 * 1024;
