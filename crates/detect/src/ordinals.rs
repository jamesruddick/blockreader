use bitcoin::Transaction;
use bitcoin::hashes::Hash;
use bitcoin::opcodes::all::{OP_ENDIF, OP_IF, OP_PUSHNUM_1, OP_PUSHNUM_16, OP_PUSHNUM_NEG1};
use bitcoin::script::{Instruction, Script};

use crate::finding::Encoding;
use crate::source::{Field, Stream};

/// The bytes every envelope starts with: `OP_FALSE OP_IF PUSH3 "ord"`.
const START: &[u8] = &[0x00, 0x63, 0x03, b'o', b'r', b'd'];

const TAG_CONTENT_TYPE: &[u8] = &[1];
const TAG_PARENT: &[u8] = &[3];
const TAG_METADATA: &[u8] = &[5];
const TAG_METAPROTOCOL: &[u8] = &[7];
const TAG_ENCODING: &[u8] = &[9];
const TAG_DELEGATE: &[u8] = &[11];
/// Most parents kept for one inscription.
const MAX_PARENTS: usize = 8;
const MAX_METADATA: usize = 64 * 1024;

#[derive(Default)]
pub struct Envelope {
    pub content_type: Option<Vec<u8>>,
    pub encoding: Option<Vec<u8>>,
    pub delegate: Option<String>,
    pub parents: Vec<String>,
    /// CBOR, which may be split over several pushes.
    pub metadata: Vec<u8>,
    pub metaprotocol: Option<Vec<u8>>,
    /// Position and length of every body push inside the witness field.
    pub body: Vec<(usize, usize)>,
}

impl Envelope {
    pub fn size(&self) -> usize {
        self.body.iter().map(|(_, len)| len).sum()
    }

    pub fn encoding(&self) -> Encoding {
        match self.encoding.as_deref() {
            Some(b"gzip") => Encoding::Gzip,
            Some(b"br") => Encoding::Brotli,
            _ => Encoding::Plain,
        }
    }
}

/// The witness item that holds the script being run, if this could be a script-path spend.
pub fn script_item(tx: &Transaction, input: usize) -> Option<(Field, &[u8])> {
    let witness = &tx.input.get(input)?.witness;
    let mut count = witness.len();
    if count >= 2 && witness.last().is_some_and(|w| w.first() == Some(&0x50)) {
        count -= 1;
    }
    let at = count.checked_sub(2)?;
    Some((Field::Witness(input as u32, at as u32), witness.nth(at)?))
}

/// An inscription ID, as the delegate and parent fields store it.
fn delegate_id(value: &[u8]) -> Option<String> {
    let (txid, index) = value.split_at_checked(32)?;
    if index.len() > 4 {
        return None;
    }
    let mut number = [0; 4];
    number[..index.len()].copy_from_slice(index);
    let txid = bitcoin::Txid::from_slice(txid).ok()?;
    Some(format!("{txid}i{}", u32::from_le_bytes(number)))
}

pub fn envelopes(script: &[u8]) -> Vec<Envelope> {
    let mut found = Vec::new();
    if !script.windows(START.len()).any(|w| w == START) {
        return found;
    }
    let base = script.as_ptr() as usize;
    let mut code = Script::from_bytes(script).instructions().map_while(Result::ok).peekable();
    while let Some(instruction) = code.next() {
        if !matches!(instruction, Instruction::PushBytes(p) if p.is_empty()) {
            continue;
        }
        if code.next_if(|i| matches!(i, Instruction::Op(op) if *op == OP_IF)).is_none() {
            continue;
        }
        if code.next_if(|i| matches!(i, Instruction::PushBytes(p) if p.as_bytes() == b"ord")).is_none() {
            continue;
        }
        let mut envelope = Envelope::default();
        let mut in_body = false;
        let mut tag: Option<Vec<u8>> = None;
        let mut closed = false;
        for instruction in code.by_ref() {
            let (value, at) = match instruction {
                // An empty push does not point into the script.
                Instruction::PushBytes(p) if p.is_empty() => (Vec::new(), 0),
                Instruction::PushBytes(p) => (p.as_bytes().to_vec(), p.as_bytes().as_ptr() as usize - base),
                Instruction::Op(op) if op == OP_ENDIF => {
                    closed = true;
                    break;
                }
                Instruction::Op(op) if op == OP_PUSHNUM_NEG1 => (vec![0x81], 0),
                Instruction::Op(op) if (OP_PUSHNUM_1.to_u8()..=OP_PUSHNUM_16.to_u8()).contains(&op.to_u8()) => {
                    (vec![op.to_u8() - OP_PUSHNUM_1.to_u8() + 1], 0)
                }
                Instruction::Op(_) => break,
            };
            if in_body {
                if at > 0 && !value.is_empty() {
                    envelope.body.push((at, value.len()));
                }
                continue;
            }
            match tag.take() {
                None if value.is_empty() => in_body = true,
                None => tag = Some(value),
                Some(tag) => match tag.as_slice() {
                    TAG_CONTENT_TYPE => envelope.content_type = envelope.content_type.or(Some(value)),
                    TAG_ENCODING => envelope.encoding = envelope.encoding.or(Some(value)),
                    TAG_DELEGATE => envelope.delegate = envelope.delegate.or_else(|| delegate_id(&value)),
                    TAG_PARENT if envelope.parents.len() < MAX_PARENTS => {
                        envelope.parents.extend(delegate_id(&value));
                    }
                    TAG_METADATA if envelope.metadata.len() + value.len() <= MAX_METADATA => {
                        envelope.metadata.extend(value);
                    }
                    TAG_METAPROTOCOL => envelope.metaprotocol = envelope.metaprotocol.or(Some(value)),
                    _ => {}
                },
            }
        }
        if closed {
            found.push(envelope);
        }
    }
    found
}

