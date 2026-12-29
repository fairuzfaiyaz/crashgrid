# Step 2: the B+ tree

Read the code in this order: `node.rs`, then `tree.rs`.

## The idea

One page holds up to 255 sorted entries. With more keys than that, several pages are needed, and something has to say which page holds which keys. That is the job of the inner nodes.

```text
                 inner: [0 -> page 3 | 40 -> page 2]
                         /                  \
      leaf, page 3: keys 0 to 39     leaf, page 2: keys 40 and up
```

To find key 57, start at the root. The last entry that is not above 57 is `40 -> page 2`, so read page 2 and search there. Each level costs one page read, and each level multiplies the capacity by up to 255. The test with 100,000 random keys needs only 3 levels.

## Following one `put`

1. Walk down to the leaf that covers the key.
2. If the leaf has room, insert the entry and stop.
3. If it is full, split it: the upper half moves to a new page.
4. Tell the parent about the new page. That is an insert into the parent, so the parent may be full and split too.
5. If the root splits, both halves move to other pages and page 1 becomes their parent. This is the only way the tree gets taller, so every leaf is always at the same depth.

## Questions worth being able to answer

**Why can leaves and inner nodes share the same code?**
Both are sorted lists of `(key, number)`. Only the meaning of the number differs: a value, or a child page.

**Why does `search` return a position when the key is missing?**
`insert` needs it to know where to put the key, and `child_for` needs it to know which child covers the key.

**Why does `insert` move entries starting from the end?**
Starting from the front would overwrite the next entry before it had been moved.

**Why does the root stay on page 1?**
Otherwise the file would have to record where the root is, which is one more write to get right during a crash.

**What happens when keys arrive in rising order?**
Every split leaves behind a half-full leaf that never receives another key, so the file is about twice as big as it needs to be. Real databases treat this case specially.

**What goes wrong if the program dies in the middle of a split?**
A split writes the new page, the old page and the parent. If only the first two are written, the parent does not know about the new page, and its keys cannot be found. Step 3 fixes this.

**What is missing compared with a real B+ tree?**
Deleting keys, text keys and values, and links between neighbouring leaves for faster scans.

## Break it on purpose

1. In `split`, change `len / 2` to `len / 4`. Do the tests still pass? What gets worse?
2. In `put_below`, swap the last two writes, `append` and `write`. The tests still pass. Which crash is now worse?
3. Add a `crashgrid height <file>` command. How many keys does `fill` need to reach height 3?
