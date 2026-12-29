use std::collections::HashSet;
use std::sync::LazyLock;

static WORDS: LazyLock<HashSet<&str>> = LazyLock::new(|| include_str!("words.txt").split_ascii_whitespace().collect());

/// Letter pairs that occur at least three times across word lists in several Latin-script languages.
static PAIRS: LazyLock<[bool; 26 * 26]> = LazyLock::new(|| {
    let lists = [
        include_str!("words.txt"),
        include_str!("bip39-en.txt"),
        include_str!("bip39-es.txt"),
        include_str!("bip39-fr.txt"),
        include_str!("bip39-it.txt"),
        include_str!("bip39-pt.txt"),
        include_str!("bip39-cs.txt"),
    ];
    let mut counts = [0u16; 26 * 26];
    lists.iter().flat_map(|list| list.split_ascii_whitespace()).for_each(|word| {
        pairs(word).for_each(|pair| counts[pair] = counts[pair].saturating_add(1));
    });
    counts.map(|n| n >= 3)
});

/// Positions of ASCII letter pairs inside words, ignoring case.
fn pairs(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.as_bytes().windows(2).filter_map(|w| {
        let (a, b) = (w[0].to_ascii_lowercase(), w[1].to_ascii_lowercase());
        (a.is_ascii_lowercase() && b.is_ascii_lowercase()).then(|| (a - b'a') as usize * 26 + (b - b'a') as usize)
    })
}

/// The share of letter pairs that real words use. Made-up words from a generator score well below
/// any language written in the Latin alphabet.
pub fn plausibility(text: &str) -> f32 {
    let (mut known, mut total) = (0, 0);
    for pair in pairs(text) {
        total += 1;
        known += usize::from(PAIRS[pair]);
    }
    if total == 0 { 1.0 } else { known as f32 / total as f32 }
}

/// Splits lower-case text into words, keeping accents and dropping apostrophe endings.
pub fn split(lower: &str) -> impl Iterator<Item = &str> {
    lower.split(|c: char| !c.is_alphabetic()).filter(|w| w.len() >= 2)
}

pub fn is_known(word: &str) -> bool {
    if WORDS.contains(word) {
        return true;
    }
    ["s", "es", "d", "ed", "ing", "ly", "er", "n"].iter().any(|ending| {
        word.strip_suffix(ending).is_some_and(|stem| {
            stem.len() >= 3
                && (WORDS.contains(stem)
                    || (*ending == "ing" && WORDS.contains(format!("{stem}e").as_str()))
                    || (stem.ends_with('i') && WORDS.contains(format!("{}y", &stem[..stem.len() - 1]).as_str())))
        })
    })
}
