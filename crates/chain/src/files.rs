use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use bitcoin::Network;
use bitcoin::block::Header;
use bitcoin::consensus::deserialize;

use crate::{ChainError, XorKey};

const HEADER_LEN: usize = 80;
const PREFIX_LEN: usize = 8;
const RECORD_LEN: usize = PREFIX_LEN + HEADER_LEN;
const MAX_BLOCK: u32 = 4_000_000;
const PROBE: usize = 8 * 1024;
const SEARCH_CHUNK: usize = 1024 * 1024;

/// Where one block's bytes are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    pub file: u32,
    pub offset: u64,
    pub size: u32,
}

pub fn block_path(dir: &Path, file: u32) -> PathBuf {
    dir.join(format!("blk{file:05}.dat"))
}

pub fn list(dir: &Path) -> Result<BTreeMap<u32, u64>, ChainError> {
    let entries = std::fs::read_dir(dir).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => ChainError::MissingFolder(dir.to_owned()),
        _ => ChainError::io(dir, e),
    })?;
    let mut files = BTreeMap::new();
    for entry in entries {
        let entry = entry.map_err(|e| ChainError::io(dir, e))?;
        let name = entry.file_name();
        let number = name
            .to_str()
            .and_then(|n| n.strip_prefix("blk")?.strip_suffix(".dat"))
            .filter(|n| n.len() >= 5)
            .and_then(|n| n.parse().ok());
        if let Some(number) = number {
            let path = entry.path();
            let len = std::fs::metadata(&path).map_err(|e| ChainError::io(&path, e))?.len();
            files.insert(number, len);
        }
    }
    let Some(&last) = files.keys().next_back() else {
        return Err(ChainError::NoBlockFiles(dir.to_owned()));
    };
    match (0..last).find(|n| !files.contains_key(n)) {
        Some(missing) => Err(ChainError::Pruned { missing }),
        None => Ok(files),
    }
}

/// Reads and unscrambles bytes. The file is only ever opened for reading.
pub fn read_at(dir: &Path, key: XorKey, file: u32, offset: u64, len: usize) -> Result<Vec<u8>, ChainError> {
    let path = block_path(dir, file);
    let read = || -> io::Result<Vec<u8>> {
        let mut handle = File::open(&path)?;
        handle.seek(SeekFrom::Start(offset))?;
        let mut data = vec![0; len];
        handle.read_exact(&mut data)?;
        Ok(data)
    };
    let mut data = read().map_err(|e| ChainError::io(&path, e))?;
    key.apply(offset, &mut data);
    Ok(data)
}

pub struct FoundHeader {
    pub header: Header,
    pub location: Location,
}

pub struct FileScan {
    pub found: Vec<FoundHeader>,
    /// Everything before this position has been dealt with.
    pub resume: u64,
}

struct Reader {
    file: File,
    key: XorKey,
    len: u64,
    start: u64,
    buf: Vec<u8>,
}

impl Reader {
    fn slice(&mut self, offset: u64, len: usize) -> io::Result<&[u8]> {
        let end = offset + len as u64;
        if offset < self.start || end > self.start + self.buf.len() as u64 {
            let want = (PROBE.max(len) as u64).min(self.len.saturating_sub(offset)) as usize;
            self.buf.resize(want, 0);
            self.start = offset;
            self.file.seek(SeekFrom::Start(offset))?;
            self.file.read_exact(&mut self.buf)?;
        }
        let from = (offset - self.start) as usize;
        self.buf.get(from..from + len).ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }

    /// Finds the next plausible record at or after `offset`, skipping padding and garbage.
    fn search(&mut self, mut offset: u64, magic: [u8; 4]) -> io::Result<Option<u64>> {
        let mut chunk = Vec::new();
        while offset + RECORD_LEN as u64 <= self.len {
            let want = (SEARCH_CHUNK as u64).min(self.len - offset) as usize;
            chunk.resize(want, 0);
            self.file.seek(SeekFrom::Start(offset))?;
            self.file.read_exact(&mut chunk)?;
            self.key.apply(offset, &mut chunk);
            if let Some(at) = chunk.windows(4).position(|w| w == magic) {
                return Ok(Some(offset + at as u64));
            }
            offset += (want - 3) as u64;
        }
        Ok(None)
    }
}

/// Collects block headers from one file, starting at `from`.
///
/// Bitcoin Core reserves space ahead of time, so the end of the newest file is padding. A record
/// that is not complete yet is left for the next pass by not moving `resume` past it.
pub fn scan_headers(
    dir: &Path,
    key: XorKey,
    network: Network,
    file: u32,
    len: u64,
    from: u64,
) -> Result<FileScan, ChainError> {
    let path = block_path(dir, file);
    let scan = || -> io::Result<FileScan> {
        let mut result = FileScan { found: Vec::new(), resume: from };
        if from + RECORD_LEN as u64 > len {
            return Ok(result);
        }
        let magic = network.magic().to_bytes();
        let mut reader = Reader { file: File::open(&path)?, key, len, start: 0, buf: Vec::new() };
        let mut at = from;
        let first_pass = from == 0;
        while at + RECORD_LEN as u64 <= len {
            let raw = reader.slice(at, RECORD_LEN)?;
            if raw.iter().all(|b| *b == 0) && !first_pass {
                break;
            }
            let mut record = raw.to_vec();
            key.apply(at, &mut record);
            if record[..4] != magic {
                match reader.search(at, magic)? {
                    Some(next) => at = next,
                    None => break,
                }
                continue;
            }
            let size = u32::from_le_bytes(record[4..8].try_into().unwrap());
            if !(HEADER_LEN as u32 + 1..=MAX_BLOCK).contains(&size) {
                at += 4;
                continue;
            }
            let end = at + PREFIX_LEN as u64 + u64::from(size);
            let header =
                deserialize::<Header>(&record[PREFIX_LEN..]).ok().filter(|h| h.validate_pow(h.target()).is_ok());
            let Some(header) = header.filter(|_| end <= len) else {
                // Either still being written, or damaged. A later record settles which.
                match reader.search(at + 4, magic)? {
                    Some(next) => at = next,
                    None => break,
                }
                continue;
            };
            let location = Location { file, offset: at + PREFIX_LEN as u64, size };
            result.found.push(FoundHeader { header, location });
            at = end;
            result.resume = at;
        }
        Ok(result)
    };
    scan().map_err(|e| ChainError::io(&path, e))
}
