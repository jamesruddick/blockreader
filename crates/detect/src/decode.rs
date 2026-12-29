//! Undoes the ways content is wrapped for storage: compression, Base64 and yEnc.

use std::io::Read;

use crate::MAX_CONTENT;
use crate::file::crc32;
use crate::finding::Encoding;

/// Shortest Base64 worth decoding. Shorter runs are as likely to be names or codes.
pub const MIN_BASE64: usize = 32;

/// Rebuilds stored content, refusing to grow past the content limit.
pub fn content(data: &[u8], encoding: Encoding) -> Option<Vec<u8>> {
    let limit = MAX_CONTENT as u64 + 1;
    let mut out = Vec::new();
    match encoding {
        Encoding::Plain => out.extend_from_slice(data),
        Encoding::Gzip => drop(flate2::read::GzDecoder::new(data).take(limit).read_to_end(&mut out).ok()?),
        Encoding::Brotli => drop(brotli::Decompressor::new(data, 4096).take(limit).read_to_end(&mut out).ok()?),
        Encoding::Base64 => out = base64(data),
        Encoding::Yenc => out = yenc(data)?.data,
    }
    (out.len() <= MAX_CONTENT).then_some(out)
}

fn base64_value(byte: u8) -> Option<u8> {
    Some(match byte {
        b'A'..=b'Z' => byte - b'A',
        b'a'..=b'z' => byte - b'a' + 26,
        b'0'..=b'9' => byte - b'0' + 52,
        b'+' | b'-' => 62,
        b'/' | b'_' => 63,
        _ => return None,
    })
}

/// Reads standard or URL-safe Base64, skipping line breaks and stopping at anything else.
pub fn base64(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0);
    for &byte in data {
        let value = match base64_value(byte) {
            Some(value) => value,
            None if matches!(byte, b'\r' | b'\n') => continue,
            None => break,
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

/// Stretches of text that look like Base64: long, in both cases, and with digits or symbols, so
/// ordinary words and hex codes are left alone. Line breaks inside a stretch are allowed.
pub fn base64_runs(text: &[u8]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < text.len() {
        if base64_value(text[at]).is_none() {
            at += 1;
            continue;
        }
        let start = at;
        let mut end = at;
        while end < text.len() {
            match text[end] {
                b if base64_value(b).is_some() => end += 1,
                b'\r' | b'\n' if text.get(end + 1).is_some_and(|b| base64_value(*b).is_some() || *b == b'\n') => {
                    end += 1;
                }
                _ => break,
            }
        }
        for _ in 0..2 {
            end += usize::from(text.get(end) == Some(&b'='));
        }
        let run = &text[start..end];
        let symbol = |b: &u8| b.is_ascii_digit() || b"+/-_".contains(b);
        let looks = run.len() >= MIN_BASE64
            && run.iter().any(u8::is_ascii_uppercase)
            && run.iter().any(u8::is_ascii_lowercase)
            && run.iter().any(symbol)
            && !run.contains(&b' ');
        if looks {
            found.push((start, end - start));
        }
        at = end.max(at + 1);
    }
    found
}

/// A file encoded with yEnc, as Usenet posts carry them.
#[derive(Debug, PartialEq, Eq)]
pub struct Yenc {
    pub data: Vec<u8>,
    /// Bytes read, through the end of the closing line, or all of them when it is missing.
    pub len: usize,
    /// The closing line was found.
    pub complete: bool,
    /// The size and checksum on the closing line match the data.
    pub proven: bool,
}

pub const YENC_START: &[u8] = b"=ybegin ";

fn line(data: &[u8]) -> (&[u8], usize) {
    match data.iter().position(|b| *b == b'\n') {
        Some(at) => (&data[..at], at + 1),
        None => (data, data.len()),
    }
}

fn field<'a>(line: &'a [u8], name: &str) -> Option<&'a str> {
    let text = std::str::from_utf8(line).ok()?;
    text.split_ascii_whitespace().find_map(|word| word.strip_prefix(name)?.strip_prefix('='))
}

/// Decodes yEnc that starts with its `=ybegin` line. A missing end decodes as far as the data goes.
pub fn yenc(data: &[u8]) -> Option<Yenc> {
    if !data.starts_with(YENC_START) {
        return None;
    }
    let (head, mut at) = line(data);
    let size: usize = field(head, "size")?.trim_end_matches('\r').parse().ok()?;
    if size > MAX_CONTENT {
        return None;
    }
    let (next, skip) = line(&data[at..]);
    if next.starts_with(b"=ypart ") {
        at += skip;
    }
    let mut out = Vec::with_capacity(size.min(data.len()));
    let mut escaped = false;
    while at < data.len() {
        let byte = data[at];
        if !escaped && byte == b'=' && data[at..].starts_with(b"=yend") {
            let (tail, used) = line(&data[at..]);
            let checksum = field(tail, "pcrc32").or_else(|| field(tail, "crc32"));
            let crc = checksum.and_then(|c| u32::from_str_radix(c.trim_end_matches('\r'), 16).ok());
            let length = field(tail, "size").and_then(|s| s.trim_end_matches('\r').parse::<usize>().ok());
            let proven = length == Some(out.len()) && crc.is_some_and(|c| c == crc32(&out));
            return Some(Yenc { data: out, len: at + used, complete: true, proven });
        }
        at += 1;
        match byte {
            _ if escaped => {
                out.push(byte.wrapping_sub(106));
                escaped = false;
            }
            b'=' => escaped = true,
            b'\r' | b'\n' => {}
            _ => out.push(byte.wrapping_sub(42)),
        }
        if out.len() > size {
            return None;
        }
    }
    Some(Yenc { data: out, len: data.len(), complete: false, proven: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(data: &[u8]) -> Vec<u8> {
        let mut out = format!("=ybegin line=128 size={} name=a.bin\r\n", data.len()).into_bytes();
        for (i, byte) in data.iter().enumerate() {
            let b = byte.wrapping_add(42);
            if matches!(b, 0 | b'\n' | b'\r' | b'=') {
                out.extend([b'=', b.wrapping_add(64)]);
            } else {
                out.push(b);
            }
            if i % 128 == 127 {
                out.extend(b"\r\n");
            }
        }
        out.extend(format!("\r\n=yend size={} crc32={:08x}\r\n", data.len(), crc32(data)).as_bytes());
        out
    }

    #[test]
    fn yenc_round_trips_and_checks_itself() {
        let data: Vec<u8> = (0..=255).cycle().take(1000).collect();
        let encoded = encode(&data);
        let found = yenc(&encoded).unwrap();
        assert_eq!((found.data, found.len, found.proven), (data.clone(), encoded.len(), true));

        let mut broken = encoded.clone();
        broken[60] ^= 1;
        assert!(!yenc(&broken).unwrap().proven);

        let cut = yenc(&encoded[..500]).unwrap();
        assert!(!cut.complete && data.starts_with(&cut.data));
        assert_eq!(content(&encoded, Encoding::Yenc), Some(data));
    }

    #[test]
    fn base64_runs_skip_words_and_hex() {
        let text = b"see aGVsbG8gd29ybGQsIHRoaXMgaXMgYmFzZTY0IHRleHQ= and 0123456789abcdef0123456789abcdef plus internationalizationsareverylongwords";
        let runs = base64_runs(text);
        assert_eq!(runs.len(), 1);
        let (at, len) = runs[0];
        assert_eq!(base64(&text[at..at + len]), b"hello world, this is base64 text");
    }
}
