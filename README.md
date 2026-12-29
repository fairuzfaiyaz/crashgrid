# crashgrid

A small database, written from scratch in Rust, that is built to be crashed at every possible moment.

The goal: record every disk write a workload makes, cut the power after each one (and halfway through it), run recovery, and check that no committed data was lost. The results appear as a grid. Green means the data survived, red means it was lost, and clicking a red square shows which page broke. Safety rules can be switched off to see why databases need them.

**Status: step 3 of 5.** The database stores and finds keys, and a crash leaves either all of a commit or none of it. The tests cut a commit off at every write, in order. Real disks can also reorder writes that are not synced yet, which step 4 will test.

## Roadmap

- [x] **1. Pages:** 4 KB pages with checksums in a file
- [x] **2. B+ tree:** insert, search and splits
- [x] **3. Write-ahead log:** commit and recovery
- [ ] **4. Crash testing:** a fake disk that loses power at every write
- [ ] **5. Window:** the tree, the pages and the crash grid, live

## Try it

```sh
cargo run -- put test.db 7 700
cargo run -- get test.db 7
cargo run -- fill test.db 1000
cargo run -- list test.db
```

Keys and values are whole numbers for now. The log is kept next to the database, in `test.db-wal`. Do not delete it after a crash: it may hold the only good copy of a commit.

To see recovery protect you, run `cargo run -- fill crash.db 5000000`, press Ctrl+C before it says "saved", and list the file. None of the unfinished keys are there.

## Test it

```sh
cargo test
```

## Layout

| File | Job |
|---|---|
| `src/disk.rs` | The `Disk` trait: the only way to reach storage |
| `src/page.rs` | A 4 KB page and its checksum |
| `src/log.rs` | The write-ahead log: a safe copy of each commit |
| `src/pager.rs` | Numbered pages, commit and recovery |
| `src/checksum.rs` | CRC-32 |
| `src/node.rs` | One tree node: sorted entries in a page |
| `src/tree.rs` | The B+ tree: get, put, splits and scan |
| `src/main.rs` | A small command for trying it by hand |

New to the code? Start with [pages](docs/01-pages.md), then [the tree](docs/02-tree.md) and [crash recovery](docs/03-log.md).
