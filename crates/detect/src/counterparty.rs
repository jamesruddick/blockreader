use bitcoin::Transaction;
use bitcoin::hashes::Hash;
use bitcoin::opcodes::all::{OP_CHECKMULTISIG, OP_CHECKSIG, OP_PUSHNUM_1};

use crate::arc4::arc4;
use crate::file::FileType;
use crate::source::{Field, Group, Source, Span, Stream, pushes, stream};

const PREFIX: &[u8] = b"CNTRPRTY";
const STAMP: &[u8] = b"stamp:";
/// Counterparty never sends more than this to an address that only carries data.
const DUST: u64 = 10_000;

fn key(tx: &Transaction) -> Option<Vec<u8>> {
    let mut key = tx.input.first()?.previous_output.txid.to_byte_array().to_vec();
    key.reverse();
    Some(key)
}

/// Unscrambles `data` if the marker follows a leading length byte.
fn counted(key: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    let head = data.get(..PREFIX.len() + 1)?;
    let plain = &head[1..] == PREFIX;
    if !plain && &arc4(key, head)[1..] != PREFIX {
        return None;
    }
    let text = if plain { data.to_vec() } else { arc4(key, data) };
    let len = (text[0] as usize).min(text.len() - 1);
    text.get(1 + PREFIX.len()..=len).map(<[u8]>::to_vec)
}

/// Joins and unscrambles the Counterparty message in a transaction.
///
/// The marker's place depends on the format: first in `OP_RETURN`, and after a length byte in
/// addresses and multisig keys.
pub fn message(tx: &Transaction) -> Option<Stream> {
    let key = key(tx)?;
    let mut data = Vec::new();
    let mut spans = Vec::new();
    for (i, output) in tx.output.iter().enumerate() {
        let raw = output.script_pubkey.as_bytes();
        let field = Field::Output(i as u32);
        let whole = Span { field, start: 0, len: raw.len() as u32 };
        let part = if output.script_pubkey.is_op_return() {
            pushes(raw).next().and_then(|(_, p)| {
                let head = p.get(..PREFIX.len())?;
                (arc4(&key, head) == PREFIX).then(|| arc4(&key, p)[PREFIX.len()..].to_vec())
            })
        } else if raw.last() == Some(&OP_CHECKSIG.to_u8()) {
            (output.script_pubkey.is_p2pkh() && output.value.to_sat() <= DUST)
                .then(|| counted(&key, &raw[3..23]))
                .flatten()
        } else if raw.last() == Some(&OP_CHECKMULTISIG.to_u8()) {
            let keys: Vec<_> = pushes(raw).map(|(_, p)| p).filter(|p| p.len() >= 2).collect();
            let joined = match keys.as_slice() {
                [first, _] => first[1..first.len() - 1].to_vec(),
                [first, second, _] => [&first[1..first.len() - 1], &second[1..second.len() - 1]].concat(),
                _ => Vec::new(),
            };
            // Before scrambling was introduced, the second of two keys held the data as it was.
            counted(&key, &joined).or_else(|| match keys.as_slice() {
                [_, second] if second.get(1..9) == Some(PREFIX) => counted(&key, second),
                _ => None,
            })
        } else {
            None
        };
        if let Some(part) = part {
            data.extend(part);
            spans.push(whole);
        }
    }
    (!data.is_empty()).then(|| Stream::decoded(data, spans))
}

pub fn message_type(data: &[u8]) -> Option<(&'static str, usize)> {
    let (id, len) = match data {
        [0, a, b, c, ..] => (u32::from_be_bytes([0, *a, *b, *c]), 4),
        [id, ..] => (u32::from(*id), 1),
        [] => return None,
    };
    let name = match id {
        0 => "Send",
        2 => "Send",
        3 => "Multi-send",
        4 => "Sweep",
        10 => "Order",
        11 => "Payment",
        12 => "Dispenser",
        13 => "Dispense",
        20..=23 => "Asset issuance",
        30 => "Broadcast",
        40 => "Bet",
        50 => "Dividend",
        60 => "Burn",
        70 => "Cancel",
        80 | 81 => "Rock, paper, scissors",
        90 => "Fair minter",
        91 => "Fair mint",
        100..=102 => "Asset move",
        110 => "Destroy",
        _ => return None,
    };
    Some((name, len))
}

pub const BROADCAST: &str = "Broadcast";

fn find_stamp(data: &[u8]) -> Option<usize> {
    data.windows(STAMP.len()).position(|w| w.eq_ignore_ascii_case(STAMP)).map(|at| at + STAMP.len())
}

pub fn mentions_stamp(data: &[u8]) -> bool {
    find_stamp(data).is_some()
}

