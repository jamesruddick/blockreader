use std::collections::HashSet;
use std::sync::LazyLock;

static WORDS: LazyLock<HashSet<&str>> = LazyLock::new(|| include_str!("words.txt").split_ascii_whitespace().collect());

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
