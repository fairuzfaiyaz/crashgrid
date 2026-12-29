//! Stops the database in the middle of its work and checks what is left.

use std::cell::{Cell, RefCell};
use std::io;
use std::ops::Range;
use std::path::Path;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::Duration;

use crashgrid::disk::{Disk, FileDisk, MemDisk};
use crashgrid::pager::{Error, Pager};
use crashgrid::tree::Tree;

/// A disk that stops working after a number of changes. The change that hits
/// the limit is only half done. The database and its log share one limit.
///
/// Changes before the limit are kept in order, synced or not. Losing or
/// reordering unsynced changes is left for step 4.
struct FailingDisk {
    /// Shared, so the test can look at it after the database has failed.
    disk: Rc<RefCell<MemDisk>>,
    changes_left: Rc<Cell<usize>>,
}

impl FailingDisk {
    /// Counts one change. Returns whether it may be done in full.
    fn spend(&self) -> io::Result<bool> {
        match self.changes_left.get() {
            0 => Err(io::Error::other("the power is off")),
            left => {
                self.changes_left.set(left - 1);
                Ok(left > 1)
            }
        }
    }
}

impl Disk for FailingDisk {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.disk.borrow_mut().read_at(offset, buf)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        if self.spend()? {
            self.disk.borrow_mut().write_at(offset, data)
        } else {
            let half = &data[..data.len() / 2];
            self.disk.borrow_mut().write_at(offset, half)?;
            Err(io::Error::other("the power went out"))
        }
    }

    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn resize(&mut self, size: u64) -> io::Result<()> {
        if self.spend()? {
            self.disk.borrow_mut().resize(size)
        } else {
            Err(io::Error::other("the power went out"))
        }
    }

    fn size(&self) -> io::Result<u64> {
        self.disk.borrow().size()
    }
}

/// Opens the database, puts `keys` and commits, but loses power after `limit`
/// changes. Returns whether it finished, and what is left on disk.
fn run_until_power_loss(
    (disk, log): (MemDisk, MemDisk),
    keys: Range<u64>,
    limit: usize,
) -> (bool, (MemDisk, MemDisk)) {
    let changes_left = Rc::new(Cell::new(limit));
    let (disk, log) = (Rc::new(RefCell::new(disk)), Rc::new(RefCell::new(log)));
    let failing = |disk: &Rc<RefCell<MemDisk>>| FailingDisk {
        disk: Rc::clone(disk),
        changes_left: Rc::clone(&changes_left),
    };
    let work = || {
        let mut tree = Tree::open(failing(&disk), failing(&log))?;
        for key in keys {
            tree.put(key, key)?;
        }
        tree.commit()
    };
    let finished = work().is_ok();
    (finished, (disk.take(), log.take()))
}

/// Opens the database normally and returns its keys.
fn keys_in((disk, log): (MemDisk, MemDisk)) -> Vec<u64> {
    let mut keys = Vec::new();
    let mut tree = Tree::open(disk, log).unwrap();
    tree.scan(|key, _| keys.push(key)).unwrap();
    keys
}

/// Commits `new` on top of `old` keys, losing power after every possible number
/// of changes. Then does the same to the recovery itself.
fn check_every_power_loss(old: u64, new: u64) {
    let start = match old {
        0 => (MemDisk::default(), MemDisk::default()),
        _ => run_until_power_loss(Default::default(), 0..old, usize::MAX).1,
    };
    let before: Vec<u64> = (0..old).collect();
    let after: Vec<u64> = (0..new).collect();
    let (mut kept_old, mut kept_new) = (0, 0);

    for limit in 0.. {
        let (finished, left) = run_until_power_loss(start.clone(), old..new, limit);
        let keys = keys_in(left.clone());
        if keys == before {
            kept_old += 1;
        } else {
            assert!(keys == after, "limit {limit} left part of a commit");
            kept_new += 1;
        }
        if finished {
            assert!(keys == after, "a finished commit was lost");
            break;
        }

        for second_limit in 0.. {
            // An empty range of keys: this only opens the database.
            let (opened, left) = run_until_power_loss(left.clone(), 0..0, second_limit);
            assert!(keys_in(left) == keys, "limits {limit}, {second_limit}");
            if opened {
                break;
            }
        }
    }
    assert!(kept_old > 1 && kept_new > 1, "both outcomes should happen");
}

#[test]
fn power_loss_while_creating_a_database() {
    check_every_power_loss(0, 10);
}

#[test]
fn power_loss_during_a_commit_that_splits_pages() {
    check_every_power_loss(1_000, 3_000);
}

#[test]
fn changes_without_a_commit_are_dropped() {
    let mut tree = Tree::open(MemDisk::default(), MemDisk::default()).unwrap();
    tree.put(1, 10).unwrap();
    tree.commit().unwrap();
    tree.put(2, 20).unwrap();
    assert_eq!(tree.get(2).unwrap(), Some(20), "visible before the commit");
    assert_eq!(keys_in(tree.into_disks()), [1]);
}

#[test]
fn a_log_without_its_database_is_refused() {
    let created = run_until_power_loss(Default::default(), 0..1, usize::MAX).1;
    // Of all the moments to stop, find one that leaves a complete log.
    let hot_log = (0..)
        .map(|limit| run_until_power_loss(created.clone(), 1..2, limit).1.1)
        .find(|log| {
            crashgrid::log::Log::new(log.clone())
                .read()
                .unwrap()
                .is_some()
        })
        .unwrap();
    let result = Pager::open(MemDisk::default(), hot_log);
    assert!(matches!(result, Err(Error::StrayLog)));
}

#[test]
fn a_file_cannot_be_opened_twice() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("locked.db");
    let first = FileDisk::open(&path).unwrap();
    assert!(FileDisk::open(&path).is_err());
    drop(first);
    assert!(FileDisk::open(&path).is_ok());
}

#[test]
fn killing_the_real_program_keeps_earlier_commits() {
    let program = env!("CARGO_BIN_EXE_crashgrid");
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("killed.db");
    for name in ["killed.db", "killed.db-wal"] {
        let _ = std::fs::remove_file(path.with_file_name(name));
    }
    let start = |command: &str, count: &[&str]| {
        Command::new(program)
            .arg(command)
            .arg(&path)
            .args(count)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    };
    assert!(start("fill", &["10"]).wait().unwrap().success());

    for delay in [20, 100, 300] {
        let mut child = start("fill", &["100000000"]);
        std::thread::sleep(Duration::from_millis(delay));
        child.kill().unwrap();
        child.wait().unwrap();

        let list = start("list", &[]).wait_with_output().unwrap();
        assert!(list.status.success());
        let lines = String::from_utf8(list.stdout).unwrap().lines().count();
        assert_eq!(lines, 10, "killed after {delay} ms");
    }
}
