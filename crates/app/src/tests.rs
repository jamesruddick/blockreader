//! Whole-program tests on made-up chains.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bitcoin::script::Builder;
use bitcoin::{Block, Transaction, Txid};
use chain::testing::{Folder, NETWORK, genesis, mine, record};
use detect::join::content_hash;
use detect::testing::*;
use detect::{Kind, Level, View};
use index::{Filter, Method, Row, Status};
use notes::Show;
use serde_json::{Value, json};

use crate::config::{Config, ScanTo};
use crate::content::as_bytes;
use crate::scanner::{cycle, search_missing};
use crate::server;
use crate::state::{App, Stage, lock};
use crate::storage::Previews;

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A made-up node: a folder of block files and a chain to add to.
struct Node {
    root: PathBuf,
    folder: Folder,
    blocks: Vec<Block>,
}

impl Drop for Node {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Node {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("blockreader-app-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = Folder::new(&root.join("blocks"), Some([3, 1, 4, 1, 5, 9, 2, 6]));
        folder.append(0, &[genesis()]);
        Self { root, folder, blocks: vec![genesis()] }
    }

    fn config(&self) -> Config {
        Config {
            blocks: self.root.join("blocks"),
            data: self.root.join("data"),
            backups: Some(self.root.join("backups")),
            listen: ([127, 0, 0, 1], 0).into(),
            scan_to: ScanTo::Tip,
            index_limit_gb: 100.0,
            min_free_gb: 0.000_001,
            allowed_hosts: vec![],
            threads: 0,
            network: NETWORK,
            poll: 1,
            command: None,
        }
    }

    fn next(&self, salt: &[u8], txs: Vec<Transaction>) -> Block {
        mine(self.blocks.last().unwrap().block_hash(), self.blocks.len() as u32, salt, txs)
    }

    /// Adds a block and returns its height.
    fn add(&mut self, txs: Vec<Transaction>) -> u32 {
        let block = self.next(&[0, 1, 0, 1], txs);
        self.folder.append(0, std::slice::from_ref(&block));
        self.blocks.push(block);
        self.blocks.len() as u32 - 1
    }

    fn open(&self) -> Arc<App> {
        App::open(self.config()).unwrap()
    }

