use std::net::SocketAddr;
use std::path::PathBuf;

use clap::{Parser, Subcommand};

pub const GB: f64 = 1_000_000_000.0;

/// Find the messages, images and files hidden in the Bitcoin blockchain.
#[derive(Clone, Debug, Parser)]
#[command(version, about)]
pub struct Config {
    /// Bitcoin Core's "blocks" folder. It is only ever read.
    #[arg(long, env = "BLOCKREADER_BLOCKS", default_value = "blocks")]
    pub blocks: PathBuf,

    /// Folder for the index and notes.
    #[arg(long, env = "BLOCKREADER_DATA", default_value = "blockreader-data")]
    pub data: PathBuf,

    /// Folder for daily backups of notes. Defaults to "backups" inside the data folder.
    #[arg(long, env = "BLOCKREADER_BACKUPS")]
    pub backups: Option<PathBuf>,

    /// Address and port to serve the page on. Use 127.0.0.1:8400 to keep it to this computer.
    #[arg(long, env = "BLOCKREADER_LISTEN", default_value = "0.0.0.0:8400")]
    pub listen: SocketAddr,

    /// Last block to scan: "tip" or a height.
    #[arg(long, env = "SCAN_TO", default_value = "tip", value_parser = parse_scan_to)]
    pub scan_to: ScanTo,

    /// Most space to use, in gigabytes.
    #[arg(long, env = "INDEX_LIMIT_GB", default_value_t = 100.0, value_parser = parse_positive)]
    pub index_limit_gb: f64,

    /// Pause when the disk has less than this many gigabytes free.
    #[arg(long, env = "MIN_FREE_GB", default_value_t = 10.0, value_parser = parse_positive)]
    pub min_free_gb: f64,

    /// Extra computer names the page may be opened by, separated by commas.
    #[arg(long, env = "ALLOWED_HOSTS", default_value = "", value_delimiter = ',')]
    pub allowed_hosts: Vec<String>,

    /// Threads used for scanning. Defaults to one per CPU core.
    #[arg(long, env = "SCAN_THREADS", default_value_t = 0)]
    pub threads: usize,

    /// Bitcoin network the files belong to.
    #[arg(long, env = "BITCOIN_NETWORK", default_value = "bitcoin", hide = true)]
    pub network: bitcoin::Network,

    /// Seconds between checks for new blocks.
    #[arg(long, default_value_t = 30, hide = true)]
    pub poll: u64,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Clone, Debug, Subcommand)]
pub enum Command {
    /// Check that a running server is healthy.
    Health,
    /// Replace the notes with a backup. Stop BlockReader first.
    Restore {
        /// The backup file, such as backups/notes-2026-01-31.db.
        file: PathBuf,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanTo {
    Tip,
    Height(u32),
}

fn parse_scan_to(text: &str) -> Result<ScanTo, String> {
    match text {
        "tip" => Ok(ScanTo::Tip),
        _ => text.parse().map(ScanTo::Height).map_err(|_| "use \"tip\" or a block height".into()),
    }
}

fn parse_positive(text: &str) -> Result<f64, String> {
    text.parse().ok().filter(|n: &f64| n.is_finite() && *n > 0.0).ok_or_else(|| "use a number above 0".into())
}

impl Config {
    pub fn backups(&self) -> PathBuf {
        self.backups.clone().unwrap_or_else(|| self.data.join("backups"))
    }
}
