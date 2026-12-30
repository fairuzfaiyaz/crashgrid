//! A pretend computer whose power can fail.
//!
//! It remembers every change the database makes to its two files. Afterwards,
//! [`left_after_power_loss`] works out what could be on the disks if the power
//! had failed at a given moment.
//!
//! The model follows one rule: a change is only certain to survive if a later
//! sync of the same file finished. Any other change may have arrived, been
//! lost, or arrived in part, whatever happened to the changes around it.

use std::cell::RefCell;
use std::io;
use std::rc::Rc;

use crate::disk::{Disk, MemDisk};

/// Pieces of this size arrive completely or not at all.
const PIECE: usize = 512;

/// The size of each pretend disk. Without checksums, recovery can read a page
/// number that is nonsense and try to write far beyond the end.
const CAPACITY: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    Database,
    Log,
}

#[derive(Clone, Debug)]
pub enum Change {
    Write { offset: u64, data: Vec<u8> },
    Resize(u64),
    Sync,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub file: File,
    pub change: Change,
}

/// The contents of both files.
#[derive(Clone, Default, PartialEq)]
pub struct Files {
    pub database: MemDisk,
    pub log: MemDisk,
}

impl Files {
    fn get(&mut self, file: File) -> &mut MemDisk {
        match file {
            File::Database => &mut self.database,
            File::Log => &mut self.log,
        }
    }
}

struct State {
    files: Files,
    events: Vec<Event>,
}

pub struct Machine {
    state: Rc<RefCell<State>>,
}

impl Machine {
    pub fn new(files: Files) -> Self {
        let events = Vec::new();
        Self {
            state: Rc::new(RefCell::new(State { files, events })),
        }
    }

    pub fn disk(&self, file: File) -> SimDisk {
        SimDisk {
            file,
            state: Rc::clone(&self.state),
        }
    }

    pub fn event_count(&self) -> usize {
        self.state.borrow().events.len()
    }

    pub fn events(&self) -> Vec<Event> {
        self.state.borrow().events.clone()
    }

    /// What a running program sees, including changes that are not synced.
    pub fn files(&self) -> Files {
        self.state.borrow().files.clone()
    }
}

/// One of the machine's two files.
pub struct SimDisk {
    file: File,
    state: Rc<RefCell<State>>,
}

impl SimDisk {
    fn remember(&self, change: Change) {
        let file = self.file;
        self.state.borrow_mut().events.push(Event { file, change });
    }
}

impl Disk for SimDisk {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let mut state = self.state.borrow_mut();
        state.files.get(self.file).read_at(offset, buf)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        if offset.saturating_add(data.len() as u64) > CAPACITY {
            return Err(io::ErrorKind::StorageFull.into());
        }
        self.remember(Change::Write {
            offset,
            data: data.to_vec(),
        });
        let mut state = self.state.borrow_mut();
        state.files.get(self.file).write_at(offset, data)
    }

    fn sync(&mut self) -> io::Result<()> {
        self.remember(Change::Sync);
        Ok(())
    }

    fn resize(&mut self, size: u64) -> io::Result<()> {
        self.remember(Change::Resize(size));
        self.state.borrow_mut().files.get(self.file).resize(size)
    }

    fn size(&self) -> io::Result<u64> {
        self.state.borrow_mut().files.get(self.file).size()
    }
}

/// Which of the changes that were not synced yet made it to the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    AllArrived,
    NoneArrived,
    OnlyDatabase,
    OnlyLog,
    NewestHalfWritten,
    NewestLost,
    OnlyNewest,
    EveryOther,
    /// Each piece is kept or lost at random. The number picks the pattern.
    Random(u64),
}

impl Outcome {
    pub const ALL: [Self; 12] = [
        Self::AllArrived,
        Self::NoneArrived,
        Self::OnlyDatabase,
        Self::OnlyLog,
        Self::NewestHalfWritten,
        Self::NewestLost,
        Self::OnlyNewest,
        Self::EveryOther,
        Self::Random(1),
        Self::Random(2),
        Self::Random(3),
        Self::Random(4),
    ];

    pub fn name(self) -> String {
        match self {
            Self::AllArrived => "all arrived".into(),
            Self::NoneArrived => "none arrived".into(),
            Self::OnlyDatabase => "only database".into(),
            Self::OnlyLog => "only log".into(),
            Self::NewestHalfWritten => "newest torn".into(),
            Self::NewestLost => "newest lost".into(),
            Self::OnlyNewest => "only newest".into(),
            Self::EveryOther => "every other".into(),
            Self::Random(pattern) => format!("random {pattern}"),
        }
    }

