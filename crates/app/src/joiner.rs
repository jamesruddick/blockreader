//! Puts split content back together while blocks are being saved.

use std::time::{Duration, Instant};

use bitcoin::Txid;
use detect::file::FileType;
use detect::finding::{Kind, Level, Reason, View};
use detect::join::{self, Progress, assess, content_hash};
use detect::{Finding, Source, stream, text};
use index::{BlockEntry, Id, Join, JoinDraft, Method, OpenJoin, Piece, Session, SqlError, Status, TxEntry};

use crate::content::{as_bytes, join_pieces, piece_bytes};
use crate::log;
use crate::state::App;

const MAX_PIECES: usize = 1024;
const MAX_LINKED: usize = 64;
const MAX_OPEN_DATA: usize = 8 * 1024 * 1024;
const MAX_BRANCHES: usize = 16;
/// Time allowed for one join, so a false lead cannot hold up the scan.
const MAX_TIME: Duration = Duration::from_secs(20);

type Result<T> = std::result::Result<T, SqlError>;
/// Where a listed transaction is, its source and offset, and its data.
type Fetched = (Id, String, u32, Vec<u8>);

/// A file or message that was split over the outputs of one transaction.
pub fn same_transaction(root: Id, txid: [u8; 32], finding: &Finding, data: &[u8]) -> Option<JoinDraft> {
    let wanted = finding.view == View::Discoveries
        && finding.parts >= 2
        && finding.kind != Kind::Data
        && finding.level == Level::Clear;
    let content = data.get(finding.start as usize..finding.end() as usize).filter(|_| wanted)?;
    let (method, status) = match finding.reason {
        Reason::Checksum => (Method::Checksum, Status::Verified),
        Reason::FileProven => (Method::SameTransaction, Status::Verified),
        _ => (Method::SameTransaction, Status::Likely),
    };
    let source = finding.source.to_string();
    Some(JoinDraft {
        root,
        hash: content_hash(content),
        height: root.height(),
        status,
        method,
        kind: finding.kind,
        mime: finding.mime.clone(),
        start: 0,
        len: finding.len,
        preview: finding.preview.clone(),
        pieces: vec![Piece { tx: Some(root), txid, source: Some(source), start: finding.start, len: finding.len }],
    })
}

/// Fills in what joined bytes turned out to be.
fn draft(
    root: Id,
    method: Method,
    status: Status,
    pieces: Vec<Piece>,
    data: &[u8],
    range: (usize, usize),
) -> JoinDraft {
    let content = &data[range.0..range.0 + range.1];
    let file = FileType::identify(content);
    let readable = file.is_none() && std::str::from_utf8(content).is_ok();
    // What is there so far can equal one of its own pieces, so an unfinished item is told apart by
    // the transactions it needs.
    let hash = match status {
        Status::Incomplete => {
            let ids: Vec<u8> = pieces.iter().flat_map(|p| p.txid).collect();
            content_hash(&[content, &ids].concat())
        }
        _ => content_hash(content),
    };
    JoinDraft {
        root,
        hash,
        height: pieces.iter().filter_map(|p| p.tx).map(Id::height).max().unwrap_or(root.height()),
        status,
        method,
        kind: file.map_or(if readable { Kind::Text } else { Kind::Data }, FileType::kind),
        mime: file.map(|f| f.mime().to_owned()),
        start: range.0 as u32,
        len: range.1 as u32,
        preview: if readable { text::preview(content, detect::PREVIEW_CHARS) } else { String::new() },
        pieces,
    }
}

pub struct Joiner<'a> {
    pub app: &'a App,
    pub session: &'a Session<'a>,
}

