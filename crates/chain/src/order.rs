use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use bitcoin::block::Header;
use bitcoin::consensus::deserialize;
use bitcoin::constants::genesis_block;
use bitcoin::hashes::Hash;
use bitcoin::{
    Block, BlockHash, Network, Transaction, TxMerkleNode, Txid, WitnessMerkleNode, Work, Wtxid, merkle_tree,
};
use rayon::prelude::*;

use crate::files::{self, Location};
use crate::{ChainError, XorKey};

const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockRef {
    pub height: u32,
    pub hash: BlockHash,
    pub location: Location,
    pub time: u32,
}

struct Node {
    hash: BlockHash,
    parent: u32,
    height: u32,
    time: u32,
    work: Work,
    location: Location,
}

/// What a refresh found, for progress and messages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refresh {
    pub new_headers: usize,
    /// Blocks whose parent is not in the files yet, so the node is still syncing.
    pub unconnected: usize,
}

/// Every block found on disk, and the chain with the most work through them.
pub struct Chain {
    dir: PathBuf,
    key: XorKey,
    network: Network,
    resume: BTreeMap<u32, u64>,
    nodes: Vec<Node>,
    by_hash: HashMap<BlockHash, u32>,
    waiting: HashMap<BlockHash, Vec<(Header, Location)>>,
    copies: HashMap<BlockHash, Vec<Location>>,
    best: Vec<u32>,
    bytes: Vec<u64>,
}

impl Chain {
    pub fn open(dir: &Path, network: Network) -> Result<Self, ChainError> {
        files::list(dir)?;
        Ok(Self {
            dir: dir.to_owned(),
            key: XorKey::load(dir)?,
            network,
            resume: BTreeMap::new(),
            nodes: Vec::new(),
            by_hash: HashMap::new(),
            waiting: HashMap::new(),
            copies: HashMap::new(),
            best: Vec::new(),
            bytes: vec![0],
        })
    }

    /// Reads headers that are new since the last call and picks the best chain again.
    pub fn refresh(&mut self) -> Result<Refresh, ChainError> {
        let files = files::list(&self.dir)?;
        let scans: Vec<_> = files
            .par_iter()
            .map(|(&file, &len)| {
                let from = self.resume.get(&file).copied().unwrap_or(0);
                files::scan_headers(&self.dir, self.key, self.network, file, len, from).map(|scan| (file, scan))
            })
            .collect::<Result<_, _>>()?;

        let mut new_headers = 0;
        for (file, scan) in scans {
            self.resume.insert(file, scan.resume);
            new_headers += scan.found.len();
            for found in scan.found {
                self.add(found.header, found.location);
            }
        }
        if self.nodes.is_empty() {
            return Err(ChainError::NoGenesis);
        }
        if new_headers > 0 {
            self.choose_best();
        }
        Ok(Refresh { new_headers, unconnected: self.waiting.values().map(Vec::len).sum() })
    }

    fn add(&mut self, header: Header, location: Location) {
        let mut queue = vec![(header, location)];
        while let Some((header, location)) = queue.pop() {
            let hash = header.block_hash();
            if self.by_hash.contains_key(&hash) {
                self.copies.entry(hash).or_default().push(location);
                continue;
            }
            let (parent, height, work) = if header.prev_blockhash == BlockHash::all_zeros() {
                if hash != genesis_block(self.network).block_hash() {
                    continue;
                }
                (NONE, 0, header.work())
            } else if let Some(&parent) = self.by_hash.get(&header.prev_blockhash) {
                let node = &self.nodes[parent as usize];
                (parent, node.height + 1, node.work + header.work())
            } else {
                let siblings = self.waiting.entry(header.prev_blockhash).or_default();
                if siblings.iter().any(|(h, _)| h.block_hash() == hash) {
                    self.copies.entry(hash).or_default().push(location);
                } else {
                    siblings.push((header, location));
                }
                continue;
            };
            self.by_hash.insert(hash, self.nodes.len() as u32);
            self.nodes.push(Node { hash, parent, height, time: header.time, work, location });
            queue.extend(self.waiting.remove(&hash).unwrap_or_default());
        }
    }

