//! Reads the lists in `fixtures`, and the transactions they name.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bitcoin::consensus::deserialize;
use bitcoin::{Block, Network, Transaction, Txid};
use chain::Chain;
use detect::{Finding, scan_tx};

/// One line of a list: where something is, and a last column that differs by list.
pub struct Item {
    /// Not known for every item.
    pub height: Option<u32>,
    pub txid: Txid,
    pub source: String,
    pub start: u32,
    pub len: u32,
    pub last: String,
}

pub fn read_list(name: &str) -> Vec<Item> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let lines = text.lines().filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines.map(|line| parse(line).unwrap_or_else(|| panic!("this line is not complete: {line}"))).collect()
}

fn parse(line: &str) -> Option<Item> {
    let mut parts = line.split('\t');
    Some(Item {
        height: match parts.next()? {
            "-" => None,
            height => Some(height.parse().ok()?),
        },
        txid: parts.next()?.parse().ok()?,
        source: parts.next()?.to_owned(),
        start: parts.next()?.parse().ok()?,
        len: parts.next()?.parse().ok()?,
        last: parts.next()?.to_owned(),
    })
}

/// Scans the listed transactions, reading each block once.
///
/// `folder` is Bitcoin Core's blocks folder, or a folder of raw blocks named `HEIGHT.bin` and raw
/// transactions named `TXID.bin`.
pub fn scan(folder: &Path, items: &[Item]) -> HashMap<Txid, Vec<Finding>> {
    let chain = folder.join("blk00000.dat").exists().then(|| {
        let mut chain = Chain::open(folder, Network::Bitcoin).expect("the blocks folder should be readable");
        chain.refresh().expect("the block files should be readable");
        chain
    });
    let mut wanted: HashMap<Option<u32>, Vec<Txid>> = HashMap::new();
    for item in items {
        wanted.entry(item.height).or_default().push(item.txid);
    }
    let mut found = HashMap::new();
    for (height, txids) in wanted {
        let block: Option<Block> = height.and_then(|height| match &chain {
            Some(chain) => chain.source(height)?.read().ok(),
            None => raw(&folder.join(format!("{height}.bin"))),
        });
        for txid in txids {
            let listed = block.as_ref().and_then(|b| b.txdata.iter().find(|t| t.compute_txid() == txid).cloned());
            if let Some(tx) = listed.or_else(|| raw::<Transaction>(&folder.join(format!("{txid}.bin")))) {
                found.insert(txid, scan_tx(&tx).findings);
            }
        }
    }
    found
}

fn raw<T: bitcoin::consensus::Decodable>(path: &Path) -> Option<T> {
    deserialize(&std::fs::read(path).ok()?).ok()
}

/// Where a listed item is, for messages.
pub fn place(item: &Item) -> String {
    item.height.map_or_else(|| "unknown block".into(), |h| format!("block {h}"))
}

/// The clearest finding that covers most of a listed item.
pub fn matching<'a>(findings: &'a [Finding], item: &Item) -> Option<&'a Finding> {
    let covered = |f: &&Finding| {
        let shared = f.end().min(item.start + item.len).saturating_sub(f.start.max(item.start));
        f.source.to_string() == item.source && shared * 2 >= item.len
    };
    findings.iter().filter(covered).min_by_key(|f| f.level)
}

pub fn folder() -> PathBuf {
    std::env::args().nth(1).map(PathBuf::from).expect("name the blocks folder")
}
