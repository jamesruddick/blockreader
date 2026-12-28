use std::path::PathBuf;

use bitcoin::Block;
use chain::testing::{Folder, NETWORK, genesis, mine, record};
use chain::{Chain, ChainError};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("blockreader-chain-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn blocks(count: u32) -> Vec<Block> {
    let mut chain = vec![genesis()];
    for height in 1..=count {
        chain.push(mine(chain.last().unwrap().block_hash(), height, b"main", vec![]));
    }
    chain
}

fn open(folder: &Folder) -> Chain {
    let mut chain = Chain::open(&folder.dir, NETWORK).unwrap();
    chain.refresh().unwrap();
    chain
}

fn hashes(chain: &Chain) -> Vec<String> {
    (0..=chain.tip().unwrap()).map(|h| chain.at(h).unwrap().hash.to_string()).collect()
}

fn expected(blocks: &[Block]) -> Vec<String> {
    blocks.iter().map(|b| b.block_hash().to_string()).collect()
}

#[test]
fn scrambled_and_out_of_order() {
    let dir = Dir::new("order");
    let folder = Folder::new(&dir.0, Some([9, 8, 7, 6, 5, 4, 3, 2]));
    let all = blocks(8);
    let shuffled: Vec<Block> = [3, 0, 5, 1, 4, 2].iter().map(|i| all[*i].clone()).collect();
    folder.append(0, &shuffled);
    folder.append(1, &[all[8].clone(), all[6].clone(), all[7].clone()]);
    let chain = open(&folder);
    assert_eq!(hashes(&chain), expected(&all));
    for (height, block) in all.iter().enumerate() {
        assert_eq!(chain.source(height as u32).unwrap().read().unwrap(), *block);
        assert_eq!(chain.height_of(&block.block_hash()), Some(height as u32));
    }
    let total: u64 = all.iter().map(|b| b.total_size() as u64).sum();
    assert_eq!(chain.bytes_before(9), total);
}

#[test]
fn stale_blocks_and_reorganizations() {
    let dir = Dir::new("stale");
    let folder = Folder::new(&dir.0, None);
    let main = blocks(4);
    let stale = mine(main[3].block_hash(), 4, b"stale", vec![]);
    folder.append(0, &main);
    folder.append(0, std::slice::from_ref(&stale));
    let mut chain = open(&folder);
    assert_eq!(hashes(&chain), expected(&main));
    assert_eq!(chain.height_of(&stale.block_hash()), None);

    let next = mine(stale.block_hash(), 5, b"stale", vec![]);
    folder.append(0, std::slice::from_ref(&next));
    assert_eq!(chain.refresh().unwrap().new_headers, 1);
    assert_eq!(chain.at(4).unwrap().hash, stale.block_hash());
    assert_eq!(chain.at(5).unwrap().hash, next.block_hash());
    assert_eq!(chain.height_of(&main[4].block_hash()), None);
    let total: u64 = main[..4].iter().chain([&stale, &next]).map(|b| b.total_size() as u64).sum();
    assert_eq!(chain.bytes_before(6), total);
}

#[test]
fn missing_files_mean_a_pruned_node() {
    let dir = Dir::new("pruned");
    let folder = Folder::new(&dir.0, None);
    folder.append(3, &blocks(1));
    assert!(matches!(Chain::open(&folder.dir, NETWORK), Err(ChainError::Pruned { missing: 0 })));
    std::fs::remove_file(dir.0.join("blk00003.dat")).unwrap();
    assert!(matches!(Chain::open(&folder.dir, NETWORK), Err(ChainError::NoBlockFiles(_))));
    assert!(matches!(Chain::open(&dir.0.join("nope"), NETWORK), Err(ChainError::MissingFolder(_))));
}

