use std::collections::HashMap;

use bitcoin::secp256k1::PublicKey;
use bitcoin::{Transaction, Txid};

use crate::counterparty;
use crate::decode::{self, YENC_START};
use crate::file::{self, Check, FileType, Header};
use crate::finding::{Encoding, Finding, Kind, Level, Links, Reason, View};
use crate::join;
use crate::keys;
use crate::markers;
use crate::ordinals::{self, Envelope};
use crate::signed;
use crate::source::{self, Field, Group, Source, Span, Stream, stream};
use crate::text::{self, Verdict};
use crate::{MAX_CONTENT, PREVIEW_CHARS};

/// Most findings kept for one transaction.
const MAX_FINDINGS: usize = 4096;
const MAX_RUNS: usize = 8;
/// Shortest readable run worth judging where data may be random.
const MIN_RUN: usize = 8;
const MAX_LIST: usize = 10_000;
const MAX_SPENDS: usize = 64;
/// Outputs at or below this hold too little to be payments.
const DUST: u64 = 10_000;
const LARGE: usize = 200;
const LARGE_RETURN: usize = 83;
/// Inscriptions are read through for a preview and links only up to this size.
const MAX_READ: usize = 4 * 1024 * 1024;
const MAX_USES: usize = 16;
const MAX_NAMES: usize = 8;
/// A list of transaction IDs is mostly IDs, not text that mentions a few.
const LIST_SHARE: usize = 3;

/// Signs that a transaction holds stored data, kept so later pieces can find it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Candidate {
    pub flags: u8,
    /// A file that starts here but does not end, read with and without change: source, offset, length.
    pub open: Vec<(Source, u32, u32)>,
    /// Transaction IDs this transaction lists.
    pub list: Vec<Txid>,
    /// Unexplained data made of 32-byte chunks, which could be a list of transaction IDs.
    pub chunks: Vec<u8>,
}

impl Candidate {
    pub const FAKE_KEYS: u8 = 1;
    pub const EQUAL_OUTPUTS: u8 = 2;
    pub const CHECKSUM: u8 = 4;
    pub const LARGE: u8 = 8;
    pub const FILE: u8 = 16;
}

#[derive(Clone, Debug, Default)]
pub struct TxScan {
    pub findings: Vec<Finding>,
    pub candidate: Option<Candidate>,
    /// Transactions this one spends from, when that could matter for joining.
    pub spends: Vec<Txid>,
}

struct Scanner<'a> {
    tx: &'a Transaction,
    found: Vec<(Finding, Vec<Span>)>,
    candidate: Candidate,
}

/// Finds everything worth showing in one transaction.
pub fn scan_tx(tx: &Transaction) -> TxScan {
    let mut scanner = Scanner { tx, found: Vec::new(), candidate: Candidate::default() };
    if tx.is_coinbase() {
        scanner.coinbase();
    } else {
        scanner.counterparty();
        scanner.inputs();
    }
    scanner.outputs();
    scanner.finish()
}

fn file_finding(file: FileType, source: Source, start: usize, len: usize, level: Level, reason: Reason) -> Finding {
    Finding {
        view: View::Discoveries,
        level,
        kind: file.kind(),
        mime: Some(file.mime().to_owned()),
        source,
        start: start as u32,
        len: len as u32,
        encoding: Encoding::Plain,
        reason,
        count: 0,
        preview: String::new(),
        text_key: None,
        links: Links::default(),
        parts: 1,
    }
}

fn text_finding(source: Source, start: usize, data: &[u8], kind: Kind, verdict: Verdict) -> Finding {
    let text = String::from_utf8_lossy(data);
    Finding {
        view: View::Discoveries,
        level: verdict.level,
        kind,
        mime: None,
        source,
        start: start as u32,
        len: data.len() as u32,
        encoding: Encoding::Plain,
        reason: verdict.reason,
        count: verdict.count,
        preview: text::preview(data, PREVIEW_CHARS),
        text_key: Some(if matches!(kind, Kind::Key | Kind::Mnemonic) {
            text::exact_key(&text)
        } else {
            text::key(&text)
        }),
        links: Links::default(),
        parts: 1,
    }
}

