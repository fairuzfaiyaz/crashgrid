//! A B+ tree: finds one key among many by reading one page per level.
//!
//! The root always lives on page 1. When it splits, both halves move to new
//! pages and page 1 becomes their parent, so nothing has to record where the
//! root is.
//!
//! A split changes several pages. They all belong to the same commit, so a
//! crash can never leave the tree half split.

use crate::disk::Disk;
use crate::node::{Kind, Node};
use crate::pager::{Error, PageId, Pager, Result};
use crate::rules::Rules;

const ROOT: PageId = 1;

pub struct Tree<D: Disk> {
    pager: Pager<D>,
}

impl<D: Disk> Tree<D> {
    /// Opens the tree on `disk`, creating an empty one on an empty disk.
    /// `log` keeps each commit safe while it is being written.
    pub fn open(disk: D, log: D) -> Result<Self> {
        Self::open_with_rules(disk, log, Rules::default())
    }

    /// Like [`Tree::open`], but can switch safety rules off for crash tests.
    pub fn open_with_rules(disk: D, log: D, rules: Rules) -> Result<Self> {
        let mut pager = Pager::open_with_rules(disk, log, rules)?;
        if pager.page_ids().is_empty() {
            pager.append(Node::new(Kind::Leaf).page());
        }
        Ok(Self { pager })
    }

    pub fn get(&mut self, key: u64) -> Result<Option<u64>> {
        let mut node = self.load(ROOT)?;
        while node.kind() == Kind::Inner {
            node = self.load(node.child_for(key))?;
        }
        Ok(node.get(key))
    }

    /// Stores `value` under `key`, replacing any earlier value.
    /// The change is lost unless [`Tree::commit`] is called.
    pub fn put(&mut self, key: u64, value: u64) -> Result<()> {
        if let Some((upper_key, upper_id)) = self.put_below(ROOT, key, value)? {
            // The root was split, so the tree grows by one level.
            let lower = self.load(ROOT)?;
            let lower_id = self.pager.append(lower.page());
            let mut root = Node::new(Kind::Inner);
            // The first child covers everything from the smallest possible key.
            for (key, child) in [(u64::MIN, lower_id), (upper_key, upper_id)] {
                root.insert(key, child).expect("a new node has room");
            }
            self.pager.write(ROOT, root.page())?;
        }
        Ok(())
    }

    /// Calls `visit` with every key and value, in key order.
    pub fn scan(&mut self, mut visit: impl FnMut(u64, u64)) -> Result<()> {
        self.walk(|_, _, node| {
            if node.kind() == Kind::Leaf {
                node.entries().for_each(|(key, value)| visit(key, value));
            }
        })
    }

    /// Calls `visit` with the page number, level and contents of every node.
    /// The root is on level 0. Parents come before their children.
    pub fn walk(&mut self, mut visit: impl FnMut(PageId, usize, &Node)) -> Result<()> {
        let mut unvisited = self.pager.page_ids().count();
        // Pages still to visit. The next one is at the end.
        let mut waiting = vec![(ROOT, 0)];
        while let Some((id, level)) = waiting.pop() {
            // Load first: a missing page is a clearer error than a loop.
            let node = self.load(id)?;
            unvisited = unvisited.checked_sub(1).ok_or(Error::Loop)?;
            visit(id, level, &node);
            if node.kind() == Kind::Inner {
                let first = waiting.len();
                waiting.extend(node.entries().map(|(_, child)| (child, level + 1)));
                waiting[first..].reverse();
            }
        }
        Ok(())
    }

    /// Numbers of the pages changed since the last commit.
    pub fn changed_ids(&self) -> impl Iterator<Item = PageId> {
        self.pager.changed_ids()
    }

    /// Number of levels. A tree that is a single leaf has height 1.
    pub fn height(&mut self) -> Result<usize> {
        let mut height = 1;
        let mut node = self.load(ROOT)?;
        while node.kind() == Kind::Inner {
            node = self.load(node.entry(0).1)?;
            height += 1;
        }
        Ok(height)
    }

    /// Makes every `put` since the last commit durable: all of them, or none if
    /// a crash comes first.
    pub fn commit(&mut self) -> Result<()> {
        self.pager.commit()
    }

    /// Gives back the disk and the log. Uncommitted changes are lost.
    pub fn into_disks(self) -> (D, D) {
        self.pager.into_disks()
    }

    /// Inserts into the part of the tree under page `id`.
    ///
    /// If that page had to be split, returns the lowest key and the page number
    /// of the new upper half, which the caller must add to the parent.
    fn put_below(&mut self, id: PageId, key: u64, value: u64) -> Result<Option<(u64, PageId)>> {
        let mut node = self.load(id)?;
        // What goes into this node: the entry itself, or a child's new half.
        let (key, number) = match node.kind() {
            Kind::Leaf => (key, value),
            Kind::Inner => match self.put_below(node.child_for(key), key, value)? {
                Some(new_child) => new_child,
                None => return Ok(None),
            },
        };
        if node.insert(key, number).is_ok() {
            self.pager.write(id, node.page())?;
            return Ok(None);
        }

        let mut upper = node.split();
        let upper_key = upper.entry(0).0;
        let half = if key < upper_key {
            &mut node
        } else {
            &mut upper
        };
        half.insert(key, number).expect("a split node has room");
        let upper_id = self.pager.append(upper.page());
        self.pager.write(id, node.page())?;
        Ok(Some((upper_key, upper_id)))
    }

    fn load(&mut self, id: PageId) -> Result<Node> {
        Node::from_page(self.pager.read(id)?).ok_or(Error::NotANode(id))
    }
}
