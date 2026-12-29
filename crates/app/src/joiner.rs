//! Puts split content back together while blocks are being saved.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bitcoin::{Block, Transaction, Txid};
use detect::file::FileType;
use detect::finding::{Encoding, Kind, Level, Reason, View};
use detect::join::{self, Progress, assess, content_hash};
use detect::{Finding, Source, decode, stream, text};
use index::{BlockEntry, Id, Join, JoinDraft, Method, OpenJoin, Piece, Session, SqlError, Status, TxEntry};

use crate::content::{as_bytes, continues, join_pieces, piece_bytes};
use crate::log;
use crate::state::App;

const MAX_PIECES: usize = 1024;
const MAX_LINKED: usize = 64;
/// Most messages kept in one pool's series, and how far back the last one may be.
const MAX_SERIES: usize = 256;
const SERIES_BLOCKS: u32 = 2016;
const MAX_OPEN_DATA: usize = 8 * 1024 * 1024;
const MAX_BRANCHES: usize = 16;
/// Time allowed for one join, so a false lead cannot hold up the scan.
const MAX_TIME: Duration = Duration::from_secs(20);
/// Shortest text in one input that is joined with the others, so a stray word is left alone.
const MIN_INPUT_TEXT: usize = 64;
/// Ways an unfinished file can be shown while it waits for its next piece.
const OPEN_METHODS: [Method; 2] = [Method::Spending, Method::Siblings];
const TEXT_METHODS: [Method; 2] = [Method::LinkedText, Method::Thread];

type Result<T> = std::result::Result<T, SqlError>;
/// Where a listed transaction is, its source and offset, and its data.
type Fetched = (Id, String, u32, Vec<u8>);

/// A file or message that was split over the outputs of one transaction.
pub fn same_transaction(root: Id, txid: [u8; 32], finding: &Finding, data: &[u8]) -> Option<JoinDraft> {
    let wanted = finding.view == View::Discoveries
        && finding.parts >= 2
        && finding.kind != Kind::Data
        && finding.level == Level::Clear;
    let stored = data.get(finding.start as usize..finding.end() as usize).filter(|_| wanted)?;
    let content = decode::content(stored, finding.encoding)?;
    let (method, status) = match finding.reason {
        Reason::Checksum => (Method::Checksum, Status::Verified),
        Reason::FileProven => (Method::SameTransaction, Status::Verified),
        _ => (Method::SameTransaction, Status::Likely),
    };
    let source = finding.source.to_string();
    Some(JoinDraft {
        root,
        hash: content_hash(&content),
        height: root.height(),
        status,
        method,
        kind: finding.kind,
        mime: finding.mime.clone(),
        start: 0,
        len: finding.len,
        encoding: finding.encoding,
        preview: finding.preview.clone(),
        pieces: vec![Piece { tx: Some(root), txid, source: Some(source), start: finding.start, len: finding.len }],
    })
}

/// Text spread over a transaction's inputs, with signatures in between, read as one document.
pub fn input_text(root: Id, txid: [u8; 32], findings: &[Finding], data: &[u8]) -> Option<JoinDraft> {
    let piece = |f: &&Finding| {
        f.source == Source::Inputs
            && f.view == View::Discoveries
            && f.kind == Kind::Text
            && f.level == Level::Clear
            && f.len as usize >= MIN_INPUT_TEXT
    };
    let mut parts: Vec<&Finding> = findings.iter().filter(piece).collect();
    if parts.len() < 2 {
        return None;
    }
    parts.sort_by_key(|f| f.start);
    let mut joined = Vec::new();
    let mut pieces = Vec::new();
    for f in parts {
        joined.extend_from_slice(data.get(f.start as usize..f.end() as usize)?);
        let source = Some(f.source.to_string());
        pieces.push(Piece { tx: Some(root), txid, source, start: f.start, len: f.len });
    }
    let range = Range::plain(0, joined.len());
    Some(draft(root, Method::SameTransaction, Status::Likely, pieces, &joined, range))
}

