# BlockReader

Find the messages, images and files hidden in the Bitcoin blockchain, and browse them block by block in a web page. Everything runs on your own computer, in Docker or as a standalone program, using the copy of the blockchain you already have. Other devices on your home network can open the page.

## Goals

1. Read blocks straight from the stored block files, on demand.
2. Highlight what is clearly a message or file. Dim the rest, but never hide or delete it.
3. Rejoin content that was split across outputs, transactions or blocks.
4. Work well on phones, tablets and desktops.
5. Let people bookmark, add notes and correct mistakes.
6. Show what is new when interesting blocks arrive.
7. Export findings and notes.

**Not in scope:** wallets, balances, price data, sending transactions, changing the block files, or access from outside the home network.

## Technology

| Part | Choice | Why |
|---|---|---|
| Scanner, joiner and local server | Rust | Parses a very large amount of binary data and uses all CPU cores |
| Web page | TypeScript, React, Vite, managed with pnpm | Fast to develop and easy to make responsive |
| Index, previews and notes | SQLite, in three separate files | Nothing extra to run. The index can be rebuilt, and previews dropped, without touching notes |
| Packaging | Docker, for `amd64` and `arm64` | One setup for Windows, macOS and Linux. It can also be built and run as a standalone program |

### Could it all be Node?

Not comfortably. Node with worker threads could handle the early chain, but this project reads everything up to the latest block. That is hundreds of gigabytes of hashing, byte parsing and key checks, so the scanner is written in Rust.

Node is only needed to **build** the web page. The finished page is embedded in the Rust program, so the final container holds one program and no Node.

## How it works

```text
blk*.dat files (read only)
        |
        v
  1. Find blocks and work out their order
        |
        v
  2. Scan transactions and score what is found ---> SQLite index
        |                                               |
        v                                               |
  3. Join split pieces  ------------------------------->|
                                                        v
                              Local server ---> Web page in your browser
                                   |
                                   +--> reads the full block from disk when opened
```

The index holds findings and block locations, not a second copy of the chain. Bookmarks, notes and corrections live in their own file.

## Project layout

```text
blockreader/
├── Cargo.toml                 Rust workspace
├── Dockerfile
├── compose.yaml
├── LICENSE                    MIT
├── crates/
│   ├── chain/                 block files, XOR key, parsing, block order
│   ├── detect/                text scoring, file detection, joining
│   ├── index/                 index schema and queries
│   ├── notes/                 bookmarks, notes, corrections and their history
│   └── app/                   command line, scan jobs, web server
├── web/
│   ├── package.json
│   └── src/
│       ├── api/               typed API client
│       ├── components/
│       └── pages/             Discoveries, Inscriptions, Stamps, Block, Search,
│                              Joined item, What's new, Notes, History, Settings
└── fixtures/                  small test blocks and made-up split files
```

**Suggested Rust crates:** `bitcoin` (parsing), `rayon` (parallel work), `rusqlite` (index), `axum` and `tokio` (server), `clap` (command line), `serde` (JSON), `flate2` and `brotli` (compressed data), `rust-embed` (bundling the page).

## Reading the block files

- Input is a Bitcoin Core `blocks` folder containing `blk00000.dat`, `blk00001.dat` and so on.
- If `xor.dat` exists, use its key to unscramble the files. The key repeats by position in the file.
- Blocks are **not always stored in height order**. Read all the headers, link each to its parent, and follow the chain with the most work.
- Ignore stale blocks. If the best chain changes, re-index the affected heights.
- Stop with a clear message if early files are missing, since that means a pruned node.
- If the chain has a gap, say the node is still syncing and index only the connected part. This happens during a first sync, or after starting from a snapshot.
- Check each block's merkle root before indexing it. The newest block may be only partly written, so retry it on the next check instead of marking it damaged.
- Open files read-only, always. The container also mounts the folder read-only.
- Check for new blocks on a timer (every 30 seconds). File-change events are not reliable through Docker on Windows and macOS.
- Scan from the genesis block to the latest block, then keep following new blocks as the node adds them.
- Save findings and progress in the same database transaction, so a stopped scan can resume without gaps or duplicates. Results can be browsed while the scan is still running.

## Where to look

| Location | What can be there |
|---|---|
| Coinbase input | Miner messages, including the genesis block headline |
| Fake addresses (P2PKH, P2SH) | 20 bytes of data per output |
| Fake public keys (P2PK, bare multisig) | Up to 65 bytes per key |
| Fake script addresses (P2WSH, P2TR) | 32 bytes of data per output, used by newer Bitcoin Stamps |
| `OP_RETURN` outputs | Notes, protocol markers and whole files. Expect large ones, and several per transaction, since Bitcoin Core 30 |
| Input scripts | Larger pieces of data |
| Witness data | Ordinals images and text |
| Nonstandard scripts | Anything |

