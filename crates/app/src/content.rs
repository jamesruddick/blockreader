//! Reads findings and joined items back out of the block files.

use bitcoin::Transaction;
use detect::{Source, decode, stream};
use index::{Id, JoinDraft, Method, Piece, Row};

use crate::state::App;

pub fn piece_bytes(tx: &Transaction, source: &str, start: u32, len: u32) -> Option<Vec<u8>> {
    let data = stream(tx, source.parse::<Source>().ok()?)?.data;
    let end = (start as usize).checked_add(len as usize)?;
    data.get(start as usize..end).map(<[u8]>::to_vec)
}

/// Whether text in one transaction carries on from the text before it, rather than starting anew.
pub fn continues(before: &[u8], after: &[u8]) -> bool {
    let end = before.trim_ascii_end();
    let start = after.trim_ascii_start();
    let open_end = ["...", "\u{2026}", ",", ";", "-", ":"].iter().any(|m| end.ends_with(m.as_bytes()));
    let open_start = start.starts_with(b"...") || start.starts_with("\u{2026}".as_bytes());
    let mid_sentence = before.last().is_some_and(|b| b.is_ascii_alphanumeric() || *b == b' ')
        && after.first().is_some_and(u8::is_ascii_lowercase);
    open_end || open_start || mid_sentence
}

/// Joins pieces in order. Missing ones are left out. In a thread or series, a message that starts
/// anew goes on a line of its own, while text split mid-sentence is joined as it was.
pub fn join_pieces(tx_at: impl Fn(Id) -> Option<Transaction>, method: Method, pieces: &[Piece]) -> Option<Vec<u8>> {
    let lines = matches!(method, Method::Thread | Method::Series);
    let mut out = Vec::new();
    let mut last: Vec<u8> = Vec::new();
    for piece in pieces {
        let (Some(tx), Some(source)) = (piece.tx, &piece.source) else { continue };
        let bytes = piece_bytes(&tx_at(tx)?, source, piece.start, piece.len)?;
        if lines && !out.is_empty() && !continues(&last, &bytes) {
            out.push(b'\n');
        }
        out.extend_from_slice(&bytes);
        if out.len() > detect::MAX_CONTENT {
            return None;
        }
        last = bytes;
    }
    Some(out)
}

/// The bytes of a finding in its transaction, decoded if they were stored compressed or encoded.
pub fn content_in(tx: &Transaction, row: &Row) -> Option<Vec<u8>> {
    decode::content(&piece_bytes(tx, &row.source, row.start, row.len)?, row.encoding)
}

impl App {
    pub fn finding_content(&self, row: &Row) -> Option<Vec<u8>> {
        content_in(&self.tx(row.id)?, row)
    }

    pub fn join_content(&self, item: &JoinDraft) -> Option<Vec<u8>> {
        let data = join_pieces(|id| self.tx(id), item.method, &item.pieces)?;
        let end = (item.start as usize + item.len as usize).min(data.len());
        decode::content(data.get(item.start as usize..end)?, item.encoding)
    }

    /// Finds a transaction by ID among those noted during the scan.
    pub fn locate(&self, txid: &[u8; 32]) -> Option<Id> {
        let places = self.db.places_of(txid).ok()?;
        places.into_iter().find(|id| self.tx(*id).is_some_and(|tx| as_bytes(&tx.compute_txid()) == *txid))
    }
}

pub fn as_bytes(txid: &bitcoin::Txid) -> [u8; 32] {
    *<bitcoin::Txid as AsRef<[u8; 32]>>::as_ref(txid)
}

#[cfg(test)]
mod tests {
    use super::continues;

    #[test]
    fn text_that_carries_on_is_told_from_new_messages() {
        assert!(continues(b"I believe that Thy Divine Son became man, ...", b"...and died for our sins"));
        assert!(continues(b"The quick brown fo", b"x jumps over"));
        assert!(continues(b"The quick brown ", b"fox jumps over"));
        assert!(!continues(b"Happy birthday!", b"Happy new year!"));
        assert!(!continues(b"Credit my account", b"Credit me Walahor"));
    }
}