/// A finding for content that had to be decoded first. What the content is sets its kind.
fn decoded_finding(source: Source, start: usize, len: usize, encoding: Encoding, content: &[u8]) -> Finding {
    let file = FileType::identify(content);
    let readable = file.is_none() && text::is_readable(content);
    let (kind, mime) = match file {
        Some(file) => (file.kind(), Some(file.mime().to_owned())),
        None => (if readable { Kind::Text } else { Kind::Data }, None),
    };
    let names = (file == Some(FileType::Zip)).then(|| file::zip_names(content, MAX_NAMES).join(", "));
    let preview = match (readable, names) {
        (true, _) => text::preview(content, PREVIEW_CHARS),
        (_, Some(names)) => text::preview(names.as_bytes(), PREVIEW_CHARS),
        _ => String::new(),
    };
    Finding {
        view: View::Discoveries,
        level: Level::Possible,
        kind,
        mime,
        source,
        start: start as u32,
        len: len as u32,
        encoding,
        reason: Reason::FileUnproven,
        count: 0,
        preview,
        text_key: readable.then(|| text::key(&String::from_utf8_lossy(content))),
        links: Links::default(),
        parts: 1,
    }
}

/// Judges content that was compressed or encoded as if it had been stored as it is. Nothing comes
/// back when it is neither a file nor readable.
fn unwrapped(source: Source, start: usize, len: usize, encoding: Encoding, content: &[u8]) -> Option<Finding> {
    let mut finding = decoded_finding(source, start, len, encoding, content);
    if let Some(file) = FileType::identify(content) {
        (finding.level, finding.reason) = match file.check(content) {
            Check::Complete { proven: true, .. } => (Level::Clear, Reason::FileProven),
            Check::Complete { .. } => (Level::Possible, Reason::FileUnproven),
            Check::Partial => (Level::Possible, Reason::FilePartial),
            Check::Invalid => return None,
        };
        return Some(finding);
    }
    let text = std::str::from_utf8(content).ok().filter(|_| text::is_readable(content))?;
    if is_token_record(content) {
        (finding.kind, finding.level, finding.reason) = (Kind::Token, Level::Repeated, Reason::TokenRecord);
        return Some(finding);
    }
    // Posts are often JSON with the words in one field.
    let shown = text::json_text(text).unwrap_or_else(|| text.to_owned());
    let key = keys::recognize(&shown).into_iter().max_by_key(|hit| hit.level == Level::Clear);
    if let Some(hit) = key {
        finding.kind = hit.kind;
    }
    let verdict = match (key, signed::armor(&shown)) {
        (Some(hit), _) => Verdict { level: hit.level, reason: hit.reason, count: hit.count },
        (None, Some(reason)) => Verdict { level: Level::Clear, reason, count: 0 },
        (None, None) => text::judge(&shown, true)?,
    };
    (finding.level, finding.reason, finding.count) = (verdict.level, verdict.reason, verdict.count);
    finding.preview = text::preview(shown.as_bytes(), PREVIEW_CHARS);
    finding.text_key = Some(if key.is_some() { text::exact_key(&shown) } else { text::key(&shown) });
    Some(finding)
}

/// Drops the length in front of text in a record, which can read as a stray character: one byte in
/// older Counterparty records, and CBOR heads in newer ones, sometimes after an empty item.
fn without_length(mut part: &[u8]) -> &[u8] {
    const EMPTY_TEXT: u8 = 0x60;
    while part.len() > 1 && part[0] == EMPTY_TEXT {
        part = &part[1..];
    }
    let rest = |skip: usize| part.len().checked_sub(skip);
    match part {
        [len, ..] if Some(*len as usize) == rest(1) => &part[1..],
        [0x40..=0x57 | 0x60..=0x77, ..] if Some((part[0] & 31) as usize) == rest(1) => &part[1..],
        [0x58 | 0x78, len, ..] if Some(*len as usize) == rest(2) => &part[2..],
        _ => part,
    }
}

/// Posts are often sent twice: as encoded JSON, and as plain text that repeats its start. The plain
/// copy is dropped, as the decoded post holds all of it.
fn without_copies(findings: Vec<Finding>) -> Vec<Finding> {
    let posts: Vec<String> = findings
        .iter()
        .filter(|f| f.kind == Kind::Text && f.encoding != Encoding::Plain)
        .map(|f| f.preview.clone())
        .collect();
    let copy = |f: &Finding| {
        f.kind == Kind::Text
            && f.encoding == Encoding::Plain
            && f.preview.chars().count() >= MIN_RUN * 3
            && posts.iter().any(|post| post.starts_with(&f.preview))
    };
    findings.into_iter().filter(|f| !copy(f)).collect()
}

/// Where each tagged message in a stream begins, so messages from separate outputs are read apart.
fn message_starts(stream: &Stream) -> Vec<usize> {
    let mut starts = vec![0];
    let read: usize = stream.spans.iter().map(|s| s.len as usize).sum();
    if read != stream.data.len() {
        return starts;
    }
    let mut at = 0;
    for span in &stream.spans {
        if at > 0 && markers::message_tag(&stream.data[at..]) > 0 {
            starts.push(at);
        }
        at += span.len as usize;
    }
    starts
}

