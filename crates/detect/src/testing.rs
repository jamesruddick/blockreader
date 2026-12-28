//! Hides made-up data in transactions the way real uploaders do.

use std::io::{Cursor, Write};

use bitcoin::absolute::LockTime;
use bitcoin::hashes::Hash;
use bitcoin::opcodes::OP_FALSE;
use bitcoin::opcodes::all::{
    OP_CHECKMULTISIG, OP_CHECKSIG, OP_DUP, OP_ENDIF, OP_EQUALVERIFY, OP_HASH160, OP_IF, OP_PUSHNUM_1, OP_RETURN,
};
use bitcoin::script::{Builder, PushBytesBuf};
use bitcoin::{Amount, OutPoint, ScriptBuf, Sequence, Transaction, TxIn, TxOut, Txid, Witness, transaction};
use image::{ImageFormat, Rgb, RgbImage};

use crate::arc4::arc4;
use crate::file::crc32;

/// A small repeatable random number generator.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn word(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        (self.word() >> 16) as usize % limit
    }

    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| (self.word() >> 32) as u8).collect()
    }
}

fn push(builder: Builder, data: &[u8]) -> Builder {
    builder.push_slice(PushBytesBuf::try_from(data.to_vec()).expect("test pushes are small"))
}

pub fn tx(inputs: &[(Txid, u32)], outputs: Vec<(u64, ScriptBuf)>) -> Transaction {
    let input = inputs
        .iter()
        .map(|&(txid, vout)| TxIn {
            previous_output: OutPoint { txid, vout },
            script_sig: ScriptBuf::new(),
            sequence: Sequence::MAX,
            witness: Witness::new(),
        })
        .collect();
    let output = outputs.into_iter().map(|(v, s)| TxOut { value: Amount::from_sat(v), script_pubkey: s }).collect();
    Transaction { version: transaction::Version::TWO, lock_time: LockTime::ZERO, input, output }
}

pub fn some_txid(seed: u64) -> Txid {
    Txid::from_slice(&Random::new(seed).bytes(32)).unwrap()
}

pub fn p2pkh(hash: &[u8]) -> ScriptBuf {
    let start = Builder::new().push_opcode(OP_DUP).push_opcode(OP_HASH160);
    push(start, hash).push_opcode(OP_EQUALVERIFY).push_opcode(OP_CHECKSIG).into_script()
}

/// An ordinary payment to a real-looking address.
pub fn change(seed: u64) -> (u64, ScriptBuf) {
    (1_000_000 + seed, p2pkh(&Random::new(seed ^ 0xC4A6E).bytes(20)))
}

fn padded(data: &[u8], size: usize) -> impl Iterator<Item = Vec<u8>> {
    data.chunks(size).map(move |c| {
        let mut c = c.to_vec();
        c.resize(size, 0);
        c
    })
}

pub fn in_addresses(data: &[u8]) -> Vec<(u64, ScriptBuf)> {
    padded(data, 20).map(|c| (546, p2pkh(&c))).collect()
}

pub fn in_script_hashes(data: &[u8]) -> Vec<(u64, ScriptBuf)> {
    padded(data, 32).map(|c| (330, push(Builder::new().push_opcode(OP_FALSE), &c).into_script())).collect()
}

/// Whole 65-byte keys, three to an output.
pub fn in_keys(data: &[u8]) -> Vec<(u64, ScriptBuf)> {
    let keys: Vec<Vec<u8>> = padded(data, 65).collect();
    keys.chunks(3)
        .map(|keys| {
            let script = keys.iter().fold(Builder::new().push_int(1), |b, k| push(b, k));
            (10_000, script.push_int(keys.len() as i64).push_opcode(OP_CHECKMULTISIG).into_script())
        })
        .collect()
}

pub fn op_return(data: &[u8]) -> (u64, ScriptBuf) {
    (0, push(Builder::new().push_opcode(OP_RETURN), data).into_script())
}

/// Puts a length and CRC32 in front, as the 2013 uploader did.
pub fn with_checksum(data: &[u8]) -> Vec<u8> {
    [&(data.len() as u32).to_le_bytes(), &crc32(data).to_le_bytes(), data].concat()
}

fn key(txid: Txid) -> Vec<u8> {
    let mut key = txid.to_byte_array().to_vec();
    key.reverse();
    key
}

pub fn counterparty_return(first_input: Txid, message: &[u8]) -> (u64, ScriptBuf) {
    op_return(&arc4(&key(first_input), &[b"CNTRPRTY", message].concat()))
}

