//! A leaf: the bottom level of the B+ tree, where the data lives.
//!
//! One leaf fills one page. Entries are kept sorted by key.
//!
//! ```text
//! payload byte 0       2        8          24         40
//!              | count | unused | entry 0  | entry 1  | ...
//!
//! entry: key (8 bytes), then value (8 bytes)
//! ```

use crate::page::{PAYLOAD_SIZE, Page};

const HEADER_SIZE: usize = 8;
const ENTRY_SIZE: usize = 16;

/// How many entries fit in one leaf.
pub const CAPACITY: usize = (PAYLOAD_SIZE - HEADER_SIZE) / ENTRY_SIZE;

/// The leaf has no room for a new key. It has to be split first.
#[derive(Debug, PartialEq, Eq)]
pub struct Full;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leaf {
    page: Page,
}

// ---- Your part ----
impl Leaf {
    /// Exercise 1. Looks for `key` with binary search.
    ///
    /// `Ok(i)`: the key is at position `i`.
    /// `Err(i)`: the key is missing, and `i` is where it would belong.
    pub fn search(&self, key: u64) -> Result<usize, usize> {
        todo!("exercise 1: search for {key}")
    }

    /// Exercise 2. Returns the value stored under `key`.
    pub fn get(&self, key: u64) -> Option<u64> {
        todo!("exercise 2: get {key}")
    }

    /// Exercise 3. Stores `value` under `key`, keeping the entries sorted.
    ///
    /// Replacing the value of an existing key always works, even in a full
    /// leaf. Adding a new key to a full leaf returns `Err(Full)` and changes
    /// nothing.
    pub fn insert(&mut self, key: u64, value: u64) -> Result<(), Full> {
        todo!("exercise 3: insert {key} = {value}")
    }

    /// Exercise 4. Moves the upper half of the entries into a new leaf.
    ///
    /// With `n` entries, this leaf keeps the first `n / 2`.
    pub fn split(&mut self) -> Leaf {
        todo!("exercise 4: split {} entries", self.len())
    }
}

// ---- Helpers, already done ----
impl Leaf {
    /// Number of entries in the leaf.
    pub fn len(&self) -> usize {
        let bytes = self.page.payload();
        usize::from(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The key and value at `position`. Panics if there is no such entry.
    pub fn entry(&self, position: usize) -> (u64, u64) {
        assert!(position < self.len(), "no entry at position {position}");
        let start = HEADER_SIZE + position * ENTRY_SIZE;
        (self.number_at(start), self.number_at(start + 8))
    }

    /// Changes the number of entries. Does not touch the entries themselves.
    #[allow(dead_code, reason = "used by exercises 3 and 4")]
    fn set_len(&mut self, len: usize) {
        assert!(len <= CAPACITY, "{len} entries do not fit");
        self.page.payload_mut()[..2].copy_from_slice(&(len as u16).to_le_bytes());
    }

    /// Overwrites the entry at `position`, which must be below `len()`.
    #[allow(dead_code, reason = "used by exercises 3 and 4")]
    fn set_entry(&mut self, position: usize, key: u64, value: u64) {
        assert!(position < self.len(), "no entry at position {position}");
        let start = HEADER_SIZE + position * ENTRY_SIZE;
        let bytes = self.page.payload_mut();
        bytes[start..start + 8].copy_from_slice(&key.to_le_bytes());
        bytes[start + 8..start + 16].copy_from_slice(&value.to_le_bytes());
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

    /// Builds a leaf without using `insert`, so exercises 1 and 2 can be
    /// tested before exercise 3 is written. Each value is its key times 10.
    fn leaf_with(keys: &[u64]) -> Leaf {
        let mut leaf = Leaf::default();
        leaf.set_len(keys.len());
        for (position, &key) in keys.iter().enumerate() {
            leaf.set_entry(position, key, key * 10);
        }
        leaf
    }

    fn entries(leaf: &Leaf) -> Vec<(u64, u64)> {
        (0..leaf.len())
            .map(|position| leaf.entry(position))
            .collect()
    }

    #[test]
    fn ex1_search_finds_every_key() {
        let leaf = leaf_with(&[10, 20, 30, 40]);
        for (position, key) in [10, 20, 30, 40].into_iter().enumerate() {
            assert_eq!(leaf.search(key), Ok(position), "key {key}");
        }
    }

    #[test]
    fn ex1_search_says_where_a_missing_key_belongs() {
        let leaf = leaf_with(&[10, 20, 30]);
        for (key, position) in [(5, 0), (15, 1), (25, 2), (35, 3)] {
            assert_eq!(leaf.search(key), Err(position), "key {key}");
        }
        assert_eq!(Leaf::default().search(1), Err(0), "empty leaf");
    }

    #[test]
    fn ex2_get_returns_the_value_or_none() {
        let leaf = leaf_with(&[10, 20]);
        assert_eq!(leaf.get(20), Some(200));
        assert_eq!(leaf.get(15), None);
    }

    #[test]
    fn ex3_insert_keeps_entries_sorted() {
        let mut leaf = Leaf::default();
        for key in [30, 10, 40, 20] {
            assert_eq!(leaf.insert(key, key * 10), Ok(()));
        }
        assert_eq!(leaf, leaf_with(&[10, 20, 30, 40]));
    }

    #[test]
    fn ex3_insert_replaces_an_existing_value() {
        let mut leaf = leaf_with(&[10, 20]);
        assert_eq!(leaf.insert(10, 7), Ok(()));
        assert_eq!(entries(&leaf), [(10, 7), (20, 200)]);
    }

    #[test]
    fn ex3_insert_handles_a_full_leaf() {
        let keys: Vec<u64> = (1..=CAPACITY as u64).collect();
        let mut leaf = leaf_with(&keys);
        let before = leaf.clone();

        assert_eq!(leaf.insert(0, 0), Err(Full));
        assert_eq!(leaf, before, "a failed insert must change nothing");

        assert_eq!(leaf.insert(1, 99), Ok(()), "replacing needs no room");
        assert_eq!(leaf.entry(0), (1, 99));
    }

    #[test]
    fn ex4_split_moves_the_upper_half() {
        let mut left = leaf_with(&[1, 2, 3, 4, 5]);
        let right = left.split();
        assert_eq!(entries(&left), [(1, 10), (2, 20)]);
        assert_eq!(entries(&right), [(3, 30), (4, 40), (5, 50)]);
    }
}