/// Where the content is in the joined bytes, and how it is stored there.
#[derive(Clone, Copy)]
struct Range {
    start: usize,
    len: usize,
    encoding: Encoding,
}

impl Range {
    fn plain(start: usize, len: usize) -> Self {
        Self { start, len, encoding: Encoding::Plain }
    }
}

/// Fills in what joined bytes turned out to be.
fn draft(root: Id, method: Method, status: Status, pieces: Vec<Piece>, data: &[u8], range: Range) -> JoinDraft {
    let stored = &data[range.start..range.start + range.len];
    let content = decode::content(stored, range.encoding).unwrap_or_default();
    let file = FileType::identify(&content);
    let readable = file.is_none() && std::str::from_utf8(&content).is_ok();
    // What is there so far can equal one of its own pieces, so an unfinished item is told apart by
    // the transactions it needs.
    let hash = match status {
        Status::Incomplete => {
            let ids: Vec<u8> = pieces.iter().flat_map(|p| p.txid).collect();
            content_hash(&[content.as_slice(), &ids].concat())
        }
        _ => content_hash(&content),
    };
    JoinDraft {
        root,
        hash,
        height: pieces.iter().filter_map(|p| p.tx).map(Id::height).max().unwrap_or(root.height()),
        status,
        method,
        kind: file.map_or(if readable { Kind::Text } else { Kind::Data }, FileType::kind),
        mime: file.map(|f| f.mime().to_owned()),
        start: range.start as u32,
        len: range.len as u32,
        encoding: range.encoding,
        preview: if readable { text::preview(&content, detect::PREVIEW_CHARS) } else { String::new() },
        pieces,
    }
}

/// The pool tag in a coinbase, which names who mined the block.
fn pool_tag(entry: &TxEntry) -> Option<i64> {
    entry.findings.iter().find(|f| f.reason == Reason::PoolTag).and_then(|f| f.text_key)
}

pub struct Joiner<'a> {
    pub app: &'a App,
    pub session: &'a Session<'a>,
    /// Blocks just scanned, so their transactions need not be read from disk again.
    pub recent: &'a HashMap<u32, Arc<Block>>,
}

