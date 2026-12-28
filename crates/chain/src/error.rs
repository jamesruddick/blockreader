use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// Problems with the blocks folder, worded for the person running the program.
#[derive(Debug)]
pub enum ChainError {
    MissingFolder(PathBuf),
    NoBlockFiles(PathBuf),
    Pruned { missing: u32 },
    NoGenesis,
    BadKey(PathBuf),
    NoPermission(PathBuf),
    Damaged { height: u32, reason: String },
    Incomplete { height: u32 },
    Io { path: PathBuf, source: io::Error },
}

impl ChainError {
    pub fn io(path: &Path, source: io::Error) -> Self {
        match source.kind() {
            io::ErrorKind::PermissionDenied => Self::NoPermission(path.to_owned()),
            _ => Self::Io { path: path.to_owned(), source },
        }
    }
}

impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingFolder(p) => {
                write!(f, "The blocks folder was not found: {}. Check the path you set.", p.display())
            }
            Self::NoBlockFiles(p) => write!(
                f,
                "No block files (blk00000.dat and so on) were found in {}. Choose the \"blocks\" folder inside your Bitcoin Core data folder.",
                p.display()
            ),
            Self::Pruned { missing } => write!(
                f,
                "Block file blk{missing:05}.dat is missing. This looks like a pruned node, which deletes old blocks. BlockReader needs the full chain."
            ),
            Self::NoGenesis => write!(
                f,
                "The first Bitcoin block was not found in these files. They may belong to another network, or the xor.dat key may not match."
            ),
            Self::BadKey(p) => write!(f, "The key file {} is not valid. It should hold 8 bytes.", p.display()),
            Self::NoPermission(p) => write!(
                f,
                "No permission to read {}. Give this user read access, or run as a user who has it.",
                p.display()
            ),
            Self::Damaged { height, reason } => write!(f, "Block {height} is damaged on disk: {reason}."),
            Self::Incomplete { height } => write!(f, "Block {height} is not fully written yet."),
            Self::Io { path, source } => write!(f, "Could not read {}: {source}.", path.display()),
        }
    }
}

impl std::error::Error for ChainError {}
