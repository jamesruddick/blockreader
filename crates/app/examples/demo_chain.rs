//! Writes a small made-up blockchain for trying out the page and for its tests.
//!
//! `cargo run --example demo_chain -- FOLDER [FILES...]`
//!
//! Extra raw block or transaction files are added as further blocks, which is a quick way to try a
//! real transaction. Then run: `blockreader --blocks FOLDER --network regtest`
//!
//! Two more blocks are left in FOLDER/later. Copy that file into FOLDER to see new blocks arrive.

use std::path::Path;

use bitcoin::consensus::deserialize;
use bitcoin::script::Builder;
use bitcoin::{Block, NetworkKind, PrivateKey, Transaction, Txid};
use chain::testing::{Folder, genesis, mine};
use detect::testing::*;
use image::ImageFormat;

const FILLER: u32 = 2600;
const KEY: Option<[u8; 8]> = Some([7, 1, 8, 2, 9, 3, 6, 4]);

fn say(seed: u64, text: &str) -> Transaction {
    tx(&[(some_txid(seed), 0)], vec![change(seed), op_return(text.as_bytes())])
}

fn follow(previous: Txid, text: &str) -> Transaction {
    tx(&[(previous, 0)], vec![change(9), op_return(text.as_bytes())])
}

fn spread(data: &[u8], pieces: usize, seed: u64) -> Vec<Transaction> {
    let mut previous = some_txid(seed);
    data.chunks(data.len().div_ceil(pieces).next_multiple_of(20))
        .enumerate()
        .map(|(n, part)| {
            let tx = tx(&[(previous, 0)], [in_addresses(part), vec![change(seed + n as u64)]].concat());
            previous = tx.compute_txid();
            tx
        })
        .collect()
}

