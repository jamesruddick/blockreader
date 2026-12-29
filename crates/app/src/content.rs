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

/// Separate messages go on lines of their own. Text split mid-sentence is joined as it was.
pub fn separator(method: Method) -> &'static [u8] {
    if matches!(method, Method::Thread | Method::Series) { b"\n" } else { b"" }
}

/// Joins pieces in order. Missing ones are left out.
pub fn join_pieces(app: &App, method: Method, pieces: &[Piece]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for piece in pieces {
        let (Some(tx), Some(source)) = (piece.tx, &piece.source) else { continue };
        let bytes = piece_bytes(&app.tx(tx)?, source, piece.start, piece.len)?;
        if !out.is_empty() {
            out.extend(separator(method));
        }
        out.extend(bytes);
        if out.len() > detect::MAX_CONTENT {
            return None;
        }
    }
    Some(out)
}

impl App {
    /// The bytes of a finding, decoded if they were stored compressed or encoded.
    pub fn finding_content(&self, row: &Row) -> Option<Vec<u8>> {
        let raw = piece_bytes(&self.tx(row.id)?, &row.source, row.start, row.len)?;
        decode::content(&raw, row.encoding)
    }

    pub fn join_content(&self, item: &JoinDraft) -> Option<Vec<u8>> {
        let data = join_pieces(self, item.method, &item.pieces)?;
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
