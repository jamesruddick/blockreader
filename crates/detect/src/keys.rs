//! Recognizes private keys and mnemonic phrases in readable runs.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use bitcoin::PrivateKey;
use bitcoin::hashes::{Hash, sha256};

use crate::finding::{Kind, Level, Reason};

/// What a run turned out to be, and where it sits inside the text passed to `recognize`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub kind: Kind,
    pub level: Level,
    pub reason: Reason,
    pub count: u32,
    pub from: usize,
    pub to: usize,
}

/// One BIP39 word list, in the language it was published for.
struct List {
    words: HashSet<&'static str>,
    index: HashMap<&'static str, u16>,
}

/// Every published BIP39 word list. A phrase must come wholly from one of them. Lists with accents
/// or marks are also read decomposed, so a phrase matches however its characters were written.
static LISTS: LazyLock<Vec<List>> = LazyLock::new(|| {
    [
        (include_str!("bip39-en.txt"), ""),
        (include_str!("bip39-es.txt"), include_str!("bip39-es-nfd.txt")),
        (include_str!("bip39-fr.txt"), include_str!("bip39-fr-nfd.txt")),
        (include_str!("bip39-it.txt"), ""),
        (include_str!("bip39-pt.txt"), ""),
        (include_str!("bip39-cs.txt"), ""),
        (include_str!("bip39-ja.txt"), include_str!("bip39-ja-nfd.txt")),
        (include_str!("bip39-ko.txt"), include_str!("bip39-ko-nfd.txt")),
        (include_str!("bip39-zh-hans.txt"), ""),
        (include_str!("bip39-zh-hant.txt"), ""),
    ]
    .into_iter()
    .map(|(composed, decomposed)| {
        let mut index = HashMap::new();
        for text in [composed, decomposed] {
            index.extend(text.split_ascii_whitespace().enumerate().map(|(i, w)| (w, i as u16)));
        }
        List { words: index.keys().copied().collect(), index }
    })
    .collect()
});

/// The word counts a BIP39 phrase can have.
const PHRASES: [usize; 5] = [12, 15, 18, 21, 24];

/// A private key as 64 hex digits, with or without an `0x` prefix. Almost any 64 hex digits are
/// a valid key, including every transaction ID, so this is never more than possible.
fn hex_key(text: &str) -> Option<Hit> {
    let core = text.strip_prefix("0x").unwrap_or(text);
    if core.len() != 64 || !core.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut key = [0u8; 32];
    for (i, pair) in core.as_bytes().chunks(2).enumerate() {
        key[i] = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    bitcoin::secp256k1::SecretKey::from_slice(&key).ok()?;
    Some(Hit { kind: Kind::Key, level: Level::Possible, reason: Reason::PrivateKey, count: 0, from: 0, to: text.len() })
}

/// A private key as WIF, compressed or not. The checksum proves it. Only keys for Bitcoin itself
/// count: a test network key holds nothing on this chain.
fn wif_key(text: &str) -> Option<Hit> {
    PrivateKey::from_wif(text).ok().filter(|key| key.network.is_mainnet())?;
    Some(Hit { kind: Kind::Key, level: Level::Clear, reason: Reason::PrivateKey, count: 1, from: 0, to: text.len() })
}

/// Stretches of at least `min` bytes that all satisfy `accept`, with their positions.
fn tokens(text: &str, accept: fn(u8) -> bool, min: usize) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut start = None;
    for (i, b) in text.bytes().enumerate() {
        if accept(b) {
            start.get_or_insert(i);
        } else if let Some(s) = start.take().filter(|s| i - s >= min) {
            found.push((s, i));
        }
    }
    if let Some(s) = start.filter(|s| text.len() - s >= min) {
        found.push((s, text.len()));
    }
    found
}

fn is_base58(b: u8) -> bool {
    b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz".contains(&b)
}

/// Keys sitting inside a longer run, delimited by anything that is not part of a key.
fn embedded(text: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    for (from, to) in tokens(text, is_base58, 40) {
        if let Some(hit) = wif_key(&text[from..to]) {
            hits.push(Hit { from: from + hit.from, to: from + hit.to, ..hit });
        }
    }
    for (from, to) in tokens(text, |b| b.is_ascii_hexdigit(), 64).into_iter().filter(|&(from, to)| to - from == 64) {
        // A key written with an 0x prefix keeps the prefix in its finding.
        let from = if text[..from].ends_with("0x") { from - 2 } else { from };
        if let Some(hit) = hex_key(&text[from..to]) {
            hits.push(Hit { from: from + hit.from, to: from + hit.to, ..hit });
        }
    }
    hits
}