impl Joiner<'_> {
    fn tx(&self, id: Id) -> Option<Transaction> {
        match self.recent.get(&id.height()) {
            Some(block) => block.txdata.get(id.tx() as usize).cloned(),
            None => self.app.tx(id),
        }
    }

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
                    self.extend(&open, id, entry.txid, Method::Spending)?;
                }
            }
            let siblings = self.session.siblings(&entry.spends, id)?;
            for open in self.session.open_beside(&siblings)? {
                self.extend(&open, id, entry.txid, Method::Siblings)?;
            }
            for &(source, start, len) in &candidate.open {
                self.start(id, entry.txid, source, start, len, &siblings)?;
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
            match pool_tag(entry) {
                Some(tag) if id.tx() == 0 => self.series(id, tag)?,
                _ => self.link_text(id, entry)?,
            }
        }
        Ok(())
    }

    /// Remembers a file whose end is missing, and shows it as incomplete. Transactions sent beside
    /// it may already hold the rest.
    fn start(&self, id: Id, txid: [u8; 32], source: Source, start: u32, len: u32, siblings: &[Id]) -> Result<()> {
        let Some(tx) = self.tx(id) else { return Ok(()) };
        let name = source.to_string();
        let Some(data) = piece_bytes(&tx, &name, start, len).filter(|d| d.len() <= MAX_OPEN_DATA) else {
            return Ok(());
        };
        let piece = Piece { tx: Some(id), txid, source: Some(name), start, len };
        let open = OpenJoin { root: id, tail: txid, height: id.height(), pieces: vec![piece], data };
        self.keep_open(open.clone())?;
        for &sibling in siblings {
            let Some(other) = self.tx(sibling) else { continue };
            self.extend(&open, sibling, as_bytes(&other.compute_txid()), Method::Siblings)?;
        }
        Ok(())
    }

    fn keep_open(&self, open: OpenJoin) -> Result<()> {
        if self.session.open_count(open.root)? < MAX_BRANCHES {
            self.session.put_open(&open)?;
        }
        self.show_open(open.root)
    }

    /// Shows the furthest version of an unfinished file, unless it has been finished.
    fn show_open(&self, root: Id) -> Result<()> {
        let shown = self.session.join_from(root, &OPEN_METHODS)?;
        if shown.as_ref().is_some_and(|j| j.item.status != Status::Incomplete) {
            return Ok(());
        }
        let Some(open) = self.session.longest_open(root)? else { return Ok(()) };
        let skip = if detect::file::header(&open.data).is_some() { detect::file::HEADER_LEN } else { 0 };
        let mut range = Range::plain(skip, open.data.len() - skip);
        if open.data.starts_with(decode::YENC_START) {
            range.encoding = Encoding::Yenc;
        }
        let method = if open.pieces.iter().any(|p| p.tx.is_some_and(|t| t < root)) {
            Method::Siblings
        } else {
            Method::Spending
        };
        self.replace(shown, &draft(root, method, Status::Incomplete, open.pieces, &open.data, range))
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

    /// Tries a transaction that spends from the last piece, or one sent beside it, as the next piece
    /// of an unfinished file.
    fn extend(&self, open: &OpenJoin, id: Id, txid: [u8; 32], method: Method) -> Result<()> {
        if open.pieces.len() >= MAX_PIECES || open.pieces.iter().any(|p| p.txid == txid) {
            return Ok(());
        }
        let Some(tx) = self.tx(id) else { return Ok(()) };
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
                Progress::Done { start, len, proven, encoding, .. } if start + len > open.data.len() => {
                    let pieces = with(start + len - open.data.len());
                    let status = if proven { Status::Verified } else { Status::Likely };
                    let item = draft(open.root, method, status, pieces, &data, Range { start, len, encoding });
                    let shown = self.session.join_from(open.root, &OPEN_METHODS)?;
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
        let whole = Range::plain(0, data.len());
        let (range, status) = match assess(data) {
            _ if !complete => (whole, Status::Incomplete),
            Progress::Done { start, len, proven: true, encoding, .. } => {
                (Range { start, len, encoding }, Status::Verified)
            }
            Progress::Done { start, len, encoding, .. } => (Range { start, len, encoding }, Status::Likely),
            _ => (whole, Status::Likely),
        };
        draft(root, Method::List, status, pieces, data, range)
    }

    fn fetch(&self, txid: &[u8; 32]) -> Result<Option<Fetched>> {
        for id in self.session.candidates(txid)? {
            let Some(tx) = self.tx(id).filter(|tx| as_bytes(&tx.compute_txid()) == *txid) else { continue };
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

    /// The bytes of a piece of text, to compare it with its neighbors.
    fn text_of(&self, piece: &Piece) -> Option<Vec<u8>> {
        piece_bytes(&self.tx(piece.tx?)?, piece.source.as_deref()?, piece.start, piece.len)
    }

    /// Adds a piece to a chain of text unless it only repeats the last one.
    fn grow(
        &self,
        chain: Option<Join>,
        previous: Piece,
        piece: Piece,
        max: usize,
    ) -> Option<(Option<Join>, Vec<Piece>)> {
        let chain =
            chain.filter(|j| j.item.pieces.len() < max && j.item.pieces.last().and_then(|p| p.tx) == previous.tx);
        let mut pieces = chain.as_ref().map_or_else(|| vec![previous], |j| j.item.pieces.clone());
        let last = pieces.last().and_then(|p| self.text_of(p));
        if last.is_some_and(|last| Some(last.trim_ascii()) == self.text_of(&piece).as_deref().map(<[u8]>::trim_ascii)) {
            return None;
        }
        pieces.push(piece);
        Some((chain, pieces))
    }

    /// Joins readable text from transactions that spend from one another.
    fn link_text(&self, id: Id, entry: &TxEntry) -> Result<()> {
        let after = Id(id.0 + Id::MAX_N as i64 + 1);
        let Some((_, piece)) = self.session.clear_text(&entry.txid, after)? else { return Ok(()) };
        for spent in &entry.spends {
            let Some((_, previous)) = self.session.clear_text(spent, id)? else { continue };
            let through = match previous.tx {
                Some(tx) => self.session.join_through(tx, &TEXT_METHODS)?,
                None => None,
            };
            return match self.grow(through, previous, piece, MAX_LINKED) {
                Some((chain, pieces)) => self.save_text(chain, pieces),
                None => Ok(()),
            };
        }
        Ok(())
    }

    /// Follows one mining pool's coinbase messages from block to block.
    fn series(&self, id: Id, tag: i64) -> Result<()> {
        let Some(piece) = self.session.clear_text_in(id)? else { return Ok(()) };
        let after = Id::first_in(id.height().saturating_sub(SERIES_BLOCKS));
        let previous = match self.session.last_in_series(tag, after, id)? {
            Some(prev) => self.session.clear_text_in(prev)?.map(|piece| (prev, piece)),
            None => None,
        };
        let Some((prev, previous)) = previous else { return self.session.put_series(tag, id) };
        let through = self.session.join_through(prev, &[Method::Series])?;
        // A message mined again is left out, so the series carries on from its first copy.
        let Some((chain, pieces)) = self.grow(through, previous, piece, MAX_SERIES) else { return Ok(()) };
        self.session.put_series(tag, id)?;
        self.save_series(chain, pieces)
    }

    fn save_series(&self, old: Option<Join>, pieces: Vec<Piece>) -> Result<()> {
        let Some(root) = pieces.first().and_then(|p| p.tx) else { return Ok(()) };
        let Some(data) = join_pieces(|id| self.tx(id), Method::Series, &pieces) else { return Ok(()) };
        self.replace(old, &draft(root, Method::Series, Status::Likely, pieces, &data, Range::plain(0, data.len())))
    }

    /// Saves linked text as one message when each piece carries on from the last, or as a thread.
    fn save_text(&self, old: Option<Join>, pieces: Vec<Piece>) -> Result<()> {
        let Some(root) = pieces.first().and_then(|p| p.tx) else { return Ok(()) };
        let texts: Option<Vec<Vec<u8>>> = pieces.iter().map(|p| self.text_of(p)).collect();
        let Some(texts) = texts else { return Ok(()) };
        let split = texts.windows(2).all(|w| continues(&w[0], &w[1]));
        let method = if split { Method::LinkedText } else { Method::Thread };
        let Some(data) = join_pieces(|id| self.tx(id), method, &pieces) else { return Ok(()) };
        self.replace(old, &draft(root, method, Status::Likely, pieces, &data, Range::plain(0, data.len())))
    }

    /// Rebuilds items that lost pieces when the chain was reorganized.
    pub fn repair(&self, damaged: Vec<Join>) -> Result<()> {
        for join in damaged {
            match join.item.method {
                Method::List => self.refresh_list(join)?,
                Method::Spending | Method::Siblings => {
                    let root = join.item.root;
                    match self.session.longest_open(root)? {
                        Some(_) => {
                            self.session.delete_join(join.id)?;
                            self.show_open(root)?;
                        }
                        None => self.session.delete_join(join.id)?,
                    }
                }
                Method::LinkedText | Method::Thread if join.item.pieces.len() >= 2 => {
                    let pieces = join.item.pieces.clone();
                    self.save_text(Some(join), pieces)?;
                }
                Method::Series if join.item.pieces.len() >= 2 => {
                    let pieces = join.item.pieces.clone();
                    self.save_series(Some(join), pieces)?;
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
            let Some(tx) = self.tx(*id) else { continue };
            let Some((source, start, len)) = join::payload(&tx) else { continue };
            piece.tx = Some(*id);
            (piece.source, piece.start, piece.len) = (Some(source.to_string()), start as u32, len as u32);
        }
        let pieces = join.item.pieces.clone();
        let Some(data) = join_pieces(|id| self.tx(id), Method::List, &pieces) else { return Ok(()) };
        let item = self.judge_list(join.item.root, pieces, &data);
        self.replace(Some(join), &item)
    }
}
