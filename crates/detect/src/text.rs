//! Finds readable text in bytes and judges whether it says something.

use std::borrow::Cow;

use bitcoin::hashes::{Hash, sha256};

use crate::finding::{Level, Reason};
use crate::words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub start: usize,
    pub len: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub level: Level,
    pub reason: Reason,
    pub count: u32,
}

/// The length of the readable character at the start of `data`, or 0.
fn readable(data: &[u8]) -> usize {
    let len = match data[0] {
        0x20..=0x7E | b'\n' | b'\r' | b'\t' => return 1,
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return 0,
    };
    let ch = data.get(..len).and_then(|d| std::str::from_utf8(d).ok()).and_then(|s| s.chars().next());
    match ch {
        Some(c) if !c.is_control() && !is_private(c) => len,
        _ => 0,
    }
}

fn is_private(c: char) -> bool {
    matches!(c as u32, 0xE000..=0xF8FF | 0xFFF0..=0xFFFF | 0xE0000..)
}

/// Readable stretches of at least `min` bytes.
pub fn runs(data: &[u8], min: usize) -> Vec<Run> {
    let mut found = Vec::new();
    let mut start = 0;
    let mut at = 0;
    while at < data.len() {
        let n = readable(&data[at..]);
        if n > 0 {
            at += n;
            continue;
        }
        if at - start >= min {
            found.push(Run { start, len: at - start });
        }
        at += 1;
        start = at;
    }
    if at - start >= min {
        found.push(Run { start, len: at - start });
    }
    found
}

/// Rejoins long runs that only a stray byte or two separates, such as a badly encoded letter.
pub fn merge(runs: Vec<Run>) -> Vec<Run> {
    let mut merged: Vec<Run> = Vec::new();
    for run in runs {
        match merged.last_mut() {
            Some(last) if last.len >= 16 && run.len >= 16 && run.start - (last.start + last.len) <= 2 => {
                last.len = run.start + run.len - last.start;
            }
            _ => merged.push(run),
        }
    }
    merged
}

/// Alphabets other than Latin, coarse enough that random bytes rarely stay inside one.
fn script_of(c: char) -> Option<u8> {
    Some(match c as u32 {
        0x0370..=0x03FF => 1,
        0x0400..=0x052F => 2,
        0x0530..=0x058F => 3,
        0x0590..=0x05FF => 4,
        0x0600..=0x06FF => 5,
        0x0900..=0x0DFF => 6,
        0x0E00..=0x0E7F => 7,
        0x3040..=0x30FF | 0x4E00..=0x9FFF | 0x3000..=0x303F | 0xFF00..=0xFFEF => 8,
        0xAC00..=0xD7AF => 9,
        0x1F300..=0x1FAFF | 0x2600..=0x27BF => 10,
        _ => return None,
    })
}

fn non_latin(text: &str) -> usize {
    let mut counts = [0usize; 11];
    for c in text.chars() {
        if let Some(s) = script_of(c) {
            counts[s as usize] += 1;
        }
    }
    counts.into_iter().max().unwrap_or(0)
}

fn has_address(lower: &str) -> bool {
    let named = |s: &str| s.split(['/', '?', ':']).next().is_some_and(|h| h.contains('.') && h.len() >= 4);
    if let Some((_, rest)) = lower.split_once("://") {
        return named(rest);
    }
    lower.split(|c: char| c.is_whitespace() || "<>()[]\"',;".contains(c)).any(|word| {
        if let Some(rest) = word.strip_prefix("www.") {
            return named(rest);
        }
        word.split_once('@').is_some_and(|(user, host)| {
            user.len() >= 2 && user.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b)) && {
                let end = host.rsplit('.').next().unwrap_or("");
                named(host) && (2..=6).contains(&end.len()) && end.bytes().all(|b| b.is_ascii_lowercase())
            }
        })
    })
}

fn is_art(text: &str) -> bool {
    let lines: Vec<&str> = text.split('\n').filter(|l| l.trim().len() >= 4).collect();
    let mut symbols = [0usize; 128];
    let mut visible = 0;
    for b in text.bytes().filter(|b| b.is_ascii_graphic()) {
        symbols[b as usize] += 1;
        visible += 1;
    }
    let punctuation: usize = (0..128u8).filter(|b| b.is_ascii_punctuation()).map(|b| symbols[b as usize]).sum();
    let mut most: Vec<usize> = symbols.to_vec();
    most.sort_unstable_by(|a, b| b.cmp(a));
    let top: usize = most[..4].iter().sum();
    let dense = text.len() >= 60 && visible >= 20;
    // Token records and code are full of punctuation too, but not of the same few symbols.
    let structured = matches!(text.trim_start().as_bytes().first(), Some(b'{' | b'[' | b'<'));
    dense
        && !structured
        && ((lines.len() >= 3 && punctuation * 2 > visible) || (top * 2 > visible && punctuation * 3 > visible))
}

