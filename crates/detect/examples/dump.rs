//! Prints what the detector finds in raw block or transaction files: `cargo run --example dump -- FILE...`

use bitcoin::consensus::deserialize;
use bitcoin::{Block, Transaction};
use detect::scan_tx;

fn main() {
    for path in std::env::args().skip(1) {
        let raw = std::fs::read(&path).expect("the file should be readable");
        let txs = match deserialize::<Block>(&raw) {
            Ok(block) => block.txdata,
            Err(_) => vec![deserialize::<Transaction>(&raw).expect("the file should hold a block or a transaction")],
        };
        let name = std::path::Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        for (n, tx) in txs.iter().enumerate() {
            for f in scan_tx(tx).findings {
                println!(
                    "{name}\t{n}\t{}\t{}\t{}\t{}\t{}+{}\t{}\t{}\t{:?}",
                    tx.compute_txid(),
                    f.view.as_str(),
                    f.level.as_str(),
                    f.kind.as_str(),
                    f.source,
                    f.start,
                    f.len,
                    f.reason.describe(f.count),
                    f.preview.chars().take(110).collect::<String>()
                );
            }
        }
    }
}