#[test]
fn gaps_mean_the_node_is_syncing() {
    let dir = Dir::new("gap");
    let folder = Folder::new(&dir.0, None);
    let all = blocks(6);
    folder.append(0, &all[..3]);
    folder.append(1, &all[4..]);
    let mut chain = Chain::open(&folder.dir, NETWORK).unwrap();
    assert_eq!(chain.refresh().unwrap().unconnected, 3);
    assert_eq!(chain.tip(), Some(2));
    folder.append(1, &all[3..4]);
    assert_eq!(chain.refresh().unwrap().unconnected, 0);
    assert_eq!(chain.tip(), Some(6));
}

#[test]
fn half_written_blocks_are_picked_up_later() {
    let dir = Dir::new("partial");
    let folder = Folder::new(&dir.0, Some([1; 8]));
    let all = blocks(3);
    folder.append(0, &all[..3]);
    let end = std::fs::metadata(dir.0.join("blk00000.dat")).unwrap().len();
    // Bitcoin Core reserves space ahead of time, without scrambling it.
    let file = std::fs::OpenOptions::new().write(true).open(dir.0.join("blk00000.dat")).unwrap();
    file.set_len(end + 100_000).unwrap();
    let bytes = record(&all[3]);

    let mut chain = open(&folder);
    assert_eq!(chain.tip(), Some(2));
    folder.write_at(0, end, &bytes[..40]);
    assert_eq!(chain.refresh().unwrap().new_headers, 0);
    folder.write_at(0, end, &bytes[..bytes.len() - 60]);
    chain.refresh().unwrap();
    assert_eq!(chain.tip(), Some(3));
    assert!(matches!(chain.source(3).unwrap().read(), Err(ChainError::Incomplete { height: 3 })));
    folder.write_at(0, end, &bytes);
    assert_eq!(chain.source(3).unwrap().read().unwrap(), all[3]);
}

#[test]
fn truncated_file_ends_are_picked_up_later() {
    let dir = Dir::new("cut");
    let folder = Folder::new(&dir.0, None);
    let all = blocks(3);
    let last = folder.append(0, &all[..3]);
    let end = last + record(&all[2]).len() as u64;
    let bytes = record(&all[3]);
    folder.write_at(0, end, &bytes[..bytes.len() - 5]);
    let mut chain = open(&folder);
    assert_eq!(chain.tip(), Some(2));
    folder.write_at(0, end, &bytes);
    chain.refresh().unwrap();
    assert_eq!(chain.tip(), Some(3));
}

#[test]
fn damaged_blocks_use_another_copy_if_there_is_one() {
    let dir = Dir::new("damaged");
    let folder = Folder::new(&dir.0, None);
    let all = blocks(5);
    folder.append(0, &all);
    let chain = open(&folder);
    let at = chain.at(2).unwrap().location;
    folder.write_at(0, at.offset + 120, &[0xEE; 8]);
    assert!(matches!(chain.source(2).unwrap().read(), Err(ChainError::Damaged { height: 2, .. })));
    folder.append(1, &all[2..3]);
    let chain = open(&folder);
    assert_eq!(chain.source(2).unwrap().read().unwrap(), all[2]);
}

#[test]
fn garbage_between_blocks_is_skipped() {
    let dir = Dir::new("garbage");
    let folder = Folder::new(&dir.0, None);
    let all = blocks(3);
    let last = folder.append(0, &all[..2]);
    let end = last + record(&all[1]).len() as u64;
    let magic = NETWORK.magic().to_bytes();
    let garbage = [&[0u8; 500][..], &magic, &[0xFF; 200], &magic, &200u32.to_le_bytes(), &[7; 200]].concat();
    folder.write_at(0, end, &garbage);
    folder.append(0, &all[2..]);
    assert_eq!(hashes(&open(&folder)), expected(&all));
}

#[test]
fn another_network_is_refused() {
    let dir = Dir::new("network");
    let folder = Folder::new(&dir.0, None);
    folder.append(0, &blocks(1));
    let mut chain = Chain::open(&folder.dir, bitcoin::Network::Bitcoin).unwrap();
    assert!(matches!(chain.refresh(), Err(ChainError::NoGenesis)));
}
