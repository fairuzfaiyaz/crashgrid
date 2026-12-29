# Step 2, part 1: a leaf

A B+ tree finds one key among thousands by reading only a few pages. Its bottom level is made of **leaves**: pages that hold sorted keys and their values. This part builds one leaf. The next part connects many of them into a tree.

Everything to write is in `src/leaf.rs`, under "Your part". Replace one `todo!` at a time.

| Exercise | Function | Test it with |
|---|---|---|
| 1 | `search` | `cargo test ex1` |
| 2 | `get` | `cargo test ex2` |
| 3 | `insert` | `cargo test ex3` |
| 4 | `split` | `cargo test ex4` |

## Hints

**1. `search`:** keep two positions, `low` and `high`, and halve the space between them until they meet. Use `self.entry(i).0` to read a key. The standard library's `binary_search` returns the same kind of `Result`, so its documentation shows the idea.

**2. `get`:** call `search` and handle its two outcomes with `match`.

**3. `insert`:** `search` tells you which case you are in. For a new key, make room by moving later entries one place to the right. Which end do you have to start from so that nothing is overwritten? Call `set_len` before writing to the new last position.

**4. `split`:** copy the upper entries into a `Leaf::default()`, then shorten this one.

## Questions worth being able to answer

- Why binary search and not a simple loop over 255 entries?
- Why does `search` return a position even when the key is missing?
- Why split in the middle? What happens to the leaves if keys always arrive in increasing order?
