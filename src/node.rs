//! A node of the B+ tree. One node fills one page.
//!
//! Every node is a sorted list of `(key, number)` entries:
//! - in a **leaf**, the number is the value stored under that key;
//! - in an **inner** node, the number is a child page, and the key is the
//!   lowest key that child may hold.
//!
//! ```text
//! payload byte 0       2      3        8          24         40
//!              | count | kind | unused | entry 0  | entry 1  | ...
//!
//! entry: key (8 bytes), then number (8 bytes)
//! ```

use crate::page::{PAYLOAD_SIZE, Page};

const HEADER_SIZE: usize = 8;
const ENTRY_SIZE: usize = 16;

/// How many entries fit in one node.
pub const CAPACITY: usize = (PAYLOAD_SIZE - HEADER_SIZE) / ENTRY_SIZE;

/// The node has no room for a new key. It has to be split first.
#[derive(Debug, PartialEq, Eq)]
pub struct Full;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Leaf = 1,
    Inner = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    kind: Kind,
    page: Page,
}

impl Node {
    pub fn new(kind: Kind) -> Self {
        let mut page = Page::default();
        page.payload_mut()[2] = kind as u8;
        Self { kind, page }
    }

    /// Returns `None` if the page does not hold a valid node.
    pub fn from_page(page: Page) -> Option<Self> {
        let kind = match page.payload()[2] {
            1 => Kind::Leaf,
            2 => Kind::Inner,
            _ => return None,
        };
        let node = Self { kind, page };
        let childless = kind == Kind::Inner && node.is_empty();
        (node.len() <= CAPACITY && !childless).then_some(node)
    }