### Ordinals

There are tens of millions of them, so they need their own handling:

- Read the content type and body from the witness envelope, including bodies split over several pushes.
- Handle several inscriptions in one transaction, and decompress Brotli and Gzip bodies.
- If an inscription points to another one for its content, show the link. Also show its parents and the inscriptions it loads.
- Use the title from its metadata or markup as the preview when it has no text of its own.
- Give them their own **Inscriptions** filter, separate from Discoveries, so they don't bury the older hidden messages.
- Mark routine token records, such as BRC-20 JSON, as **Repeated**.
- Store only the type, size, location and a short text preview in the index. Read the full content from the block files when opened.

### Counterparty and Bitcoin Stamps

This data looks like random bytes, but it is only scrambled. The key is public: it is the ID of the transaction's first input.

- Unscramble candidate data with ARC4, and accept it only if the `CNTRPRTY` marker is found. Its position depends on the format.
- Read Stamps images from both formats: older ones in fake public keys, newer ones in P2WSH outputs.
- Put Stamps in their own **Stamps** filter, with routine token records marked **Repeated**. Other Counterparty records, such as broadcasts, go to Discoveries.
- Build this from the published specifications, and test against known examples.

## Deciding what is real

| Level | Meaning | Examples |
|---|---|---|
| **Clear** | Almost certainly deliberate | Real words, ASCII art, a file that validates |
| **Possible** | Needs a human look | Short fragments, unknown structured data |
| **Repeated** | Readable but routine | Mining pool tags, protocol markers |
| **Raw** | No sign of a message | Normal keys, hashes and signatures |

Evidence to score:

- Printable or valid UTF-8 text, its length, and whether it contains real words
- File signatures: PNG, JPEG, GIF, WebP, PDF, ZIP, Gzip, 7-Zip
- Whether the file validates, such as PNG checksums and end markers
- Data that is encoded or compressed, such as Base64, yEnc, Gzip and Brotli, judged by what it holds once decoded
- Words that read like a real language, so made-up words are not marked Clear
- Signed messages whose signature checks out, and PGP messages
- "Public keys" that are not valid points on the curve, so cannot be real keys
- Private keys as 64 hex digits or as WIF, whose checksum proves them, and BIP39 mnemonic phrases of 12, 15, 18, 21 or 24 words in any of the published BIP39 languages, with or without a passphrase after them. Only a phrase whose checksum matches is marked, and it is Clear, since prose can hold a run of common words. A WIF key is Clear, as its checksum proves it. A hex key has no checksum and could as well be a transaction ID, so it is only Possible and never hides the message around it.
- The same text appearing in 25 or more blocks, which moves it to Repeated. Keep running counts, and move earlier copies too.

Every finding records **why** it was flagged, and the page shows that reason.

Record the detector version with each scan. When the rules improve, offer a rescan instead of silently mixing old and new results.

## Joining split content

Try these methods in order:

1. **Same transaction:** join data from neighbouring outputs, inputs or keys.
2. **Length and checksum header:** some uploads start with a 4-byte length and a 4-byte CRC32. A match is strong proof.
3. **Lists of pieces:** a message may list transaction IDs. Fetch and join them in the listed order.
4. **Spending links:** if a file ends early, check whether a transaction that spends from it holds the next piece. This works across blocks.
5. **Linked text:** join readable text from transactions that spend from one another. Separate messages from the same sender are shown together as a **thread**.
6. **Side by side:** pieces sent at the same time often spend outputs of the same parent transaction.
7. **Coinbase series:** messages a mining pool puts in its coinbases over about two weeks are shown together as a **series**.

| Result | When to use it |
|---|---|
| **Verified** | A checksum or the file's own structure confirms the join |
| **Likely** | The pieces are linked and fit together, but nothing proves it |
| **Incomplete** | The start was found, but pieces are missing |

### Finding the pieces

Middle pieces of a file often look random, so they must be noted during the scan:

- Save a small **candidate** record (transaction ID, location, inputs it spends) for any transaction with signs of stored data: impossible public keys, several equal-value outputs to never-reused addresses, a valid length and checksum, or unusual large scripts.
- Do not index every transaction. There are more than a billion, which would use much of the storage limit.
- If a list names a transaction that is not a candidate, show it as missing and offer a targeted search for it.
- Join during the scan as pieces appear, and again when new blocks arrive. A file may be finished days later.
- Cap the pieces, total size and time spent on each join, so false leads cannot stall the scan.