/// Words of a run, each with its byte range.
fn words(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(rest) = text[at..].find(|c: char| !c.is_whitespace()).map(|s| at + s) {
        let end = text[rest..].find(char::is_whitespace).map(|e| rest + e).unwrap_or(text.len());
        found.push((rest, end));
        at = end;
    }
    found
}

fn is_bip39(word: &str) -> bool {
    LISTS.iter().any(|list| list.words.contains(word) || list.words.contains(word.to_ascii_lowercase().as_str()))
}

/// Every list that holds all the words of a phrase, so its words are not mixed between languages.
fn lists_of(phrase: &[String]) -> Vec<&'static List> {
    LISTS.iter().filter(|list| phrase.iter().all(|word| list.index.contains_key(word.as_str()))).collect()
}

/// The BIP39 checksum: the first bits of the hash of the entropy must be the last bits of the phrase.
fn checksum_ok(phrase: &[String], list: &List) -> bool {
    let n = phrase.len();
    let entropy = n * 4 / 3;
    let mut bits = Vec::with_capacity(n * 11);
    for word in phrase {
        let Some(index) = list.index.get(word.as_str()) else { return false };
        bits.extend((0..11).rev().map(|b| ((index >> b) & 1) as u8));
    }
    let mut bytes = vec![0u8; entropy];
    for (i, bit) in bits.iter().take(entropy * 8).enumerate() {
        bytes[i / 8] |= *bit << (7 - i % 8);
    }
    let hash = sha256::Hash::hash(&bytes);
    bits.iter().skip(entropy * 8).enumerate().all(|(i, bit)| ((hash.as_byte_array()[i / 8] >> (7 - i % 8)) & 1) == *bit)
}

/// How many words after the phrase count as a passphrase, when the tail is short and word-like.
fn passphrase(words: &[(usize, usize)], text: &str, from: usize) -> usize {
    let tail = &words[from..];
    if tail.is_empty() || tail.len() > 6 {
        return 0;
    }
    for &(start, end) in tail {
        let word = &text[start..end];
        if word.chars().count() > 24 || !word.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c)) {
            return 0;
        }
    }
    tail.len()
}

/// A mnemonic phrase whose checksum matches, with or without a passphrase after it.
fn mnemonic(text: &str) -> Option<Hit> {
    let words = words(text);
    // How many list words follow each word, counted once so long runs stay quick to search.
    let mut runs = vec![0; words.len() + 1];
    for i in (0..words.len()).rev() {
        runs[i] = if is_bip39(&text[words[i].0..words[i].1]) { runs[i + 1] + 1 } else { 0 };
    }
    for start in 0..words.len() {
        // The longest phrase first, so extra words become a passphrase rather than breaking the match.
        for &len in PHRASES.iter().rev().filter(|&&n| n <= runs[start]) {
            let phrase: Vec<String> =
                words[start..start + len].iter().map(|&(s, e)| text[s..e].to_lowercase()).collect();
            // The same word can sit at different places in different lists, and words mixed
            // between two lists are not one phrase, so any single list that checks out will do.
            if !lists_of(&phrase).iter().any(|list| checksum_ok(&phrase, list)) {
                continue;
            }
            let tail = passphrase(&words, text, start + len);
            let end = words[start + len + tail - 1].1;
            let (from, count) = (words[start].0, len as u32);
            return Some(Hit {
                kind: Kind::Mnemonic,
                level: Level::Clear,
                reason: Reason::Mnemonic,
                count,
                from,
                to: end,
            });
        }
    }
    None
}

