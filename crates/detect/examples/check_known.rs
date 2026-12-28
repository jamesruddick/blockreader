//! Checks that every well-known message in `fixtures/known.tsv` is found.
//!
//! `cargo run --release -p detect --example check_known -- /path/to/Bitcoin/blocks`

mod shared;

use std::process::ExitCode;

use detect::Level;

fn main() -> ExitCode {
    let items = shared::read_list("known.tsv");
    let found = shared::scan(&shared::folder(), &items);
    let (mut clear, mut possible, mut missed) = (0, 0, 0);
    for item in &items {
        let level = found.get(&item.txid).and_then(|f| shared::matching(f, item)).map(|f| f.level);
        match level {
            Some(Level::Clear) => clear += 1,
            Some(Level::Possible) => possible += 1,
            _ => {
                missed += 1;
                let why = if found.contains_key(&item.txid) { "not found" } else { "transaction not read" };
                println!("{why}: {}, {}, {}", shared::place(item), item.txid, item.last);
            }
        }
    }
    println!("{} listed: {clear} clear, {possible} possible, {missed} missed", items.len());
    if missed == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
