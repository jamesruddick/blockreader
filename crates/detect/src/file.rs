//! Recognizes files by signature and checks whether they are whole.

use std::io::Read;

use flate2::Crc;
use flate2::bufread::GzDecoder;

use crate::MAX_CONTENT;
use crate::finding::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileType {
    Png,
    Jpeg,
    Gif,
    WebP,
    Avif,
    Pdf,
    Zip,
    Gzip,
    SevenZip,
}

/// Whether a file is all there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// Start and end were found. `proven` means its own structure or checksums confirm it.
    Complete {
        len: usize,
        proven: bool,
    },
    /// Everything so far fits, but the data runs out.
    Partial,
    Invalid,
}

impl FileType {
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::WebP => "image/webp",
            Self::Avif => "image/avif",
            Self::Pdf => "application/pdf",
            Self::Zip => "application/zip",
            Self::Gzip => "application/gzip",
            Self::SevenZip => "application/x-7z-compressed",
        }
    }

    pub fn kind(self) -> Kind {
        match self {
            Self::Png | Self::Jpeg | Self::Gif | Self::WebP | Self::Avif => Kind::Image,
            Self::Pdf => Kind::Document,
            Self::Zip | Self::Gzip | Self::SevenZip => Kind::Archive,
        }
    }

    /// Reads the signature at the start of `data`.
    pub fn identify(data: &[u8]) -> Option<Self> {
        match data {
            [0x89, b'P', b'N', b'G', 13, 10, 26, 10, ..] => Some(Self::Png),
            [0xFF, 0xD8, 0xFF, 0xC0..=0xFE, ..] => Some(Self::Jpeg),
            [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some(Self::Gif),
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(Self::WebP),
            [_, _, _, _, b'f', b't', b'y', b'p', ..] if avif_brand(data) => Some(Self::Avif),
            [b'%', b'P', b'D', b'F', b'-', b'0'..=b'9', ..] => Some(Self::Pdf),
            [b'P', b'K', 3, 4, ..] => Some(Self::Zip),
            [0x1F, 0x8B, 8, ..] => Some(Self::Gzip),
            [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C, ..] => Some(Self::SevenZip),
            _ => None,
        }
    }

    pub fn check(self, data: &[u8]) -> Check {
        match self {
            Self::Png => png(data),
            Self::Jpeg => jpeg(data),
            Self::Gif => gif(data),
            Self::WebP => webp(data),
            Self::Avif => avif(data),
            Self::Pdf => pdf(data),
            Self::Zip => zip(data),
            Self::Gzip => gzip(data),
            Self::SevenZip => seven_zip(data),
        }
    }
}

const MIN_PARTIAL: usize = 16;

/// The first file in `data` that is whole, or failing that one that starts correctly.
pub fn find(data: &[u8]) -> Option<(usize, FileType, Check)> {
    const MAX_TRIES: usize = 32;
    let mut partial = None;
    let mut tries = 0;
    for at in 0..data.len().saturating_sub(5) {
        if !matches!(data[at], 0x89 | 0xFF | b'G' | b'R' | 0 | b'%' | b'P' | 0x1F | b'7') {
            continue;
        }
        let Some(kind) = FileType::identify(&data[at..]) else { continue };
        tries += 1;
        if tries > MAX_TRIES {
            break;
        }
        match kind.check(&data[at..]) {
            Check::Invalid => {}
            // A signature in the last few bytes says too little to wait for the rest.
            Check::Partial if data.len() - at < MIN_PARTIAL => {}
            Check::Partial => {
                partial.get_or_insert((at, kind, Check::Partial));
            }
            done => return Some((at, kind, done)),
        }
    }
    partial
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(data);
    crc.sum()
}

fn be32(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().unwrap()) as usize)
}

fn le32(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().unwrap()) as usize)
}

fn le16(data: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().unwrap()) as usize)
}

fn png(data: &[u8]) -> Check {
    let mut at = 8;
    loop {
        let (Some(len), Some(name)) = (be32(data, at), data.get(at + 4..at + 8)) else { return Check::Partial };
        if len > MAX_CONTENT || !name.iter().all(u8::is_ascii_alphabetic) || (at == 8 && name != b"IHDR") {
            return Check::Invalid;
        }
        let Some(crc) = be32(data, at + 8 + len) else { return Check::Partial };
        if crc32(&data[at + 4..at + 8 + len]) as usize != crc {
            return Check::Invalid;
        }
        at += len + 12;
        if name == b"IEND" {
            return Check::Complete { len: at, proven: true };
        }
    }
}

