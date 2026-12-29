//! Every place data hides in, checked with made-up examples.

use bitcoin::script::Builder;
use bitcoin::{NetworkKind, PrivateKey, ScriptBuf, Transaction};
use detect::file::{Check, FileType};
use detect::testing::*;
use detect::{Encoding, Finding, Kind, Level, Reason, Source, View, scan_tx, stream};
use image::ImageFormat;

const AVIF: &[u8] = include_bytes!("data/picture.avif");

fn only(tx: &Transaction) -> Finding {
    let mut findings = scan_tx(tx).findings;
    assert_eq!(findings.len(), 1, "{findings:#?}");
    findings.pop().unwrap()
}

fn bytes(tx: &Transaction, finding: &Finding) -> Vec<u8> {
    stream(tx, finding.source).unwrap().data[finding.start as usize..finding.end() as usize].to_vec()
}

fn with_change(mut outputs: Vec<(u64, ScriptBuf)>) -> Transaction {
    outputs.push(change(5));
    tx(&[(some_txid(1), 0)], outputs)
}

#[test]
fn genesis_headline() {
    let genesis = bitcoin::constants::genesis_block(bitcoin::Network::Bitcoin);
    let hash = "000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f";
    assert_eq!(genesis.block_hash().to_string(), hash);
    let found = only(&genesis.txdata[0]);
    assert_eq!(found.preview, "The Times 03/Jan/2009 Chancellor on brink of second bailout for banks");
    assert_eq!(found.level, Level::Clear);
}

fn mined_with(script: &[u8]) -> Transaction {
    let mut coinbase = bitcoin::constants::genesis_block(bitcoin::Network::Bitcoin).txdata.remove(0);
    coinbase.input[0].script_sig = ScriptBuf::from_bytes(script.to_vec());
    coinbase
}

#[test]
fn a_headline_full_of_names_and_numbers() {
    let text = "XQTimes 07/Mar/2031 With $4.6T Zorblat, Qed's Plan Far Outvexes 2019 Rescue";
    let found = only(&mined_with(&[&[3, 0xEF, 0x9C, 9, 0], text.as_bytes()].concat()));
    assert_eq!((found.level, found.preview.as_str()), (Level::Clear, text));
}

#[test]
fn a_first_letter_is_not_taken_for_a_length() {
    // The value of "G" is 71, which is also how many letters follow it.
    let text = format!("Good morning to all {}", "of you ".repeat(7)).trim_end().to_owned();
    let text = format!("{text}{}", "!".repeat(72 - text.len()));
    let inside = only(&mined_with(&[&[73, 0], text.as_bytes()].concat()));
    assert_eq!(inside.preview, text);
    let length = only(&mined_with(text.as_bytes()));
    assert_eq!(length.preview, text[1..]);
}

#[test]
fn text_in_every_kind_of_output() {
    let text = "Remember the people who built this, and be kind to strangers.";
    let mut keys = text.as_bytes().to_vec();
    keys.resize(65, b' ');
    for tx in [
        with_change(in_addresses(text.as_bytes())),
        with_change(in_script_hashes(text.as_bytes())),
        with_change(in_keys(&keys)),
        with_change(vec![op_return(text.as_bytes())]),
    ] {
        let found = only(&tx);
        assert_eq!((found.level, found.kind, found.reason), (Level::Clear, Kind::Text, Reason::Words));
        assert!(found.preview.starts_with(text), "{}", found.preview);
    }
}

#[test]
fn text_in_input_scripts() {
    let mut tx = with_change(vec![]);
    let text = b"A message left in the input script for whoever looks here";
    tx.input[0].script_sig = Builder::new().push_slice(text).into_script();
    assert_eq!(bytes(&tx, &only(&tx)), text);
    let redeem = Builder::new().push_slice(text).push_opcode(bitcoin::opcodes::all::OP_DROP).into_script();
    let push = bitcoin::script::PushBytesBuf::try_from(redeem.into_bytes()).unwrap();
    tx.input[0].script_sig = Builder::new().push_slice(push).into_script();
    assert!(String::from_utf8(bytes(&tx, &only(&tx))).unwrap().contains("whoever looks here"));
}

#[test]
fn other_alphabets_and_drawings() {
    for (text, reason) in [
        ("中本聪发明了比特币", Reason::Script),
        ("Привет всем, кто это читает", Reason::Script),
        ("  /\\_/\\  \n ( o.o ) \n  > ^ <  \n /|   |\\ \n(_|   |_)\n =======  \n ======= ", Reason::Art),
        ("write to someone@example.org", Reason::Address),
    ] {
        let found = only(&with_change(vec![op_return(text.as_bytes())]));
        assert_eq!((found.level, found.reason), (Level::Clear, reason), "{text}");
    }
}