/// Judges a readable run as private keys or mnemonic phrases, wherever they sit in it.
pub fn recognize(text: &str) -> Vec<Hit> {
    let trimmed = text.trim_matches(|c: char| c.is_whitespace());
    let from = text.len() - text.trim_start().len();
    // A run that is nothing but a key is that key, and nothing else need be looked for.
    if let Some(hit) = hex_key(trimmed).or_else(|| wif_key(trimmed)) {
        return vec![Hit { from: from + hit.from, to: from + hit.to, ..hit }];
    }
    let mut hits = embedded(text);
    if let Some(hit) = mnemonic(trimmed) {
        hits.push(Hit { from: from + hit.from, to: from + hit.to, ..hit });
    }
    hits
}

/// Every key and phrase in `text`, each written out on its own: a phrase as its words alone,
/// without a passphrase after it.
pub fn written(text: &str) -> Vec<String> {
    recognize(text)
        .into_iter()
        .map(|hit| {
            let found = &text[hit.from..hit.to];
            match hit.kind {
                Kind::Mnemonic => found.split_whitespace().take(hit.count as usize).collect::<Vec<_>>().join(" "),
                _ => found.to_owned(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bitcoin::NetworkKind;

    fn wif(secret: [u8; 32], compressed: bool) -> String {
        let key = PrivateKey::new(bitcoin::secp256k1::SecretKey::from_slice(&secret).unwrap(), NetworkKind::Main);
        if compressed { key.to_wif() } else { PrivateKey::new_uncompressed(key.inner, NetworkKind::Main).to_wif() }
    }

    #[test]
    fn hex_keys() {
        let key = "e9873d79c6d87dc0fb6a5778633389f4453213303da61f20bd67fc233aa33262";
        for text in [key.to_owned(), format!("0x{key}"), format!("  {key}\n")] {
            let hits = recognize(&text);
            assert_eq!(hits.len(), 1, "{text}");
            let hit = hits[0];
            assert_eq!((hit.kind, hit.level, hit.count), (Kind::Key, Level::Possible, 0));
            assert_eq!(&text[hit.from..hit.to], text.trim());
        }
        // Zero is not a scalar, and a short or odd run is not a key.
        assert!(recognize(&"0".repeat(64)).is_empty());
        assert!(recognize(&key[..63]).is_empty());
    }

    #[test]
    fn wif_keys() {
        let secret = [0xE9; 32];
        for text in [wif(secret, true), wif(secret, false)] {
            let hits = recognize(&text);
            assert_eq!(hits.len(), 1, "{text}");
            assert_eq!((hits[0].kind, hits[0].level, hits[0].count), (Kind::Key, Level::Clear, 1));
        }
        let mut broken = wif(secret, true);
        broken.pop();
        broken.push('5');
        assert!(recognize(&broken).is_empty());
        // A test network key has a valid checksum, but is not a key for this chain.
        assert!(recognize("cQtd2VtiuZ5CTqMJxVWjvRNLdXPJqiZwj9T3YeqRQXho9uMAj4aE").is_empty());
    }

    #[test]
    fn keys_mid_sentence() {
        let first = wif([0xE9; 32], true);
        let text = format!("the key is {first} and please use it well");
        let hits = recognize(&text);
        assert_eq!(hits.len(), 1, "{text}");
        assert_eq!(&text[hits[0].from..hits[0].to], first);

        let hex = "e9873d79c6d87dc0fb6a5778633389f4453213303da61f20bd67fc233aa33262";
        let text = format!("key: 0x{hex} done");
        let hits = recognize(&text);
        assert_eq!(hits.len(), 1, "{text}");
        assert_eq!(&text[hits[0].from..hits[0].to], format!("0x{hex}"));

        // Two keys in one run are both marked.
        let second = wif([7; 32], false);
        let hits = recognize(&format!("{first} and {second}"));
        assert_eq!(hits.len(), 2, "{hits:?}");

        // A run of 65 hex digits is ambiguous, and short hex is not a key.
        assert!(recognize(&format!("0x{}", "a".repeat(65))).is_empty());
        assert!(recognize("deadbeef cafe").is_empty());
    }

    #[test]
    fn mnemonics() {
        let phrase = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        let hits = recognize(phrase);
        assert_eq!(hits.len(), 1);
        let hit = hits[0];
        assert_eq!((hit.kind, hit.level, hit.count), (Kind::Mnemonic, Level::Clear, 12));
        assert_eq!(&phrase[hit.from..hit.to], phrase);

        // A passphrase after the phrase is part of the finding.
        let with = format!("{phrase} my horse and me");
        let hits = recognize(&with);
        assert_eq!(hits.len(), 1);
        assert_eq!(&with[hits[0].from..hits[0].to], with);

        // A wrong checksum is not a phrase at all.
        assert!(recognize(&phrase.replace(" about", " ability")).is_empty());

        // List words after a phrase do not hide it, and become its passphrase.
        let longer = format!("{phrase} zoo zoo zoo");
        let hits = recognize(&longer);
        assert_eq!((hits.len(), hits[0].count, hits[0].to), (1, 12, longer.len()), "{hits:?}");

        // Prose before a phrase is left out; a short word-like tail counts as a passphrase.
        let embedded = format!("note: {phrase} thanks");
        let hits = recognize(&embedded);
        assert_eq!(hits.len(), 1);
        assert_eq!(&embedded[hits[0].from..hits[0].to], format!("{phrase} thanks"));
        let prose = format!("left for whoever finds it {phrase} and then the note goes on about the weather");
        let hits = recognize(&prose);
        assert_eq!(hits.len(), 1);
        assert_eq!(&prose[hits[0].from..hits[0].to], phrase);

        // A key and a phrase in one run are both marked.
        let first = wif([0xE9; 32], true);
        let both = format!("{phrase} key {first}");
        let hits = recognize(&both);
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert!(hits.iter().any(|h| h.kind == Kind::Mnemonic), "{hits:?}");
        assert!(hits.iter().any(|h| h.kind == Kind::Key && both[h.from..h.to] == first), "{hits:?}");

        // Eleven words are not a phrase, and neither is a run of common words.
        assert!(recognize("abandon ability able about above absent absorb abstract absurd").is_empty());
        assert!(recognize("the cat sat on the mat and the dog ran fast in the park today").is_empty());
    }

    #[test]
    fn every_language() {
        for text in [
            include_str!("bip39-en.txt"),
            include_str!("bip39-es.txt"),
            include_str!("bip39-fr.txt"),
            include_str!("bip39-it.txt"),
            include_str!("bip39-pt.txt"),
            include_str!("bip39-cs.txt"),
            include_str!("bip39-ja.txt"),
            include_str!("bip39-ko.txt"),
            include_str!("bip39-zh-hans.txt"),
            include_str!("bip39-zh-hant.txt"),
        ] {
            let words: Vec<&str> = text.split_ascii_whitespace().collect();
            // Zero entropy: the first eleven words are the list's first word, and the
            // checksum makes the twelfth the word at index 3.
            let phrase: Vec<String> = (0..11).map(|_| words[0].to_owned()).chain([words[3].to_owned()]).collect();
            let text = phrase.join(" ");
            let hits = recognize(&text);
            assert_eq!(hits.len(), 1, "{text}");
            assert_eq!((hits[0].kind, hits[0].level, hits[0].count), (Kind::Mnemonic, Level::Clear, 12), "{text}");
        }
    }

    #[test]
    fn long_runs_of_mixed_words_stay_quick() {
        let text = "ability abaisser ".repeat(20_000);
        let started = std::time::Instant::now();
        assert!(recognize(&text).is_empty());
        assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
    }

    #[test]
    fn keys_and_phrases_are_written_out_alone() {
        let key = wif([7; 32], true);
        let phrase = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        let spread = phrase.replace(' ', "\n  ");
        let text = format!("first {key} then\n{spread} my own words");
        assert_eq!(written(&text), [key.as_str(), phrase]);
        let hex = "ab".repeat(32);
        assert_eq!(written(&format!("key: 0x{hex}.")), [format!("0x{hex}")]);
        assert!(written(&phrase.replace("about", "zoo")).is_empty());
    }

    #[test]
    fn phrases_of_every_length() {
        for (words, last) in [(12, "about"), (15, "address"), (18, "agent"), (21, "admit"), (24, "art")] {
            let mut phrase = vec!["abandon"; words - 1];
            phrase.push(last);
            let text = phrase.join(" ");
            let hits = recognize(&text);
            assert_eq!(hits.len(), 1, "{text}");
            assert_eq!(
                (hits[0].kind, hits[0].level, hits[0].count),
                (Kind::Mnemonic, Level::Clear, words as u32),
                "{text}"
            );
        }
    }
}