**Known limit:** pieces with no link, list or recognizable format cannot be joined reliably. Encrypted data looks the same as random bytes, unless its key is public as with Counterparty. In both cases, keep the raw data visible and don't guess.

## Storage

Both the block files and the index are on an internal SSD.

| File | Holds | If it is lost |
|---|---|---|
| `index.db` | Findings, block locations, candidates, joins | Rebuild it by scanning again |
| `previews.db` | Searchable text previews for Ordinals and Stamps | Rebuild it by scanning again |
| `notes.db` | Bookmarks, notes, corrections, history | Restore it from a backup |

- **Notes survive a rebuild.** Attach them to block hash, transaction ID, field and byte range, not to an index row number.
  - A transaction ID alone is not enough: two pairs of early blocks contain identical transactions (91,722 and 91,880; 91,812 and 91,842).
  - If the byte range shifts after a detector update, match the finding that overlaps it.
  - If a block is replaced, move its notes to the same transaction in the new block.
  - Notes on joined items use a hash of the rebuilt content.
  - Never drop a note that no longer matches. List it as **Unattached**.
- **Backups:** once a day, use SQLite's backup function, not a plain file copy, which can miss recent changes. Keep the last 14 copies.
- **Keep backups in a `backups` folder inside the data folder.** With Docker, make the data folder a normal folder, not a Docker volume, so `docker compose down -v` cannot delete the notes and backups.
- **Upgrades:** version all three files. Back up `notes.db` before changing its structure.

### The 100 GB limit

This is the default, and it can be raised. The limit covers everything the app stores, including temporary files. Show the current size and a projected final size during the scan, and warn at 80%.

At 95%, **pause the scan and ask**, leaving room for notes and backups. Browsing and editing keep working. The page offers:

1. Raise the limit
2. Drop text previews of routine tokens, such as BRC-20
3. Drop all Ordinals and Stamps text previews
4. Stop here and keep what has been scanned

Options 2 and 3 make that text unsearchable, but it can still be read from the block files.

Deleting rows does not shrink a SQLite file, and compacting it needs a lot of spare space, which won't exist at the limit. So option 3 deletes `previews.db` outright, and option 2 keeps routine tokens in tables whose space is reused. Measure used space, not just file size.

Use SQLite's full-text search, and cap each preview at about 200 characters. Report the size per million inscriptions during the scan, so the projected total is based on real numbers.

Also pause if the disk itself has less than 10 GB free.

## Web page

### Discoveries (home)

- A feed of findings, with **Clear** shown by default
- Filters for level, type and block range, plus text search
- Separate **Inscriptions** and **Stamps** views
- A strip showing where in the chain findings cluster; tap to jump there
- Scan progress, with results appearing as they are found

### Block

- Highlighted findings first, then every transaction, collapsed
- Raw hex and text views of every field, with the matching bytes marked. Load very large fields in parts.
- Previous and next block, plus previous and next **interesting** block
- Links to any joined item that includes this block

### Joined item

- The rebuilt text or file, with its Verified, Likely or Incomplete status
- An ordered list of the pieces, each linking to its block

### What's new

- A badge and a list of **Clear** findings from blocks that arrived after the first scan finished
- "Since your last visit" is remembered separately in each browser
- Ordinals and Repeated items are left out unless switched on
- Alerts appear only inside the page. There are no emails or phone notifications.

### Bookmarks, notes and corrections

- Anyone on the home network can view and edit. There are no accounts, and the page says so.
- Notes are plain text, up to 10,000 characters.
- **Corrections** set a finding to "Really something" or "Not a message". They override the automatic level but keep the original, and they carry over after a rebuild.
- Every change goes into a history list with an **Undo** button, since anyone can edit. Deleting hides an item and can be undone.
- If two people edit the same note, the second is shown the newer version and nothing is silently overwritten.

### Export

- Export one finding, the current filtered list, or all bookmarks and notes
- **CSV and JSON** for lists, and the original file or text for a single finding
- Large exports download as a stream and leave out image and file contents
- In CSV, neutralize cells starting with `=`, `+`, `-` or `@`, since spreadsheets could run them as formulas

### Design rules

- **Minimum width is 320 px.** Everything works from there up to large desktop screens, with no sideways page scrolling. Narrower screens are not supported: set `min-width: 320px` on the page and add no layouts below it.
- Wide content such as hex and ASCII art scrolls inside its own box
- Side-by-side hex and text on wide screens, stacked on phones
- Touch targets at least 44 px, full keyboard use, WCAG AA contrast
- Light and dark themes that follow the device
- Never rely on color alone to show a level
- Long lists load in pages, so large blocks stay responsive
- Browsers block some features on plain `http://` addresses, including the usual copy-to-clipboard method. Provide a fallback that works on phones.