#[test]
fn script_tags_stay_plain_text() {
    let text = "<script>alert('this page is not safe')</script>";
    let found = only(&with_change(vec![op_return(text.as_bytes())]));
    assert_eq!((found.kind, found.preview.as_str()), (Kind::Text, text));
}

fn wif(secret: [u8; 32], compressed: bool) -> String {
    let key = PrivateKey::new(bitcoin::secp256k1::SecretKey::from_slice(&secret).unwrap(), NetworkKind::Main);
    if compressed { key.to_wif() } else { PrivateKey::new_uncompressed(key.inner, NetworkKind::Main).to_wif() }
}

#[test]
fn private_keys_in_hex_and_wif() {
    let hex = "e9873d79c6d87dc0fb6a5778633389f4453213303da61f20bd67fc233aa33262";
    // Hex digits have no checksum, and could as well be a transaction ID.
    for text in [hex.to_owned(), format!("0x{hex}")] {
        let found = only(&with_change(vec![op_return(text.as_bytes())]));
        assert_eq!((found.level, found.kind, found.reason), (Level::Possible, Kind::Key, Reason::PrivateKey));
        assert_eq!(found.preview, text);
    }
    let message = format!("Hello to whoever finds this in the far future, the transaction {hex} was our first");
    let found = only(&with_change(vec![op_return(message.as_bytes())]));
    assert_eq!((found.level, found.kind, found.preview.as_str()), (Level::Clear, Kind::Text, message.as_str()));
    for secret in [[0xE9; 32], [7; 32]] {
        for compressed in [true, false] {
            let text = wif(secret, compressed);
            let found = only(&with_change(vec![op_return(text.as_bytes())]));
            assert_eq!(
                (found.level, found.kind, found.reason),
                (Level::Clear, Kind::Key, Reason::PrivateKey),
                "{text}"
            );
            assert_eq!(found.preview, text);
        }
    }
    // The curve order is not a scalar, and a broken checksum is not a key.
    let order = format!("{}e", "f".repeat(63));
    let scan = scan_tx(&with_change(vec![op_return(order.as_bytes())]));
    assert!(scan.findings.iter().all(|f| f.kind != Kind::Key), "{scan:?}");
    let mut broken = wif([0xE9; 32], true);
    broken.pop();
    broken.push('5');
    let scan = scan_tx(&with_change(vec![op_return(broken.as_bytes())]));
    assert!(scan.findings.iter().all(|f| f.kind != Kind::Key), "{scan:?}");
}

#[test]
fn keys_after_bytes_that_are_not_utf8() {
    let key = wif([0xE9; 32], true);
    // Long runs either side of a stray byte are read as one, and the stray byte is not UTF-8.
    let mut message = b"Hello there my old friend\xffand after all of that\x80\x81the key is ".to_vec();
    message.extend_from_slice(key.as_bytes());
    let tx = with_change(vec![op_return(&message)]);
    let scan = scan_tx(&tx);
    let found = scan.findings.iter().find(|f| f.kind == Kind::Key).expect("the key is found");
    assert_eq!(bytes(&tx, found), key.as_bytes());
}

#[test]
fn mnemonic_phrases() {
    let phrase = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    let found = only(&with_change(vec![op_return(phrase.as_bytes())]));
    assert_eq!(
        (found.level, found.kind, found.reason, found.count),
        (Level::Clear, Kind::Mnemonic, Reason::Mnemonic, 12)
    );
    assert_eq!(found.preview, phrase);

    // A passphrase after the phrase is kept in the finding.
    let found = only(&with_change(vec![op_return(format!("{phrase} my horse and me").as_bytes())]));
    assert_eq!(found.kind, Kind::Mnemonic);
    assert!(found.preview.ends_with("my horse and me"), "{}", found.preview);

    // A wrong checksum is not a phrase, so the words are judged as any other text.
    let scan = scan_tx(&with_change(vec![op_return(phrase.replace(" about", " ability").as_bytes())]));
    assert!(scan.findings.iter().all(|f| f.kind != Kind::Mnemonic), "{scan:?}");

    // An inscription of a phrase is labelled the same way.
    let found = only(&inscription(some_txid(2), "text/plain", phrase.as_bytes()));
    assert_eq!((found.view, found.kind, found.level), (View::Inscriptions, Kind::Mnemonic, Level::Clear));
}

