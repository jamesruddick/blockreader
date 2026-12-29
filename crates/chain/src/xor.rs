use std::io;
use std::path::Path;

use crate::ChainError;

/// The key Bitcoin Core uses to scramble block files. It repeats by file position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XorKey([u8; 8]);

impl XorKey {
    pub fn new(key: [u8; 8]) -> Self {
        Self(key)
    }

    pub fn load(blocks_dir: &Path) -> Result<Self, ChainError> {
        let path = blocks_dir.join("xor.dat");
        match std::fs::read(&path) {
            Ok(bytes) => bytes.try_into().map(Self).map_err(|_| ChainError::BadKey(path)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(ChainError::io(&path, e)),
        }
    }

    pub fn apply(&self, offset: u64, data: &mut [u8]) {
        if self.0 == [0; 8] {
            return;
        }
        let mut key = self.0;
        key.rotate_left((offset % 8) as usize);
        let word = u64::from_ne_bytes(key);
        let (chunks, rest) = data.as_chunks_mut::<8>();
        for bytes in chunks {
            *bytes = (u64::from_ne_bytes(*bytes) ^ word).to_ne_bytes();
        }
        for (byte, k) in rest.iter_mut().zip(key) {
            *byte ^= k;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_by_file_position() {
        let key = XorKey::new([1, 2, 3, 4, 5, 6, 7, 8]);
        let mut whole = vec![0u8; 40];
        key.apply(0, &mut whole);
        let mut part = vec![0u8; 20];
        key.apply(13, &mut part);
        assert_eq!(part, whole[13..33]);
        key.apply(0, &mut whole);
        assert_eq!(whole, vec![0u8; 40]);
    }
}
