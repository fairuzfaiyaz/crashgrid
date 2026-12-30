# Step 3: commit and crash recovery

Read the code in this order: `log.rs`, then `commit` and `recover` in `pager.rs`.

## The problem

One `put` can change several pages, and the disk writes them one at a time. If the power goes out in between, the file holds a mix of old and new pages, and nothing says which is which.

## The idea

Never change the only copy. A commit works in three steps:

1. Write all the changed pages to a separate log file, then a checksum over everything, then sync.
2. Write the same pages to their real places in the database, then sync.
3. Empty the log.

| Power goes out during | The log is | After reopening |
|---|---|---|
| Step 1 | Incomplete, so the checksum is wrong | The log is ignored, and you have the old data |
| Step 2 | Complete | The pages are copied again, and you have the new data |
| Step 3 | Complete or empty | The new data is already in place |

The commit happens at one exact moment: when the sync in step 1 finishes. Before it you get none of the change, after it all of it. That is the "A" in ACID, atomicity. Surviving the crash afterwards is the "D", durability.

## Questions worth being able to answer

**Why must the log be synced before the database is touched?**
The operating system may write things in a different order than it was told to. Without the sync, database pages could reach the disk before the log does, and a crash would leave half-changed pages with nothing to repair them.

**Why must the database be synced before the log is emptied?**
Otherwise the log could be gone while the new pages are still only in memory.

**What if the power goes out again during recovery?**
Recovery starts over. Copying the same pages twice gives the same result as copying them once. This property is called idempotence.

**Where are changes kept before a commit?**
In memory only, in `Pager::changed`. That keeps recovery simple, because the file never holds uncommitted pages that would have to be undone. The price is that one commit has to fit in memory.

**Why is the database file locked?**
A second program opening it during a commit would see the log and try to "recover" work that is still going on.

**What does this design do slowly?**
Every commit writes each page twice and syncs twice. Real databases let the log grow over many commits and update the main file occasionally, which is called a checkpoint.

**What can it not protect against?**
A disk that claims to have synced when it has not, or damage to a page long after it was written. The checksum detects the second case but cannot repair it.

## Break it on purpose

1. In `commit`, move `self.log.write(...)` after `apply(...)`. Which test fails, and what does its message mean?
2. In `Log::read`, ignore the final checksum and always return the pages. Which tests fail?
3. In `commit`, remove `self.log.sync()`. The [crash tester](04-crash-tester.md) notices, because its pretend disk can lose writes that were not synced.
