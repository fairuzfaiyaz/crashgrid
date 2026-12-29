# Step 1: pages

Read the code in this order: `disk.rs`, `page.rs`, `pager.rs`.

## Questions worth being able to answer

**Why 4 KB pages, and not one row at a time?**
Storage hardware and operating systems work in blocks, commonly 4 KB. Fixed-size pages also make finding one easy: page `n` starts at byte `n * 4096`.

**Why is there a `Disk` trait?**
The code above it does not know whether it is using a file or memory. Step 4 adds a third kind of disk that loses power on purpose, and nothing else has to change.

**What does `sync` do?**
A finished write may still be in the operating system's memory. `sync` asks for it to be put on stable storage. Until it returns, a power cut can undo the write.

**What does the checksum catch, and what does it not?**
It detects a page that was only half written. It cannot repair it. Repair needs a second copy of the data, which is what the write-ahead log in step 3 provides.

**Why is there no page counter in the header?**
A counter would be a second thing to update on every new page, and a crash between the two writes would leave them disagreeing. The file size already gives the answer.

## Break it on purpose

1. In `Page::from_bytes`, remove the checksum test. Which tests fail?
2. Run `cargo run -- put test.db 1 10`, change one byte near the end of the file in a hex editor, then run `cargo run -- list test.db`.
3. Add a `crashgrid pages <file>` command that prints the number of data pages.
