//! Builds small, made-up block files for tests.

use std::fs::OpenOptions;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use bitcoin::absolute::LockTime;
use bitcoin::block::{Header, Version};
use bitcoin::consensus::serialize;
use bitcoin::constants::genesis_block;
use bitcoin::hashes::Hash;
use bitcoin::script::Builder;
use bitcoin::{
    Amount, Block, BlockHash, Network, OutPoint, ScriptBuf, Sequence, Transaction, TxIn, TxMerkleNode, TxOut, Txid,
    Witness, transaction,
};

use crate::XorKey;
use crate::files::block_path;

pub const NETWORK: Network = Network::Regtest;

pub fn genesis() -> Block {
    genesis_block(NETWORK)
}

pub fn coinbase(height: u32, note: &[u8]) -> Transaction {
    let script =
        Builder::new().push_int(i64::from(height)).push_slice(<&bitcoin::script::PushBytes>::try_from(note).unwrap());
    transaction(
        vec![TxIn {
            previous_output: OutPoint::null(),
            script_sig: script.into_script(),
            sequence: Sequence::MAX,
            witness: Witness::new(),
        }],
        vec![(50_0000_0000, ScriptBuf::new())],
    )
}

pub fn spend(txid: Txid, vout: u32) -> TxIn {
    TxIn { previous_output: OutPoint { txid, vout }, ..TxIn::default() }
}

pub fn transaction(input: Vec<TxIn>, output: Vec<(u64, ScriptBuf)>) -> Transaction {
    let output =
        output.into_iter().map(|(v, script_pubkey)| TxOut { value: Amount::from_sat(v), script_pubkey }).collect();
    Transaction { version: transaction::Version::TWO, lock_time: LockTime::ZERO, input, output }
}

/// Mines a block on top of `prev`. `salt` makes otherwise equal blocks differ.
pub fn mine(prev: BlockHash, height: u32, salt: &[u8], txs: Vec<Transaction>) -> Block {
    let mut txdata = vec![coinbase(height, salt)];
    txdata.extend(txs);
    let bits = genesis().header.bits;
    let mut block = Block {
        header: Header {
            version: Version::TWO,
            prev_blockhash: prev,
            merkle_root: TxMerkleNode::all_zeros(),
            time: 1_300_000_000 + height * 600,
            bits,
            nonce: 0,
        },
        txdata,
    };
    if block.txdata.iter().any(|tx| tx.input.iter().any(|i| !i.witness.is_empty())) {
        let reserved = [0u8; 32];
        block.txdata[0].input[0].witness = Witness::from_slice(&[reserved]);
        let root = block.witness_root().unwrap();
        let commitment = Block::compute_witness_commitment(&root, &reserved);
        let mut script = vec![0x6a, 0x24, 0xaa, 0x21, 0xa9, 0xed];
        script.extend(commitment.to_byte_array());
        block.txdata[0].output.push(TxOut { value: Amount::ZERO, script_pubkey: ScriptBuf::from_bytes(script) });
    }
    block.header.merkle_root = block.compute_merkle_root().unwrap();
    while block.header.validate_pow(block.header.target()).is_err() {
        block.header.nonce += 1;
    }
    block
}

pub fn record(block: &Block) -> Vec<u8> {
    let raw = serialize(block);
    let mut out = NETWORK.magic().to_bytes().to_vec();
    out.extend((raw.len() as u32).to_le_bytes());
    out.extend(raw);
    out
}

/// A folder of block files that can be written the way Bitcoin Core writes them.
pub struct Folder {
    pub dir: PathBuf,
    key: XorKey,
}

impl Folder {
    pub fn new(dir: &Path, key: Option<[u8; 8]>) -> Self {
        std::fs::create_dir_all(dir).unwrap();
        if let Some(key) = key {
            std::fs::write(dir.join("xor.dat"), key).unwrap();
        }
        Self { dir: dir.to_owned(), key: XorKey::new(key.unwrap_or_default()) }
    }

    pub fn write_at(&self, file: u32, offset: u64, data: &[u8]) {
        let mut data = data.to_vec();
        self.key.apply(offset, &mut data);
        let path = block_path(&self.dir, file);
        let mut handle = OpenOptions::new().create(true).write(true).truncate(false).open(path).unwrap();
        handle.seek(SeekFrom::Start(offset)).unwrap();
        handle.write_all(&data).unwrap();
    }

    /// Appends blocks and returns the offset where the last one starts.
    pub fn append(&self, file: u32, blocks: &[Block]) -> u64 {
        let mut last = 0;
        for block in blocks {
            last = std::fs::metadata(block_path(&self.dir, file)).map_or(0, |m| m.len());
            self.write_at(file, last, &record(block));
        }
        last
    }
}