    fn scanned(&self) -> Arc<App> {
        let app = self.open();
        scan(&app);
        app
    }
}

fn scan(app: &Arc<App>) {
    cycle(app, &mut false).unwrap();
}

fn stage(app: &App) -> Stage {
    lock(&app.progress).stage
}

fn filter(view: View) -> Filter {
    Filter {
        view,
        levels: Level::ALL.to_vec(),
        kinds: Kind::ALL.to_vec(),
        query: None,
        from: None,
        to: None,
        cursor: None,
        newest_first: false,
        limit: 1000,
    }
}

fn rows(app: &App, view: View) -> Vec<Row> {
    app.db.findings(&filter(view)).unwrap().rows
}

fn search(app: &App, view: View, query: &str) -> Vec<Row> {
    app.db.findings(&Filter { query: Some(query.into()), ..filter(view) }).unwrap().rows
}

/// Everything in the index that matters, for comparing two scans.
fn contents(app: &App) -> Vec<String> {
    let mut all: Vec<String> = View::ALL
        .iter()
        .flat_map(|v| rows(app, *v))
        .map(|r| format!("{:?} {:?} {} {} {} {}", r.id, r.level, r.source, r.start, r.len, r.preview))
        .collect();
    let (joins, _) = app.db.joins(None, 1000).unwrap();
    let mut joined: Vec<String> =
        joins.iter().map(|j| format!("{} {:?} {:?}", j.item.hash, j.item.status, j.item.method)).collect();
    joined.sort();
    all.extend(joined);
    all.push(format!("{:?}", app.db.totals().unwrap()));
    all
}

fn say(input: Txid, text: &str) -> Transaction {
    tx(&[(input, 0)], vec![change(3), op_return(text.as_bytes())])
}

/// Splits data over transactions that spend from one another.
fn spread(data: &[u8], pieces: usize) -> Vec<Transaction> {
    let size = data.len().div_ceil(pieces).next_multiple_of(20);
    let mut previous = some_txid(900);
    data.chunks(size)
        .enumerate()
        .map(|(n, part)| {
            let tx = tx(&[(previous, 0)], [in_addresses(part), vec![change(n as u64)]].concat());
            previous = tx.compute_txid();
            tx
        })
        .collect()
}

fn mixed_chain() -> Node {
    let mut node = Node::new();
    let image = png(40, 4);
    let parts = spread(&image, 3);
    let input = some_txid(50);
    node.add(vec![say(some_txid(1), "Hello to everyone who reads this in the future")]);
    node.add(vec![parts[0].clone(), inscription(input, "text/plain", b"A small poem about the moon")]);
    node.add(vec![inscription(input, "text/plain", br#"{"p":"brc-20","op":"mint","tick":"ordi"}"#)]);
    node.add(vec![parts[1].clone(), say(parts[0].compute_txid(), "Love always finds a way home")]);
    node.add(vec![tx(&[(input, 0)], stamp_record(input, br#"{"p":"src-20","op":"mint","tick":"stam"}"#))]);
    node.add(vec![parts[2].clone(), tx(&[(input, 1)], in_addresses(&with_checksum(&pdf("Made up paper"))))]);
    for n in 0..8 {
        node.add(vec![say(some_txid(100 + n), &format!("Letter number {n} to my dear friend"))]);
    }
    node
}

#[test]
fn a_full_scan_finds_everything() {
    let node = mixed_chain();
    let app = node.scanned();
    assert_eq!(stage(&app), Stage::UpToDate);
    let found = rows(&app, View::Discoveries);
    assert!(found[0].id.height() == 0 && found[0].preview.starts_with("The Times 03/Jan/2009"));
    assert!(found.iter().any(|r| r.mime.as_deref() == Some("application/pdf") && r.level == Level::Clear));
    assert_eq!(rows(&app, View::Inscriptions).len(), 2);
    assert_eq!(rows(&app, View::Stamps).len(), 1);

    assert_eq!(search(&app, View::Discoveries, "dear frie").len(), 8);
    assert_eq!(search(&app, View::Discoveries, "\"times\" AND -").len(), 0);
    assert_eq!(search(&app, View::Discoveries, "the times").len(), 1);
    assert_eq!(search(&app, View::Inscriptions, "brc-20")[0].level, Level::Repeated);
    assert_eq!(search(&app, View::Stamps, "stam").len(), 1);

    let page = app.db.findings(&Filter { limit: 3, ..filter(View::Discoveries) }).unwrap();
    let rest = app.db.findings(&Filter { cursor: page.next, ..filter(View::Discoveries) }).unwrap();
    assert_eq!(page.rows.len() + rest.rows.len(), found.len());
    let newest = app.db.findings(&Filter { newest_first: true, ..filter(View::Discoveries) }).unwrap().rows;
    assert!(newest.iter().rev().map(|r| r.id).eq(found.iter().map(|r| r.id)));

    let density: i64 = app.db.density(View::Discoveries, Level::ALL).unwrap().iter().map(|s| s.count).sum();
    assert_eq!(density as usize, found.len());
}

#[test]
fn an_image_split_across_three_blocks_is_rebuilt() {
    let image = png(48, 9);
    let parts = spread(&image, 3);
    let mut node = Node::new();
    node.add(vec![parts[0].clone()]);
    node.add(vec![say(some_txid(4), "Something else entirely in between")]);
    node.add(vec![parts[1].clone()]);
    let app = node.scanned();
    let (joins, _) = app.db.joins(None, 10).unwrap();
    assert_eq!((joins.len(), joins[0].item.status), (1, Status::Incomplete));
    let early = joins[0].item.hash.clone();
    let place = notes::Target { join_hash: Some(early.clone()), ..Default::default() };
    let note = notes::Change { body: Some("Watch this one".into()), ..Default::default() };
    app.notes.save(&place, note, None).unwrap();

    // The last piece arrives days later.
    node.add(vec![parts[2].clone()]);
    scan(&app);
    let join = app.db.join(&content_hash(&image)).unwrap().expect("the image is joined");
    assert_eq!((join.item.status, join.item.method), (Status::Verified, Method::Spending));
    assert_eq!(app.join_content(&join.item).unwrap(), image);
    let heights: Vec<u32> = join.item.pieces.iter().map(|p| p.tx.unwrap().height()).collect();
    assert_eq!(heights, [1, 3, 4]);
    assert!(app.db.join(&early).unwrap().is_none());
    assert_eq!(app.notes.on_join(&join.item.hash).unwrap().unwrap().body, "Watch this one");
}

#[test]
fn unrelated_spends_do_not_break_a_join() {
    let image = png(48, 10);
    let parts = spread(&image, 2);
    let first = parts[0].compute_txid();
    let decoy = tx(&[(first, 1)], [in_addresses(&Random::new(5).bytes(400)), vec![change(8)]].concat());
    let mut node = Node::new();
    node.add(vec![parts[0].clone()]);
    node.add(vec![decoy]);
    node.add(vec![parts[1].clone()]);
    let app = node.scanned();
    let join = app.db.join(&content_hash(&image)).unwrap().expect("the image is joined");
    assert_eq!(join.item.status, Status::Verified);
}

/// Pieces and the transaction that lists them.
fn listed(data: &[u8], binary: bool) -> (Vec<Transaction>, Transaction) {
    let parts: Vec<Transaction> = data
        .chunks(1000)
        .enumerate()
        .map(|(n, part)| tx(&[(some_txid(300 + n as u64), 0)], in_keys(&with_checksum(part))))
        .collect();
    let list = if binary {
        let ids: Vec<u8> = parts.iter().flat_map(|p| as_bytes(&p.compute_txid())).collect();
        in_script_hashes(&ids)
    } else {
        let lines: Vec<String> = parts.iter().map(|p| p.compute_txid().to_string()).collect();
        in_keys(&with_checksum(format!("Fetch these in order\n{}\n", lines.join("\n")).as_bytes()))
    };
    (parts, tx(&[(some_txid(400), 0)], list))
}

#[test]
fn listed_pieces_are_joined_in_order() {
    for binary in [false, true] {
        let image = png(50, 11);
        let (mut parts, list) = listed(&image, binary);
        assert!(parts.len() >= 3);
        parts.reverse();
        let mut node = Node::new();
        for part in parts {
            node.add(vec![part]);
        }
        node.add(vec![list]);
        let app = node.scanned();
        let join = app.db.join(&content_hash(&image)).unwrap().unwrap_or_else(|| panic!("binary: {binary}"));
        assert_eq!((join.item.status, join.item.method), (Status::Verified, Method::List));
        assert_eq!(app.join_content(&join.item).unwrap(), image);
    }
}

#[test]
fn a_missing_listed_piece_can_be_searched_for() {
    let image = png(50, 12);
    let (mut parts, _) = listed(&image, false);
    // One piece carries nothing that stands out, so the scan does not note it.
    let odd = tx(&[(some_txid(7), 0)], vec![(5_000, p2pkh(&image[1000..1020])), (6_000, p2pkh(&image[1020..1040]))]);
    let hidden = [&image[..1000], &image[1000..1040]].concat();
    parts.truncate(1);
    let lines = [parts[0].compute_txid(), odd.compute_txid(), some_txid(999)].map(|t| t.to_string()).join("\n");
    let list = tx(&[(some_txid(400), 0)], in_keys(&with_checksum(lines.as_bytes())));
    let mut node = Node::new();
    node.add(vec![parts.remove(0)]);
    node.add(vec![odd]);
    node.add(vec![list]);
    let app = node.scanned();
    let join = |app: &App| {
        let (joins, _) = app.db.joins(None, 10).unwrap();
        joins
            .into_iter()
            .map(|j| app.db.join(&j.item.hash).unwrap().unwrap())
            .find(|j| j.item.method == Method::List)
            .unwrap()
    };
    let before = join(&app);
    assert_eq!(before.item.status, Status::Incomplete);
    assert_eq!(before.item.pieces.iter().filter(|p| p.tx.is_none()).count(), 2);

    search_missing(&app, before.item.hash).unwrap();
    let after = join(&app);
    assert_eq!(after.item.pieces.iter().filter(|p| p.tx.is_none()).count(), 1);
    assert_eq!(app.join_content(&after.item).unwrap(), hidden);
    assert!(lock(&app.progress).search.as_ref().unwrap().finished);
}

#[test]
fn linked_messages_are_joined() {
    let first = say(some_txid(1), "This is the first part of my story");
    let second = say(first.compute_txid(), "and this is the second part of it");
    let third = say(second.compute_txid(), "which ends here with a happy third part");
    let mut node = Node::new();
    node.add(vec![first, second]);
    node.add(vec![third]);
    let app = node.scanned();
    let (joins, _) = app.db.joins(None, 10).unwrap();
    assert_eq!(joins.len(), 1);
    let join = app.db.join(&joins[0].item.hash).unwrap().unwrap();
    assert_eq!((join.item.status, join.item.method, join.item.pieces.len()), (Status::Likely, Method::LinkedText, 3));
    let text = String::from_utf8(app.join_content(&join.item).unwrap()).unwrap();
    assert!(text.starts_with("This is the first") && text.ends_with("happy third part"));
}

#[test]
fn wrong_checksums_are_never_verified() {
    let mut data = with_checksum(&png(30, 1));
    data[5] ^= 1;
    let mut node = Node::new();
    node.add(vec![tx(&[(some_txid(1), 0)], in_addresses(&data[..400]))]);
    let app = node.scanned();
    assert!(app.db.joins(None, 10).unwrap().0.iter().all(|j| j.item.status != Status::Verified));
}

#[test]
fn stopping_anywhere_loses_and_repeats_nothing() {
    let node = mixed_chain();
    let whole = contents(&node.scanned());
    let last = node.blocks.len() as u32 - 1;

    // Scan one block at a time, starting the program again each time.
    std::fs::remove_dir_all(node.root.join("data")).unwrap();
    for height in 0..=last {
        let app = App::open(Config { scan_to: ScanTo::Height(height), ..node.config() }).unwrap();
        scan(&app);
        assert_eq!(app.db.tip().unwrap().unwrap().0, height);
    }
    assert_eq!(contents(&node.open()), whole);
}

#[test]
fn common_text_moves_to_repeated() {
    let mut node = Node::new();
    let text = "Buy our wonderful product today";
    for n in 0..24 {
        node.add(vec![say(some_txid(n), text), say(some_txid(n + 100), text)]);
    }
    let app = node.scanned();
    let levels =
        |app: &App| -> Vec<Level> { search(app, View::Discoveries, "wonderful").iter().map(|r| r.level).collect() };
    assert!(levels(&app).iter().all(|l| *l == Level::Clear) && levels(&app).len() == 48);
    node.add(vec![say(some_txid(77), text)]);
    scan(&app);
    assert!(levels(&app).iter().all(|l| *l == Level::Repeated) && levels(&app).len() == 49);
    let clear = app.db.density(View::Discoveries, &[Level::Clear]).unwrap();
    assert_eq!(clear.iter().map(|s| s.count).sum::<i64>(), 1);
}

/// Makes a longer branch that replaces the last `depth` blocks.
fn reorganize(node: &mut Node, depth: usize, txs: Vec<Vec<Transaction>>) {
    node.blocks.truncate(node.blocks.len() - depth);
    for txs in txs {
        let block = node.next(b"another branch", txs);
        node.folder.append(0, std::slice::from_ref(&block));
        node.blocks.push(block);
    }
}

#[test]
fn a_reorganized_chain_is_indexed_again() {
    let image = png(48, 13);
    let parts = spread(&image, 3);
    let kept = say(some_txid(1), "A message that moves to another block");
    let gone = say(some_txid(2), "A message that is dropped for good");
    let mut node = Node::new();
    node.add(vec![parts[0].clone()]);
    node.add(vec![parts[1].clone()]);
    node.add(vec![kept.clone(), gone.clone(), parts[2].clone()]);
    let app = node.scanned();
    for (row, body) in rows(&app, View::Discoveries).iter().filter(|r| r.id.height() == 3).zip(["one", "two"]) {
        let target = notes::Target {
            block_hash: app.db.block_hash(3).unwrap(),
            height: Some(3),
            tx: Some(row.id.tx()),
            txid: Some(crate::server::testing::txid_text(&row.txid)),
            field: Some(row.source.clone()),
            start: Some(row.start),
            len: Some(row.len),
            join_hash: None,
            on_finding: true,
        };
        let change =
            notes::Change { body: Some(body.into()), verdict: Some(Some(notes::Verdict::Not)), ..Default::default() };
        app.notes.save(&target, change, None).unwrap();
    }
    assert!(app.db.join(&content_hash(&image)).unwrap().is_some());

    let filler = say(some_txid(3), "This branch wins because it is longer");
    reorganize(&mut node, 1, vec![vec![filler], vec![kept]]);
    scan(&app);
    assert_eq!(app.db.tip().unwrap().unwrap().0, 4);
    assert!(search(&app, View::Discoveries, "dropped").is_empty());
    let moved = &search(&app, View::Discoveries, "moves")[0];
    assert_eq!((moved.id.height(), moved.level, moved.corrected), (4, Level::Raw, true));
    let entries = app.notes.list(Show::Notes, None, 10).unwrap();
    assert_eq!(entries[1].target.height, Some(4));
    assert!(server::testing::attached(&app, entries[1].clone()));
    assert!(!server::testing::attached(&app, entries[0].clone()));

    // The join goes back to incomplete, then is finished again on the new branch.
    let (joins, _) = app.db.joins(None, 10).unwrap();
    assert_eq!(joins.iter().filter(|j| j.item.status == Status::Incomplete).count(), 1);
    node.add(vec![parts[2].clone()]);
    scan(&app);
    assert_eq!(app.db.join(&content_hash(&image)).unwrap().unwrap().item.status, Status::Verified);

    let after = contents(&app);
    drop(app);
    std::fs::remove_dir_all(node.root.join("data")).unwrap();
    let fresh: Vec<String> = contents(&node.scanned());
    let plain = |c: Vec<String>| c.into_iter().filter(|l| !l.contains("moves to another")).collect::<Vec<_>>();
    let (mut a, mut b) = (plain(after), plain(fresh));
    // The correction changes one total, and only the first scan has it.
    a.pop();
    b.pop();
    assert_eq!(a, b);
}

#[test]
fn damaged_blocks_are_reported_and_tried_again() {
    let mut node = Node::new();
    node.add(vec![say(some_txid(1), "This block will be damaged for a while")]);
    node.add(vec![say(some_txid(2), "This block is always perfectly fine")]);
    node.add(vec![]);
    let start = record(&genesis()).len() as u64;
    let bytes = record(&node.blocks[1]);
    node.folder.write_at(0, start + 150, &[0xAA; 4]);
    let app = node.scanned();
    let errors = app.db.block_errors(10).unwrap();
    assert!(errors.len() == 1 && errors[0].1.contains("Block 1 is damaged"));
    assert_eq!(search(&app, View::Discoveries, "always").len(), 1);
    drop(app);
    node.folder.write_at(0, start, &bytes);
    let app = node.scanned();
    assert!(app.db.block_errors(10).unwrap().is_empty());
    assert_eq!(search(&app, View::Discoveries, "damaged").len(), 1);
}

#[test]
fn every_unread_block_is_tried_again() {
    let mut node = Node::new();
    let mut at = record(&genesis()).len() as u64;
    let mut starts = Vec::new();
    for n in 0..250 {
        node.add(vec![say(some_txid(n), &format!("This is message number {n} in the chain"))]);
        starts.push(at);
        at += record(node.blocks.last().unwrap()).len() as u64;
    }
    node.add(vec![]);
    node.add(vec![]);
    for start in &starts {
        node.folder.write_at(0, start + 150, &[0xAA; 4]);
    }
    let app = node.scanned();
    assert_eq!(app.db.unread_blocks(0, 1000).unwrap().len(), 250);
    drop(app);
    for (start, block) in starts.iter().zip(&node.blocks[1..]) {
        node.folder.write_at(0, *start, &record(block));
    }
    let app = node.scanned();
    assert!(app.db.unread_blocks(0, 1000).unwrap().is_empty());
    assert_eq!(search(&app, View::Discoveries, "message").len(), 250);
    assert_eq!(app.db.tip().unwrap().unwrap().0, 252);
}

#[test]
fn an_index_from_another_chain_is_refused() {
    let mut node = Node::new();
    node.add(vec![]);
    drop(node.scanned());
    let folder = node.root.join("blocks");
    std::fs::remove_dir_all(&folder).unwrap();
    let app = App::open(Config { network: bitcoin::Network::Bitcoin, ..node.config() }).unwrap();
    assert!(cycle(&app, &mut false).unwrap_err().contains("was not found"));
}

#[test]
fn only_one_copy_uses_a_data_folder() {
    let node = Node::new();
    let app = node.open();
    assert!(App::open(node.config()).err().unwrap().contains("already using"));
    drop(app);
    assert!(App::open(node.config()).is_ok());
}

/// A running server and a tiny client for it.
struct Client {
    address: SocketAddr,
    _runtime: tokio::runtime::Runtime,
}

struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&self.body)))
    }
}

impl Client {
    fn new(app: &Arc<App>) -> Self {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let address = listener.local_addr().unwrap();
        let service = server::router(app.clone()).into_make_service_with_connect_info::<SocketAddr>();
        runtime.spawn(async move { axum::serve(listener, service).await });
        Self { address, _runtime: runtime }
    }

    fn send(&self, method: &str, path: &str, headers: &str, body: &str) -> Reply {
        let mut stream = TcpStream::connect(self.address).unwrap();
        let length = body.len();
        write!(stream, "{method} {path} HTTP/1.0\r\n{headers}Content-Length: {length}\r\n\r\n{body}").unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8(raw[..split].to_vec()).unwrap().to_lowercase();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        Reply { status, head, body: raw[split + 4..].to_vec() }
    }

    fn get(&self, path: &str) -> Reply {
        self.send("GET", path, &format!("Host: {}\r\n", self.address), "")
    }

    fn change(&self, method: &str, path: &str, body: &Value) -> Reply {
        let a = self.address;
        let headers = format!("Host: {a}\r\nOrigin: http://{a}\r\nContent-Type: application/json\r\n");
        self.send(method, path, &headers, &body.to_string())
    }
}

#[test]
fn notes_and_corrections_survive_a_rebuild() {
    let node = mixed_chain();
    let app = node.scanned();
    let client = Client::new(&app);
    let id = search(&app, View::Discoveries, "everyone")[0].id.0;
    let saved = client.change("POST", "/api/notes", &json!({ "place": { "finding": id }, "body": "My favorite" }));
    assert_eq!(saved.status, 200);
    let corrected = client.change("PUT", "/api/corrections", &json!({ "finding": id, "verdict": "not" }));
    assert_eq!(corrected.json()["body"], "My favorite");
    let found = client.get(&format!("/api/findings/{id}")).json();
    assert_eq!((found["level"].as_str(), found["autoLevel"].as_str()), (Some("raw"), Some("clear")));

    assert_eq!(client.change("POST", "/api/rescan", &json!({})).status, 200);
    scan(&app);
    let found = client.get(&format!("/api/findings/{id}")).json();
    assert_eq!((found["level"].as_str(), found["note"]["body"].as_str()), (Some("raw"), Some("My favorite")));

    drop(client);
    drop(app);
    std::fs::remove_file(node.root.join("data/index.db")).unwrap();
    std::fs::remove_file(node.root.join("data/previews.db")).unwrap();
    let app = node.scanned();
    let client = Client::new(&app);
    let listed = client.get("/api/notes").json();
    assert_eq!(
        (listed["items"][0]["attached"].as_bool(), listed["items"][0]["finding"].as_i64()),
        (Some(true), Some(id))
    );
    assert_eq!(client.get(&format!("/api/findings/{id}")).json()["corrected"], true);

    let history = client.get("/api/history").json();
    let marked =
        history["items"].as_array().unwrap().iter().find(|h| h["action"] == "Marked as Not a Message").unwrap();
    let undone = client.change("POST", &format!("/api/history/{}/undo", marked["id"]), &json!({}));
    assert_eq!(undone.status, 200);
    assert_eq!(client.get(&format!("/api/findings/{id}")).json()["level"], "clear");
}

#[test]
fn shifted_findings_keep_their_notes() {
    let mut node = Node::new();
    node.add(vec![say(some_txid(1), "The ranges may move when detection improves")]);
    let app = node.scanned();
    let row = &rows(&app, View::Discoveries)[1];
    let target = notes::Target {
        block_hash: app.db.block_hash(1).unwrap(),
        height: Some(1),
        tx: Some(1),
        txid: Some(server::testing::txid_text(&row.txid)),
        field: Some(row.source.clone()),
        start: Some(row.start + 5),
        len: Some(4),
        on_finding: true,
        ..Default::default()
    };
    let change = notes::Change { body: Some("still here".into()), ..Default::default() };
    let entry = app.notes.save(&target, change, None).unwrap();
    assert!(server::testing::attached(&app, entry.clone()));
    let mut lost = entry;
    lost.target.field = Some("ins".into());
    assert!(!server::testing::attached(&app, lost));
}

#[test]
fn edit_conflicts_show_the_newer_version() {
    let node = mixed_chain();
    let app = node.scanned();
    let client = Client::new(&app);
    let note = client
        .change("POST", "/api/notes", &json!({ "place": { "block": app.db.block_hash(1).unwrap() }, "body": "one" }))
        .json();
    let path = format!("/api/notes/{}", note["id"]);
    assert_eq!(client.change("PATCH", &path, &json!({ "version": 1, "body": "two" })).status, 200);
    let refused = client.change("PATCH", &path, &json!({ "version": 1, "body": "three" }));
    assert_eq!((refused.status, refused.json()["error"]["current"]["body"].as_str()), (409, Some("two")));
    assert_eq!(client.change("DELETE", &path, &json!({ "version": 1 })).status, 409);
    assert_eq!(client.change("DELETE", &path, &json!({ "version": 2 })).status, 200);
    assert!(client.get("/api/notes").json()["items"].as_array().unwrap().is_empty());
}

#[test]
fn the_storage_limit_pauses_and_every_choice_works() {
    let mut node = mixed_chain();
    let app = App::open(Config { index_limit_gb: 0.000_1, ..node.config() }).unwrap();
    let client = Client::new(&app);
    scan(&app);
    assert_eq!(stage(&app), Stage::LimitReached);
    let status = client.get("/api/status").json();
    assert_eq!((status["stage"].as_str(), status["storage"]["warning"].as_bool()), (Some("limit-reached"), Some(true)));
    let decide = |body: Value| client.change("POST", "/api/storage/decision", &body).status;

    // Browsing and editing go on while the scan is paused.
    assert_eq!(client.get("/api/findings").status, 200);
    let hash = genesis().block_hash().to_string();
    assert_eq!(
        client.change("POST", "/api/notes", &json!({ "place": { "block": hash }, "bookmarked": true })).status,
        200
    );

    assert_eq!(decide(json!({ "choice": "stop" })), 200);
    scan(&app);
    assert_eq!(stage(&app), Stage::Stopped);

    assert_eq!(decide(json!({ "choice": "raise", "limitGb": 0.00001 })), 400);
    assert_eq!(decide(json!({ "choice": "raise", "limitGb": 5 })), 200);
    scan(&app);
    assert_eq!(stage(&app), Stage::UpToDate);
    assert_eq!(search(&app, View::Inscriptions, "ordi").len(), 1);

    assert_eq!(decide(json!({ "choice": "drop-routine" })), 200);
    assert!(search(&app, View::Inscriptions, "ordi").is_empty());
    assert_eq!(search(&app, View::Inscriptions, "poem").len(), 1);
    node.add(vec![inscription(some_txid(5), "text/plain", br#"{"p":"brc-20","op":"mint","tick":"later"}"#)]);
    scan(&app);
    assert!(search(&app, View::Inscriptions, "later").is_empty());

    assert_eq!(decide(json!({ "choice": "drop-previews" })), 200);
    assert!(!node.root.join("data/previews.db").exists());
    assert!(search(&app, View::Inscriptions, "poem").is_empty());
    let kept = &rows(&app, View::Inscriptions)[0];
    let text = client.get(&format!("/api/text/{}", kept.id.0)).json();
    assert_eq!(text["text"], "A small poem about the moon");
    node.add(vec![inscription(some_txid(6), "text/plain", b"One more small poem")]);
    scan(&app);
    assert_eq!(app.storage.previews(), Previews::None);

    let history = client.get("/api/history").json();
    let actions: Vec<&str> = history["items"].as_array().unwrap().iter().filter_map(|h| h["action"].as_str()).collect();
    assert_eq!(actions[..2], ["Removed All Ordinals and Stamps Previews", "Removed Previews of Routine Tokens"]);

    // The choice is remembered.
    drop(client);
    drop(app);
    let app = App::open(Config { index_limit_gb: 0.000_1, ..node.config() }).unwrap();
    scan(&app);
    assert_eq!((stage(&app), app.storage.previews()), (Stage::UpToDate, Previews::None));
}

#[test]
fn a_nearly_full_disk_pauses_the_scan() {
    let node = mixed_chain();
    let app = App::open(Config { min_free_gb: 1e9, ..node.config() }).unwrap();
    scan(&app);
    assert_eq!(stage(&app), Stage::DiskFull);
}

#[test]
fn content_is_served_safely() {
    let mut node = Node::new();
    let image = png(200, 5);
    let evil = "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
    let script = envelope(Builder::new(), "image/png", &[], &image);
    node.add(vec![
        reveal(tx(&[(some_txid(1), 0)], vec![change(1)]), script),
        inscription(some_txid(2), "image/svg+xml", evil.as_bytes()),
        inscription(some_txid(3), "image/png", b"not an image at all"),
    ]);
    let app = node.scanned();
    let client = Client::new(&app);
    let ids: Vec<i64> = rows(&app, View::Inscriptions).iter().map(|r| r.id.0).collect();

    let full = client.get(&format!("/api/images/{}", ids[0]));
    assert!(full.body == image && full.head.contains("content-type: image/png") && full.head.contains("sandbox"));
    // SVG is sent as it is, under a policy that lets nothing in it run or load.
    let svg = client.get(&format!("/api/images/{}", ids[1]));
    assert!(svg.status == 200 && svg.head.contains("content-type: image/svg+xml") && svg.body == evil.as_bytes());
    assert!(svg.head.contains("default-src 'none'") && svg.head.contains("sandbox"), "{}", svg.head);
    assert_eq!(client.get(&format!("/api/images/{}", ids[2])).status, 400);
    let file = client.get(&format!("/api/files/{}", ids[1]));
    assert_eq!(file.body, evil.as_bytes());
    for expected in ["application/octet-stream", "attachment; filename=\"block-1-tx-2-0.txt\"", "nosniff", "sandbox"] {
        assert!(file.head.contains(expected), "{expected} in {}", file.head);
    }
}

#[test]
fn strangers_are_kept_out() {
    let node = Node::new();
    let app = node.scanned();
    let client = Client::new(&app);
    assert_eq!(client.send("GET", "/api/status", "Host: evil.example\r\n", "").status, 403);
    let headers =
        format!("Host: {}\r\nOrigin: http://evil.example\r\nContent-Type: application/json\r\n", client.address);
    assert_eq!(client.send("POST", "/api/rescan", &headers, "{}").status, 403);
    assert!(client.get("/api/status").head.contains("content-security-policy: default-src 'none'"));
    let big = json!({ "place": { "finding": 1 }, "body": "x".repeat(70_000) });
    assert_eq!(client.change("POST", "/api/notes", &big).status, 413);
    assert_eq!(client.get("/api/nothing").status, 404);
}

#[test]
fn blocks_can_be_read_in_parts() {
    let mut node = Node::new();
    let long = Random::new(1).bytes(9000);
    let mut txs = vec![tx(&[(some_txid(1), 0)], vec![change(1)])];
    txs[0].output.push(bitcoin::TxOut {
        value: bitcoin::Amount::ZERO,
        script_pubkey: bitcoin::ScriptBuf::from_bytes([&[0x6A, 0x4D, 0x28, 0x23][..], &long].concat()),
    });
    txs.extend((2..60).map(|n| tx(&[(some_txid(n), 0)], vec![change(n)])));
    node.add(txs);
    let app = node.scanned();
    let client = Client::new(&app);
    let block = client.get("/api/blocks/1").json();
    assert_eq!((block["txCount"].as_i64(), block["nextCursor"].as_i64()), (Some(60), Some(25)));
    let last = client.get("/api/blocks/1?cursor=50").json();
    assert_eq!((last["txs"].as_array().unwrap().len(), last["nextCursor"].is_null()), (10, true));

    let hash = block["hash"].as_str().unwrap();
    let mut data = String::new();
    let mut next = Some(0);
    while let Some(offset) = next {
        let part = client.get(&format!("/api/blocks/{hash}/tx/1/fields/out.1?offset={offset}")).json();
        data += part["hex"].as_str().unwrap();
        next = part["next"].as_i64();
    }
    assert!(data.ends_with(&server::testing::hex(&long)));
    let raw = client.get(&format!("/api/blocks/{hash}/tx/1/raw"));
    assert_eq!(raw.body, bitcoin::consensus::serialize(&node.blocks[1].txdata[1]));
    for path in ["/api/blocks/2", "/api/blocks/zz", "/api/blocks/1/tx/99", "/api/blocks/1/tx/1/fields/out.7"] {
        assert_eq!(client.get(path).status, 404, "{path}");
    }
}

#[test]
fn news_starts_after_the_first_scan() {
    let mut node = mixed_chain();
    let app = node.scanned();
    let client = Client::new(&app);
    assert_eq!(client.get("/api/new?since=0&count=true").json()["count"], 0);
    let height = node.add(vec![
        say(some_txid(60), "Breaking news from the newest block"),
        inscription(some_txid(61), "text/plain", b"An inscription is news only if wanted"),
    ]);
    scan(&app);
    assert_eq!(client.get("/api/new?since=0&count=true").json()["count"], 1);
    assert_eq!(client.get("/api/new?since=0").json()["items"][0]["height"], height);
    assert_eq!(client.get("/api/new?since=0&ordinals=true").json()["items"].as_array().unwrap().len(), 2);
    assert_eq!(client.get(&format!("/api/new?since={height}&count=true")).json()["count"], 0);
}

#[test]
fn exports_follow_the_filters() {
    let node = mixed_chain();
    let app = node.scanned();
    let client = Client::new(&app);
    let all = client.get("/api/export?format=json&q=friend").json();
    assert_eq!(all.as_array().unwrap().len(), 8);
    let csv = String::from_utf8(client.get("/api/export?format=csv&from=7&to=8").body).unwrap();
    assert_eq!(csv.lines().count(), 3, "{csv}");
    assert_eq!(client.get("/api/export?format=json&q=zzz").json(), json!([]));
    assert_eq!(client.get("/api/export?format=csv&level=wrong").status, 400);
    client.change(
        "POST",
        "/api/notes",
        &json!({ "place": { "block": genesis().block_hash().to_string() }, "body": "=1+1" }),
    );
    let notes = String::from_utf8(client.get("/api/export?format=csv&what=notes").body).unwrap();
    assert!(notes.contains("\"'=1+1\""), "{notes}");
}

#[test]
fn every_key_and_phrase_is_listed_once() {
    let secret = bitcoin::secp256k1::SecretKey::from_slice(&[0xE9; 32]).unwrap();
    let wif = bitcoin::PrivateKey::new(secret, bitcoin::NetworkKind::Main).to_wif();
    let phrase = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    let mut node = Node::new();
    node.add(vec![say(some_txid(1), &format!("the key is {wif} use it well"))]);
    node.add(vec![say(some_txid(2), phrase)]);
    node.add(vec![say(some_txid(3), &format!("again {wif}"))]);
    node.add(vec![say(some_txid(4), &"7f".repeat(32))]);
    node.add(vec![say(some_txid(5), &format!("write this down\n{}\nand keep it safe", phrase.replace(' ', "\n")))]);
    // Keys further in than a preview reaches, and keys in Base64, are listed too.
    let long = "letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor \
                acoustic avoid letter advice cage absurd amount doctor acoustic bless";
    let story = format!("{} Here is everything I saved: {long}", "A note to whoever reads this one day. ".repeat(8));
    node.add(vec![inscription(some_txid(6), "text/plain", story.as_bytes())]);
    let other = bitcoin::PrivateKey::new(
        bitcoin::secp256k1::SecretKey::from_slice(&[7; 32]).unwrap(),
        bitcoin::NetworkKind::Main,
    )
    .to_wif();
    let post = format!("pwb1:post:{}", base64(format!(r#"{{"v":1,"text":"my key is {other}"}}"#).as_bytes()));
    node.add(vec![say(some_txid(7), &post)]);
    let app = node.scanned();
    let client = Client::new(&app);
    let reply = client.get("/api/keys");
    assert_eq!(reply.status, 200);
    assert!(reply.head.contains("attachment; filename=\"keys.txt\""), "{}", reply.head);
    let text = String::from_utf8(reply.body).unwrap();
    let mut listed: Vec<&str> = text.lines().collect();
    let mut expected = [wif.as_str(), phrase, &"7f".repeat(32), long, &other];
    listed.sort_unstable();
    expected.sort_unstable();
    assert_eq!(listed, expected);
}

#[test]
fn lookups_recognize_what_was_typed() {
    let node = mixed_chain();
    let app = node.scanned();
    let client = Client::new(&app);
    let inscribed = node.blocks[2].txdata[2].compute_txid();
    assert_eq!(client.get("/api/lookup?q=5").json()["block"], 5);
    assert_eq!(client.get(&format!("/api/lookup?q={}", node.blocks[3].block_hash())).json()["block"], 3);
    let found = client.get(&format!("/api/lookup?q={inscribed}i0")).json();
    assert_eq!(
        (found["block"].as_i64(), found["finding"].as_i64()),
        (Some(2), Some(rows(&app, View::Inscriptions)[0].id.0))
    );
    assert_eq!(
        client.get(&format!("/api/lookup?q={}", some_txid(12345))).json()["unknownTx"],
        some_txid(12345).to_string()
    );
    assert!(client.get("/api/lookup?q=hello").json()["block"].is_null());
}

#[test]
fn text_spread_over_inputs_is_read_as_one() {
    let lines = [
        "09:30 < alice> the first part of a long conversation that was kept on the chain",
        "09:31 < bob> and the second part, carried by the next input of the same transaction",
        "09:32 < alice> with the third part closing it, after a signature like the others",
    ];
    let mut spender = tx(&[(some_txid(1), 0), (some_txid(1), 1), (some_txid(1), 2)], vec![change(1)]);
    for (input, line) in spender.input.iter_mut().zip(lines) {
        let text = bitcoin::script::PushBytesBuf::try_from(line.as_bytes().to_vec()).unwrap();
        input.script_sig = Builder::new().push_slice(text).push_slice([0u8; 20]).into_script();
    }
    let mut node = Node::new();
    node.add(vec![spender]);
    let app = node.scanned();
    let (joins, _) = app.db.joins(None, 10).unwrap();
    assert_eq!(joins.len(), 1);
    let join = app.db.join(&joins[0].item.hash).unwrap().unwrap();
    assert_eq!((join.item.method, join.item.pieces.len()), (Method::SameTransaction, 3));
    assert_eq!(String::from_utf8(app.join_content(&join.item).unwrap()).unwrap(), lines.concat());
}

#[test]
fn different_hex_keys_are_not_repeats() {
    let mut node = Node::new();
    for n in 1..=30u8 {
        let key: String =
            (0..32u8).map(|i| format!("{:02x}", n.wrapping_mul(37).wrapping_add(i.wrapping_mul(11)) | 1)).collect();
        node.add(vec![say(some_txid(u64::from(n)), &key)]);
    }
    let app = node.scanned();
    let keys: Vec<Row> = rows(&app, View::Discoveries).into_iter().filter(|r| r.kind == Kind::Key).collect();
    assert_eq!(keys.len(), 30);
    assert!(keys.iter().all(|r| r.level == Level::Possible), "{:?}", keys.iter().map(|r| r.level).collect::<Vec<_>>());
}
