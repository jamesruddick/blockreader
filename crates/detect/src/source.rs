use std::fmt;
use std::str::FromStr;

use bitcoin::opcodes::all::{OP_CHECKMULTISIG, OP_CHECKSIG, OP_RETURN};
use bitcoin::script::{Instruction, Script};
use bitcoin::{Transaction, TxOut};

use crate::{counterparty, ordinals};

/// One raw field of a transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Input(u32),
    Witness(u32, u32),
    Output(u32),
}

impl Field {
    pub fn bytes<'a>(&self, tx: &'a Transaction) -> Option<&'a [u8]> {
        match *self {
            Self::Input(i) => tx.input.get(i as usize).map(|t| t.script_sig.as_bytes()),
            Self::Witness(i, n) => tx.input.get(i as usize).and_then(|t| t.witness.nth(n as usize)),
            Self::Output(i) => tx.output.get(i as usize).map(|t| t.script_pubkey.as_bytes()),
        }
    }
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(i) => write!(f, "in.{i}"),
            Self::Witness(i, n) => write!(f, "wit.{i}.{n}"),
            Self::Output(i) => write!(f, "out.{i}"),
        }
    }
}

impl FromStr for Field {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let mut parts = text.split('.');
        let name = parts.next().ok_or(())?;
        let mut number = || parts.next().and_then(|p| p.parse::<u32>().ok()).ok_or(());
        let field = match name {
            "in" => Self::Input(number()?),
            "wit" => Self::Witness(number()?, number()?),
            "out" => Self::Output(number()?),
            _ => return Err(()),
        };
        parts.next().is_none().then_some(field).ok_or(())
    }
}

/// Which outputs are read together as one piece of data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    /// 20-byte P2PKH and P2SH hashes.
    Hashes,
    /// 20-byte P2PKH hashes only.
    KeyHashes,
    /// 20-byte P2WPKH programs.
    WitnessKeyHashes,
    /// 32-byte P2WSH programs.
    ScriptHashes,
    /// 32-byte P2TR keys.
    Taproot,
    /// Whole public keys.
    Keys,
    /// Public keys without their first byte.
    KeysTail,
    /// Public keys without their first and last byte.
    KeysMiddle,
    /// Every push of 20 bytes or more.
    Pushes,
    /// `OP_RETURN` data.
    Returns,
}

impl Group {
    const NAMES: [(Self, &'static str); 10] = [
        (Self::Hashes, "hashes"),
        (Self::KeyHashes, "keyhashes"),
        (Self::WitnessKeyHashes, "wkeyhashes"),
        (Self::ScriptHashes, "scripthashes"),
        (Self::Taproot, "taproot"),
        (Self::Keys, "keys"),
        (Self::KeysTail, "keystail"),
        (Self::KeysMiddle, "keysmid"),
        (Self::Pushes, "pushes"),
        (Self::Returns, "returns"),
    ];

    pub fn all() -> impl Iterator<Item = Self> {
        Self::NAMES.iter().map(|(g, _)| *g)
    }
}

/// Names a run of bytes that can be rebuilt from the transaction at any time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// A field as it is stored.
    Raw(Field),
    /// The pushed data inside a script field.
    Pushes(Field),
    /// Data spread over outputs. `equal` keeps only those with the most common value, which leaves
    /// out change.
    Outputs { group: Group, equal: bool },
    /// Pushed data from all input scripts, without signatures and keys.
    Inputs,
    /// Pushed data inside the redeem scripts of all inputs.
    Redeem,
    /// An Ordinals body: input number, then position within that input.
    Inscription(u32, u32),
    /// An unscrambled Counterparty message.
    Counterparty,
    /// The image inside a Counterparty stamp record.
    Stamp,
    /// A file stored in P2WSH outputs.
    StampOutputs,
    /// A `stamp:` record stored in multisig keys or P2WSH outputs.
    StampRecord,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Raw(field) => write!(f, "raw:{field}"),
            Self::Pushes(field) => write!(f, "push:{field}"),
            Self::Outputs { group, equal } => {
                let name = Group::NAMES.iter().find(|(g, _)| g == group).unwrap().1;
                write!(f, "outs:{name}{}", if *equal { "=" } else { "" })
            }
            Self::Inputs => f.write_str("ins"),
            Self::Redeem => f.write_str("redeem"),
            Self::Inscription(i, n) => write!(f, "insc:{i}.{n}"),
            Self::Counterparty => f.write_str("cp"),
            Self::Stamp => f.write_str("stamp"),
            Self::StampOutputs => f.write_str("olga"),
            Self::StampRecord => f.write_str("srec"),
        }
    }
}