fn split_at(runs: Vec<text::Run>, cuts: &[usize]) -> Vec<text::Run> {
    let mut split = Vec::with_capacity(runs.len());
    for run in runs {
        let mut start = run.start;
        let end = run.start + run.len;
        for &cut in cuts.iter().filter(|&&cut| run.start < cut && cut < end) {
            split.push(text::Run { start, len: cut - start });
            start = cut;
        }
        split.push(text::Run { start, len: end - start });
    }
    split
}

fn is_token_record(text: &[u8]) -> bool {
    let compact: Vec<u8> = text.iter().copied().filter(|b| !b.is_ascii_whitespace()).take(400).collect();
    compact.first() == Some(&b'{') && compact.windows(5).any(|w| w == b"\"p\":\"")
}

/// Names such as `123.sats` that are registered in bulk.
fn is_registered_name(text: &[u8]) -> bool {
    text.len() <= 64
        && !text.iter().any(u8::is_ascii_whitespace)
        && std::str::from_utf8(text).ok().and_then(|t| t.rsplit_once('.')).is_some_and(|(name, end)| {
            let endings = ["sats", "bitmap", "unisat", "btc", "xbt", "ord", "gm", "sat", "x", "satsx", "blockmap"];
            let word = end.len() >= 3 && end.bytes().all(|b| b.is_ascii_lowercase());
            let numbered = word && !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit());
            numbered || !name.is_empty() && (endings.contains(&end))
        })
}

fn mime_kind(mime: &str) -> Kind {
    let base = mime.split(';').next().unwrap_or("").trim();
    match base {
        "image/svg+xml"
        | "text/html"
        | "text/css"
        | "text/javascript"
        | "application/javascript"
        | "application/x-javascript"
        | "application/xhtml+xml" => Kind::Web,
        "application/pdf" => Kind::Document,
        "application/zip" | "application/gzip" | "application/x-7z-compressed" => Kind::Archive,
        "application/json" | "application/yaml" => Kind::Text,
        _ if base.starts_with("text/") => Kind::Text,
        _ if base.starts_with("image/") => Kind::Image,
        _ if base.starts_with("audio/") || base.starts_with("video/") || base.starts_with("model/") => Kind::Media,
        _ => Kind::Data,
    }
}

/// Names the files in a zip archive, and judges what a gzip file holds.
fn look_inside(finding: &mut Finding, bytes: &[u8], file: FileType) {
    match file {
        FileType::Zip => {
            let names = file::zip_names(bytes, MAX_NAMES).join(", ");
            finding.preview = text::preview(names.as_bytes(), PREVIEW_CHARS);
        }
        FileType::Gzip => {
            let (source, start, len) = (finding.source, finding.start as usize, finding.len as usize);
            let inner = decode::content(bytes, Encoding::Gzip);
            match inner.and_then(|content| unwrapped(source, start, len, Encoding::Gzip, &content)) {
                Some(inner) => *finding = inner,
                None => (finding.level, finding.reason) = (Level::Possible, Reason::Compressed),
            }
        }
        _ => {}
    }
}

fn inscription_body(script: &[u8], envelope: &Envelope, encoding: Encoding) -> Option<Vec<u8>> {
    let raw: Vec<u8> = envelope.body.iter().flat_map(|&(at, len)| &script[at..at + len]).copied().collect();
    decode::content(&raw, encoding)
}

fn inscribed_text(body: &[u8], finding: &mut Finding) {
    finding.preview = text::preview(body, PREVIEW_CHARS);
    if is_token_record(body) {
        finding.kind = Kind::Token;
        finding.level = Level::Repeated;
        finding.reason = Reason::TokenRecord;
    } else if is_registered_name(body.trim_ascii()) {
        finding.level = Level::Repeated;
        finding.reason = Reason::TokenRecord;
    } else {
        let text = String::from_utf8_lossy(body);
        finding.text_key = Some(text::key(&text));
        if let Some(hit) = keys::recognize(&text).into_iter().next() {
            (finding.kind, finding.level, finding.reason, finding.count) = (hit.kind, hit.level, hit.reason, hit.count);
            finding.text_key = Some(text::exact_key(&text));
        } else if let Some(reason) = signed::armor(&text) {
            finding.reason = reason;
        }
    }
}

/// The opcode in front of a push can itself be a readable character.
fn skip_opcode(data: &[u8], run: &mut text::Run) {
    let first = data[run.start] as usize;
    let fits = first < 0x4C && (first == run.len - 1 || run.start + 1 + first == data.len());
    // A letter inside a push is part of the message, even if its value happens to fit.
    let inside = source::pushes(data).any(|(at, p)| at <= run.start && run.start < at + p.len());
    if fits && !inside {
        run.start += 1;
        run.len -= 1;
    }
}