fn base64(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0);
    for byte in data {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'\r' | b'\n' => continue,
            _ => break,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    out
}

/// The older stamp format: an image as Base64 in an asset description.
pub fn stamp_image(tx: &Transaction) -> Option<Stream> {
    let message = message(tx)?;
    let mut text = &message.data[find_stamp(&message.data)?..];
    let marker = b"base64,";
    if let Some(at) = text.windows(marker.len()).take(100).position(|w| w == marker) {
        text = &text[at + marker.len()..];
    }
    let image = base64(text);
    (image.len() >= 8).then(|| Stream::decoded(image, message.spans))
}

/// Reads the length in front of a file stored in P2WSH outputs, as described in CIP-33.
///
/// The length takes 2 bytes, but encoders wrote longer ones as 5 or 6 hex digits, which leaves the
/// file half a byte out of line.
fn unpack(data: &[u8]) -> Option<Vec<u8>> {
    let zeros = |rest: &[u8]| rest.iter().all(|b| *b == 0);
    let len = usize::from(u16::from_be_bytes(data.get(..2)?.try_into().unwrap()));
    if let Some(body) = data.get(2..2 + len)
        && len > 0
        && data.len() - 2 - len < 32
        && zeros(&data[2 + len..])
    {
        return Some(body.to_vec());
    }
    let digit = |i: usize| data.get(i / 2).map(|b| if i.is_multiple_of(2) { b >> 4 } else { b & 15 });
    for (width, smallest) in [(5, 0x1_0000), (6, 0x10_0000)] {
        let len = (0..width).try_fold(0usize, |n, i| Some(n << 4 | digit(i)? as usize))?;
        let end = width + 2 * len;
        if len < smallest || end > data.len() * 2 || (end..data.len() * 2).any(|i| digit(i) != Some(0)) {
            continue;
        }
        return (0..len).map(|i| Some(digit(width + 2 * i)? << 4 | digit(width + 2 * i + 1)?)).collect();
    }
    None
}

fn script_outputs(tx: &Transaction) -> Option<(Vec<u8>, Vec<Span>)> {
    if !tx.output.iter().any(|o| o.script_pubkey.is_p2wsh()) {
        return None;
    }
    let raw = stream(tx, Source::Outputs { group: Group::ScriptHashes, equal: false })?;
    // Real script addresses can sit around the data, so also try only the equal-value outputs.
    unpack(&raw.data).map(|d| (d, raw.spans)).or_else(|| {
        let raw = stream(tx, Source::Outputs { group: Group::ScriptHashes, equal: true })?;
        unpack(&raw.data).map(|d| (d, raw.spans))
    })
}

pub fn stamp_outputs(tx: &Transaction) -> Option<Stream> {
    let (data, spans) = script_outputs(tx)?;
    let marked = || message(tx).is_some_and(|m| mentions_stamp(&m.data));
    (!data.starts_with(STAMP) && (FileType::identify(&data).is_some() || marked()))
        .then(|| Stream::decoded(data, spans))
}

/// A `stamp:` record, such as SRC-20, in scrambled multisig keys or plain P2WSH outputs.
pub fn stamp_record(tx: &Transaction) -> Option<Stream> {
    if let Some((data, spans)) = script_outputs(tx)
        && let Some(record) = data.strip_prefix(STAMP)
    {
        return Some(Stream::decoded(record.to_vec(), spans));
    }
    let mut joined = Vec::new();
    let mut spans = Vec::new();
    for (i, output) in tx.output.iter().enumerate() {
        let raw = output.script_pubkey.as_bytes();
        if raw.last() != Some(&OP_CHECKMULTISIG.to_u8()) || raw.first() != Some(&OP_PUSHNUM_1.to_u8()) {
            continue;
        }
        let keys: Vec<_> = pushes(raw).filter(|(_, p)| p.len() == 33).collect();
        if keys.len() != 3 {
            continue;
        }
        for (at, key) in &keys[..2] {
            joined.extend(&key[1..32]);
            spans.push(Span { field: Field::Output(i as u32), start: *at as u32, len: 33 });
        }
    }
    let key = key(tx)?;
    let head = 2 + STAMP.len();
    if arc4(&key, joined.get(..head)?)[2..] != *STAMP {
        return None;
    }
    let text = arc4(&key, &joined);
    let len = usize::from(u16::from_be_bytes([text[0], text[1]]));
    let record = text.get(head..(2 + len).min(text.len()))?;
    let end = record.iter().rposition(|b| *b != 0)? + 1;
    Some(Stream::decoded(record[..end].to_vec(), spans))
}