/// Interesting transactions and the height they go in.
fn contents() -> Vec<(u32, Transaction)> {
    let mut all = Vec::new();
    let art = "      /\\      \n     /  \\     \n    / /\\ \\    \n   / ____ \\   \n  /_/    \\_\\  \n ============ \n  the  peak   \n ============ ";
    for (height, text) in [
        (12, "Hello to whoever finds this in the far future"),
        (140, "For Nora, who taught me to look closer"),
        (141, "Happy birthday Dad, we all love you"),
        (322, "https://example.org/a-link-that-must-not-be-clickable"),
        (505, "<script>alert('harmless text')</script> is only text here"),
        (610, "Привет всем, кто это читает"),
        (742, "写给未来的人们：保持好奇心"),
        (801, "hidden\u{200b}\u{202e}marks can disguise what a message says"),
        (1210, art),
        (1500, "The bridge opens at noon and nobody is late"),
    ] {
        all.push((height, say(u64::from(height), text)));
    }
    // A private key and a mnemonic phrase, the way wallets get stuck in the chain.
    let secret = bitcoin::secp256k1::SecretKey::from_slice(&[0xE9; 32]).unwrap();
    all.push((1600, say(16, &PrivateKey::new(secret, NetworkKind::Main).to_wif())));
    let phrase = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    all.push((1601, say(17, &format!("{phrase} a passphrase of my own"))));
    all.push((1602, say(18, "的 的 的 的 的 的 的 的 的 的 的 在")));
    let long = "It was a quiet evening and the harbor lights were already on. ".repeat(40);
    all.push((230, tx(&[(some_txid(77), 0)], in_addresses(&with_checksum(long.as_bytes())))));

    let first = say(1700, "This is the first part of a longer story");
    let second = follow(first.compute_txid(), "and here the story goes on in another block");
    all.extend([(1700, first), (1704, second)]);

    let picture = |side, seed, format| encoded(&picture(side, seed), format);
    all.push((400, tx(&[(some_txid(40), 0)], in_keys(&with_checksum(&picture(64, 40, ImageFormat::Png))))));
    all.push((450, tx(&[(some_txid(41), 0)], in_script_hashes(&with_checksum(&pdf("A made-up paper"))))));
    for (n, part) in spread(&picture(72, 42, ImageFormat::Jpeg), 3, 4200).into_iter().enumerate() {
        all.push((900 + n as u32 * 7, part));
    }
    all.push((1100, spread(&picture(72, 43, ImageFormat::Png), 3, 4300).remove(0)));

    let image = picture(64, 44, ImageFormat::Png);
    let parts: Vec<Transaction> = image
        .chunks(4000)
        .enumerate()
        .map(|(n, part)| tx(&[(some_txid(4400 + n as u64), 0)], in_keys(&with_checksum(part))))
        .collect();
    let mut lines: Vec<String> = parts.iter().map(|p| p.compute_txid().to_string()).collect();
    lines.push(some_txid(4499).to_string());
    all.extend(parts.into_iter().enumerate().map(|(n, p)| (1300 + n as u32, p)));
    let list = format!("Fetch these in order\n{}\n", lines.join("\n"));
    all.push((1310, tx(&[(some_txid(45), 0)], in_keys(&with_checksum(list.as_bytes())))));

    let mut noise = Random::new(5).bytes(65 * 9);
    noise.chunks_mut(65).for_each(|k| k[0] = 4);
    all.push((1400, tx(&[(some_txid(46), 0)], in_keys(&noise))));
    let mut mystery = tx(&[(some_txid(47), 0)], vec![change(47)]);
    mystery.output.push(bitcoin::TxOut {
        value: bitcoin::Amount::ZERO,
        script_pubkey: bitcoin::ScriptBuf::from_bytes(
            [&[0x6A, 0x4D, 0x20, 0x4E][..], &Random::new(6).bytes(20_000)].concat(),
        ),
    });
    all.push((1401, mystery));

    let formats = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::WebP];
    for n in 0..24u32 {
        let format = formats[n as usize % 4];
        let body = picture(80 + n, u64::from(n) + 60, format);
        all.push((1800 + n * 20, inscription(some_txid(6000 + u64::from(n)), format.to_mime_type(), &body)));
    }
    let web = "<!doctype html><h1>An inscribed page</h1><script>document.title = 'x'</script>";
    all.push((1805, inscription(some_txid(6100), "text/html;charset=utf-8", web.as_bytes())));
    let poem = "Small stones remember\nthe long patience of rivers\nand say nothing back";
    let poem = inscription(some_txid(6101), "text/plain;charset=utf-8", poem.as_bytes());
    let id = [&poem.compute_txid()[..], &[0]].concat();
    all.push((1806, poem));
    let pointer = envelope(Builder::new(), "", &[(11, id)], b"");
    all.push((1850, reveal(tx(&[(some_txid(6102), 0)], vec![change(1)]), pointer)));
    all.push((1807, inscription(some_txid(6103), "text/plain;charset=utf-8", phrase.as_bytes())));
    for n in 0..60 {
        let token = format!("{{\"p\":\"brc-20\",\"op\":\"mint\",\"tick\":\"demo\",\"amt\":\"{n}\"}}");
        all.push((1900 + n, inscription(some_txid(6200 + u64::from(n)), "text/plain", token.as_bytes())));
    }

    for n in 0..6u32 {
        let input = some_txid(7000 + u64::from(n));
        let image = picture(24, u64::from(n) + 90, ImageFormat::Png);
        let old = [&[20u8][..], &[0; 24], b"STAMP:", base64(&image).as_bytes()].concat();
        all.push((2300 + n * 9, tx(&[(input, 0)], [counterparty_multisig(input, &old), vec![change(1)]].concat())));
    }
    let input = some_txid(7100);
    let cast = [&[30u8][..], &[0x55; 16], b"The weather in the capital is sunny today"].concat();
    all.push((2360, tx(&[(input, 0)], vec![counterparty_return(input, &cast), change(1)])));
    let record = br#"{"p":"src-20","op":"mint","tick":"demo","amt":"1"}"#;
    all.push((2365, tx(&[(input, 0)], stamp_record(input, record))));
    all
}

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args.next().expect("give the folder to write to");
    assert!(!Path::new(&folder).join("blk00000.dat").exists(), "{folder} already holds block files");
    let mut contents = contents();
    let mut height = FILLER;
    for path in args {
        let raw = std::fs::read(&path).expect("the file should be readable");
        let txs = deserialize::<Block>(&raw).map(|b| b.txdata).unwrap_or_else(|_| {
            vec![deserialize::<Transaction>(&raw).expect("the file should hold a block or a transaction")]
        });
        contents.extend(txs.into_iter().map(|tx| (height, tx)));
        height += 1;
    }

    let folder = Folder::new(Path::new(&folder), KEY);
    let mut blocks = vec![genesis()];
    for h in 1..height.max(FILLER) {
        let mut txs: Vec<Transaction> = contents.iter().filter(|(at, _)| *at == h).map(|(_, tx)| tx.clone()).collect();
        let plain = u64::from(h) * 10;
        txs.extend(
            (0..u64::from(h % 4))
                .map(|n| tx(&[(some_txid(plain + n + 100_000), 0)], vec![change(plain + n), change(plain + n + 5)])),
        );
        let salt = [h as u8, 0xF1, (h >> 8) as u8, 0xF1];
        blocks.push(mine(blocks[h as usize - 1].block_hash(), h, &salt, txs));
    }
    folder.append(0, &blocks[..1000]);
    folder.append(1, &blocks[1000..]);
    println!("Wrote {} blocks", blocks.len());

    let height = blocks.len() as u32;
    let news = mine(
        blocks[height as usize - 1].block_hash(),
        height,
        b"later",
        vec![say(9001, "Fresh news from the newest block")],
    );
    let quiet = mine(news.block_hash(), height + 1, b"later", vec![]);
    Folder::new(&folder.dir.join("later"), KEY).append(2, &[news, quiet]);
}