## API

| Request | Returns |
|---|---|
| `GET /api/status` | Scan stage, progress, errors |
| `GET /api/findings?level=&kind=&q=&from=&cursor=` | One page of findings |
| `GET /api/density` | Findings per section of the chain |
| `GET /api/blocks/:heightOrHash?cursor=` | Block details and a page of transactions |
| `GET /api/blocks/:hash/tx/:n/raw` | Raw transaction download, by position in the block |
| `GET /api/blocks/:hash/tx/:n/fields/:field?offset=` | Part of a large field |
| `GET /api/joined/:contentHash` | Joined item and its pieces |
| `GET /api/files/:id` | File download |
| `GET /api/images/:id` | The image, shown in full |
| `GET /api/new?since=` | New clear findings since a block height |
| `GET`, `POST`, `PATCH`, `DELETE /api/notes` | Bookmarks and notes |
| `PUT /api/corrections` | Set or clear a correction |
| `GET /api/export?format=csv\|json&...` | Export using the same filters as findings |
| `GET /api/keys` | Every private key and mnemonic phrase found, read from each finding's whole content, one per line, as `keys.txt` |
| `GET /api/history`, `POST /api/history/:id/undo` | Change history and undo |
| `POST /api/storage/decision` | Answer to the storage limit question |
| `GET /api/health` | Container health check |

## Safety

The blockchain contains malicious code and reportedly some illegal material, so treat everything in it as hostile.

- Show all chain text as plain text. Never insert it as HTML or run it.
- Show text written in Markdown with its formatting, built from page elements and never from HTML. Links stay plain text, images are never loaded, and a switch shows the text as written.
- Isolate text direction and mark invisible characters, which can disguise what a message says. Never turn links in chain text into clickable ones.
- Show images in full, straight from the stored bytes, with their own locked-down Content Security Policy. The server does not decode them.
- Show PNG, JPEG, GIF, WebP, AVIF and SVG. SVG is only ever loaded as an image, where nothing in it can run or load. HTML and everything else is download only.
- Never open or execute extracted files. Limit decompressed size.
- Send a strict Content Security Policy and `X-Content-Type-Options: nosniff`.
- Accept only `localhost`, IP addresses and names listed in `ALLOWED_HOSTS` in the `Host` header. This stops other websites from reaching the app.
- Accept changes only as JSON with a matching `Origin` header, with limits on size and request rate.
- Run the container as a non-root user by default, with the blocks folder mounted read-only.

### Accepted risk: open home access

Anyone on the Wi-Fi, including guests, can view everything and change notes. There is no password, and traffic is not encrypted. This is a deliberate choice for home use.

- That includes answering the storage limit question, so log it in the history list too.
- **Never forward the port to the internet.** Say this in the README and on the settings page.
- On Linux, ports published by Docker can bypass `ufw` firewall rules, so `ufw` alone may not block access.
- To keep it to one computer, publish the port as `127.0.0.1:8400:8400`.

## Running it

This is the intended setup. It will not work until the project is built.

```yaml
# compose.yaml
services:
  blockreader:
    build: .
    user: ${PUID:-65532}:${PGID:-65532}
    ports:
      - 8400:8400
    volumes:
      - ${BLOCKS_DIR:?Set BLOCKS_DIR to your blocks folder}:/blocks:ro
      - ./data:/data
    restart: unless-stopped
```

The health check and `SQLITE_TMPDIR` are set in the `Dockerfile`. Put the folder in a `.env` file next to `compose.yaml`, then run `docker compose up -d`:

```bash
BLOCKS_DIR=/path/to/Bitcoin/blocks
```

| System | Usual blocks folder |
|---|---|
| Windows | `C:/Users/you/AppData/Local/Bitcoin/blocks`, or `AppData/Roaming` on older installs |
| macOS | `/Users/you/Library/Application Support/Bitcoin/blocks` |
| Linux | `/home/you/.bitcoin/blocks` |

Use the real folder if Bitcoin Core was set up with a custom data or blocks folder.

Open `http://localhost:8400` on that computer, or `http://<computer's IP address>:8400` on other devices.

- **Windows and macOS:** Docker reads shared folders through a virtual machine, which can be much slower. If the scan is too slow, use the standalone program.
- **Linux:** the container's user must be able to read the blocks folder and write to `./data`. Bitcoin Core often keeps its folder private to one user, so document setting `PUID` and `PGID` in `.env` to match, and test that the data folder is still writable.
- **Computer names:** to open the page by name, such as `http://my-pc.local:8400`, add the name to `ALLOWED_HOSTS` under `environment:` in `compose.yaml`.

