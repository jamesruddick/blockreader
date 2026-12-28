//! Compares the current levels with the labels in `fixtures/labels.tsv`.
//!
//! `cargo run --release -p detect --example check_labels -- /path/to/Bitcoin/blocks`

mod shared;

use std::process::ExitCode;

use detect::{Level, View};

fn main() -> ExitCode {
    let items = shared::read_list("labels.tsv");
    if items.is_empty() {
        println!("There are no labels in fixtures/labels.tsv yet");
        return ExitCode::FAILURE;
    }
    let found = shared::scan(&shared::folder(), &items);
    let mut absent = 0;
    let mut good = true;
    for view in View::ALL {
        let (mut real, mut wrong, mut hidden) = (0, 0, 0);
        for item in &items {
            let Some(findings) = found.get(&item.txid) else {
                absent += usize::from(*view == View::Discoveries);
                continue;
            };
            let Some(finding) = shared::matching(findings, item).filter(|f| f.view == *view) else { continue };
            match (finding.level, item.last.as_str()) {
                (Level::Clear, "real") => real += 1,
                (Level::Clear, _) => {
                    wrong += 1;
                    println!("Clear, but labeled {}: {}, {}", item.last, shared::place(item), item.txid);
                }
                (_, "real") => hidden += 1,
                _ => {}
            }
        }
        let share = 100.0 * f64::from(real) / f64::from((real + wrong).max(1));
        println!(
            "{}: {real} of {} marked Clear are real ({share:.1}%), {hidden} real ones are at a lower level",
            view.as_str(),
            real + wrong
        );
        good &= share >= 95.0 || real + wrong == 0;
    }
    println!("{} labels, {absent} in blocks that are not in this folder", items.len());
    if good { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
