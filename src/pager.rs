//! Numbered pages with all-or-nothing commits.
//!
//! Changes stay in memory until [`Pager::commit`], which works in this order:
//!
//! 1. Write every changed page to the log, and sync the log.
//! 2. Write the same pages to the database file, and sync that.
//! 3. Empty the log.
//!
//! A crash during 1 leaves the database file untouched. A crash during 2 or 3
//! leaves a complete log, and [`Pager::open`] repeats step 2 from it.
//!
//! Page 0 identifies the file. Data pages start at 1. The page count comes from
//! the file size, so there is no counter to keep in step with the data.

use std::collections::BTreeMap;
use std::{fmt, io};

use crate::disk::Disk;
use crate::log::Log;
use crate::page::{PAGE_SIZE, Page};
use crate::rules::Rules;

const MAGIC: &[u8; 8] = b"CRSHGRID";
const VERSION: u32 = 2;
const HEADER: PageId = 0;

pub type PageId = u64;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// The file exists but was not made by this program.
    NotADatabase,
    UnsupportedVersion(u32),
    /// The log holds a commit for a database that is no longer there.
    StrayLog,
    /// The checksum is wrong: the page was half-written or damaged.
    CorruptPage(PageId),
    /// Page 0 is reserved, and pages past the end do not exist.
    NoSuchPage(PageId),
    /// The page is intact but does not hold a tree node.
    NotANode(PageId),
    /// Following the tree leads back to pages already seen.
    Loop,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "disk error: {error}"),
            Self::NotADatabase => write!(f, "this file is not a crashgrid database"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported file version {v}"),
            Self::StrayLog => write!(
                f,
                "the database is empty, but its log holds changes to an older one"
            ),
            Self::CorruptPage(id) => write!(f, "page {id} is corrupt"),
            Self::NoSuchPage(id) => write!(f, "page {id} does not exist"),
            Self::NotANode(id) => write!(f, "page {id} is not a tree node"),
            Self::Loop => write!(f, "the tree loops back on itself"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct Pager<D: Disk> {
    disk: D,
    log: Log<D>,
    /// Pages changed since the last commit. They exist only in memory.
    changed: BTreeMap<PageId, Page>,
    /// Includes the header and pages that are not committed yet.
    page_count: u64,
    rules: Rules,
}

impl<D: Disk> Pager<D> {
    /// Opens the database on `disk`, first finishing any commit left in `log`.
    /// An empty disk becomes a new database at the first commit.
    pub fn open(disk: D, log: D) -> Result<Self> {
        Self::open_with_rules(disk, log, Rules::default())
    }

    /// Like [`Pager::open`], but can switch safety rules off for crash tests.
    pub fn open_with_rules(disk: D, log: D, rules: Rules) -> Result<Self> {
        let mut pager = Self {
            disk,
            log: Log::new(log),
            changed: BTreeMap::new(),
            page_count: 0,
            rules,
        };
        pager.recover()?;
        match pager.disk.size()? {
            0 => {
                pager.changed.insert(HEADER, new_header());
                pager.page_count = 1;
            }
            size if size < PAGE_SIZE as u64 => return Err(Error::NotADatabase),
            size => {
                pager.check_header()?;
                // An unfinished page at the end does not count.
                pager.page_count = size / PAGE_SIZE as u64;
            }
        }
        Ok(pager)
    }

    /// Adds `page` at the end and returns its number.
    pub fn append(&mut self, page: &Page) -> PageId {
        let id = self.page_count;
        self.changed.insert(id, page.clone());
        self.page_count += 1;
        id
    }

    pub fn read(&mut self, id: PageId) -> Result<Page> {
        self.check_id(id)?;
        if let Some(page) = self.changed.get(&id) {
            return Ok(page.clone());
        }
        Page::from_bytes(&self.read_raw(id)?).ok_or(Error::CorruptPage(id))
    }

    /// Replaces an existing page.
    pub fn write(&mut self, id: PageId, page: &Page) -> Result<()> {
        self.check_id(id)?;
        self.changed.insert(id, page.clone());
        Ok(())
    }

    /// Makes all changes since the last commit durable, together.
    ///
    /// After an error, the commit may or may not have happened. Reopening the
    /// database settles it, and never leaves only part of the changes.
    pub fn commit(&mut self) -> Result<()> {
        if self.changed.is_empty() {
            return Ok(());
        }
        if self.rules.write_log {
            self.log.write(&self.changed)?;
            if self.rules.sync_log {
                self.log.sync()?;
            }
        }
        apply(&self.changed, &mut self.disk, self.rules)?;
        self.log.clear()?;
        self.changed.clear();
        Ok(())
    }

    /// Numbers of all data pages, in order.
    pub fn page_ids(&self) -> std::ops::Range<PageId> {
        1..self.page_count
    }

    /// Numbers of the pages changed since the last commit.
    pub fn changed_ids(&self) -> impl Iterator<Item = PageId> {
        self.changed.keys().copied()
    }

    /// Gives back the disk and the log. Uncommitted changes are lost.
    pub fn into_disks(self) -> (D, D) {
        (self.disk, self.log.into_disk())
    }

    fn recover(&mut self) -> Result<()> {
        if let Some(pages) = self.log.read(self.rules.check_log)? {
            // The commit that creates a database always includes its header.
            if self.disk.size()? == 0 && !pages.contains_key(&HEADER) {
                return Err(Error::StrayLog);
            }
            apply(&pages, &mut self.disk, self.rules)?;
        }
        Ok(self.log.clear()?)
    }

    fn check_id(&self, id: PageId) -> Result<()> {
        if self.page_ids().contains(&id) {
            Ok(())
        } else {
            Err(Error::NoSuchPage(id))
        }
    }

    fn read_raw(&mut self, id: PageId) -> Result<[u8; PAGE_SIZE]> {
        let mut bytes = [0; PAGE_SIZE];
        self.disk.read_at(id * PAGE_SIZE as u64, &mut bytes)?;
        Ok(bytes)
    }

    fn check_header(&mut self) -> Result<()> {
        let bytes = self.read_raw(HEADER)?;
        // Look for the magic before the checksum, so that some other file is
        // reported as "not a database" and not as damage to one of ours.
        if &bytes[4..12] != MAGIC {
            return Err(Error::NotADatabase);
        }
        let header = Page::from_bytes(&bytes).ok_or(Error::CorruptPage(HEADER))?;
        let mut version = [0; 4];
        version.copy_from_slice(&header.payload()[8..12]);
        match u32::from_le_bytes(version) {
            VERSION => Ok(()),
            other => Err(Error::UnsupportedVersion(other)),
        }
    }
}

fn new_header() -> Page {
    let mut header = Page::default();
    header.payload_mut()[..8].copy_from_slice(MAGIC);
    header.payload_mut()[8..12].copy_from_slice(&VERSION.to_le_bytes());
    header
}

/// Writes `pages` to their places and syncs. Doing it twice changes nothing,
/// so a crash in the middle is repaired by starting again.
fn apply(pages: &BTreeMap<PageId, Page>, disk: &mut impl Disk, rules: Rules) -> io::Result<()> {
    for (id, page) in pages {
        disk.write_at(id.saturating_mul(PAGE_SIZE as u64), &page.to_bytes())?;
    }
    if rules.sync_database {
        disk.sync()?;
    }
    Ok(())
}