impl Scanner<'_> {
    fn add(&mut self, finding: Finding, stream: &Stream) {
        let spans = stream.locate(finding.start, finding.len);
        self.found.push((finding, spans));
    }

    fn coinbase(&mut self) {
        let source = Source::Raw(Field::Input(0));
        let Some(mut stream) = stream(self.tx, source) else { return };
        // Since block 227,836 the script starts with the block height, which can look like text.
        if stream.data.first() == Some(&3) {
            stream.data.iter_mut().take(4).for_each(|b| *b = 0);
        }
        self.text(source, &stream, 4, true, true);
    }

    fn inputs(&mut self) {
        let mut plain = true;
        for (i, input) in self.tx.input.iter().enumerate() {
            let script = input.script_sig.as_bytes();
            if !script.is_empty() {
                plain &= source::pushes(script).all(|(_, p)| source::is_signature(p) || source::looks_like_key(p));
                let read: usize = source::pushes(script).map(|(at, p)| at + p.len()).last().unwrap_or(0);
                if read == 0 && script.len() >= MIN_RUN {
                    self.analyze(Source::Raw(Field::Input(i as u32)), false);
                }
            }
            self.witness(i);
        }
        if !plain {
            for source in [Source::Inputs, Source::Redeem] {
                if stream(self.tx, source).is_some_and(|s| s.data.len() >= LARGE) {
                    self.candidate.flags |= Candidate::LARGE;
                }
                self.analyze(source, false);
            }
        }
    }

    fn witness(&mut self, input: usize) {
        let witness = &self.tx.input[input].witness;
        if witness.len() < 2 {
            return;
        }
        let script = ordinals::script_item(self.tx, input);
        let mut inscribed = None;
        if let Some((field, bytes)) = script {
            let envelopes = ordinals::envelopes(bytes);
            if !envelopes.is_empty() {
                inscribed = Some(field);
            }
            for (n, envelope) in envelopes.iter().enumerate() {
                self.inscription(field, bytes, input as u32, n as u32, envelope);
            }
        }
        let last = witness.len() - 1;
        for (n, item) in witness.iter().enumerate() {
            let field = Field::Witness(input as u32, n as u32);
            let boring = item.len() < MIN_RUN
                || matches!(item.len(), 32 | 64 | 65)
                || source::is_signature(item)
                || source::looks_like_key(item)
                || (n == last && item.len() % 32 == 1 && item[0] & 0xFE >= 0xC0);
            if boring || inscribed == Some(field) {
                continue;
            }
            let is_script = n == last || script.is_some_and(|(f, _)| f == field);
            if item.len() >= LARGE && !(is_script && source::pushes(item).all(|(_, p)| p.len() <= 33)) {
                self.candidate.flags |= Candidate::LARGE;
            }
            self.analyze(if is_script { Source::Pushes(field) } else { Source::Raw(field) }, false);
        }
    }

    fn inscription(&mut self, field: Field, script: &[u8], input: u32, n: u32, envelope: &Envelope) {
        let mime = envelope.content_type.as_deref().map(|m| text::preview(m, 100)).filter(|m| !m.is_empty());
        let encoding = envelope.encoding();
        let size = envelope.size();
        let kind = mime.as_deref().map_or(Kind::Data, mime_kind);
        let mut finding = Finding {
            view: View::Inscriptions,
            level: Level::Clear,
            kind,
            mime,
            source: Source::Inscription(input, n),
            start: 0,
            len: size as u32,
            encoding,
            reason: Reason::Inscription,
            count: 0,
            preview: String::new(),
            text_key: None,
            links: Links { delegate: envelope.delegate.clone(), parents: envelope.parents.clone(), uses: Vec::new() },
            parts: 1,
        };
        let readable = matches!(kind, Kind::Text | Kind::Web) && size <= MAX_READ;
        let body = readable.then(|| inscription_body(script, envelope, encoding)).flatten();
        if let Some(body) = &body {
            finding.links.uses = ordinals::uses(body, MAX_USES);
        }
        if finding.links.delegate.is_some() && size == 0 {
            finding.reason = Reason::Delegate;
        } else if size == 0 || finding.mime.is_none() {
            finding.level = Level::Possible;
            finding.reason = Reason::EmptyInscription;
        } else if let Some(body) = &body {
            match kind {
                Kind::Text => inscribed_text(body, &mut finding),
                _ => finding.preview = text::preview(ordinals::markup_text(body).as_bytes(), PREVIEW_CHARS),
            }
        }
        // Records of token protocols name the protocol in their envelope.
        if envelope.metaprotocol.is_some() && matches!(finding.kind, Kind::Text | Kind::Data | Kind::Token) {
            (finding.kind, finding.level, finding.reason) = (Kind::Token, Level::Repeated, Reason::TokenRecord);
        }
        if finding.preview.is_empty()
            && let Some(title) = ordinals::metadata_title(&envelope.metadata)
        {
            finding.preview = text::preview(title.as_bytes(), PREVIEW_CHARS);
        }
        let spans = envelope.body.iter().map(|&(at, len)| Span { field, start: at as u32, len: len as u32 }).collect();
        self.found.push((finding, spans));
    }

    fn counterparty(&mut self) {
        let mut stamped = false;
        if let Some(message) = counterparty::message(self.tx) {
            if counterparty::mentions_stamp(&message.data) {
                stamped = true;
                self.stamp(Source::Stamp);
            }
            if self.found.is_empty() && !self.stamp(Source::StampOutputs) {
                self.counterparty_record(&message, stamped);
            }
        } else if !self.stamp(Source::StampOutputs)
            && let Some(record) = stream(self.tx, Source::StampRecord)
        {
            let mut finding = stamp_finding(Source::StampRecord, &record.data);
            finding.preview = text::preview(&record.data, PREVIEW_CHARS);
            if is_token_record(&record.data) {
                (finding.kind, finding.level, finding.reason) = (Kind::Token, Level::Repeated, Reason::TokenRecord);
            }
            self.add(finding, &record);
        }
    }

    fn stamp(&mut self, source: Source) -> bool {
        let Some(stream) = stream(self.tx, source) else { return false };
        self.add(stamp_finding(source, &stream.data), &stream);
        true
    }

    fn counterparty_record(&mut self, message: &Stream, stamped: bool) {
        let (name, skip) = counterparty::message_type(&message.data).unwrap_or(("Record", 0));
        let body = &message.data[skip..];
        let best = text::runs(body, 4)
            .into_iter()
            .filter_map(|r| {
                let part = without_length(&body[r.start..r.start + r.len]);
                let verdict = text::judge(&String::from_utf8_lossy(part), name == counterparty::BROADCAST)?;
                Some((verdict, part))
            })
            .min_by_key(|(v, part)| (v.level, usize::MAX - part.len()));
        let mut finding = stamp_finding(Source::Counterparty, &message.data);
        // Only Stamps belong in that list. Other records are found like any other data.
        if !stamped {
            finding.view = View::Discoveries;
        }
        finding.kind = Kind::Token;
        finding.mime = None;
        finding.reason = if stamped { Reason::StampBroken } else { Reason::Counterparty };
        finding.level = if stamped { Level::Possible } else { Level::Repeated };
        finding.preview = name.to_owned();
        if let Some((verdict, part)) = best {
            finding.preview = format!("{name}: {}", text::preview(part, PREVIEW_CHARS - name.len() - 2));
            if verdict.level == Level::Clear {
                finding.level = Level::Clear;
                finding.kind = Kind::Text;
                finding.text_key = Some(text::key(&String::from_utf8_lossy(part)));
            }
        }
        self.add(finding, message);
    }

    fn outputs(&mut self) {
        let mut has = [false; 6];
        let mut returns = 0;
        let mut returned = 0;
        for (i, output) in self.tx.output.iter().enumerate() {
            let script = &output.script_pubkey;
            let raw = script.as_bytes();
            let field = Field::Output(i as u32);
            if script.is_op_return() {
                // Witness commitments and Runes are always binary.
                let routine = raw.starts_with(&[0x6A, 0x24, 0xAA, 0x21, 0xA9, 0xED]) || raw.get(1) == Some(&0x5D);
                if !routine && raw.len() > 4 {
                    returns += 1;
                    returned += raw.len();
                    let parsed = source::pushes(raw).next().is_some();
                    self.analyze(if parsed { Source::Pushes(field) } else { Source::Raw(field) }, true);
                }
            } else if script.is_p2pkh() {
                has[0] = true;
            } else if script.is_p2sh() {
                has[1] = true;
            } else if script.is_p2wpkh() {
                has[2] = true;
            } else if script.is_p2wsh() {
                has[3] = true;
            } else if script.is_p2tr() {
                has[4] = true;
            } else if !source::output_keys(raw).is_empty() {
                has[5] = true;
            } else if raw.len() >= MIN_RUN {
                let parsed = source::pushes(raw).next().is_some();
                self.analyze(if parsed { Source::Pushes(field) } else { Source::Raw(field) }, false);
                if raw.len() >= LARGE {
                    self.candidate.flags |= Candidate::LARGE;
                }
            }
        }
        if returns > 1 {
            self.analyze(Source::Outputs { group: Group::Returns, equal: false }, true);
        }
        if returned > LARGE_RETURN {
            self.candidate.flags |= Candidate::LARGE;
        }

        let common = source::common_value(self.tx).filter(|(_, n)| *n < self.tx.output.len());
        let mut group = |on: bool, groups: &[Group]| {
            for &group in groups.iter().filter(|_| on) {
                self.analyze(Source::Outputs { group, equal: false }, false);
                if common.is_some() {
                    self.analyze(Source::Outputs { group, equal: true }, false);
                }
            }
        };
        group(has[0] || has[1], &[Group::Hashes]);
        group(has[0] && has[1], &[Group::KeyHashes]);
        group(has[2], &[Group::WitnessKeyHashes]);
        group(has[3], &[Group::ScriptHashes]);
        group(has[4], &[Group::Taproot]);
        group(has[5], &[Group::Pushes, Group::KeysTail, Group::KeysMiddle]);
        if has[5] {
            self.fake_keys();
        }
        if let Some((value, count)) = source::common_value(self.tx)
            && count >= 3
            && value <= DUST
            && has[..5].contains(&true)
        {
            self.candidate.flags |= Candidate::EQUAL_OUTPUTS;
        }
    }

    fn fake_keys(&mut self) {
        let keys = self.tx.output.iter().flat_map(|o| source::output_keys(o.script_pubkey.as_bytes()));
        let fake = keys.filter(|(_, key)| PublicKey::from_slice(key).is_err()).count();
        if fake == 0 {
            return;
        }
        self.candidate.flags |= Candidate::FAKE_KEYS;
        let source = Source::Outputs { group: Group::Keys, equal: false };
        let explained = self
            .found
            .iter()
            .any(|(f, _)| f.view == View::Stamps || matches!(f.source, Source::Outputs { .. } | Source::Counterparty));
        if let Some(stream) = stream(self.tx, source).filter(|_| !explained) {
            let protocol = markers::key_protocol(&stream.data);
            let mut finding = Finding {
                view: View::Discoveries,
                level: Level::Possible,
                kind: Kind::Data,
                mime: None,
                source,
                start: 0,
                len: stream.data.len() as u32,
                encoding: Encoding::Plain,
                reason: Reason::FakeKeys,
                count: fake as u32,
                preview: String::new(),
                text_key: None,
                links: Links::default(),
                parts: 1,
            };
            if let Some(name) = protocol {
                (finding.level, finding.reason, finding.preview) = (Level::Repeated, Reason::Marker, name.to_owned());
            }
            self.add(finding, &stream);
        }
    }

    /// Looks for a checksum header, then files, then text.
    fn analyze(&mut self, source: Source, deliberate: bool) {
        let Some(stream) = stream(self.tx, source) else { return };
        let data = &stream.data;
        if let Some(at) = data.windows(YENC_START.len()).position(|w| w == YENC_START)
            && self.yenc(source, &stream, at)
        {
            return;
        }
        match file::header(data) {
            Some(Header::Verified { len }) => {
                self.candidate.flags |= Candidate::CHECKSUM;
                return self.checked(source, &stream, len);
            }
            Some(Header::Partial { .. }) => {
                self.candidate.flags |= Candidate::CHECKSUM;
                self.candidate.open.push((source, 0, data.len() as u32));
                if let Some(file) = FileType::identify(&data[file::HEADER_LEN..]) {
                    let len = data.len() - file::HEADER_LEN;
                    let reason = Reason::ChecksumPartial;
                    self.add(file_finding(file, source, file::HEADER_LEN, len, Level::Possible, reason), &stream);
                }
                return;
            }
            None => {}
        }
        if let Some((at, file, check)) = file::find(data) {
            self.candidate.flags |= Candidate::FILE;
            let (len, level, reason) = match check {
                Check::Complete { len, proven: true } => (len, Level::Clear, Reason::FileProven),
                Check::Complete { len, .. } => (len, Level::Possible, Reason::FileUnproven),
                _ => (data.len() - at, Level::Possible, Reason::FilePartial),
            };
            let mut finding = file_finding(file, source, at, len, level, reason);
            if matches!(check, Check::Complete { .. }) {
                look_inside(&mut finding, &data[at..at + len], file);
            }
            self.add(finding, &stream);
            if check != Check::Partial {
                return;
            }
            self.candidate.open.push((source, at as u32, len as u32));
        }
        self.text(source, &stream, if deliberate { 4 } else { MIN_RUN }, deliberate, false);
    }

    /// A yEnc file, which can be checked once its closing line has arrived.
    fn yenc(&mut self, source: Source, stream: &Stream, at: usize) -> bool {
        let Some(found) = decode::yenc(&stream.data[at..]) else { return false };
        let mut finding = decoded_finding(source, at, found.len, Encoding::Yenc, &found.data);
        (finding.level, finding.reason) = match (found.complete, found.proven) {
            (true, true) => (Level::Clear, Reason::FileProven),
            (true, false) => (Level::Possible, Reason::FileUnproven),
            _ => (Level::Possible, Reason::FilePartial),
        };
        self.candidate.flags |= Candidate::FILE;
        if !found.complete {
            self.candidate.open.push((source, at as u32, found.len as u32));
        }
        self.add(finding, stream);
        true
    }

    /// Data confirmed by its own length and checksum.
    fn checked(&mut self, source: Source, stream: &Stream, len: usize) {
        let body = &stream.data[file::HEADER_LEN..file::HEADER_LEN + len];
        let mut finding = match (FileType::identify(body), std::str::from_utf8(body)) {
            (Some(file), _) => file_finding(file, source, file::HEADER_LEN, len, Level::Clear, Reason::Checksum),
            (None, Ok(_)) => {
                let verdict = Verdict { level: Level::Clear, reason: Reason::Checksum, count: 0 };
                text_finding(source, file::HEADER_LEN, body, Kind::Text, verdict)
            }
            (None, Err(_)) => {
                let mut f = file_finding(FileType::Zip, source, file::HEADER_LEN, len, Level::Clear, Reason::Checksum);
                (f.kind, f.mime) = (Kind::Data, None);
                f
            }
        };
        self.note_list(body);
        finding.count = 0;
        self.add(finding, stream);
    }

    fn note_list(&mut self, text: &[u8]) {
        if text.len() >= 128 && self.candidate.list.is_empty() {
            let list = join::txids(text, MAX_LIST);
            let words = text.iter().filter(|b| !b.is_ascii_whitespace()).count();
            if list.len() >= 2 && list.len() * 64 * LIST_SHARE >= words {
                self.candidate.list = list;
            }
        }
    }

    fn text(&mut self, source: Source, stream: &Stream, min: usize, deliberate: bool, coinbase: bool) {
        let mut added = 0;
        let atomical = matches!(source, Source::Pushes(f @ Field::Witness(..)) if f.bytes(self.tx).is_some_and(markers::is_atomical));
        // A protocol's marker can be binary, so the text after it does not show it.
        let marked = deliberate && !coinbase && markers::is_protocol_data(&stream.data);
        let tagged = deliberate && !coinbase;
        let cuts = if tagged { message_starts(stream) } else { vec![0] };
        for mut run in split_at(text::merge(text::runs(&stream.data, min)), &cuts) {
            if added == MAX_RUNS {
                break;
            }
            if matches!(source, Source::Raw(_)) {
                skip_opcode(&stream.data, &mut run);
            }
            if tagged && cuts.contains(&run.start) {
                let tag = markers::message_tag(&stream.data[..run.len]);
                (run.start, run.len) = (tag, run.len - tag);
            }
            if run.len == 0 {
                continue;
            }
            let bytes = &stream.data[run.start..run.start + run.len];
            let text = String::from_utf8_lossy(bytes);
            // A private key or a mnemonic phrase is what it is, wherever it sits in the run. One
            // that cannot be proven, such as a hex key, does not hide the message around it.
            let hits = keys::recognize(&text::same_length(bytes));
            let proven = hits.iter().any(|hit| hit.level == Level::Clear);
            for hit in hits {
                let data = &stream.data[run.start + hit.from..run.start + hit.to];
                let verdict = Verdict { level: hit.level, reason: hit.reason, count: hit.count };
                self.add(text_finding(source, run.start + hit.from, data, hit.kind, verdict), stream);
                added += 1;
            }
            if proven {
                if !coinbase {
                    self.note_list(bytes);
                }
                continue;
            }
            let mut decoded = 0;
            for (at, len) in decode::base64_runs(bytes).into_iter().take(MAX_RUNS) {
                let content = decode::base64(&bytes[at..at + len]);
                if let Some(finding) = unwrapped(source, run.start + at, len, Encoding::Base64, &content) {
                    self.add(finding, stream);
                    (added, decoded) = (added + 1, decoded + len);
                }
            }
            // Little is left once the Base64 is read, such as the tag or quotes around it.
            if decoded > 0 && run.len - decoded < MIN_RUN * 3 {
                continue;
            }
            // Miners put random bytes next to their tags, so short runs there prove nothing.
            let whole = deliberate && !coinbase && run.len * 2 >= stream.data.len();
            let lower = text.trim().to_lowercase();
            let routine = match (coinbase, deliberate) {
                (true, _) => markers::is_pool_tag(&lower).then_some(Reason::PoolTag),
                (false, true) => (marked || markers::is_protocol(&lower)).then_some(Reason::Marker),
                _ => atomical.then_some(Reason::Marker),
            };
            let armored = signed::armor(&text).map(|reason| Verdict { level: Level::Clear, reason, count: 0 });
            let verdict = armored.or_else(|| text::judge(&text, whole));
            let verdict = match (routine, verdict) {
                (_, Some(v)) if armored.is_some() => v,
                (Some(_), Some(v)) if !atomical && v.reason == Reason::Words && v.count >= 5 => v,
                (Some(reason), _) => Verdict { level: Level::Repeated, reason, count: 0 },
                (None, Some(_)) if is_token_record(bytes) => {
                    Verdict { level: Level::Repeated, reason: Reason::TokenRecord, count: 0 }
                }
                (None, Some(v)) => v,
                (None, None) => continue,
            };
            self.add(text_finding(source, run.start, bytes, Kind::Text, verdict), stream);
            added += 1;
            if !coinbase {
                self.note_list(bytes);
            }
        }
    }

    /// Drops findings that read the same bytes as a better one.
    fn finish(mut self) -> TxScan {
        // Stamps and Counterparty records explain the outputs they were read from, so they come first.
        let decoded = |f: &Finding| f.view == View::Stamps || f.source == Source::Counterparty;
        self.found.sort_by_key(|(f, _)| (!decoded(f), f.level, usize::MAX - f.len as usize));
        let mut kept: Vec<(Finding, Vec<Span>)> = Vec::new();
        let mut taken: HashMap<Field, Vec<(u32, u32)>> = HashMap::new();
        for (finding, spans) in self.found {
            if kept.len() == MAX_FINDINGS {
                break;
            }
            // Inscriptions cannot overlap anything else.
            if finding.view != View::Inscriptions {
                let read = |s: &Span| {
                    taken
                        .get(&s.field)
                        .is_some_and(|t| t.iter().any(|(from, to)| s.start < *to && *from < s.start + s.len))
                };
                if spans.iter().any(read) {
                    continue;
                }
                for s in &spans {
                    taken.entry(s.field).or_default().push((s.start, s.start + s.len));
                }
            }
            kept.push((finding, spans));
        }
        kept.sort_by_key(|(f, spans)| (spans.first().map(|s| (s.field, s.start)), f.source, f.start));
        let findings: Vec<Finding> = kept
            .into_iter()
            .map(|(mut finding, spans)| {
                finding.parts = spans.chunk_by(|a, b| a.field == b.field).count() as u32;
                finding
            })
            .collect();
        let findings = without_copies(findings);

        let stamped = findings.iter().any(decoded);
        let mut candidate = self.candidate;
        let wanted = !self.tx.is_coinbase() && !stamped && (candidate.flags != 0 || !candidate.list.is_empty());
        let linkable =
            findings.iter().any(|f| f.view == View::Discoveries && f.kind == Kind::Text && f.level == Level::Clear);
        let explained = findings.iter().any(|f| f.kind != Kind::Data);
        if wanted && !explained && candidate.list.is_empty() {
            candidate.chunks = join::payload(self.tx).map_or_else(Vec::new, |(source, start, len)| {
                let data = stream(self.tx, source).map(|s| s.data).unwrap_or_default();
                match len % 32 == 0 && (64..=MAX_LIST * 32).contains(&len) {
                    true => data[start..start + len].to_vec(),
                    false => Vec::new(),
                }
            });
        }
        let mut spends = Vec::new();
        if !self.tx.is_coinbase() && (wanted || linkable) {
            for input in &self.tx.input {
                let txid = input.previous_output.txid;
                if spends.len() < MAX_SPENDS && !spends.contains(&txid) {
                    spends.push(txid);
                }
            }
        }
        TxScan { findings, candidate: wanted.then_some(candidate), spends }
    }
}

