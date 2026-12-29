//! Throws damaged data at every parser. Set `FUZZ_ROUNDS` to run for longer.

use bitcoin::consensus::{deserialize, serialize};
use bitcoin::script::Builder;
use bitcoin::{ScriptBuf, Transaction};
use detect::file::{self, FileType};
use detect::testing::*;
use detect::{Encoding, join, scan_tx, stream, text};
use image::ImageFormat;

fn rounds(default: usize) -> usize {
    std::env::var("FUZZ_ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(default)
}

fn damage(data: &mut Vec<u8>, random: &mut Random) {
    for _ in 0..=random.below(6) {
        if data.is_empty() {
            return;
        }
        let at = random.below(data.len());
        match random.below(5) {
            0 => data.truncate(at),
            1 => data[at] = random.word() as u8,
            2 => data[at] = [0, 0xFF, 0x7F, 0x80, 0x4E][random.below(5)],
            3 => {
                let extra = random.below(20);
                let extra = random.bytes(extra);
                data.splice(at..at, extra);
            }
            _ => drop(data.drain(at..(at + 1 + random.below(30)).min(data.len()))),
        }
    }
}

/// Reads everything the server could read from a transaction.
fn exercise(tx: &Transaction) {
    let scan = scan_tx(tx);
    for finding in &scan.findings {
        let stream = stream(tx, finding.source).expect("a finding's source can always be read again");
        assert!(finding.end() as usize <= stream.data.len());
        for span in stream.locate(finding.start, finding.len) {
            let field = span.field.bytes(tx).unwrap();
            assert!((span.start + span.len) as usize <= field.len());
        }
        join::decompress(&stream.data, Encoding::Brotli);
    }
    if let Some((source, start, len)) = join::payload(tx) {
        assert!(stream(tx, source).unwrap().data.len() >= start + len);
    }
}

#[test]
fn files_never_crash() {
    let picture = picture(16, 1);
    let mut samples: Vec<Vec<u8>> = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::WebP]
        .iter()
        .map(|f| encoded(&picture, *f))
        .collect();
    samples.extend([
        pdf("x"),
        gzip(b"some text to compress"),
        b"7z\xBC\xAF\x27\x1C".repeat(9),
        b"PK\x03\x04".repeat(20),
        include_bytes!("data/picture.avif").to_vec(),
    ]);
    let mut random = Random::new(1);
    for _ in 0..rounds(4000) {
        let mut data = samples[random.below(samples.len())].clone();
        damage(&mut data, &mut random);
        if let Some(kind) = FileType::identify(&data) {
            kind.check(&data);
        }
        file::find(&data);
        file::header(&data);
        join::assess(&data);
        detect::image::preview(&data);
        text::runs(&data, 4).iter().for_each(|r| {
            text::judge(&String::from_utf8_lossy(&data[r.start..r.start + r.len]), true);
        });
        join::txids(&data, 10);
    }
}

#[test]
fn transactions_never_crash() {
    let input = some_txid(1);
    let image = png(20, 1);
    let sample = |outputs| serialize(&tx(&[(input, 0)], outputs));
    let samples = [
        sample(in_addresses(&with_checksum(&image))),
        sample(in_script_hashes(&image)),
        sample(in_keys(&image)),
        sample(counterparty_multisig(input, b"\x14STAMP:aGVsbG8gdGhlcmUgZnJpZW5k")),
        sample(stamp_record(input, b"{\"p\":\"src-20\"}")),
        serialize(&inscription(input, "image/png", &image)),
        serialize(&bitcoin::constants::genesis_block(bitcoin::Network::Bitcoin).txdata[0]),
    ];
    let mut random = Random::new(2);
    for _ in 0..rounds(20_000) {
        let mut data = samples[random.below(samples.len())].clone();
        damage(&mut data, &mut random);
        if let Ok(tx) = deserialize::<Transaction>(&data) {
            exercise(&tx);
        }
        let _ = deserialize::<bitcoin::Block>(&data);
    }
}

#[test]
fn scripts_never_crash() {
    let mut random = Random::new(3);
    let envelope = envelope(Builder::new(), "text/plain", &[(9, b"br".to_vec())], b"hello").into_script().into_bytes();
    for _ in 0..rounds(20_000) {
        let len = random.below(200);
        let mut script = if random.below(2) == 0 { random.bytes(len) } else { envelope.clone() };
        damage(&mut script, &mut random);
        let mut tx = tx(&[(some_txid(4), 0)], vec![(546, ScriptBuf::from_bytes(script.clone()))]);
        tx.input[0].script_sig = ScriptBuf::from_bytes(script.clone());
        tx.input[0].witness = bitcoin::Witness::from_slice(&[script.clone(), script, vec![0xC0; 33]]);
        exercise(&tx);
    }
}
