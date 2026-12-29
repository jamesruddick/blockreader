# Contributing

## Set Up

You need a current stable [Rust](https://rustup.rs), [Node](https://nodejs.org) 24 or newer, [pnpm](https://pnpm.io), and [dav1d](https://code.videolan.org/videolan/dav1d) with `pkg-config` (`brew install dav1d pkgconf`, or `apt install libdav1d-dev pkg-config`).

```bash
pnpm --dir web install
pnpm --dir web build
cargo run --example demo_chain -- target/demo
cargo run -- --blocks target/demo --data target/demo-data --network regtest
```

This opens a small made-up blockchain at `http://localhost:8400`, so you do not need a real one. To see new blocks arrive, copy `target/demo/later/blk00002.dat` into `target/demo`.

To work on the page, also run `pnpm --dir web dev` in another terminal and open `http://localhost:5173`. It forwards `/api` to the Rust server.

## Test

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
pnpm --dir web lint
pnpm --dir web typecheck
pnpm --dir web test
pnpm --dir web e2e
```

The browser tests need `pnpm --dir web exec playwright install chromium webkit` once. To fuzz the parsers for longer:

```bash
FUZZ_ROUNDS=1000000 cargo test --release -p detect --test fuzz
```

Two more checks run against your own copy of the chain:

```bash
# Every well-known message in fixtures/known.tsv has to be found
cargo run --release -p detect --example check_known -- /path/to/Bitcoin/blocks

# How the current rules compare with the labels people have added to fixtures/labels.tsv
cargo run --release -p detect --example check_labels -- /path/to/Bitcoin/blocks
```

Both lists still need work. `known.tsv` should reach 50 entries with every block filled in, and `labels.tsv` needs 1,000 findings judged by a person, not by a script. Open findings in the page, decide, and add a line for each.

## Layout

| Folder | Job |
|---|---|
| `crates/chain` | Reads block files and works out the best chain |
| `crates/detect` | Finds and scores content. Has no files or database, only transactions in and findings out |
| `crates/index` | The rebuildable index and previews |
| `crates/notes` | Bookmarks, notes, corrections, history, and backups |
| `crates/app` | Command line, scan, joining, and web server |
| `web` | The page |

## Add a Detector

1. **Say where the bytes are.** If they are in a place that is not read yet, add a `Source` in `crates/detect/src/source.rs`. It has to give the same bytes every time, since a finding is read again from its source when it is opened.
2. **Recognize them.** Add a file in `crates/detect/src`, and call it from `scan_tx` in `scan.rs`. Return a `Finding` with a `Reason`, which is the sentence people see. New reasons go at the end of the list, because their numbers are stored.
3. **Score carefully.** Use Clear only for what is almost certainly deliberate. Routine records are Repeated.
4. **Test it** with made-up data in `crates/detect/tests/find.rs`: one that must be found, and a near miss that must not. Check with random data that chance does not produce it, and add its input to `tests/fuzz.rs`.
5. **Raise `DETECTOR_VERSION`** in `crates/detect/src/lib.rs`, so people are offered a new scan.

Assume the data was built to break your parser: limit sizes, depth, and counts, and never trust a length.

## Rules

- **Never commit anything taken from the chain.** Fixtures are made up, except for the genesis block. The lists in `fixtures` hold only transaction IDs, labels, and hashes.
- Page text is short and plain. Everything works from 320 px wide, by touch and keyboard, in both themes.
- Discuss new dependencies first.