    fn choose_best(&mut self) {
        let mut tip = 0;
        for (i, node) in self.nodes.iter().enumerate() {
            // On a tie, stay on the current chain and otherwise keep the first one seen.
            let better = node.work > self.nodes[tip].work;
            let tied = node.work == self.nodes[tip].work;
            if better || (tied && self.best.last() == Some(&(i as u32))) {
                tip = i;
            }
        }
        let height = self.nodes[tip].height as usize;
        let mut at = tip as u32;
        let keep = self.best.len().min(height + 1);
        self.best.resize(height + 1, NONE);
        let mut changed_from = height + 1;
        loop {
            let h = self.nodes[at as usize].height as usize;
            if h < keep && self.best[h] == at {
                break;
            }
            self.best[h] = at;
            changed_from = h;
            at = self.nodes[at as usize].parent;
            if at == NONE {
                break;
            }
        }
        self.bytes.truncate(changed_from + 1);
        for h in changed_from..=height {
            let size = self.nodes[self.best[h] as usize].location.size;
            self.bytes.push(self.bytes[h] + u64::from(size));
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn key(&self) -> XorKey {
        self.key
    }

    pub fn tip(&self) -> Option<u32> {
        (self.best.len() as u32).checked_sub(1)
    }

    pub fn at(&self, height: u32) -> Option<BlockRef> {
        let node = &self.nodes[*self.best.get(height as usize)? as usize];
        Some(BlockRef { height, hash: node.hash, location: node.location, time: node.time })
    }

    /// The height of a block, if it is part of the best chain.
    pub fn height_of(&self, hash: &BlockHash) -> Option<u32> {
        let &i = self.by_hash.get(hash)?;
        let height = self.nodes[i as usize].height;
        (self.best.get(height as usize) == Some(&i)).then_some(height)
    }

    /// Total size of all blocks below `height`.
    pub fn bytes_before(&self, height: u32) -> u64 {
        self.bytes[(height as usize).min(self.bytes.len() - 1)]
    }

    pub fn copies(&self, hash: &BlockHash) -> Vec<Location> {
        self.copies.get(hash).cloned().unwrap_or_default()
    }

    pub fn source(&self, height: u32) -> Option<BlockSource> {
        let block = self.at(height)?;
        let mut locations = vec![block.location];
        locations.extend(self.copies(&block.hash));
        Some(BlockSource {
            block,
            locations,
            dir: self.dir.clone(),
            key: self.key,
            newest: self.tip().is_some_and(|tip| height + 2 > tip),
        })
    }
}

/// The first block that had to follow the witness rules.
const SEGWIT_HEIGHT: u32 = 481_824;

const WITNESS_MAGIC: [u8; 6] = [0x6a, 0x24, 0xaa, 0x21, 0xa9, 0xed];

fn has_witness(tx: &Transaction) -> bool {
    tx.input.iter().any(|i| !i.witness.is_empty())
}

/// The same check as `Block::check_witness_commitment`, but a transaction without witness data
/// reuses its ID, which is the same, instead of being hashed again.
fn witness_committed(block: &Block, txids: &[Txid]) -> bool {
    let Some(coinbase) = block.txdata.first().filter(|tx| tx.is_coinbase()) else { return false };
    let Some(output) = coinbase
        .output
        .iter()
        .rev()
        .find(|o| o.script_pubkey.len() >= 38 && o.script_pubkey.as_bytes()[..6] == WITNESS_MAGIC)
    else {
        return !block.txdata.iter().any(has_witness);
    };
    let witness = &coinbase.input[0].witness;
    let Some(reserved) = witness.nth(0).filter(|r| witness.len() == 1 && r.len() == 32) else { return false };
    let wtxids = block.txdata.iter().zip(txids).enumerate().map(|(i, (tx, txid))| match i {
        0 => Wtxid::all_zeros().to_raw_hash(),
        _ if has_witness(tx) => tx.compute_wtxid().to_raw_hash(),
        _ => txid.to_raw_hash(),
    });
    let Some(root) = merkle_tree::calculate_root(wtxids).map(WitnessMerkleNode::from) else { return false };
    Block::compute_witness_commitment(&root, reserved).as_byte_array()[..] == output.script_pubkey.as_bytes()[6..38]
}

/// Before SegWit, miners already committed to witness data that their blocks did not include.
fn witness_matches(block: &Block, txids: &[Txid], height: u32) -> bool {
    witness_committed(block, txids) || (height < SEGWIT_HEIGHT && !block.txdata.iter().any(has_witness))
}

/// Everything needed to read one block without holding on to the chain.
pub struct BlockSource {
    pub block: BlockRef,
    locations: Vec<Location>,
    dir: PathBuf,
    key: XorKey,
    newest: bool,
}

impl BlockSource {
    /// Reads and checks the block, trying other copies on disk if the first is damaged.
    pub fn read(&self) -> Result<Block, ChainError> {
        self.read_with_txids().map(|(block, _)| block)
    }

    /// Reads and checks the block, with the ID of each transaction, which checking works out anyway.
    pub fn read_with_txids(&self) -> Result<(Block, Vec<Txid>), ChainError> {
        let mut last = None;
        for location in &self.locations {
            match self.read_from(location) {
                Ok(block) => return Ok(block),
                Err(e) => last = Some(e),
            }
        }
        let error = last.unwrap_or(ChainError::NoGenesis);
        match error {
            ChainError::Damaged { height, .. } if self.newest => Err(ChainError::Incomplete { height }),
            other => Err(other),
        }
    }

    fn read_from(&self, location: &Location) -> Result<(Block, Vec<Txid>), ChainError> {
        let height = self.block.height;
        let damaged = |reason: &str| ChainError::Damaged { height, reason: reason.to_owned() };
        let raw = files::read_at(&self.dir, self.key, location.file, location.offset, location.size as usize)?;
        let block: Block = deserialize(&raw).map_err(|_| damaged("its transactions cannot be read"))?;
        if block.block_hash() != self.block.hash {
            return Err(damaged("its header does not match"));
        }
        let txids: Vec<Txid> = block.txdata.iter().map(Transaction::compute_txid).collect();
        let root = merkle_tree::calculate_root(txids.iter().map(|t| t.to_raw_hash())).map(TxMerkleNode::from);
        if root != Some(block.header.merkle_root) {
            return Err(damaged("its merkle root does not match"));
        }
        if !witness_matches(&block, &txids, height) {
            return Err(damaged("its witness data does not match"));
        }
        Ok((block, txids))
    }
}

#[cfg(test)]
mod tests {
    use bitcoin::hashes::Hash;
    use bitcoin::{Amount, BlockHash, ScriptBuf, TxOut, Witness};

    use super::*;
    use crate::testing::mine;

    #[test]
    fn early_witness_commitments_are_not_damage() {
        let mut block = mine(BlockHash::all_zeros(), 1, b"early", vec![]);
        let ids = |b: &Block| b.txdata.iter().map(Transaction::compute_txid).collect::<Vec<_>>();
        assert!(witness_matches(&block, &ids(&block), SEGWIT_HEIGHT));
        let script = [&[0x6a, 0x24, 0xaa, 0x21, 0xa9, 0xed][..], &[7; 32]].concat();
        block.txdata[0].output.push(TxOut { value: Amount::ZERO, script_pubkey: ScriptBuf::from_bytes(script) });
        assert!(witness_matches(&block, &ids(&block), SEGWIT_HEIGHT - 1));
        assert!(!witness_matches(&block, &ids(&block), SEGWIT_HEIGHT));
        block.txdata[0].input[0].witness = Witness::from_slice(&[[0u8; 32]]);
        assert!(!witness_matches(&block, &ids(&block), SEGWIT_HEIGHT - 1));
    }

    #[test]
    fn reused_ids_check_witnesses_like_the_library() {
        use crate::testing::{spend, transaction};
        let paid = || vec![(1000, ScriptBuf::from_bytes(vec![0x51]))];
        let mut signed = transaction(vec![spend(Txid::all_zeros(), 0)], paid());
        signed.input[0].witness = Witness::from_slice(&[vec![1; 72], vec![2; 33]]);
        let plain = transaction(vec![spend(Txid::all_zeros(), 1)], paid());
        let mut block = mine(BlockHash::all_zeros(), SEGWIT_HEIGHT, b"mixed", vec![plain, signed]);
        let ids = |b: &Block| b.txdata.iter().map(Transaction::compute_txid).collect::<Vec<_>>();
        assert!(block.check_witness_commitment() && witness_committed(&block, &ids(&block)));
        block.txdata[2].input[0].witness = Witness::from_slice(&[vec![3; 72], vec![2; 33]]);
        assert!(!block.check_witness_commitment() && !witness_committed(&block, &ids(&block)));
    }
}