/// Two 33-byte data keys and a real one per output.
fn multisig(first: &[u8], second: &[u8]) -> (u64, ScriptBuf) {
    let wrap = |data: &[u8]| [&[2], data, &[7]].concat();
    let real = [
        &[2u8][..],
        &[
            0x79, 0xBE, 0x66, 0x7E, 0xF9, 0xDC, 0xBB, 0xAC, 0x55, 0xA0, 0x62, 0x95, 0xCE, 0x87, 0x0B, 0x07, 0x02, 0x9B,
            0xFC, 0xDB, 0x2D, 0xCE, 0x28, 0xD9, 0x59, 0xF2, 0x81, 0x5B, 0x16, 0xF8, 0x17, 0x98,
        ],
    ]
    .concat();
    let script = push(push(push(Builder::new().push_int(1), &wrap(first)), &wrap(second)), &real);
    (7800, script.push_int(3).push_opcode(OP_CHECKMULTISIG).into_script())
}

pub fn counterparty_multisig(first_input: Txid, message: &[u8]) -> Vec<(u64, ScriptBuf)> {
    message
        .chunks(53)
        .map(|part| {
            let mut data = vec![part.len() as u8 + 8];
            data.extend(b"CNTRPRTY");
            data.extend(part);
            data.resize(62, 0);
            let data = arc4(&key(first_input), &data);
            multisig(&data[..31], &data[31..])
        })
        .collect()
}

pub fn stamp_record(first_input: Txid, record: &[u8]) -> Vec<(u64, ScriptBuf)> {
    let body = [b"stamp:", record].concat();
    let mut data = [&(body.len() as u16).to_be_bytes()[..], &body].concat();
    data.resize(data.len().div_ceil(62) * 62, 0);
    arc4(&key(first_input), &data).chunks(62).map(|c| multisig(&c[..31], &c[31..])).collect()
}

pub fn base64(data: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    data.chunks(3)
        .flat_map(|c| {
            let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
            (0..4).map(move |i| if i <= c.len() { LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
        })
        .collect()
}

/// One Ordinals envelope. `tags` are extra tag and value pairs.
pub fn envelope(builder: Builder, mime: &str, tags: &[(u8, Vec<u8>)], body: &[u8]) -> Builder {
    let mut script = push(builder.push_opcode(OP_FALSE).push_opcode(OP_IF), b"ord");
    if !mime.is_empty() {
        script = push(push(script, &[1]), mime.as_bytes());
    }
    for (tag, value) in tags {
        script = push(push(script, &[*tag]), value);
    }
    if !body.is_empty() {
        script = script.push_opcode(OP_FALSE);
        script = body.chunks(520).fold(script, push);
    }
    script.push_opcode(OP_ENDIF)
}

/// Puts a script in the first input as a Taproot script spend.
pub fn reveal(mut tx: Transaction, script: Builder) -> Transaction {
    let script = push(script, &[9; 32]).push_opcode(OP_CHECKSIG).into_script();
    let control = [&[0xC0][..], &[8; 32]].concat();
    tx.input[0].witness = Witness::from_slice(&[vec![1; 64], script.into_bytes(), control]);
    tx
}

pub fn inscription(input: Txid, mime: &str, body: &[u8]) -> Transaction {
    reveal(tx(&[(input, 0)], vec![change(1)]), envelope(Builder::new(), mime, &[], body))
}

/// A made-up picture that does not compress well, so it can be split into many pieces.
pub fn picture(side: u32, seed: u64) -> RgbImage {
    let mut random = Random::new(seed);
    let (a, b) = (random.below(200) as u32, random.below(200) as u32);
    RgbImage::from_fn(side, side, |x, y| {
        let wave = ((x * a / side) ^ (y * b / side)) as u8;
        let grain = (random.word() >> 60) as u8;
        Rgb([wave.wrapping_add(grain), (x * 255 / side) as u8, (y * 255 / side) as u8 ^ grain])
    })
}

pub fn encoded(image: &RgbImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}

pub fn png(side: u32, seed: u64) -> Vec<u8> {
    encoded(&picture(side, seed), ImageFormat::Png)
}

pub fn gzip(data: &[u8]) -> Vec<u8> {
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    out.write_all(data).unwrap();
    out.finish().unwrap()
}

pub fn brotli(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    brotli::CompressorWriter::new(&mut out, 4096, 9, 22).write_all(data).unwrap();
    out
}

pub fn pdf(text: &str) -> Vec<u8> {
    let body = format!("%PDF-1.4\n1 0 obj\n<< /Title ({text}) >>\nendobj\n");
    let at = body.len();
    format!("{body}xref\n0 1\n0000000000 65535 f \ntrailer\n<< /Size 1 >>\nstartxref\n{at}\n%%EOF\n").into_bytes()
}

/// A script that is only an opcode, for outputs nobody reads.
pub fn anyone() -> ScriptBuf {
    Builder::new().push_opcode(OP_PUSHNUM_1).into_script()
}
