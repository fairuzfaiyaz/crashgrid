# Step 4: the crash tester

Read the code in this order: `sim.rs`, `crash.rs`, then `rules.rs`.

```sh
cargo run -- crash
cargo run -- crash --without sync-log
```

Each column is a moment in the script. Each row is one possibility for what had reached the disk when the power failed. A dot means the database was right afterwards, an `X` means it was not.

## The idea

1. Run a script once on a pretend disk that writes down every change.
2. Pick a moment. Everything synced before it is certain to be on the disk. Everything else may have arrived, been lost, or arrived in part.
3. Build the files as they could look after that crash, and open the database, which starts recovery.
4. Compare what it holds with what it should hold.
5. Do the same again with a second power failure after each change that recovery makes.

## What counts as right

Commits that had finished must all be there. A commit that was under way may be there or not, but only as a whole. Commits that had not started must not be there.

## What each safety rule prevents

| Switched off | What goes wrong |
|---|---|
| `write-log` | Pages are changed in place, so a crash leaves a mix of old and new ones |
| `sync-log` | The database can be changed before the log is safe, with nothing left to repair it |
| `check-log` | A half-written log is believed, and copied over good pages |
| `sync-database` | The log is emptied while the only other copy is not stored yet |

## Questions worth being able to answer

**Is every possible crash tested?**
Every moment is. For each moment, 12 possibilities for the unsynced changes are tested, not all of them: with 10 unsynced changes there are already over 1,000 ways to keep or lose whole writes. So the tester can prove that a bug exists, but it cannot prove that there is none.

**Why did the tests in step 3 not notice a missing sync?**
Their pretend disk kept every write in order, synced or not. Real disks do not promise that.

**Why does emptying the log need no sync?**
If the old log comes back, recovery copies pages that are already in the database. The tester includes that case, and it survives.

**Has this been done before?**
Yes. ALICE and CrashMonkey are research tools that look for crash bugs in real programs and file systems, and SQLite has its own crash tests.

## Break it on purpose

1. In `Pager::commit`, call `self.log.clear()` before `apply(...)`. Which squares turn red?
2. Add a new `Outcome`, for example one where the oldest unsynced change is lost.
3. Write your own script in a text file and run `cargo run -- crash my-script.txt`.