impl FromStr for Source {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let (name, rest) = text.split_once(':').unwrap_or((text, ""));
        Ok(match name {
            "raw" => Self::Raw(rest.parse()?),
            "push" => Self::Pushes(rest.parse()?),
            "outs" => {
                let (rest, equal) = rest.strip_suffix('=').map_or((rest, false), |r| (r, true));
                let group = Group::NAMES.iter().find(|(_, n)| *n == rest).ok_or(())?.0;
                Self::Outputs { group, equal }
            }
            "ins" => Self::Inputs,
            "redeem" => Self::Redeem,
            "insc" => {
                let (i, n) = rest.split_once('.').ok_or(())?;
                Self::Inscription(i.parse().map_err(|_| ())?, n.parse().map_err(|_| ())?)
            }
            "cp" => Self::Counterparty,
            "stamp" => Self::Stamp,
            "olga" => Self::StampOutputs,
            "srec" => Self::StampRecord,
            _ => return Err(()),
        })
    }
}

/// Where part of a stream came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub field: Field,
    pub start: u32,
    pub len: u32,
}

/// Bytes gathered from one or more fields, remembering where each part came from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stream {
    pub data: Vec<u8>,
    pub spans: Vec<Span>,
}

impl Stream {
    pub(crate) fn push(&mut self, field: Field, start: usize, data: &[u8]) {
        if !data.is_empty() {
            self.data.extend_from_slice(data);
            self.spans.push(Span { field, start: start as u32, len: data.len() as u32 });
        }
    }

    /// A stream whose bytes were decoded, so its spans only say which fields were involved.
    pub(crate) fn decoded(data: Vec<u8>, spans: Vec<Span>) -> Self {
        Self { data, spans }
    }

    /// Whether spans line up with the data byte for byte.
    fn is_direct(&self) -> bool {
        self.spans.iter().map(|s| s.len as usize).sum::<usize>() == self.data.len()
    }

    /// The parts of the original fields that hold `start..start + len`.
    pub fn locate(&self, start: u32, len: u32) -> Vec<Span> {
        if !self.is_direct() {
            return self.spans.clone();
        }
        let end = start.saturating_add(len);
        let mut at = 0;
        let mut found = Vec::new();
        for span in &self.spans {
            let (from, to) = (at.max(start), (at + span.len).min(end));
            if from < to {
                found.push(Span { field: span.field, start: span.start + from - at, len: to - from });
            }
            at += span.len;
        }
        found
    }
}

/// Pushed data in a script, with its position. Stops at the first malformed push.
pub(crate) fn pushes(script: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    let base = script.as_ptr() as usize;
    Script::from_bytes(script).instructions().map_while(Result::ok).filter_map(move |i| match i {
        Instruction::PushBytes(p) if !p.is_empty() => Some((p.as_bytes().as_ptr() as usize - base, p.as_bytes())),
        _ => None,
    })
}

pub(crate) fn is_signature(data: &[u8]) -> bool {
    match data.len() {
        8..=73 => {
            data[0] == 0x30 && data[1] as usize + 3 >= data.len() && data[1] as usize + 2 <= data.len() && data[2] == 2
        }
        _ => false,
    }
}

pub(crate) fn looks_like_key(data: &[u8]) -> bool {
    matches!((data.len(), data.first()), (33, Some(2 | 3)) | (65, Some(4 | 6 | 7)))
}

/// The keys in a pay-to-pubkey or bare multisig script.
pub(crate) fn output_keys(script: &[u8]) -> Vec<(usize, &[u8])> {
    let Some(&last) = script.last() else { return Vec::new() };
    if last != OP_CHECKSIG.to_u8() && last != OP_CHECKMULTISIG.to_u8() {
        return Vec::new();
    }
    if last == OP_CHECKSIG.to_u8() && !matches!((script.len(), script[0]), (35, 33) | (67, 65)) {
        return Vec::new();
    }
    pushes(script).filter(|(_, p)| matches!(p.len(), 33 | 65)).collect()
}

fn is_return(script: &[u8]) -> bool {
    script.first() == Some(&OP_RETURN.to_u8())
}

