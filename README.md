# crashgrid

A small database, written from scratch in Rust, that is built to be crashed at every possible moment.

The goal: record every disk write a workload makes, cut the power after each one (and halfway through it), run recovery, and check that no committed data was lost. The results appear as a grid. Green means the data survived, red means it was lost, and clicking a red square shows which page broke. Safety rules can be switched off to see why databases need them.

**Status: step 2 of 5.** The database stores and finds keys. There is no crash recovery yet, so a power cut can still lose data.

## Roadmap

- [x] **1. Pages:** 4 KB pages with checksums in a file
- [x] **2. B+ tree:** insert, search and splits
- [ ] **3. Write-ahead log:** commit and recovery
- [ ] **4. Crash testing:** a fake disk that loses power at every write
- [ ] **5. Window:** the tree, the pages and the crash grid, live

## Try it

```sh
cargo run -- put test.db 7 700
cargo run -- get test.db 7
cargo run -- fill test.db 1000
cargo run -- list test.db
```

Keys and values are whole numbers for now.

## Test it

```sh
cargo test
```

## Layout

| File | Job |
|---|---|
| `src/disk.rs` | The `Disk` trait: the only way to reach storage |
| `src/page.rs` | A 4 KB page and its checksum |
| `src/pager.rs` | Numbered pages on top of a disk |
| `src/node.rs` | One tree node: sorted entries in a page |
| `src/tree.rs` | The B+ tree: get, put, splits and scan |
| `src/main.rs` | A small command for trying it by hand |

New to the code? Start with [pages](docs/01-pages.md), then [the tree](docs/02-tree.md).