    pub fn page(&self) -> &Page {
        &self.page
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        let bytes = self.page.payload();
        usize::from(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The entry at `position`. Panics if there is no such entry.
    pub fn entry(&self, position: usize) -> (u64, u64) {
        assert!(position < self.len(), "no entry at position {position}");
        let start = HEADER_SIZE + position * ENTRY_SIZE;
        (self.number_at(start), self.number_at(start + 8))
    }

    pub fn entries(&self) -> impl Iterator<Item = (u64, u64)> {
        (0..self.len()).map(|position| self.entry(position))
    }

    /// Looks for `key` with binary search.
    ///
    /// `Ok(i)`: the key is at position `i`.
    /// `Err(i)`: the key is missing, and `i` is where it would belong.
    pub fn search(&self, key: u64) -> Result<usize, usize> {
        // The answer is always within low..=high.
        let (mut low, mut high) = (0, self.len());
        while low < high {
            let middle = low + (high - low) / 2;
            let found = self.entry(middle).0;
            if found == key {
                return Ok(middle);
            } else if found < key {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        Err(low)
    }

    /// In a leaf: the value stored under `key`.
    pub fn get(&self, key: u64) -> Option<u64> {
        let position = self.search(key).ok()?;
        Some(self.entry(position).1)
    }

    /// In an inner node: the child page to follow for `key`, which is the last
    /// child whose lowest key is not above `key`.
    pub fn child_for(&self, key: u64) -> u64 {
        let position = match self.search(key) {
            Ok(position) => position,
            Err(position) => position.saturating_sub(1),
        };
        self.entry(position).1
    }

    /// Stores `number` under `key`, keeping the entries sorted.
    ///
    /// Replacing an existing key always works, even in a full node. Adding a
    /// new key to a full node returns `Err(Full)` and changes nothing.
    pub fn insert(&mut self, key: u64, number: u64) -> Result<(), Full> {
        let position = match self.search(key) {
            Ok(position) => {
                self.set_entry(position, key, number);
                return Ok(());
            }
            Err(position) => position,
        };
        let old_len = self.len();
        if old_len == CAPACITY {
            return Err(Full);
        }
        self.set_len(old_len + 1);
        // Start from the end, so no entry is overwritten before it has moved.
        for from in (position..old_len).rev() {
            let (key, number) = self.entry(from);
            self.set_entry(from + 1, key, number);
        }
        self.set_entry(position, key, number);
        Ok(())
    }

    /// Moves the upper half of the entries into a new node of the same kind.
    ///
    /// With `n` entries, this node keeps the first `n / 2`.
    pub fn split(&mut self) -> Node {
        let len = self.len();
        let kept = len / 2;
        let mut upper = Node::new(self.kind);
        upper.set_len(len - kept);
        for from in kept..len {
            let (key, number) = self.entry(from);
            upper.set_entry(from - kept, key, number);
        }
        self.set_len(kept);
        upper
    }

    /// Changes the number of entries. Does not touch the entries themselves.
    fn set_len(&mut self, len: usize) {
        assert!(len <= CAPACITY, "{len} entries do not fit");
        self.page.payload_mut()[..2].copy_from_slice(&(len as u16).to_le_bytes());
    }

    fn set_entry(&mut self, position: usize, key: u64, number: u64) {
        assert!(position < self.len(), "no entry at position {position}");
        let start = HEADER_SIZE + position * ENTRY_SIZE;
        let bytes = self.page.payload_mut();
        bytes[start..start + 8].copy_from_slice(&key.to_le_bytes());
        bytes[start + 8..start + 16].copy_from_slice(&number.to_le_bytes());
    }

    fn number_at(&self, start: usize) -> u64 {
        let mut number = [0; 8];
        number.copy_from_slice(&self.page.payload()[start..start + 8]);
        u64::from_le_bytes(number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a node without using `insert`. Each number is its key times 10.
    fn node_with(kind: Kind, keys: &[u64]) -> Node {
        let mut node = Node::new(kind);
        node.set_len(keys.len());
        for (position, &key) in keys.iter().enumerate() {
            node.set_entry(position, key, key * 10);
        }
        node
    }

    fn leaf_with(keys: &[u64]) -> Node {
        node_with(Kind::Leaf, keys)
    }

    fn entries(node: &Node) -> Vec<(u64, u64)> {
        node.entries().collect()
    }

    #[test]
    fn search_finds_every_key() {
        let leaf = leaf_with(&[10, 20, 30, 40]);
        for (position, key) in [10, 20, 30, 40].into_iter().enumerate() {
            assert_eq!(leaf.search(key), Ok(position), "key {key}");
        }
    }

    #[test]
    fn search_says_where_a_missing_key_belongs() {
        let leaf = leaf_with(&[10, 20, 30]);
        for (key, position) in [(5, 0), (15, 1), (25, 2), (35, 3)] {
            assert_eq!(leaf.search(key), Err(position), "key {key}");
        }
        assert_eq!(leaf_with(&[]).search(1), Err(0), "empty leaf");
    }

    #[test]
    fn get_returns_the_value_or_none() {
        let leaf = leaf_with(&[10, 20]);
        assert_eq!(leaf.get(20), Some(200));
        assert_eq!(leaf.get(15), None);
    }

    #[test]
    fn child_for_picks_the_child_that_covers_the_key() {
        let inner = node_with(Kind::Inner, &[0, 20, 30]);
        for (key, child) in [(0, 0), (19, 0), (20, 200), (29, 200), (u64::MAX, 300)] {
            assert_eq!(inner.child_for(key), child, "key {key}");
        }
    }

    #[test]
    fn insert_keeps_entries_sorted() {
        let mut leaf = Node::new(Kind::Leaf);
        for key in [30, 10, 40, 20] {
            assert_eq!(leaf.insert(key, key * 10), Ok(()));
        }
        assert_eq!(leaf, leaf_with(&[10, 20, 30, 40]));
    }

    #[test]
    fn insert_replaces_an_existing_value() {
        let mut leaf = leaf_with(&[10, 20]);
        assert_eq!(leaf.insert(10, 7), Ok(()));
        assert_eq!(entries(&leaf), [(10, 7), (20, 200)]);
    }

    #[test]
    fn insert_handles_a_full_node() {
        let keys: Vec<u64> = (1..=CAPACITY as u64).collect();
        let mut leaf = leaf_with(&keys);
        let before = leaf.clone();

        assert_eq!(leaf.insert(0, 0), Err(Full));
        assert_eq!(leaf, before, "a failed insert must change nothing");

        assert_eq!(leaf.insert(1, 99), Ok(()), "replacing needs no room");
        assert_eq!(leaf.entry(0), (1, 99));
    }

    #[test]
    fn split_moves_the_upper_half() {
        let mut lower = node_with(Kind::Inner, &[1, 2, 3, 4, 5]);
        let upper = lower.split();
        assert_eq!(entries(&lower), [(1, 10), (2, 20)]);
        assert_eq!(entries(&upper), [(3, 30), (4, 40), (5, 50)]);
        assert_eq!(upper.kind(), Kind::Inner);
    }

    #[test]
    fn pages_that_are_not_nodes_are_refused() {
        assert_eq!(Node::from_page(Page::default()), None, "blank page");

        let empty_inner = Node::new(Kind::Inner).page().clone();
        assert_eq!(Node::from_page(empty_inner), None, "inner without children");

        let mut too_long = Node::new(Kind::Leaf).page().clone();
        too_long.payload_mut()[..2].fill(0xFF);
        assert_eq!(Node::from_page(too_long), None, "impossible length");
    }
}
