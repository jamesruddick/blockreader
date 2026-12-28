use bitcoin::Transaction;
use bitcoin::hashes::Hash;
use bitcoin::opcodes::all::{OP_ENDIF, OP_IF, OP_PUSHNUM_1, OP_PUSHNUM_16, OP_PUSHNUM_NEG1};
use bitcoin::script::{Instruction, Script};

use crate::finding::Encoding;
use crate::source::{Field, Stream};

/// The bytes every envelope starts with: `OP_FALSE OP_IF PUSH3 "ord"`.
const START: &[u8] = &[0x00, 0x63, 0x03, b'o', b'r', b'd'];

const TAG_CONTENT_TYPE: &[u8] = &[1];
const TAG_ENCODING: &[u8] = &[9];
const TAG_DELEGATE: &[u8] = &[11];

#[derive(Default)]
pub struct Envelope {
    pub content_type: Option<Vec<u8>>,
    pub encoding: Option<Vec<u8>>,
    pub delegate: Option<String>,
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