    pub fn explain(self) -> &'static str {
        match self {
            Self::AllArrived => "Every change had reached the disk.",
            Self::NoneArrived => "Every change that was not synced was lost.",
            Self::OnlyDatabase => {
                "Unsynced changes to the database arrived, those to the log were lost."
            }
            Self::OnlyLog => {
                "Unsynced changes to the log arrived, those to the database were lost."
            }
            Self::NewestHalfWritten => "The newest unsynced change was cut off halfway.",
            Self::NewestLost => "The newest unsynced change was lost, the others arrived.",
            Self::OnlyNewest => "Only the newest unsynced change arrived.",
            Self::EveryOther => "Every second unsynced change was lost.",
            Self::Random(_) => "Random pieces of the unsynced changes were lost.",
        }
    }

    /// Whether piece `piece` of unsynced change `index` (of `total`) arrived.
    fn arrived(self, file: File, index: usize, total: usize, piece: usize, pieces: usize) -> bool {
        let newest = index + 1 == total;
        match self {
            Self::AllArrived => true,
            Self::NoneArrived => false,
            Self::OnlyDatabase => file == File::Database,
            Self::OnlyLog => file == File::Log,
            Self::NewestHalfWritten => !newest || piece < pieces / 2,
            Self::NewestLost => !newest,
            Self::OnlyNewest => newest,
            Self::EveryOther => index.is_multiple_of(2),
            Self::Random(pattern) => {
                // A third of the changes arrive, a third are lost, and a third
                // arrive in part.
                match scramble(&[pattern, total as u64, index as u64]) % 3 {
                    0 => true,
                    1 => false,
                    _ => scramble(&[pattern, total as u64, index as u64, piece as u64])
                        .is_multiple_of(2),
                }
            }
        }
    }
}

/// What the disks hold if the power fails right after `events`, which began
/// with the disks holding `start`.
pub fn left_after_power_loss(start: &Files, events: &[Event], outcome: Outcome) -> Files {
    let last_sync = |file| {
        events
            .iter()
            .rposition(|event| event.file == file && matches!(event.change, Change::Sync))
    };
    let (database_sync, log_sync) = (last_sync(File::Database), last_sync(File::Log));
    let is_certain = |index: usize, event: &Event| {
        let sync = match event.file {
            File::Database => database_sync,
            File::Log => log_sync,
        };
        sync.is_some_and(|sync| index <= sync)
    };

    let mut files = start.clone();
    let mut unsynced = Vec::new();
    for (index, event) in events.iter().enumerate() {
        if is_certain(index, event) {
            apply(&mut files, event, |_, _| true);
        } else {
            unsynced.push(event);
        }
    }
    for (index, event) in unsynced.iter().enumerate() {
        apply(&mut files, event, |piece, pieces| {
            outcome.arrived(event.file, index, unsynced.len(), piece, pieces)
        });
    }
    files
}

/// Repeats the pieces of `event` for which `arrived(piece, pieces)` is true.
fn apply(files: &mut Files, event: &Event, arrived: impl Fn(usize, usize) -> bool) {
    let disk = files.get(event.file);
    let result = match &event.change {
        Change::Sync => Ok(()),
        Change::Resize(size) if arrived(0, 1) => disk.resize(*size),
        Change::Resize(_) => Ok(()),
        Change::Write { offset, data } => {
            let pieces = data.chunks(PIECE);
            let count = pieces.len();
            pieces
                .enumerate()
                .filter(|(piece, _)| arrived(*piece, count))
                .try_for_each(|(piece, bytes)| {
                    disk.write_at(offset + (piece * PIECE) as u64, bytes)
                })
        }
    };
    result.expect("the same change already worked once in memory");
}

/// Turns numbers into one random-looking number, always the same one.
fn scramble(numbers: &[u64]) -> u64 {
    numbers.iter().fold(0, |state, &number| {
        let mut z = (state ^ number).wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes "aa", syncs, then writes "bb" and "cc" after it.
    fn sample() -> Vec<Event> {
        let machine = Machine::new(Files::default());
        let mut disk = machine.disk(File::Database);
        disk.write_at(0, b"aa").unwrap();
        disk.sync().unwrap();
        disk.write_at(2, b"bb").unwrap();
        disk.write_at(4, b"cc").unwrap();
        machine.events()
    }

    fn left(events: &[Event], outcome: Outcome) -> Vec<u8> {
        left_after_power_loss(&Files::default(), events, outcome)
            .database
            .bytes
    }

    #[test]
    fn synced_changes_always_survive() {
        for outcome in Outcome::ALL {
            let bytes = left(&sample(), outcome);
            assert!(bytes.starts_with(b"aa"), "{outcome:?}");
        }
    }

    #[test]
    fn unsynced_changes_follow_the_outcome() {
        let events = sample();
        assert_eq!(left(&events, Outcome::AllArrived), b"aabbcc");
        assert_eq!(left(&events, Outcome::NoneArrived), b"aa");
        assert_eq!(left(&events, Outcome::NewestLost), b"aabb");
        assert_eq!(left(&events, Outcome::OnlyNewest), b"aa\0\0cc");
        assert_eq!(left(&events, Outcome::OnlyLog), b"aa");
    }

    #[test]
    fn a_sync_of_one_file_does_not_protect_the_other() {
        let machine = Machine::new(Files::default());
        machine.disk(File::Log).write_at(0, b"log").unwrap();
        machine.disk(File::Database).sync().unwrap();
        let files =
            left_after_power_loss(&Files::default(), &machine.events(), Outcome::NoneArrived);
        assert_eq!(files.log.bytes, b"");
    }

    #[test]
    fn a_torn_write_leaves_its_first_half() {
        let machine = Machine::new(Files::default());
        let mut disk = machine.disk(File::Database);
        disk.write_at(0, &[1; 4096]).unwrap();
        disk.sync().unwrap();
        disk.write_at(0, &[2; 4096]).unwrap();
        let bytes = left(&machine.events(), Outcome::NewestHalfWritten);
        assert_eq!(bytes, [[2; 2048], [1; 2048]].concat());
    }
}
