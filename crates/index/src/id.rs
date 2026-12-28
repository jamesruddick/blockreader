use serde::{Deserialize, Serialize};

/// Where a finding is: block height, position in the block, and a counter.
///
/// Packed into 53 bits, so it is also exact as a JavaScript number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Id(pub i64);

impl Id {
    pub const MAX_N: usize = 0xFFFF;

    pub fn new(height: u32, tx: u32, n: u32) -> Self {
        Self(i64::from(height) << 32 | i64::from(tx & 0xFFFF) << 16 | i64::from(n & 0xFFFF))
    }

    pub fn first_in(height: u32) -> Self {
        Self::new(height, 0, 0)
    }

    pub fn height(self) -> u32 {
        (self.0 >> 32) as u32
    }

    pub fn tx(self) -> u32 {
        (self.0 >> 16 & 0xFFFF) as u32
    }

    /// The same transaction, without the counter.
    pub fn whole_tx(self) -> Self {
        Self(self.0 & !0xFFFF)
    }
}

#[cfg(test)]
mod tests {
    use super::Id;

    #[test]
    fn packs_in_chain_order() {
        let id = Id::new(982_000, 16_000, 65_535);
        assert_eq!((id.height(), id.tx()), (982_000, 16_000));
        assert!(id.0 < 1 << 53);
        assert!(id < Id::first_in(982_001));
        assert_eq!(id.whole_tx(), Id::new(982_000, 16_000, 0));
    }
}
