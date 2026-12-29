use crashgrid::disk::{Disk, MemDisk};
use crashgrid::page::{PAGE_SIZE, Page};
use crashgrid::pager::{Error, Pager};

fn page_with(byte: u8) -> Page {
    let mut page = Page::default();
    page.payload_mut().fill(byte);
    page
}

/// A database with pages 1 to 3, filled with the bytes 1 to 3.
fn sample() -> MemDisk {
    let mut pager = Pager::open(MemDisk::default()).unwrap();
    for byte in 1..=3 {
        let id = pager.allocate().unwrap();
        pager.write(id, &page_with(byte)).unwrap();
    }
    pager.into_disk()
}

#[test]
fn pages_are_still_there_after_reopening() {
    let mut pager = Pager::open(sample()).unwrap();
    assert_eq!(pager.page_ids().unwrap(), 1..4);
    for byte in 1..=3 {
        assert_eq!(pager.read(u64::from(byte)).unwrap(), page_with(byte));
    }
}

#[test]
fn a_half_written_page_is_reported_as_corrupt() {
    let mut disk = sample();
    let half = &page_with(9).to_bytes()[..PAGE_SIZE / 2];
    disk.write_at(2 * PAGE_SIZE as u64, half).unwrap();

    let mut pager = Pager::open(disk).unwrap();
    assert!(matches!(pager.read(2), Err(Error::CorruptPage(2))));
    assert_eq!(pager.read(1).unwrap(), page_with(1));
    assert_eq!(pager.read(3).unwrap(), page_with(3));
}

#[test]
fn an_unfinished_page_at_the_end_is_ignored_and_reused() {
    let mut disk = sample();
    disk.write_at(4 * PAGE_SIZE as u64, &[7; 100]).unwrap();

    let mut pager = Pager::open(disk).unwrap();
    assert_eq!(pager.page_ids().unwrap(), 1..4);
    assert_eq!(pager.allocate().unwrap(), 4);
    assert_eq!(pager.read(4).unwrap(), Page::default());
}

#[test]
fn the_header_and_missing_pages_are_off_limits() {
    let mut pager = Pager::open(sample()).unwrap();
    for id in [0, 4, u64::MAX] {
        assert!(matches!(pager.read(id), Err(Error::NoSuchPage(n)) if n == id));
        assert!(matches!(pager.write(id, &page_with(1)), Err(Error::NoSuchPage(n)) if n == id));
    }
}

#[test]
fn other_files_are_refused() {
    for bytes in [b"just some text".to_vec(), vec![b'x'; 2 * PAGE_SIZE]] {
        let result = Pager::open(MemDisk { bytes });
        assert!(matches!(result, Err(Error::NotADatabase)));
    }
}
