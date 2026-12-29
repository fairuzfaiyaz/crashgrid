# crashgrid

A small database, written from scratch in Rust, that is built to be crashed at every possible moment.

The goal: record every disk write a workload makes, cut the power after each one (and halfway through it), run recovery, and check that no committed data was lost. The results appear as a grid. Green means the data survived, red means it was lost, and clicking a red square shows which page broke. Safety rules can be switched off to see why databases need them.

**Status: step 1 of 5.** Pages work. There is no crash recovery yet, so a power cut can still lose data.

## Roadmap

- [x] **1. Pages:** 4 KB pages with checksums in a file
- [ ] **2. B+ tree:** insert, search and splits
- [ ] **3. Write-ahead log:** commit and recovery
- [ ] **4. Crash testing:** a fake disk that loses power at every write
- [ ] **5. Window:** the tree, the pages and the crash grid, live

## Try it

```sh
cargo run -- add notes.db "hello"
cargo run -- add notes.db "still here after a restart"
cargo run -- list notes.db
```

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
| `src/main.rs` | A small command for trying it by hand |

New to the code? Start with [docs/01-pages.md](docs/01-pages.md).
