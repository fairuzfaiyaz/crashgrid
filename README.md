# crashgrid

A small database, written from scratch in Rust, that is built to be crashed at every possible moment.

It runs a script once and remembers every change made to the disk. Then, for every moment in between, it asks: if the power had failed here, would the data still be right? Safety rules can be switched off to see why databases need them.

![The crash grid with the log sync switched off. Red squares are crashes that lost data.](docs/window.png)

With all safety rules on, every simulated crash of the example script is survived. In the picture, the database does not wait for its log to be synced, and 52 of 408 crashes lose data.

## See it

```sh
cargo run -- window
```

This opens a page in your browser, served by the program itself. Switch off a safety rule, pick a red square and read what went wrong. The same test also runs in the terminal:

```sh
cargo run -- crash
cargo run -- crash --without sync-log
```

## What it is made of

- 4 KB pages with checksums
- a B+ tree with splits
- a write-ahead log, with commits that are all or nothing
- a pretend disk that can lose, reorder and cut off any write that is not synced yet
- no dependencies outside the Rust standard library

## What it does not do

- Delete keys, store text, or let several programs use one database at once.
- Test every combination of lost writes. Every moment is tested, each with 12 possibilities for what had reached the disk. That can prove a bug exists, but not that there is none.

## Use the database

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
| `src/sim.rs` | The pretend computer whose power can fail |
| `src/crash.rs` | Tests a script at every moment |
| `src/rules.rs` | The safety rules that can be switched off |
| `src/script.rs` | Reads scripts |
| `src/window.rs`, `src/window.html` | The page in the browser |
| `src/main.rs` | A small command for trying it by hand |

New to the code? Start with [pages](docs/01-pages.md), then [the tree](docs/02-tree.md), [crash recovery](docs/03-log.md), [the crash tester](docs/04-crash-tester.md) and [the window](docs/05-window.md).
