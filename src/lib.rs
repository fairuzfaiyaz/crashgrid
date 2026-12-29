//! A small database built to be crashed at every possible moment.
//!
//! Layers so far, bottom to top:
//! - [`disk`]: raw bytes. The only code that touches real storage.
//! - [`page`]: a 4 KB block with a checksum.
//! - [`log`]: a safe copy of each commit, written before the real thing.
//! - [`pager`]: numbered pages with all-or-nothing commits.
//! - [`node`]: sorted entries in one page.
//! - [`tree`]: a B+ tree made of nodes.

pub mod checksum;
pub mod disk;
pub mod log;
pub mod node;
pub mod page;
pub mod pager;
pub mod tree;