fn add_output(stream: &mut Stream, group: Group, index: usize, output: &TxOut) {
    let field = Field::Output(index as u32);
    let script = &output.script_pubkey;
    let raw = script.as_bytes();
    let mut take = |from: usize, to: usize| stream.push(field, from, &raw[from..to]);
    match group {
        Group::Hashes if script.is_p2pkh() => take(3, 23),
        Group::Hashes if script.is_p2sh() => take(2, 22),
        Group::KeyHashes if script.is_p2pkh() => take(3, 23),
        Group::WitnessKeyHashes if script.is_p2wpkh() => take(2, 22),
        Group::ScriptHashes if script.is_p2wsh() => take(2, 34),
        Group::Taproot if script.is_p2tr() => take(2, 34),
        Group::Keys => output_keys(raw).iter().for_each(|(at, k)| take(*at, at + k.len())),
        Group::KeysTail => output_keys(raw).iter().for_each(|(at, k)| take(at + 1, at + k.len())),
        Group::KeysMiddle => output_keys(raw).iter().for_each(|(at, k)| take(at + 1, at + k.len() - 1)),
        Group::Pushes if !is_return(raw) => {
            pushes(raw).filter(|(_, p)| p.len() >= 20).for_each(|(at, p)| take(at, at + p.len()));
        }
        Group::Returns if is_return(raw) => {
            let mut any = false;
            for (at, p) in pushes(raw) {
                any = true;
                take(at, at + p.len());
            }
            if !any && raw.len() > 1 {
                take(1, raw.len());
            }
        }
        _ => {}
    }
}

/// The value shared by most outputs, if at least two share one.
pub(crate) fn common_value(tx: &Transaction) -> Option<(u64, usize)> {
    let mut values: Vec<u64> = tx.output.iter().map(|o| o.value.to_sat()).collect();
    values.sort_unstable();
    values.chunk_by(|a, b| a == b).map(|c| (c[0], c.len())).max_by_key(|(_, n)| *n).filter(|(_, n)| *n >= 2)
}

/// Rebuilds the bytes a source names.
pub fn stream(tx: &Transaction, source: Source) -> Option<Stream> {
    let mut out = Stream::default();
    match source {
        Source::Raw(field) => out.push(field, 0, field.bytes(tx)?),
        Source::Pushes(field) => pushes(field.bytes(tx)?).for_each(|(at, p)| out.push(field, at, p)),
        Source::Outputs { group, equal } => {
            let value = if equal { Some(common_value(tx)?.0) } else { None };
            for (i, output) in tx.output.iter().enumerate() {
                if value.is_none_or(|v| v == output.value.to_sat()) {
                    add_output(&mut out, group, i, output);
                }
            }
        }
        Source::Inputs => {
            for (i, input) in tx.input.iter().enumerate() {
                for (at, p) in pushes(input.script_sig.as_bytes()) {
                    if !is_signature(p) && !looks_like_key(p) {
                        out.push(Field::Input(i as u32), at, p);
                    }
                }
            }
        }
        Source::Redeem => {
            for (i, input) in tx.input.iter().enumerate() {
                let Some((base, redeem)) = pushes(input.script_sig.as_bytes()).last() else { continue };
                for (at, p) in pushes(redeem) {
                    if p.len() > 2 && !looks_like_key(p) {
                        out.push(Field::Input(i as u32), base + at, p);
                    }
                }
            }
        }
        Source::Inscription(input, n) => return ordinals::body(tx, input, n),
        Source::Counterparty => return counterparty::message(tx),
        Source::Stamp => return counterparty::stamp_image(tx),
        Source::StampOutputs => return counterparty::stamp_outputs(tx),
        Source::StampRecord => return counterparty::stamp_record(tx),
    }
    (!out.data.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        let mut sources = vec![
            Source::Raw(Field::Input(3)),
            Source::Pushes(Field::Witness(1, 2)),
            Source::Raw(Field::Output(9)),
            Source::Inputs,
            Source::Redeem,
            Source::Inscription(4, 5),
            Source::Counterparty,
            Source::Stamp,
            Source::StampOutputs,
            Source::StampRecord,
        ];
        for group in Group::all() {
            sources.extend([false, true].map(|equal| Source::Outputs { group, equal }));
        }
        for source in sources {
            assert_eq!(source.to_string().parse(), Ok(source));
        }
        for bad in ["", "raw:", "raw:in", "raw:in.1.2", "wit.1", "outs:nope", "insc:1"] {
            assert!(bad.parse::<Source>().is_err(), "{bad}");
        }
    }
}
