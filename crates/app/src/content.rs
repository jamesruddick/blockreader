//! Reads findings and joined items back out of the block files.

use bitcoin::Transaction;
use detect::join::decompress;
use detect::{Encoding, Source, stream};
use index::{Id, JoinDraft, Method, Piece, Row};

use crate::state::App;

pub fn piece_bytes(tx: &Transaction, source: &str, start: u32, len: u32) -> Option<Vec<u8>> {
    let data = stream(tx, source.parse::<Source>().ok()?)?.data;
    let end = (start as usize).checked_add(len as usize)?;
    data.get(start as usize..end).map(<[u8]>::to_vec)
}

pub fn separator(method: Method) -> &'static [u8] {
    if method == Method::LinkedText { b"\n" } else { b"" }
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
    /// The bytes of a finding, decompressed if they were stored compressed.
    pub fn finding_content(&self, row: &Row) -> Option<Vec<u8>> {
        let raw = piece_bytes(&self.tx(row.id)?, &row.source, row.start, row.len)?;
        match row.encoding {
            Encoding::Plain => Some(raw),
            encoding => decompress(&raw, encoding),
        }
    }

    pub fn join_content(&self, item: &JoinDraft) -> Option<Vec<u8>> {
        let data = join_pieces(self, item.method, &item.pieces)?;
        let end = (item.start as usize + item.len as usize).min(data.len());
        data.get(item.start as usize..end).map(<[u8]>::to_vec)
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
