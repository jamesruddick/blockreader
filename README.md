# BlockReader

Find the messages, images, and files hidden in the Bitcoin blockchain, and browse them block by block in a web page.

BlockReader reads the copy of the blockchain that Bitcoin Core already keeps on your computer. Nothing is uploaded, and your block files are never changed.

![The Discoveries page, a list of messages with the block each was found in](docs/discoveries.png)

- **Finds** text, ASCII art, images, documents, archives, Ordinals inscriptions, Counterparty records, Bitcoin Stamps, private keys in hex or WIF, and mnemonic phrases in any BIP39 language, with or without a passphrase
- **Rejoins** files that were split over many outputs, transactions, or blocks
- **Says why** each item was flagged, and lets you correct it
- **Follows** new blocks as they arrive, with a list of what is new
- **Keeps** bookmarks and notes, with history, undo, and daily backups
- **Exports** findings and notes as CSV or JSON

<img src="docs/block.png" alt="A transaction shown as hex and text, with the bytes of a message highlighted" width="640"> <img src="docs/phone.png" alt="The Discoveries page on a phone, in the dark theme" width="220">

The pictures show the made-up demo chain.

## Before You Start

**Anyone on your network can open BlockReader and change its notes and settings.** There is no password, and traffic is not encrypted. This is a deliberate choice for home use.

- **Never forward the port to the internet.**
- To keep it to one computer, use `127.0.0.1:8400:8400` under `ports` in `compose.yaml`, or `--listen 127.0.0.1:8400` without Docker.
- On Linux, ports published by Docker can bypass `ufw`, so `ufw` alone may not block access.

You need:

- Bitcoin Core with its full, **unpruned** `blocks` folder
- Up to 100 GB of free space on an SSD for the index. You can change the limit.

## Run It With Docker

1. Get this repository, and create a file named `.env` in it with the path to your blocks folder:

   ```bash
   BLOCKS_DIR=/path/to/Bitcoin/blocks
   ```

2. Start it:

   ```bash
   mkdir -p data
   docker compose up -d
   ```

3. Open `http://localhost:8400`, or `http://<computer's IP address>:8400` on another device.

| System | Usual blocks folder |
|---|---|
| Windows | `C:/Users/you/AppData/Local/Bitcoin/blocks`, or `AppData/Roaming` on older installs |
| macOS | `/Users/you/Library/Application Support/Bitcoin/blocks` |
| Linux | `/home/you/.bitcoin/blocks` |

Use the real folder if Bitcoin Core was set up with a custom data or blocks folder.

### Windows and macOS

- Docker reads shared folders through a virtual machine, which can be much slower. If the scan is too slow, use the standalone program below.

### Linux

Run the container as the user that owns the blocks folder, which is usually private to that user. Add the numbers from `id -u` and `id -g` to `.env`:

```bash
PUID=1000
PGID=1000
```

That user also has to own `./data`. If you change the user later, fix the folder once with:

```bash
sudo chown -R 1000:1000 data
```

## Run It Without Docker

Build it from this folder with a current stable [Rust](https://rustup.rs), [Node](https://nodejs.org) 24 or newer, [pnpm](https://pnpm.io), and [dav1d](https://code.videolan.org/videolan/dav1d) with `pkg-config` (`brew install dav1d pkgconf`, or `apt install libdav1d-dev pkg-config`), then run it:

```bash
pnpm --dir web install
pnpm --dir web build
cargo build --release --locked
target/release/blockreader --blocks "/path/to/Bitcoin/blocks" --data "./blockreader-data"
```

Then open `http://localhost:8400`. Stop it with Ctrl+C. It continues where it left off next time.

## Settings

| Option | Environment | Default | Meaning |
|---|---|---|---|
| `--blocks` | `BLOCKREADER_BLOCKS` | `blocks` | Bitcoin Core's blocks folder. Only ever read |
| `--data` | `BLOCKREADER_DATA` | `blockreader-data` | Where the index and notes are kept |
| `--backups` | `BLOCKREADER_BACKUPS` | `backups` in the data folder | Where daily backups of notes go |
| `--listen` | `BLOCKREADER_LISTEN` | `0.0.0.0:8400` | Address and port of the page |
| `--scan-to` | `SCAN_TO` | `tip` | Last block to scan, or `tip` to follow new blocks |
| `--index-limit-gb` | `INDEX_LIMIT_GB` | `100` | Most space to use. The scan pauses and asks at 95% |
| `--min-free-gb` | `MIN_FREE_GB` | `10` | Pause when the disk has less than this free |
| `--allowed-hosts` | `ALLOWED_HOSTS` | none | Computer names the page may be opened by, separated by commas |
| `--threads` | `SCAN_THREADS` | all cores | Threads used for scanning |

The page opens by `localhost` or IP address. To open it by name, such as `http://my-pc.local:8400`, add `my-pc.local` to `ALLOWED_HOSTS`.

## Backups

Notes, bookmarks, and corrections are backed up once a day, and the last 14 copies are kept. They are in `backups` inside the data folder, which is `./data/backups` with Docker. Copy that folder to another disk to be safe if this one fails.

To restore one, stop BlockReader and name the file:

```bash
docker compose down
docker compose run --rm blockreader restore /data/backups/notes-2026-01-31.db
docker compose up -d
```

Without Docker:

```bash
blockreader --data "./blockreader-data" restore "./blockreader-data/backups/notes-2026-01-31.db"
```

The notes it replaces are kept in the backups folder. The index is not backed up, since it can be rebuilt from the block files.

## What the Labels Mean

| Level | Meaning |
|---|---|
| **Clear** | Almost certainly deliberate |
| **Possible** | Needs a human look |
| **Repeated** | Readable but routine, such as mining pool tags and token records |
| **Raw** | No sign of a message |

Items that were put back together are **Verified** when a checksum or the file's own structure proves the result, **Likely** when the pieces only fit together, and **Incomplete** when some are missing. Pieces with no link, list, or recognizable format cannot be joined, and encrypted data looks the same as random bytes.

## Content Notice

This project ships no blockchain content. The blockchain is public and permanent, and it contains malicious code and reportedly some illegal material. You are responsible for what your own copy contains.

BlockReader shows chain text only as plain text, blurs images until you tap them unless you choose otherwise in Settings, and never opens or runs files it finds. Take care with anything you download.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) to build it, test it, or add a detector, and [SECURITY.md](SECURITY.md) to report a security problem.

## License

[MIT](LICENSE)
