//! Numbered pages on top of a [`Disk`].
//!
//! Page 0 identifies the file and is written once. Data pages start at 1.
//! The page count comes from the disk size, so there is no counter to keep in
//! step with the data. An unfinished page at the end is ignored and reused.

use std::{fmt, io};

use crate::disk::Disk;
use crate::page::{PAGE_SIZE, Page};

const MAGIC: &[u8; 8] = b"CRSHGRID";
const VERSION: u32 = 2;

pub type PageId = u64;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// The file exists but was not made by this program.
    NotADatabase,
    UnsupportedVersion(u32),
    /// The checksum is wrong: the page was half-written or damaged.
    CorruptPage(PageId),
    /// Page 0 is reserved, and pages past the end do not exist.
    NoSuchPage(PageId),
    /// The page is intact but does not hold a tree node.
    NotANode(PageId),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "disk error: {error}"),
            Self::NotADatabase => write!(f, "this file is not a crashgrid database"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported file version {v}"),
            Self::CorruptPage(id) => write!(f, "page {id} is corrupt"),
            Self::NoSuchPage(id) => write!(f, "page {id} does not exist"),
            Self::NotANode(id) => write!(f, "page {id} is not a tree node"),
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
}

impl<D: Disk> Pager<D> {
    /// Opens the database on `disk`, setting it up first if the disk is empty.
    pub fn open(disk: D) -> Result<Self> {
        let mut pager = Self { disk };
        match pager.disk.size()? {
            0 => pager.write_header()?,
            size if size < PAGE_SIZE as u64 => return Err(Error::NotADatabase),
            _ => pager.check_header()?,
        }
        Ok(pager)
    }

    /// Adds `page` at the end and returns its number.
    pub fn append(&mut self, page: &Page) -> Result<PageId> {
        let id = self.total_pages()?;
        self.write_raw(id, page)?;
        Ok(id)
    }

    pub fn read(&mut self, id: PageId) -> Result<Page> {
        self.check_id(id)?;
        Page::from_bytes(&self.read_raw(id)?).ok_or(Error::CorruptPage(id))
    }

    /// Replaces an existing page. Call [`Pager::sync`] to make it durable.
    pub fn write(&mut self, id: PageId, page: &Page) -> Result<()> {
        self.check_id(id)?;
        self.write_raw(id, page)
    }

    pub fn sync(&mut self) -> Result<()> {
        Ok(self.disk.sync()?)
    }

    /// Numbers of all data pages, in order.
    pub fn page_ids(&self) -> Result<std::ops::Range<PageId>> {
        Ok(1..self.total_pages()?)
    }

    pub fn into_disk(self) -> D {
        self.disk
    }

    fn total_pages(&self) -> Result<u64> {
        Ok(self.disk.size()? / PAGE_SIZE as u64)
    }

    fn check_id(&self, id: PageId) -> Result<()> {
        if self.page_ids()?.contains(&id) {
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

    fn write_raw(&mut self, id: PageId, page: &Page) -> Result<()> {
        Ok(self
            .disk
            .write_at(id * PAGE_SIZE as u64, &page.to_bytes())?)
    }

    fn write_header(&mut self) -> Result<()> {
        let mut header = Page::default();
        header.payload_mut()[..8].copy_from_slice(MAGIC);
        header.payload_mut()[8..12].copy_from_slice(&VERSION.to_le_bytes());
        self.write_raw(0, &header)?;
        self.sync()
    }

    fn check_header(&mut self) -> Result<()> {
        let bytes = self.read_raw(0)?;
        // Look for the magic before the checksum, so that some other file is
        // reported as "not a database" and not as damage to one of ours.
        if &bytes[4..12] != MAGIC {
            return Err(Error::NotADatabase);
        }
        let header = Page::from_bytes(&bytes).ok_or(Error::CorruptPage(0))?;
        let mut version = [0; 4];
        version.copy_from_slice(&header.payload()[8..12]);
        match u32::from_le_bytes(version) {
            VERSION => Ok(()),
            other => Err(Error::UnsupportedVersion(other)),
        }
    }
}