### Without Docker

The same program can also be built and run on its own. Both versions use the same settings and data files.

```bash
blockreader --blocks "/path/to/Bitcoin/blocks" --data "./blockreader-data"
```

**For development:** run `cargo run` and `pnpm --dir web dev` in separate terminals. Vite forwards `/api` to the Rust server.

## What the build includes

Everything in this document is built together as one complete release. There are no phases, and nothing is left for later. The build is finished when every item below is true.

**Reading**

- [ ] The genesis block's hash and headline are correct
- [ ] Scrambled, out-of-order, stale, missing and half-written blocks are all handled
- [ ] The full chain is scanned without memory growing past 4 GB, and new blocks appear on their own
- [ ] A scan can be killed and restarted with no lost or duplicate findings

**Finding**

- [ ] All test messages, files, inscriptions, Counterparty records and Stamps are found
- [ ] Random data is not marked Clear
- [ ] All joining methods work. A test image split across three blocks is rebuilt byte for byte, including when the last piece arrives later

**Storage**

- [ ] The scan pauses at the storage limit, and all four choices work
- [ ] Notes and corrections survive an index rebuild, a detector update and a replaced block
- [ ] Backups run daily and can be restored

**Web page**

- [ ] Discoveries, Inscriptions, Stamps, Block, Search, Joined item, What's new, Notes, History and Settings all work
- [ ] It works from 320 px up, in both themes, by touch and keyboard
- [ ] Images are shown in full
- [ ] Findings can be exported

**Running**

- [ ] It runs in Docker, and as a standalone program, on Windows, macOS and Linux
- [ ] Every item in the production checklist is done

## Testing

- **Real checks:** the genesis block, and the Bitcoin whitepaper PDF embedded in block 230,009. The second runs against a developer's own chain.
- **Made-up checks:** split files, missing pieces, wrong checksums, script tags in messages, decompression bombs, oversized images, truncated blocks
- **Accuracy:** keep a hand-labeled sample of at least 1,000 findings. At least 95% of items marked Clear should be real. Also keep a list of at least 50 well-known messages and files, all of which must be found.
- **Fuzzing:** the block, script and file parsers must never crash on bad data
- **Web page:** automated tests at 320, 375, 768, 1280 and 1920 px wide, plus accessibility checks
- **Fixtures:** commit only made-up data and the genesis block, never files taken from the chain

## Production checklist

- [ ] Tests, formatting, linting and dependency security checks run on every change
- [ ] A full scan has been completed on a real chain, with time, memory and index size recorded
- [ ] Killing the container at any point loses no notes and does not damage the index
- [ ] Restoring `notes.db` from a backup has been tested, including after `docker compose down -v`
- [ ] Upgrading from the previous version has been tested
- [ ] `amd64` and `arm64` images, and standalone programs for each system, are built and published with version numbers
- [ ] Errors are shown in plain language: missing folder, pruned node, no permission, disk full
- [ ] Logs show progress and errors, and stay small enough not to fill the disk

## Open source

- **License:** MIT, in `LICENSE`, with the line `Copyright (c) 2026 James Ruddick`. Check that every dependency's license is compatible.
- **README:** what it does, screenshots, setup for each system, the open-access warning
- **SECURITY.md:** how to report a problem privately
- **CONTRIBUTING.md:** how to build, test and add a new detector
- **Content notice:** the project ships no blockchain content, and users are responsible for what their own copy contains

## Decisions

| Question | Answer |
|---|---|
| How far should the scan go? | To the latest block, then follow new ones |
| Source | Bitcoin Core `blocks` folder, unpruned |
| Ordinals from the start? | Yes |
| Counterparty and Bitcoin Stamps? | Yes |
| Who can open it? | Any device on the home network, without a password |
| Who can edit? | Anyone who can open it, with history and undo |
| Systems | Windows, macOS, Linux |
| How it runs | Docker container, or the same program on its own |
| Storage | Internal SSD, index up to 100 GB unless raised |
| When the limit is reached | Pause and ask |
| Images | Shown in full |
| Minimum screen width | 320 px, nothing narrower |
| Alerts | Inside the page only |
| Extras | Bookmarks and notes, corrections, What's new, export |
| Private keys and mnemonics | Labeled and found, in hex, WIF and BIP39, with or without a passphrase |
| Build approach | One complete build, no phases |
| Project name | BlockReader |
| License | MIT, James Ruddick |
