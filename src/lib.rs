//! A small database built to be crashed at every possible moment.
//!
//! The database, bottom to top:
//! - [`disk`]: raw bytes. The only code that touches real storage.
//! - [`page`]: a 4 KB block with a checksum.
//! - [`log`]: a safe copy of each commit, written before the real thing.
//! - [`pager`]: numbered pages with all-or-nothing commits.
//! - [`node`]: sorted entries in one page.
//! - [`tree`]: a B+ tree made of nodes.
//!
//! Around the database:
//! - [`sim`]: a pretend computer whose power can fail.
//! - [`script`]: commands to run against the database, as text.
//! - [`crash`]: tests a script at every moment the power could fail.
//! - [`rules`]: safety rules that can be switched off to see what breaks.
//! - [`window`]: shows all of this in a browser.

pub mod checksum;
pub mod crash;
pub mod disk;
pub mod log;
pub mod node;
pub mod page;
pub mod pager;
pub mod rules;
pub mod script;
pub mod sim;
pub mod tree;
pub mod window;