#[test]
fn files_are_rebuilt_byte_for_byte() {
    let picture = picture(24, 3);
    let files = [
        (encoded(&picture, ImageFormat::Png), "image/png"),
        (encoded(&picture, ImageFormat::Jpeg), "image/jpeg"),
        (encoded(&picture, ImageFormat::Gif), "image/gif"),
        (encoded(&picture, ImageFormat::WebP), "image/webp"),
        (AVIF.to_vec(), "image/avif"),
        (pdf("Made up"), "application/pdf"),
        (gzip(&picture.clone().into_raw()), "application/gzip"),
    ];
    for (file, mime) in files {
        for outputs in [in_addresses(&file), in_script_hashes(&file), in_keys(&file)] {
            let tx = with_change(outputs);
            let found = only(&tx);
            assert_eq!((found.mime.as_deref(), found.level), (Some(mime), Level::Clear));
            let data = bytes(&tx, &found);
            assert!(data.starts_with(&file) && data[file.len()..].iter().all(|b| *b == 0), "{mime}");
        }
    }
}

#[test]
fn checksum_headers() {
    let file = Random::new(9).bytes(3000);
    let tx = with_change(in_addresses(&with_checksum(&file)));
    let found = only(&tx);
    assert_eq!((found.level, found.reason, found.kind), (Level::Clear, Reason::Checksum, Kind::Data));
    assert_eq!(bytes(&tx, &found), file);

    let mut wrong = with_checksum(&file);
    wrong[4] ^= 1;
    assert!(scan_tx(&with_change(in_addresses(&wrong))).findings.iter().all(|f| f.level != Level::Clear));
}

#[test]
fn unfinished_files_are_not_clear() {
    let file = png(40, 1);
    let scan = scan_tx(&with_change(in_addresses(&file[..2000])));
    assert_eq!((scan.findings[0].level, scan.findings[0].reason), (Level::Possible, Reason::FilePartial));
    assert!(!scan.candidate.unwrap().open.is_empty());
}

#[test]
fn damaged_files_are_not_clear() {
    let mut file = png(24, 1);
    let middle = file.len() / 2;
    file[middle] ^= 0xFF;
    assert!(scan_tx(&with_change(in_addresses(&file))).findings.iter().all(|f| f.level != Level::Clear));
}

#[test]
fn fake_keys_are_noticed() {
    let mut data = Random::new(4).bytes(65 * 6);
    data.chunks_mut(65).for_each(|k| k[0] = 4);
    let scan = scan_tx(&with_change(in_keys(&data)));
    assert_eq!((scan.findings[0].level, scan.findings[0].reason), (Level::Possible, Reason::FakeKeys));
    assert!(scan.candidate.is_some());
}

