//! Rules for putting split content back together.

use bitcoin::hashes::{Hash, sha256};
use bitcoin::{Transaction, Txid};

use crate::decode::{self, YENC_START};
use crate::file::{self, Check, FileType, Header};
use crate::finding::Encoding;
use crate::source::{Field, Group, Source, Stream, stream};

/// What joined bytes amount to so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Whole. `proven` when a checksum or the file's structure confirms it. `start` and `len` are
    /// in the stored bytes, which `encoding` turns into the content.
    Done {
        start: usize,
        len: usize,
        file: Option<FileType>,
        proven: bool,
        encoding: Encoding,
    },
    More,
    Broken,
}

/// Checks data that should start with a length and checksum, a yEnc file, or a file.
pub fn assess(data: &[u8]) -> Progress {
    if data.starts_with(YENC_START) {
        return match decode::yenc(data) {
            Some(found) if found.complete => {
                let file = FileType::identify(&found.data);
                Progress::Done { start: 0, len: found.len, file, proven: found.proven, encoding: Encoding::Yenc }
            }
            Some(_) => Progress::More,
            None => Progress::Broken,
        };
    }
    match file::header(data) {
        Some(Header::Verified { len }) => {
            let body = &data[file::HEADER_LEN..file::HEADER_LEN + len];
            let file = FileType::identify(body);
            return Progress::Done { start: file::HEADER_LEN, len, file, proven: true, encoding: Encoding::Plain };
        }
        Some(Header::Partial { .. }) => return Progress::More,
        None => {}
    }
    let Some(file) = FileType::identify(data) else { return Progress::Broken };
    match file.check(data) {
        Check::Complete { len, proven } => {
            Progress::Done { start: 0, len, file: Some(file), proven, encoding: Encoding::Plain }
        }
        Check::Partial => Progress::More,
        Check::Invalid => Progress::Broken,
    }
}

/// Transaction IDs listed in text, in order.
///
/// Only the longest unbroken list counts, since the text around it may mention other transactions.
pub fn txids(text: &[u8], max: usize) -> Vec<Txid> {
    let mut best: Vec<Txid> = Vec::new();
    let mut current: Vec<Txid> = Vec::new();
    let mut gap_has_words = false;
    for word in text.split(|b| !b.is_ascii_alphanumeric()) {
        let id = (word.len() == 64).then(|| std::str::from_utf8(word).ok()?.parse().ok()).flatten();
        match id {
            Some(id) => {
                if gap_has_words {
                    if current.len() > best.len() {
                        best = std::mem::take(&mut current);
                    }
                    current.clear();
                    gap_has_words = false;
                }
                if current.len() < max {
                    current.push(id);
                }
            }
            None => gap_has_words |= word.iter().any(u8::is_ascii_alphabetic),
        }
    }
    if current.len() > best.len() { current } else { best }
}

/// Reads 32-byte chunks as transaction IDs. `reversed` is the order explorers show.
pub fn binary_txids(data: &[u8], reversed: bool, max: usize) -> Vec<Txid> {
    data.as_chunks::<32>()
        .0
        .iter()
        .take(max)
        .map(|chunk| {
            let mut id = *chunk;
            if reversed {
                id.reverse();
            }
            Txid::from_byte_array(id)
        })
        .collect()
}

pub fn content_hash(data: &[u8]) -> String {
    sha256::Hash::hash(data).to_string()
}

const GROUPS: [Group; 9] = [
    Group::Hashes,
    Group::KeyHashes,
    Group::Pushes,
    Group::Keys,
    Group::KeysTail,
    Group::KeysMiddle,
    Group::ScriptHashes,
    Group::Taproot,
    Group::Returns,
];

/// Every way a transaction could carry the next piece, most likely first.
///
/// Uploaders keep to one method, so the way the previous piece was stored comes first.
pub fn continuations(tx: &Transaction, previous: Source) -> Vec<Source> {
    let mut order = Vec::new();
    match previous {
        Source::Outputs { group, .. } => {
            order.extend([true, false].map(|equal| Source::Outputs { group, equal }));
        }
        Source::Raw(_) | Source::Pushes(_) => order.push(previous),
        other => order.push(other),
    }
    order.extend([true, false].into_iter().flat_map(|equal| GROUPS.map(|group| Source::Outputs { group, equal })));
    order.extend([Source::Inputs, Source::Redeem]);
    let fields = tx
        .input
        .iter()
        .enumerate()
        .flat_map(|(i, input)| (0..input.witness.len()).map(move |n| Field::Witness(i as u32, n as u32)));
    for field in fields.take(16) {
        if field.bytes(tx).is_some_and(|b| b.len() > 100) {
            order.extend([Source::Pushes(field), Source::Raw(field)]);
        }
    }
    let mut seen = Vec::new();
    order.retain(|s| {
        !seen.contains(s) && {
            seen.push(*s);
            true
        }
    });
    order
}

/// The data a transaction was most likely made to carry.
pub fn payload(tx: &Transaction) -> Option<(Source, usize, usize)> {
    let mut largest: Option<(Source, usize, usize)> = None;
    for source in continuations(tx, Source::Outputs { group: Group::Hashes, equal: true }) {
        let Some(Stream { data, .. }) = stream(tx, source) else { continue };
        match assess(&data) {
            Progress::Done { start, len, .. } => return Some((source, start, len)),
            Progress::More => return Some((source, 0, data.len())),
            Progress::Broken => {}
        }
        if largest.is_none_or(|(_, _, len)| data.len() > len) {
            largest = Some((source, 0, data.len()));
        }
    }
    largest
}
