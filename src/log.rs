//! The write-ahead log: a second copy of a commit's pages, written before the
//! database file is touched.
//!
//! ```text
//! | magic (8) | page count (8) | page id (8) + page (4096) | ... | CRC-32 (4) |
//! ```
//!
//! The checksum covers everything before it and is the commit mark. If it is
//! missing or wrong, the commit never happened.

use std::collections::BTreeMap;
use std::io;

use crate::checksum::Crc32;
use crate::disk::Disk;
use crate::page::{PAGE_SIZE, Page};
use crate::pager::PageId;

const MAGIC: &[u8; 8] = b"CRSHLOG1";
const HEADER_SIZE: u64 = 16;
const RECORD_SIZE: u64 = 8 + PAGE_SIZE as u64;
const CHECKSUM_SIZE: u64 = 4;

pub struct Log<D: Disk> {
    disk: D,
}

impl<D: Disk> Log<D> {
    pub fn new(disk: D) -> Self {
        Self { disk }
    }

    /// Writes `pages` as one commit. It counts once [`Log::sync`] returns.
    pub fn write(&mut self, pages: &BTreeMap<PageId, Page>) -> io::Result<()> {
        let mut crc = Crc32::default();
        let mut offset = 0;
        let mut append = |bytes: &[u8]| {
            crc.update(bytes);
            self.disk.write_at(offset, bytes)?;
            offset += bytes.len() as u64;
            io::Result::Ok(())
        };

        let mut header = [0; HEADER_SIZE as usize];
        header[..8].copy_from_slice(MAGIC);
        header[8..].copy_from_slice(&(pages.len() as u64).to_le_bytes());
        append(&header)?;

        let mut record = [0; RECORD_SIZE as usize];
        for (id, page) in pages {
            record[..8].copy_from_slice(&id.to_le_bytes());
            record[8..].copy_from_slice(&page.to_bytes());
            append(&record)?;
        }

        self.disk.write_at(offset, &crc.finish().to_le_bytes())
    }

    pub fn sync(&mut self) -> io::Result<()> {
        self.disk.sync()
    }

    /// Returns the pages of a complete commit, or `None` if there is none.
    ///
    /// With `check` off, checksums are ignored and a broken log is believed.
    pub fn read(&mut self, check: bool) -> io::Result<Option<BTreeMap<PageId, Page>>> {
        let size = self.disk.size()?;
        if size < HEADER_SIZE + CHECKSUM_SIZE {
            return Ok(None);
        }
        let mut header = [0; HEADER_SIZE as usize];
        self.disk.read_at(0, &mut header)?;
        let (magic, count) = header.split_at(8);
        let count = u64::from_le_bytes(count.try_into().expect("8 bytes"));
        let room = (size - HEADER_SIZE - CHECKSUM_SIZE) / RECORD_SIZE;
        if magic != MAGIC || count > room {
            return Ok(None);
        }

        let mut crc = Crc32::default();
        crc.update(&header);
        let mut pages = BTreeMap::new();
        let mut record = [0; RECORD_SIZE as usize];
        for position in 0..count {
            let offset = HEADER_SIZE + position * RECORD_SIZE;
            self.disk.read_at(offset, &mut record)?;
            crc.update(&record);
            let (id, page) = record.split_at(8);
            let id = u64::from_le_bytes(id.try_into().expect("8 bytes"));
            let page = page.try_into().expect("one page");
            match Page::from_bytes(page) {
                Some(page) => pages.insert(id, page),
                None if check => return Ok(None),
                None => pages.insert(id, Page::from_bytes_unchecked(page)),
            };
        }

        let mut stored = [0; CHECKSUM_SIZE as usize];
        self.disk
            .read_at(HEADER_SIZE + count * RECORD_SIZE, &mut stored)?;
        let complete = stored == crc.finish().to_le_bytes();
        Ok((complete || !check).then_some(pages))
    }

    /// Empties the log.
    ///
    /// This needs no sync. If a crash brings the old log back, replaying it
    /// writes pages that are already in the database.
    pub fn clear(&mut self) -> io::Result<()> {
        if self.disk.size()? > 0 {
            self.disk.resize(0)?;
        }
        Ok(())
    }

    pub fn into_disk(self) -> D {
        self.disk
    }
}

/// The page number in a piece of data that [`Log::write`] wrote, if it is a page.
pub fn page_id_of_record(data: &[u8]) -> Option<PageId> {
    let id = data.first_chunk::<8>()?;
    (data.len() as u64 == RECORD_SIZE).then(|| u64::from_le_bytes(*id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::MemDisk;

    fn sample() -> (Vec<u8>, BTreeMap<PageId, Page>) {
        let mut page = Page::default();
        page.payload_mut().fill(7);
        let pages = BTreeMap::from([(1, page), (5, Page::default())]);
        let mut log = Log::new(MemDisk::default());
        log.write(&pages).unwrap();
        (log.into_disk().bytes, pages)
    }

    fn read(bytes: Vec<u8>) -> Option<BTreeMap<PageId, Page>> {
        Log::new(MemDisk { bytes }).read(true).unwrap()
    }

    #[test]
    fn a_complete_commit_is_read_back() {
        let (bytes, pages) = sample();
        assert_eq!(read(bytes), Some(pages));
    }

    #[test]
    fn a_commit_cut_short_anywhere_does_not_count() {
        let (bytes, _) = sample();
        for length in 0..bytes.len() {
            assert_eq!(read(bytes[..length].to_vec()), None, "length {length}");
        }
    }

    #[test]
    fn a_damaged_commit_does_not_count() {
        let (bytes, _) = sample();
        for position in 0..bytes.len() {
            let mut bad = bytes.clone();
            bad[position] ^= 0xFF;
            assert_eq!(read(bad), None, "byte {position}");
        }
    }
}