#[test]
fn inscriptions() {
    let image = png(30, 2);
    let tx = inscription(some_txid(2), "image/png", &image);
    let found = only(&tx);
    assert_eq!((found.view, found.kind, found.level), (View::Inscriptions, Kind::Image, Level::Clear));
    assert!(image.len() > 520 && bytes(&tx, &found) == image);

    let token = only(&inscription(some_txid(2), "text/plain;charset=utf-8", br#"{ "p": "brc-20", "op":"mint" }"#));
    assert_eq!((token.level, token.kind, token.reason), (Level::Repeated, Kind::Token, Reason::TokenRecord));

    let empty = only(&inscription(some_txid(2), "", b""));
    assert_eq!((empty.level, empty.reason), (Level::Possible, Reason::EmptyInscription));
}

#[test]
fn several_inscriptions_in_one_transaction() {
    let script = ["first one", "second one", "third one"]
        .iter()
        .fold(Builder::new(), |b, text| envelope(b, "text/plain", &[], text.as_bytes()));
    let tx = reveal(tx(&[(some_txid(3), 0)], vec![change(2)]), script);
    let found = scan_tx(&tx).findings;
    let text: Vec<_> = found.iter().map(|f| f.preview.as_str()).collect();
    assert_eq!(text, ["first one", "second one", "third one"]);
    assert_eq!(found[2].source, Source::Inscription(0, 2));
}

#[test]
fn compressed_inscriptions() {
    let text = "a poem about the sea ".repeat(50);
    for (name, body, encoding) in
        [("gzip", gzip(text.as_bytes()), Encoding::Gzip), ("br", brotli(text.as_bytes()), Encoding::Brotli)]
    {
        let script = envelope(Builder::new(), "text/plain", &[(9, name.into())], &body);
        let found = only(&reveal(tx(&[(some_txid(3), 0)], vec![change(2)]), script));
        assert_eq!(found.encoding, encoding);
        assert!(found.preview.starts_with("a poem about the sea"));
    }
}

#[test]
fn delegates_link_to_the_other_inscription() {
    let other = some_txid(8);
    let id = [&other[..], &[2]].concat();
    let script = envelope(Builder::new(), "", &[(11, id)], b"");
    let found = only(&reveal(tx(&[(some_txid(3), 0)], vec![change(2)]), script));
    assert_eq!((found.reason, found.link), (Reason::Delegate, Some(format!("{other}i2"))));
}

#[test]
fn counterparty_records() {
    let input = some_txid(11);
    let send = [&[0, 0, 0, 0][..], &7u64.to_be_bytes(), &100u64.to_be_bytes()].concat();
    let broadcast = [&[30u8][..], &[0x55; 16], b"The weather in the capital is sunny today"].concat();
    for outputs in [vec![counterparty_return(input, &send)], counterparty_multisig(input, &send)] {
        let found = only(&tx(&[(input, 0)], [outputs, vec![change(1)]].concat()));
        assert_eq!((found.view, found.level, found.reason), (View::Stamps, Level::Repeated, Reason::Counterparty));
        assert_eq!(found.preview, "Send");
    }
    for outputs in [vec![counterparty_return(input, &broadcast)], counterparty_multisig(input, &broadcast)] {
        let found = only(&tx(&[(input, 0)], [outputs, vec![change(1)]].concat()));
        assert_eq!((found.level, found.kind), (Level::Clear, Kind::Text));
        assert!(found.preview.ends_with("The weather in the capital is sunny today"), "{}", found.preview);
    }
    // With another first input the key is different, so nothing may be claimed.
    let outputs = vec![counterparty_return(input, &broadcast)];
    assert!(scan_tx(&tx(&[(some_txid(12), 0)], outputs)).findings.is_empty());
}

#[test]
fn stamps_in_both_formats() {
    let input = some_txid(21);
    let image = png(12, 6);
    let old = [&[20u8][..], &[0; 24], b"STAMP:", base64(&image).as_bytes()].concat();
    let found_tx = tx(&[(input, 0)], [counterparty_multisig(input, &old), vec![change(1)]].concat());
    let found = only(&found_tx);
    assert_eq!((found.view, found.level, found.source), (View::Stamps, Level::Clear, Source::Stamp));
    assert_eq!(bytes(&found_tx, &found), image);

    let image = png(30, 6);
    let new = [&(image.len() as u16).to_be_bytes()[..], &image].concat();
    let record = [&[20u8][..], &[0; 24], b"stamp:picture.png"].concat();
    let mut outputs = vec![counterparty_return(input, &record)];
    outputs.extend(in_script_hashes(&new));
    outputs.push(change(1));
    let found_tx = tx(&[(input, 0)], outputs);
    let found = only(&found_tx);
    assert_eq!((found.level, found.source, found.kind), (Level::Clear, Source::StampOutputs, Kind::Image));
    assert_eq!(bytes(&found_tx, &found), image);
}

#[test]
fn long_stamps_use_a_longer_length() {
    let image = png(260, 6);
    assert!(image.len() > 0xFFFF);
    let digits: String = image.iter().map(|b| format!("{b:02x}")).collect();
    let mut digits = format!("{:x}{digits}", image.len());
    if digits.len() % 2 == 1 {
        digits.push('0');
    }
    let data: Vec<u8> =
        (0..digits.len()).step_by(2).map(|i| u8::from_str_radix(&digits[i..i + 2], 16).unwrap()).collect();
    let tx = tx(&[(some_txid(1), 0)], in_script_hashes(&data));
    assert_eq!(stream(&tx, Source::StampOutputs).unwrap().data, image);
}

#[test]
fn stamp_token_records() {
    let input = some_txid(31);
    let record = br#"{"p":"src-20","op":"mint","tick":"abc","amt":"1"}"#;
    let found = only(&tx(&[(input, 0)], stamp_record(input, record)));
    assert_eq!((found.view, found.level, found.kind), (View::Stamps, Level::Repeated, Kind::Token));
    assert_eq!(found.preview.as_bytes(), record);
    let plain = [&(record.len() as u16 + 6).to_be_bytes()[..], b"stamp:", record].concat();
    let found = only(&tx(&[(input, 0)], in_script_hashes(&plain)));
    assert_eq!((found.source, found.kind), (Source::StampRecord, Kind::Token));
}

#[test]
fn pool_tags_and_markers_are_routine() {
    let found = only(&with_change(vec![op_return(b"omni\0\0\0\0\0\0\0\x1f\0\0\0\0\x05\xf5\xe1\0")]));
    assert_eq!((found.level, found.reason), (Level::Repeated, Reason::Marker));
}

#[test]
fn service_tags_are_not_part_of_the_message() {
    for (data, text) in [
        (&b"EW Be kind and reasonable to all you meet."[..], "Be kind and reasonable to all you meet."),
        (b"EWSecond message on the wall", "Second message on the wall"),
        (b"EWAN wrote this message here", "EWAN wrote this message here"),
    ] {
        let found = only(&with_change(vec![op_return(data)]));
        assert_eq!(found.preview, text);
        assert_eq!(found.start as usize, data.len() - text.len());
        assert_ne!(found.reason, Reason::Marker);
    }
    assert!(scan_tx(&with_change(vec![op_return(b"EW ")])).findings.is_empty());
}

#[test]
fn random_data_is_never_clear() {
    let mut random = Random::new(77);
    for _ in 0..20_000 {
        let data = {
            let len = 20 + random.below(600);
            random.bytes(len)
        };
        let outputs = match random.below(5) {
            0 => in_addresses(&data),
            1 => in_script_hashes(&data),
            2 => in_keys(&data),
            3 => vec![op_return(&data)],
            _ => vec![change(random.word() >> 40)],
        };
        let mut tx = with_change(outputs);
        tx.input[0].witness.push(random.bytes(72));
        tx.input[0].witness.push(random.bytes(300));
        for finding in scan_tx(&tx).findings {
            assert_ne!(finding.level, Level::Clear, "{finding:?}");
        }
    }
}

#[test]
fn compression_bombs_are_refused() {
    let bomb = brotli(&vec![0; 80 * 1024 * 1024]);
    assert!(bomb.len() < 1000);
    assert!(detect::join::decompress(&bomb, Encoding::Brotli).is_none());
    let bomb = gzip(&vec![0; 80 * 1024 * 1024]);
    assert!(detect::join::decompress(&bomb, Encoding::Gzip).is_none());
    assert_eq!(FileType::Gzip.check(&bomb), Check::Invalid);
}

#[test]
fn oversized_images_are_refused() {
    let mut file = png(8, 1);
    file[16..24].copy_from_slice(&[0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF]);
    let crc = detect::file::crc32(&file[12..29]).to_be_bytes();
    file[29..33].copy_from_slice(&crc);
    assert!(!detect::image::decodes(&file));
    assert!(detect::image::preview(&file).is_none());
}

#[test]
fn avif_is_shown() {
    assert_eq!(FileType::identify(AVIF), Some(FileType::Avif));
    assert_eq!(FileType::Avif.check(AVIF), Check::Complete { len: AVIF.len(), proven: true });
    assert_eq!(FileType::Avif.check(&AVIF[..AVIF.len() - 1]), Check::Partial);
    assert_eq!(detect::image::shown(AVIF.to_vec()), Some((AVIF.to_vec(), "image/avif")));
    assert!(detect::image::preview(AVIF).is_some());
}

#[test]
fn svg_is_drawn_as_png() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="40" height="20">
        <script>alert(1)</script><image xlink:href="/etc/hosts" width="40" height="20"/><rect width="40" height="20" fill="red"/></svg>"#;
    let (png, mime) = detect::image::shown(svg.to_vec()).unwrap();
    let drawn = image::load_from_memory(&png).unwrap().to_rgba8();
    assert_eq!((mime, drawn.dimensions()), ("image/png", (1200, 600)));
    assert_eq!(drawn.get_pixel(600, 300).0, [255, 0, 0, 255]);
    assert!(detect::image::preview(svg).is_some());
    assert!(detect::image::shown(b"<p>Not a picture</p>".to_vec()).is_none());
}

#[test]
fn previews_are_tiny() {
    let small = detect::image::preview(&png(300, 1)).unwrap();
    let decoded = image::load_from_memory(&small).unwrap();
    assert!(decoded.width() <= 20 && decoded.height() <= 20);
}

#[test]
fn listed_transactions() {
    use detect::join::txids;
    let ids: Vec<_> = (0..4).map(some_txid).collect();
    let text = format!("Use the tool in {}\nThen fetch:\n{}\n{}\n{}\nThanks", ids[0], ids[1], ids[2], ids[3]);
    assert_eq!(txids(text.as_bytes(), 100), ids[1..]);
    assert_eq!(txids(text.as_bytes(), 2), ids[1..3]);
    assert!(txids(b"nothing here", 10).is_empty());
}