impl Joiner<'_> {
    pub fn block(&self, block: &BlockEntry, same: &[JoinDraft]) -> Result<()> {
        for item in same {
            self.session.put_join(None, item)?;
        }
        for entry in &block.txs {
            self.transaction(Id::new(block.height, entry.index, 0), entry)?;
        }
        Ok(())
    }

    fn transaction(&self, id: Id, entry: &TxEntry) -> Result<()> {
        if let Some(candidate) = &entry.candidate {
            for waiting in self.session.waiting_for(&entry.txid)? {
                self.refresh_list(waiting)?;
            }
            for tail in &entry.spends {
                for open in self.session.open_at(tail)? {
                    self.extend(&open, id, entry.txid)?;
                }
            }
            for &(source, start, len) in &candidate.open {
                self.start(id, entry.txid, source, start, len)?;
            }
            let list: Vec<[u8; 32]> = candidate.list.iter().map(as_bytes).collect();
            if !list.is_empty() {
                self.list(id, &list, true)?;
            } else if !candidate.chunks.is_empty() {
                self.binary_list(id, &candidate.chunks)?;
            }
        }
        let clear = |f: &Finding| f.view == View::Discoveries && f.kind == Kind::Text && f.level == Level::Clear;
        if entry.findings.iter().any(clear) {
            self.link_text(id, entry)?;
        }
        Ok(())
    }

    /// Remembers a file whose end is missing, and shows it as incomplete.
    fn start(&self, id: Id, txid: [u8; 32], source: Source, start: u32, len: u32) -> Result<()> {
        let Some(tx) = self.app.tx(id) else { return Ok(()) };
        let name = source.to_string();
        let Some(data) = piece_bytes(&tx, &name, start, len).filter(|d| d.len() <= MAX_OPEN_DATA) else {
            return Ok(());
        };
        let piece = Piece { tx: Some(id), txid, source: Some(name), start, len };
        self.keep_open(OpenJoin { root: id, tail: txid, height: id.height(), pieces: vec![piece], data })
    }

    fn keep_open(&self, open: OpenJoin) -> Result<()> {
        if self.session.open_count(open.root)? < MAX_BRANCHES {
            self.session.put_open(&open)?;
        }
        self.show_open(open.root)
    }

    /// Shows the furthest version of an unfinished file.
    fn show_open(&self, root: Id) -> Result<()> {
        let shown = self.session.join_from(root, Method::Spending)?;
        let Some(open) = self.session.longest_open(root)? else { return Ok(()) };
        let skip = if detect::file::header(&open.data).is_some() { detect::file::HEADER_LEN } else { 0 };
        let range = (skip, open.data.len() - skip);
        self.replace(shown, &draft(root, Method::Spending, Status::Incomplete, open.pieces, &open.data, range))
    }

    /// Saves a new version of a joined item, taking its notes along.
    fn replace(&self, old: Option<Join>, new: &JoinDraft) -> Result<()> {
        if let Some(old) = old.as_ref().filter(|o| o.item.hash != new.hash)
            && let Err(e) = self.app.notes.move_join(&old.item.hash, &new.hash)
        {
            log!("Notes on a joined item could not follow it: {e}");
        }
        self.session.put_join(old.map(|o| o.id), new)
    }

    /// Tries a spending transaction as the next piece of an unfinished file.
    fn extend(&self, open: &OpenJoin, id: Id, txid: [u8; 32]) -> Result<()> {
        if open.pieces.len() >= MAX_PIECES {
            return Ok(());
        }
        let Some(tx) = self.app.tx(id) else { return Ok(()) };
        let Some(previous) = open.pieces.last().and_then(|p| p.source.as_ref()?.parse::<Source>().ok()) else {
            return Ok(());
        };
        let started = Instant::now();
        let mut longer: Vec<OpenJoin> = Vec::new();
        for source in join::continuations(&tx, previous) {
            let Some(chunk) = stream(&tx, source).map(|s| s.data) else { continue };
            if open.data.len() + chunk.len() > MAX_OPEN_DATA || started.elapsed() > MAX_TIME {
                continue;
            }
            let data = [open.data.as_slice(), &chunk].concat();
            let with = |len: usize| {
                let piece = Piece { tx: Some(id), txid, source: Some(source.to_string()), start: 0, len: len as u32 };
                [open.pieces.as_slice(), &[piece]].concat()
            };
            match assess(&data) {
                Progress::Done { start, len, proven, .. } if start + len > open.data.len() => {
                    let pieces = with(start + len - open.data.len());
                    let status = if proven { Status::Verified } else { Status::Likely };
                    let item = draft(open.root, Method::Spending, status, pieces, &data, (start, len));
                    let shown = self.session.join_from(open.root, Method::Spending)?;
                    self.replace(shown, &item)?;
                    return self.session.close_open(open.root, id.height());
                }
                Progress::More if self.is_next(open, previous, source, &longer, &data) => {
                    longer.push(OpenJoin {
                        root: open.root,
                        tail: txid,
                        height: id.height(),
                        pieces: with(chunk.len()),
                        data,
                    });
                }
                _ => {}
            }
        }
        longer.into_iter().try_for_each(|open| self.keep_open(open))
    }

    /// Whether an unproven middle piece is worth following.
    ///
    /// Middle pieces look random, so only the storage method used so far is followed. It is read
    /// both with and without change at first, since either may be right.
    fn is_next(&self, open: &OpenJoin, previous: Source, source: Source, others: &[OpenJoin], data: &[u8]) -> bool {
        let same_group = match (previous, source) {
            (Source::Outputs { group: a, .. }, Source::Outputs { group: b, .. }) => a == b,
            _ => previous == source,
        };
        let allowed = if open.pieces.len() == 1 { same_group } else { previous == source };
        (allowed || others.is_empty() && !same_group && open.pieces.len() == 1)
            && others.len() < 2
            && others.iter().all(|o| o.data != data)
    }

    /// Fetches and joins the transactions in a list, in the listed order.
    fn list(&self, root: Id, txids: &[[u8; 32]], written_out: bool) -> Result<()> {
        if let Some(item) = self.assemble(root, &txids[..txids.len().min(MAX_PIECES)])? {
            let found = item.pieces.iter().filter(|p| p.tx.is_some()).count();
            // Text often mentions a few unrelated transactions.
            if found >= 2 || (written_out && (found == 1 || txids.len() >= 3)) {
                self.session.put_join(None, &item)?;
            }
        }
        Ok(())
    }

    fn assemble(&self, root: Id, txids: &[[u8; 32]]) -> Result<Option<JoinDraft>> {
        let started = Instant::now();
        let mut data = Vec::new();
        let mut pieces = Vec::new();
        for txid in txids {
            let mut piece = Piece { tx: None, txid: *txid, source: None, start: 0, len: 0 };
            if started.elapsed() < MAX_TIME
                && let Some((id, source, start, bytes)) = self.fetch(txid)?
                && data.len() + bytes.len() <= detect::MAX_CONTENT
            {
                piece = Piece { tx: Some(id), source: Some(source), start, len: bytes.len() as u32, ..piece };
                data.extend(bytes);
            }
            pieces.push(piece);
        }
        Ok(Some(self.judge_list(root, pieces, &data)))
    }

    fn judge_list(&self, root: Id, pieces: Vec<Piece>, data: &[u8]) -> JoinDraft {
        let complete = pieces.iter().all(|p| p.tx.is_some());
        let (range, status) = match assess(data) {
            _ if !complete => ((0, data.len()), Status::Incomplete),
            Progress::Done { start, len, proven: true, .. } => ((start, len), Status::Verified),
            Progress::Done { start, len, .. } => ((start, len), Status::Likely),
            _ => ((0, data.len()), Status::Likely),
        };
        draft(root, Method::List, status, pieces, data, range)
    }

    fn fetch(&self, txid: &[u8; 32]) -> Result<Option<Fetched>> {
        for id in self.session.candidates(txid)? {
            let Some(tx) = self.app.tx(id).filter(|tx| as_bytes(&tx.compute_txid()) == *txid) else { continue };
            let Some((source, start, len)) = join::payload(&tx) else { continue };
            let Some(data) = stream(&tx, source).map(|s| s.data) else { continue };
            return Ok(Some((id, source.to_string(), start as u32, data[start..start + len].to_vec())));
        }
        Ok(None)
    }

    fn binary_list(&self, root: Id, chunks: &[u8]) -> Result<()> {
        for reversed in [false, true] {
            let ids: Vec<Txid> = join::binary_txids(chunks, reversed, MAX_PIECES);
            let ids: Vec<[u8; 32]> = ids.iter().map(as_bytes).collect();
            // Both of the first two have to be known before this is taken for a list.
            if ids.len() >= 2 && self.fetch(&ids[0])?.is_some() && self.fetch(&ids[1])?.is_some() {
                return self.list(root, &ids, false);
            }
        }
        Ok(())
    }

    /// Tries a list again after one of its missing transactions turned up.
    pub fn refresh_list(&self, join: Join) -> Result<()> {
        let txids: Vec<[u8; 32]> = join.item.pieces.iter().map(|p| p.txid).collect();
        match self.assemble(join.item.root, &txids)? {
            Some(item) => self.replace(Some(join), &item),
            None => Ok(()),
        }
    }

    /// Joins readable text from transactions that spend from one another.
    fn link_text(&self, id: Id, entry: &TxEntry) -> Result<()> {
        let after = Id(id.0 + Id::MAX_N as i64 + 1);
        let Some((_, piece)) = self.session.clear_text(&entry.txid, after)? else { return Ok(()) };
        for spent in &entry.spends {
            let Some((_, previous)) = self.session.clear_text(spent, id)? else { continue };
            let through = match previous.tx {
                Some(tx) => self.session.text_through(tx)?,
                None => None,
            };
            let chain = through
                .filter(|j| j.item.pieces.len() < MAX_LINKED && j.item.pieces.last().and_then(|p| p.tx) == previous.tx);
            let mut pieces = chain.as_ref().map_or_else(|| vec![previous], |j| j.item.pieces.clone());
            pieces.push(piece);
            return self.save_text(chain, pieces);
        }
        Ok(())
    }

    fn save_text(&self, old: Option<Join>, pieces: Vec<Piece>) -> Result<()> {
        let Some(root) = pieces.first().and_then(|p| p.tx) else { return Ok(()) };
        let Some(data) = join_pieces(self.app, Method::LinkedText, &pieces) else { return Ok(()) };
        let range = (0, data.len());
        self.replace(old, &draft(root, Method::LinkedText, Status::Likely, pieces, &data, range))
    }

    /// Rebuilds items that lost pieces when the chain was reorganized.
    pub fn repair(&self, damaged: Vec<Join>) -> Result<()> {
        for join in damaged {
            match join.item.method {
                Method::List => self.refresh_list(join)?,
                Method::Spending => {
                    let root = join.item.root;
                    match self.session.longest_open(root)? {
                        Some(_) => self.show_open(root)?,
                        None => self.session.delete_join(join.id)?,
                    }
                }
                Method::LinkedText if join.item.pieces.len() >= 2 => {
                    let pieces = join.item.pieces.clone();
                    self.save_text(Some(join), pieces)?;
                }
                _ => self.session.delete_join(join.id)?,
            }
        }
        Ok(())
    }

    /// Fills in transactions found by a targeted search.
    pub fn fill(&self, mut join: Join, found: &[(Id, [u8; 32])]) -> Result<()> {
        for piece in join.item.pieces.iter_mut().filter(|p| p.tx.is_none()) {
            let Some((id, _)) = found.iter().find(|(_, txid)| *txid == piece.txid) else { continue };
            let Some(tx) = self.app.tx(*id) else { continue };
            let Some((source, start, len)) = join::payload(&tx) else { continue };
            piece.tx = Some(*id);
            (piece.source, piece.start, piece.len) = (Some(source.to_string()), start as u32, len as u32);
        }
        let pieces = join.item.pieces.clone();
        let Some(data) = join_pieces(self.app, Method::List, &pieces) else { return Ok(()) };
        let item = self.judge_list(join.item.root, pieces, &data);
        self.replace(Some(join), &item)
    }
}