fn jpeg(data: &[u8]) -> Check {
    let mut at = 2;
    let mut segments = 0;
    // A picture needs a frame header and the start of its scan.
    let (mut frame, mut scan) = (false, false);
    // A few bytes can look like a JPEG by chance, so a partial match needs two sound segments.
    let partial = |segments| if segments >= 2 { Check::Partial } else { Check::Invalid };
    loop {
        let (Some(&mark), Some(&code)) = (data.get(at), data.get(at + 1)) else { return partial(segments) };
        if mark != 0xFF {
            return Check::Invalid;
        }
        match code {
            0xFF => at += 1,
            0xD9 => {
                let len = at + 2;
                return Check::Complete { len, proven: segments >= 3 && frame && scan };
            }
            0xC0..=0xCF | 0xDA..=0xEF | 0xFE => {
                let Some(len) = data.get(at + 2..at + 4) else { return partial(segments) };
                let len = usize::from(len[0]) << 8 | usize::from(len[1]);
                if len < 2 {
                    return Check::Invalid;
                }
                segments += 1;
                frame |= matches!(code, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF);
                scan |= code == 0xDA;
                at += 2 + len;
                if code == 0xDA {
                    loop {
                        match (data.get(at), data.get(at + 1)) {
                            (Some(0xFF), Some(0 | 0xD0..=0xD7)) => at += 2,
                            (Some(0xFF), Some(_)) => break,
                            (Some(_), Some(_)) => at += 1,
                            _ => return partial(segments),
                        }
                    }
                }
            }
            _ => return Check::Invalid,
        }
    }
}

fn gif(data: &[u8]) -> Check {
    let table = |flags: u8| if flags & 0x80 != 0 { 3 << ((flags & 7) + 1) } else { 0 };
    let (Some(width), Some(height)) = (le16(data, 6), le16(data, 8)) else { return Check::Partial };
    if width == 0 || height == 0 {
        return Check::Invalid;
    }
    let Some(&flags) = data.get(10) else { return Check::Partial };
    let mut at = 13 + table(flags);
    let mut frames = 0;
    loop {
        let Some(&block) = data.get(at) else { return Check::Partial };
        match block {
            0x3B => return Check::Complete { len: at + 1, proven: frames > 0 },
            0x21 => at += 2,
            0x2C => {
                let Some(&flags) = data.get(at + 9) else { return Check::Partial };
                at += 10 + table(flags) + 1;
                frames += 1;
            }
            _ => return Check::Invalid,
        }
        loop {
            let Some(&size) = data.get(at) else { return Check::Partial };
            at += 1 + size as usize;
            if size == 0 {
                break;
            }
        }
    }
}

fn webp(data: &[u8]) -> Check {
    let Some(size) = le32(data, 4) else { return Check::Partial };
    let len = 8 + size;
    if !(20..=MAX_CONTENT).contains(&len) {
        return Check::Invalid;
    }
    if !matches!(data.get(12..16), None | Some(b"VP8 " | b"VP8L" | b"VP8X")) {
        return Check::Invalid;
    }
    if data.len() < len {
        return Check::Partial;
    }
    let mut at = 12;
    while at + 8 <= len {
        let size = le32(data, at + 4).unwrap_or(usize::MAX);
        if size > len {
            return Check::Invalid;
        }
        at += 8 + size + (size & 1);
    }
    Check::Complete { len, proven: at == len || at == len + 1 }
}

/// AVIF names itself in the brands of its first box.
fn avif_brand(data: &[u8]) -> bool {
    let Some(size) = be32(data, 0) else { return false };
    let brands = (16..=64).contains(&size).then(|| data.get(8..size)).flatten();
    // The second four bytes are a version number, not a brand.
    brands
        .is_some_and(|b| b.as_chunks::<4>().0.iter().enumerate().any(|(i, c)| i != 1 && matches!(c, b"avif" | b"avis")))
}

/// Walks the top-level boxes. The file ends after its picture data once something that is not a box follows.
fn avif(data: &[u8]) -> Check {
    let (mut at, mut meta, mut picture) = (0, false, false);
    loop {
        let end = |otherwise| match meta && picture {
            true => Check::Complete { len: at, proven: true },
            false => otherwise,
        };
        let (Some(size), Some(name)) = (be32(data, at), data.get(at + 4..at + 8)) else { return end(Check::Partial) };
        let size = match size {
            1 => match data.get(at + 8..at + 16) {
                Some(large) => usize::try_from(u64::from_be_bytes(large.try_into().unwrap())).unwrap_or(usize::MAX),
                None => return end(Check::Partial),
            },
            size => size,
        };
        if !(8..=MAX_CONTENT).contains(&size) || !name.iter().all(|c| c.is_ascii_alphanumeric() || *c == b' ') {
            return end(Check::Invalid);
        }
        if data.len() - at < size {
            return end(Check::Partial);
        }
        meta |= name == b"meta";
        picture |= name == b"mdat";
        at += size;
    }
}

fn rfind(data: &[u8], needle: &[u8]) -> Option<usize> {
    data.windows(needle.len()).rposition(|w| w == needle)
}

fn pdf(data: &[u8]) -> Check {
    let Some(end) = rfind(data, b"%%EOF") else { return Check::Partial };
    let before = &data[..end];
    let proven = rfind(before, b"startxref").is_some_and(|at| {
        let digits: String = before[at + 9..]
            .iter()
            .skip_while(|b| b.is_ascii_whitespace())
            .take_while(|b| b.is_ascii_digit())
            .take(10)
            .map(|b| *b as char)
            .collect();
        let target = digits.parse::<usize>().ok().and_then(|at| data.get(at..at + 20));
        target.is_some_and(|t| {
            let t = t.trim_ascii_start();
            t.starts_with(b"xref") || t.windows(4).any(|w| w == b" obj")
        })
    });
    let mut len = end + 5;
    for newline in *b"\r\n" {
        if data.get(len) == Some(&newline) {
            len += 1;
        }
    }
    Check::Complete { len, proven }
}

