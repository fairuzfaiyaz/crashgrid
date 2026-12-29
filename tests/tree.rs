use std::collections::BTreeMap;

use crashgrid::disk::MemDisk;
use crashgrid::node::CAPACITY;
use crashgrid::page::{PAGE_SIZE, Page};
use crashgrid::pager::{Error, Pager};
use crashgrid::tree::Tree;

fn new_tree() -> Tree<MemDisk> {
    Tree::open(MemDisk::default(), MemDisk::default()).unwrap()
}

fn all_entries(tree: &mut Tree<MemDisk>) -> Vec<(u64, u64)> {
    let mut entries = Vec::new();
    tree.scan(|key, value| entries.push((key, value))).unwrap();
    entries
}

/// Random-looking numbers that are the same on every run (SplitMix64).
fn random_numbers() -> impl Iterator<Item = u64> {
    let mut state = 0_u64;
    std::iter::repeat_with(move || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    })
}

#[test]
fn an_empty_tree_has_no_keys() {
    let mut tree = new_tree();
    assert_eq!(tree.get(1).unwrap(), None);
    assert_eq!(all_entries(&mut tree), []);
    assert_eq!(tree.height().unwrap(), 1);
}

#[test]
fn a_hundred_thousand_random_keys_all_come_back_after_reopening() {
    let mut tree = new_tree();
    let mut expected = BTreeMap::new();
    for key in random_numbers().take(100_000) {
        tree.put(key, !key).unwrap();
        expected.insert(key, !key);
    }

    tree.commit().unwrap();
    let (disk, log) = tree.into_disks();
    let mut tree = Tree::open(disk, log).unwrap();
    for (&key, &value) in &expected {
        assert_eq!(tree.get(key).unwrap(), Some(value), "key {key}");
        let next = key.wrapping_add(1);
        assert_eq!(tree.get(next).unwrap(), expected.get(&next).copied());
    }
    assert!(all_entries(&mut tree).into_iter().eq(expected));
    assert_eq!(tree.height().unwrap(), 3);
}

#[test]
fn keys_in_rising_or_falling_order_work() {
    // Enough keys for inner nodes to split as well.
    let count = 40_000;
    let expected: Vec<(u64, u64)> = (0..count).map(|key| (key, key)).collect();

    let mut rising = new_tree();
    (0..count).for_each(|key| rising.put(key, key).unwrap());
    assert_eq!(all_entries(&mut rising), expected);

    let mut falling = new_tree();
    (0..count)
        .rev()
        .for_each(|key| falling.put(key, key).unwrap());
    assert_eq!(all_entries(&mut falling), expected);

    assert_eq!(rising.height().unwrap(), 3);
}

#[test]
fn putting_a_key_again_replaces_its_value() {
    let mut tree = new_tree();
    for round in 0..3 {
        // Few different keys, so most of these replace something.
        for key in random_numbers().take(5_000).map(|number| number % 1_000) {
            tree.put(key, key + round).unwrap();
        }
    }
    for (key, value) in all_entries(&mut tree) {
        assert_eq!(value, key + 2);
    }
}

#[test]
fn the_smallest_and_largest_keys_work() {
    let mut tree = new_tree();
    for key in 1..=2 * CAPACITY as u64 {
        tree.put(key, key).unwrap();
    }
    assert_eq!(tree.height().unwrap(), 2);
    tree.put(u64::MIN, 1).unwrap();
    tree.put(u64::MAX, 2).unwrap();
    assert_eq!(tree.get(u64::MIN).unwrap(), Some(1));
    assert_eq!(tree.get(u64::MAX).unwrap(), Some(2));
}

#[test]
fn damage_is_reported_instead_of_wrong_answers() {
    let mut tree = new_tree();
    tree.put(1, 10).unwrap();
    tree.commit().unwrap();
    let (mut disk, log) = tree.into_disks();
    disk.bytes[PAGE_SIZE + 100] ^= 1;
    let mut tree = Tree::open(disk, log).unwrap();
    assert!(matches!(tree.get(1), Err(Error::CorruptPage(1))));

    let mut pager = Pager::open(MemDisk::default(), MemDisk::default()).unwrap();
    pager.append(&Page::default());
    pager.commit().unwrap();
    let (disk, log) = pager.into_disks();
    let mut tree = Tree::open(disk, log).unwrap();
    assert!(matches!(tree.get(1), Err(Error::NotANode(1))));
}