fn vowel_share(text: &str) -> f32 {
    let (mut vowels, mut letters) = (0, 0);
    for b in text.bytes().filter(u8::is_ascii_alphabetic) {
        letters += 1;
        vowels += usize::from(b"aeiouyAEIOUY".contains(&b));
    }
    if letters == 0 { 0.0 } else { vowels as f32 / letters as f32 }
}

/// Upper case in the middle of words is what random letters look like.
fn odd_case(text: &str) -> usize {
    text.as_bytes().windows(2).filter(|w| w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase()).count()
}

/// Hex codes and plain numbers are readable, but say nothing on their own.
fn is_code(text: &str) -> bool {
    let core = text.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    let core = core.strip_prefix("0x").unwrap_or(core);
    let digits = core.bytes().filter(u8::is_ascii_digit).count();
    let hex = core.len() >= 16 && digits >= 2 && core.bytes().all(|b| b.is_ascii_hexdigit());
    let hexish = core.bytes().filter(u8::is_ascii_hexdigit).count() * 20 >= core.len() * 19;
    let long = core.len() >= 40 && hexish && !core.contains(' ');
    hex || long || (digits >= 4 && core.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_punctuation()))
}

/// One character over and over, as in filler keys.
fn is_filler(text: &str) -> bool {
    let mut counts = [0usize; 256];
    text.bytes().for_each(|b| counts[b as usize] += 1);
    !text.contains('\n') && counts.iter().max().is_some_and(|most| most * 5 >= text.len() * 4)
}

/// Real text in Latin-script languages scores 0.87 or more, and generated nonsense 0.77 or less.
const PLAUSIBLE: f32 = 0.82;

/// Judges a readable run. `deliberate` is for places that only ever hold chosen data.
pub fn judge(text: &str, deliberate: bool) -> Option<Verdict> {
    let trimmed = text.trim();
    let chars = trimmed.chars().count();
    let verdict = |level, reason, count: usize| Some(Verdict { level, reason, count: count as u32 });
    if chars < 3 || is_filler(trimmed) {
        return None;
    }
    if is_code(trimmed) {
        return if deliberate || chars >= 24 { verdict(Level::Repeated, Reason::Code, 0) } else { None };
    }

    let foreign = non_latin(trimmed);
    if foreign >= 4 && foreign * 2 >= trimmed.chars().filter(|c| c.is_alphabetic()).count() {
        let level = if foreign >= 5 { Level::Clear } else { Level::Possible };
        return verdict(level, Reason::Script, foreign);
    }

    let lower = trimmed.to_lowercase();
    if has_address(&lower) {
        return verdict(Level::Clear, Reason::Address, 1);
    }

    let letters = trimmed.chars().filter(|c| c.is_alphabetic()).count();
    let spaces = trimmed.chars().filter(|c| c.is_whitespace()).count();
    let mut known: Vec<&str> = Vec::new();
    let mut known_letters = 0;
    for word in words::split(&lower) {
        if words::is_known(word) {
            known_letters += word.len();
            if !known.contains(&word) && known.len() < 1000 {
                known.push(word);
            }
        }
    }
    let longest = known.iter().map(|w| w.len()).max().unwrap_or(0);
    let mostly_letters = (letters + spaces) * 10 >= chars * 6;
    let covered = known_letters * 2 >= letters;
    let several = known.len() >= 2 && known_letters >= 6 && longest >= 3;
    let one = known.len() == 1 && longest >= 5 && known_letters * 3 >= chars * 2;
    let many = known.len() >= 5 && known_letters * 3 >= letters;
    // Headlines are full of names, dates and amounts that no word list has.
    let headline =
        known.len() >= 4 && known_letters >= 14 && letters * 2 >= chars && (chars / 14..=chars / 3).contains(&spaces);
    if ((several || one) && covered && mostly_letters && chars >= 6) || many || headline {
        return verdict(Level::Clear, Reason::Words, known.len());
    }

    if is_art(trimmed) {
        return verdict(Level::Clear, Reason::Art, chars);
    }

    let vowels = vowel_share(trimmed);
    let natural = (0.2..=0.65).contains(&vowels) && odd_case(trimmed) * 12 <= letters;
    let sentence = chars >= 24 && letters * 10 >= chars * 7 && (chars / 14..=chars / 3).contains(&spaces) && natural;
    if sentence && words::plausibility(trimmed) >= PLAUSIBLE {
        return verdict(Level::Clear, Reason::Sentence, chars);
    }
    if chars >= 24 {
        return verdict(Level::Possible, Reason::LongText, chars);
    }
    let fragment = natural && letters * 10 >= chars * 7;
    if deliberate || (chars >= 12 && fragment) || (chars >= 6 && fragment && longest >= 4) {
        return verdict(Level::Possible, Reason::Fragment, chars);
    }
    None
}