fn stamp_finding(source: Source, data: &[u8]) -> Finding {
    let file = FileType::identify(data).map(|f| (f, f.check(data)));
    let text = file.is_none() && data.len() <= MAX_CONTENT && std::str::from_utf8(data).is_ok();
    let (kind, mime, level, reason) = match file {
        Some((file, Check::Complete { .. })) => (file.kind(), Some(file.mime()), Level::Clear, Reason::Stamp),
        Some((file, _)) => (file.kind(), Some(file.mime()), Level::Possible, Reason::StampBroken),
        None if text => {
            let head = text::preview(data, 200).to_lowercase();
            let web = head.contains("<svg") || head.contains("<html") || head.contains("<!doctype");
            (if web { Kind::Web } else { Kind::Text }, None, Level::Clear, Reason::Stamp)
        }
        None => (Kind::Data, None, Level::Possible, Reason::StampBroken),
    };
    Finding {
        view: View::Stamps,
        level,
        kind,
        mime: mime.map(str::to_owned),
        source,
        start: 0,
        len: data.len() as u32,
        encoding: Encoding::Plain,
        reason,
        count: 0,
        preview: if text { text::preview(data, PREVIEW_CHARS) } else { String::new() },
        text_key: None,
        links: Links::default(),
        parts: 1,
    }
}
