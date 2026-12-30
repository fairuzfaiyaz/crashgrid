//! Raw storage. Everything above this file reaches storage through [`Disk`],
//! so the crash tester can swap in a pretend disk without other changes.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

pub trait Disk {
    /// Fills `buf` from `offset`. Fails with `UnexpectedEof` if the data ends first.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()>;

    /// Writes all of `data` at `offset`, growing the disk if needed.
    /// The data may not survive a power cut until [`Disk::sync`] returns.
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()>;

    /// Asks the operating system to put earlier writes on stable storage.
    fn sync(&mut self) -> io::Result<()>;

    /// Cuts the disk down, or grows it with zeros, to `size` bytes.
    fn resize(&mut self, size: u64) -> io::Result<()>;

    /// Size in bytes.
    fn size(&self) -> io::Result<u64>;
}

/// A disk backed by a real file, locked so that only one program uses it.
pub struct FileDisk {
    file: File,
}

impl FileDisk {
    /// Opens `path`, creating it if missing. Existing data is kept.
    /// Fails if the file is already open here or in another program.
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        let is_new = !path.exists();
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        file.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => io::Error::new(
                io::ErrorKind::ResourceBusy,
                "it is already in use, perhaps by another program",
            ),
            TryLockError::Error(error) => error,
        })?;
        if is_new {
            sync_folder_of(path)?;
        }
        Ok(Self { file })
    }
}

impl Drop for FileDisk {
    fn drop(&mut self) {
        // Closing the file also unlocks it, but not always immediately.
        let _ = self.file.unlock();
    }
}

/// On Unix, a new file can disappear in a power cut until its folder is synced.
#[cfg(unix)]
fn sync_folder_of(path: &Path) -> io::Result<()> {
    let folder = match path.parent() {
        Some(folder) if folder != Path::new("") => folder,
        _ => Path::new("."),
    };
    File::open(folder)?.sync_all()
}

#[cfg(not(unix))]
fn sync_folder_of(_path: &Path) -> io::Result<()> {
    Ok(())
}

impl Disk for FileDisk {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.read_exact(buf)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.write_all(data)
    }

    fn sync(&mut self) -> io::Result<()> {
        self.file.sync_all()
    }

    fn resize(&mut self, size: u64) -> io::Result<()> {
        self.file.set_len(size)
    }

    fn size(&self) -> io::Result<u64> {
        Ok(self.file.metadata()?.len())
    }
}

/// A disk held in memory, for fast tests.
#[derive(Default, Clone, PartialEq, Eq)]
pub struct MemDisk {
    pub bytes: Vec<u8>,
}

impl Disk for MemDisk {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let start = to_index(offset)?;
        let source = start
            .checked_add(buf.len())
            .and_then(|end| self.bytes.get(start..end))
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        buf.copy_from_slice(source);
        Ok(())
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        let start = to_index(offset)?;
        let end = start
            .checked_add(data.len())
            .ok_or(io::ErrorKind::InvalidInput)?;
        if end > self.bytes.len() {
            self.bytes.resize(end, 0);
        }
        self.bytes[start..end].copy_from_slice(data);
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn resize(&mut self, size: u64) -> io::Result<()> {
        self.bytes.resize(to_index(size)?, 0);
        Ok(())
    }

    fn size(&self) -> io::Result<u64> {
        Ok(self.bytes.len() as u64)
    }
}

fn to_index(offset: u64) -> io::Result<usize> {
    usize::try_from(offset).map_err(|_| io::ErrorKind::InvalidInput.into())
}