/// Text for lists: capped, with control characters taken out.
/// The bytes as text of exactly the same length, so a position in one is the same in the other.
/// Each byte that is not UTF-8 becomes one placeholder, where a lossy conversion would use three.
pub fn same_length(data: &[u8]) -> Cow<'_, str> {
    if let Ok(text) = std::str::from_utf8(data) {
        return Cow::Borrowed(text);
    }
    let mut text = String::with_capacity(data.len());
    for chunk in data.utf8_chunks() {
        text.push_str(chunk.valid());
        text.extend(std::iter::repeat_n('\u{1A}', chunk.invalid().len()));
    }
    Cow::Owned(text)
}

pub fn preview(data: &[u8], max: usize) -> String {
    let head = &data[..data.len().min(max * 4)];
    let text = String::from_utf8_lossy(head);
    let mut out = String::new();
    let clean = text.trim().chars().filter(|c| *c == '\n' || !c.is_control());
    for (i, c) in clean.enumerate() {
        if i == max {
            break;
        }
        out.push(c);
    }
    out
}

/// Whether bytes are text a person could read: UTF-8 with few control characters.
pub fn is_readable(data: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(data) else { return false };
    let control = text.chars().filter(|c| c.is_control() && !c.is_whitespace()).count();
    control * 20 <= text.chars().count()
}

/// The words of a JSON post: the first string under a key such as `text` or `message`.
pub fn json_text(json: &str) -> Option<String> {
    if !json.trim_start().starts_with('{') {
        return None;
    }
    for key in ["text", "message", "msg", "content", "body"] {
        let marker = format!("\"{key}\"");
        let Some(at) = json.find(&marker) else { continue };
        let rest = json[at + marker.len()..].trim_start().strip_prefix(':')?.trim_start();
        let Some(rest) = rest.strip_prefix('"') else { continue };
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return (!out.trim().is_empty()).then_some(out),
                '\\' => match chars.next()? {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => {}
                    'u' => {
                        let unit = |chars: &mut std::str::Chars| {
                            u32::from_str_radix(&chars.take(4).collect::<String>(), 16).ok()
                        };
                        let mut code = unit(&mut chars)?;
                        // Characters outside the first plane are written as two halves.
                        if (0xD800..0xDC00).contains(&code) && chars.as_str().starts_with("\\u") {
                            chars.nth(1);
                            let low = unit(&mut chars).filter(|low| (0xDC00..0xE000).contains(low))?;
                            code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                        }
                        out.extend(char::from_u32(code));
                    }
                    other => out.push(other),
                },
                _ => out.push(c),
            }
        }
        return None;
    }
    None
}

/// Groups equal text, ignoring case and spacing. Numbers and long hex codes count as the same, so a
/// template sent over and over with a new number each time is seen to repeat.
pub fn key(text: &str) -> i64 {
    hashed(&template(&normal(text)))
}

/// Groups only text that is the same apart from case and spacing. Keys need this, since every
/// hex key would otherwise look like the same template.
pub fn exact_key(text: &str) -> i64 {
    hashed(&normal(text))
}

fn normal(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn hashed(text: &str) -> i64 {
    let hash = sha256::Hash::hash(text.as_bytes());
    i64::from_le_bytes(hash.as_byte_array()[..8].try_into().unwrap())
}

/// Replaces each number, and each hex code of 8 or more characters, with `#`.
fn template(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let run = rest.bytes().take_while(u8::is_ascii_hexdigit).count();
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let hex = run >= 8 && rest[..run].bytes().any(|b| b.is_ascii_digit());
        let take = if hex { run } else { digits };
        if take > 0 {
            out.push('#');
            rest = &rest[take..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::json_text;

    #[test]
    fn json_text_reads_escapes() {
        assert_eq!(json_text(r#"{"text":"Hi \ud83d\ude00\nthere"}"#).as_deref(), Some("Hi \u{1F600}\nthere"));
        assert_eq!(json_text(r#"{"text":"Hi \ud83d\u0041"}"#), None);
    }
}