fn zip(data: &[u8]) -> Check {
    let (Some(version), Some(method), Some(name)) = (le16(data, 4), le16(data, 8), le16(data, 26)) else {
        return Check::Partial;
    };
    let known = matches!(method, 0 | 8 | 9 | 12 | 14 | 93 | 95 | 98 | 99);
    if version & 0xFF > 63 || !known || name == 0 || name > 1024 {
        return Check::Invalid;
    }
    if data.iter().skip(30).take(name).any(|b| *b < 0x20) {
        return Check::Invalid;
    }
    let mut from = data.len();
    while let Some(at) = rfind(&data[..from], b"PK\x05\x06") {
        if let (Some(size), Some(offset), Some(comment)) =
            (le32(data, at + 12), le32(data, at + 16), le16(data, at + 20))
        {
            let len = at + 22 + comment;
            if len <= data.len() && offset.checked_add(size) == Some(at) && data[offset..].starts_with(b"PK\x01\x02") {
                return Check::Complete { len, proven: true };
            }
        }
        from = at;
        if data.len() - at > 70_000 {
            break;
        }
    }
    Check::Partial
}

/// Names of the files inside a whole zip archive, from its central directory.
pub fn zip_names(data: &[u8], max: usize) -> Vec<String> {
    let Some(end) = rfind(data, b"PK\x05\x06") else { return Vec::new() };
    let (Some(count), Some(mut at)) = (le16(data, end + 10), le32(data, end + 16)) else { return Vec::new() };
    let mut names = Vec::new();
    for _ in 0..count.min(max) {
        if data.get(at..at + 4) != Some(b"PK\x01\x02") {
            break;
        }
        let (Some(name), Some(extra), Some(comment)) = (le16(data, at + 28), le16(data, at + 30), le16(data, at + 32))
        else {
            break;
        };
        let Some(bytes) = data.get(at + 46..at + 46 + name) else { break };
        names.push(String::from_utf8_lossy(bytes).into_owned());
        at += 46 + name + extra + comment;
    }
    names
}

fn gzip(data: &[u8]) -> Check {
    // Three bytes match by chance too often to call a file started without its whole header.
    let Some(&[flags, t0, t1, t2, t3, extra, os]) = data.get(3..10) else { return Check::Invalid };
    let time = u32::from_le_bytes([t0, t1, t2, t3]);
    let plausible = flags < 0x20 && matches!(extra, 0 | 2 | 4) && (os <= 13 || os == 255);
    if !plausible || (time != 0 && !(700_000_000..2_500_000_000).contains(&time)) {
        return Check::Invalid;
    }
    let mut rest = data;
    let mut decoder = GzDecoder::new(&mut rest);
    let mut sink = [0; 16 * 1024];
    let mut total = 0;
    loop {
        match decoder.read(&mut sink) {
            Ok(0) => break,
            Ok(n) => {
                total += n;
                if total > MAX_CONTENT {
                    return Check::Invalid;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Check::Partial,
            Err(_) => return Check::Invalid,
        }
    }
    drop(decoder);
    Check::Complete { len: data.len() - rest.len(), proven: true }
}

fn seven_zip(data: &[u8]) -> Check {
    let Some(start) = data.get(12..32) else { return Check::Partial };
    if le32(data, 8) != Some(crc32(start) as usize) {
        return Check::Invalid;
    }
    let offset = u64::from_le_bytes(start[..8].try_into().unwrap());
    let size = u64::from_le_bytes(start[8..16].try_into().unwrap());
    let end = offset.saturating_add(size).saturating_add(32);
    if end > MAX_CONTENT as u64 {
        return Check::Invalid;
    }
    let (from, end) = (32 + offset as usize, end as usize);
    if data.len() < end {
        return Check::Partial;
    }
    match le32(data, 28) == Some(crc32(&data[from..end]) as usize) {
        true => Check::Complete { len: end, proven: true },
        false => Check::Invalid,
    }
}

/// A 4-byte length and CRC32 in front of the data, as some uploaders write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Header {
    Verified {
        len: usize,
    },
    /// A believable header in front of a known file type whose data runs out.
    Partial {
        len: usize,
    },
}

pub const HEADER_LEN: usize = 8;

pub fn header(data: &[u8]) -> Option<Header> {
    let len = le32(data, 0)?;
    let crc = le32(data, 4)?;
    if !(4..=MAX_CONTENT).contains(&len) {
        return None;
    }
    let body = &data[HEADER_LEN..];
    if body.len() >= len {
        return (crc32(&body[..len]) as usize == crc).then_some(Header::Verified { len });
    }
    let believable = FileType::identify(body).is_some_and(|t| t.check(body) == Check::Partial);
    believable.then_some(Header::Partial { len })
}
