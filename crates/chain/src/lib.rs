//! Reads Bitcoin Core block files and works out the order of the blocks in them.

mod error;
mod files;
mod order;
#[cfg(feature = "testing")]
pub mod testing;
mod xor;

pub use error::ChainError;
pub use files::{Location, read_at};
pub use order::{BlockRef, BlockSource, Chain, Refresh};
pub use xor::XorKey;