pub fn body(tx: &Transaction, input: u32, n: u32) -> Option<Stream> {
    let (field, script) = script_item(tx, input as usize)?;
    let envelope = envelopes(script).into_iter().nth(n as usize)?;
    let mut stream = Stream::default();
    for (at, len) in envelope.body {
        stream.push(field, at, &script[at..at + len]);
    }
    Some(stream)
}

/// A name, title or description from an inscription's metadata, which is a CBOR map.
pub fn metadata_title(cbor: &[u8]) -> Option<String> {
    let mut reader = Cbor { data: cbor, at: 0, steps: 0 };
    let entries = reader.map_len()?;
    let mut found: Option<(usize, String)> = None;
    for _ in 0..entries.min(64) {
        let key = reader.text();
        let value = reader.text();
        let rank = key
            .as_deref()
            .and_then(|k| ["name", "title", "description"].iter().position(|n| k.eq_ignore_ascii_case(n)));
        if let (Some(rank), Some(value)) = (rank, value.filter(|v| !v.trim().is_empty()))
            && found.as_ref().is_none_or(|(best, _)| rank < *best)
        {
            found = Some((rank, value));
        }
        if reader.steps > 4096 {
            break;
        }
    }
    found.map(|(_, text)| text)
}

/// Just enough CBOR to read text out of a map, skipping everything else.
struct Cbor<'a> {
    data: &'a [u8],
    at: usize,
    steps: usize,
}

impl Cbor<'_> {
    fn head(&mut self) -> Option<(u8, u64)> {
        self.steps += 1;
        let first = *self.data.get(self.at)?;
        self.at += 1;
        let (major, info) = (first >> 5, first & 31);
        let width = match info {
            0..=23 => return Some((major, u64::from(info))),
            24 => 1,
            25 => 2,
            26 => 4,
            27 => 8,
            _ => return None,
        };
        let bytes = self.data.get(self.at..self.at + width)?;
        self.at += width;
        Some((major, bytes.iter().fold(0, |n, b| n << 8 | u64::from(*b))))
    }

    fn map_len(&mut self) -> Option<u64> {
        match self.head()? {
            (5, len) => Some(len),
            _ => None,
        }
    }

    /// Reads a text item, or skips any other item and returns nothing.
    fn text(&mut self) -> Option<String> {
        let start = self.at;
        match self.head() {
            Some((3, len)) => {
                let end = self.at.checked_add(usize::try_from(len).ok()?)?;
                let text = std::str::from_utf8(self.data.get(self.at..end)?).ok()?.to_owned();
                self.at = end;
                Some(text)
            }
            _ => {
                self.at = start;
                self.skip(0);
                None
            }
        }
    }

    fn skip(&mut self, depth: usize) {
        if depth > 8 || self.steps > 4096 {
            self.at = self.data.len();
            return;
        }
        let Some((major, value)) = self.head() else {
            self.at = self.data.len();
            return;
        };
        let count = usize::try_from(value).unwrap_or(usize::MAX);
        match major {
            2 | 3 => self.at = self.at.saturating_add(count).min(self.data.len()),
            4 | 5 => {
                let items = count.min(4096).saturating_mul(if major == 5 { 2 } else { 1 });
                for _ in 0..items {
                    if self.at >= self.data.len() {
                        break;
                    }
                    self.skip(depth + 1);
                }
            }
            6 => self.skip(depth + 1),
            _ => {}
        }
    }
}

/// Other inscriptions that HTML, SVG, scripts or styles load by their `/content/` path.
pub fn uses(body: &[u8], max: usize) -> Vec<String> {
    const PATH: &[u8] = b"/content/";
    let mut found: Vec<String> = Vec::new();
    let mut from = 0;
    while found.len() < max
        && let Some(at) = body[from..].windows(PATH.len()).position(|w| w == PATH)
    {
        let id = &body[from + at + PATH.len()..];
        from += at + PATH.len();
        let digits = id.iter().skip(65).take(10).take_while(|b| b.is_ascii_digit()).count();
        let valid = id.len() >= 66 && id[..64].iter().all(u8::is_ascii_hexdigit) && id[64] == b'i' && digits > 0;
        if valid {
            let text = String::from_utf8_lossy(&id[..65 + digits]).to_ascii_lowercase();
            if !found.contains(&text) {
                found.push(text);
            }
        }
    }
    found
}

/// What a web page or picture in markup calls itself: its title, or failing that its visible text.
pub fn markup_text(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(&body[..body.len().min(256 * 1024)]);
    let lower = text.to_ascii_lowercase();
    if let Some(start) = lower.find("<title").and_then(|at| lower[at..].find('>').map(|end| at + end + 1))
        && let Some(len) = lower[start..].find("</title")
    {
        let title = text[start..start + len].trim();
        if !title.is_empty() {
            return title.to_owned();
        }
    }
    let mut out = String::new();
    let mut rest = text.as_ref();
    let mut lower_rest = lower.as_str();
    while out.chars().count() < 400 {
        let Some(open) = rest.find('<') else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..open]);
        out.push(' ');
        // Scripts and styles are code, not text a person reads.
        let skip = ["<script", "<style"].iter().find(|tag| lower_rest[open..].starts_with(**tag)).map(|tag| {
            let close = format!("</{}", &tag[1..]);
            lower_rest[open..].find(&close).map_or(rest.len(), |end| open + end)
        });
        let from = skip.unwrap_or(open);
        let Some(close) = lower_rest[from..].find('>') else { break };
        rest = &rest[from + close + 1..];
        lower_rest = &lower_rest[from + close + 1..];
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
