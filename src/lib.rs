//! A small database built to be crashed at every possible moment.
//!
//! Layers so far, bottom to top:
//! - [`disk`]: raw bytes. The only code that touches real storage.
//! - [`page`]: a 4 KB block with a checksum.
//! - [`pager`]: numbered pages on top of a disk.
//! - [`node`]: sorted entries in one page.
//! - [`tree`]: a B+ tree made of nodes.

pub mod disk;
pub mod node;
pub mod page;
pub mod pager;
pub mod tree;
