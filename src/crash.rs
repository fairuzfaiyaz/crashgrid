//! Runs a script once, then asks of every moment in it: if the power had failed
//! here, would the database still be right?
//!
//! "Right" means that after reopening it holds exactly the commits that had
//! finished. If a commit was under way, that one may be there too, but only as
//! a whole.

use std::fmt;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use crate::log::Log;
use crate::page::{PAGE_SIZE, Page};
use crate::pager::Result;
use crate::rules::Rules;
use crate::script::{Command, Line};
use crate::sim::{Event, File, Files, Machine, Outcome, SimDisk, left_after_power_loss};
use crate::tree::Tree;

type Entries = Vec<(u64, u64)>;

/// Everything that happened while a script ran without a crash.
pub struct Recording {
    rules: Rules,
    pub events: Vec<Event>,
    /// `commits[n]` describes the database after `n` commits.
    commits: Vec<Commit>,
}

struct Commit {
    /// How many events had happened when the commit returned.
    end: usize,
    entries: Entries,
    database: Vec<u8>,
}

/// The result of one simulated power failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The database is right, and holds this many commits.
    Survived(usize),
    Failed(Failure),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub problem: Problem,
    /// Set if the first recovery worked, but a second power failure during it
    /// did the damage: after how many of its changes, and what arrived.
    pub during_recovery: Option<(usize, Outcome)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    CannotRead(String),
    LostCommits {
        finished: usize,
        found: usize,
    },
    PartOfCommit {
        commit: usize,
        changes: usize,
        of: usize,
        lost: usize,
    },
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CannotRead(error) => write!(f, "The database cannot be read: {error}."),
            Self::LostCommits { finished, found } => write!(
                f,
                "{finished} commits had finished, but only {found} are there."
            ),
            Self::PartOfCommit {
                commit,
                changes,
                of,
                lost,
            } => {
                write!(
                    f,
                    "Commit {commit} is only partly there: {changes} of its {of} changes."
                )?;
                if *lost > 0 {
                    write!(f, " {lost} entries from earlier commits are gone or wrong.")?;
                }
                Ok(())
            }
        }
    }
}

/// How a page compares with what it should be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageState {
    /// As it should be, with or without the commit that was under way.
    Fine,
    /// From before the commit that was under way.
    Old,
    /// From the commit that was under way.
    New,
    Damaged,
    Missing,
    /// Intact, but neither the old nor the new version.
    Wrong,
}

/// A closer look at one simulated power failure.
pub struct Inspection {
    pub verdict: Verdict,
    pub finished: usize,
    pub under_way: bool,
    /// Pages of the database file, starting with page 0.
    pub pages_after_crash: Vec<PageState>,
    pub pages_after_recovery: Vec<PageState>,
    /// The number of pages in the log, if it holds a complete commit.
    pub log_pages: Option<usize>,
    pub log_size: usize,
}

impl Recording {
    /// Runs `script` on a new database. `after_each` can look at the tree after
    /// every command.
    pub fn new(
        script: &[Line],
        rules: Rules,
        mut after_each: impl FnMut(&Line, &mut Tree<SimDisk>) -> Result<()>,
    ) -> Result<Self> {
        let machine = Machine::new(Files::default());
        let mut tree = open(&machine, rules)?;
        let mut commits = vec![Commit {
            end: 0,
            entries: Vec::new(),
            database: Vec::new(),
        }];
        for line in script {
            line.command.run(&mut tree)?;
            if line.command == Command::Commit {
                commits.push(Commit {
                    end: machine.event_count(),
                    entries: entries_of(&mut tree)?,
                    database: machine.files().database.bytes,
                });
            }
            after_each(line, &mut tree)?;
        }
        Ok(Self {
            rules,
            events: machine.events(),
            commits,
        })
    }

    /// For each commit, how many events had happened when it returned.
    pub fn commit_ends(&self) -> impl Iterator<Item = usize> {
        self.commits.iter().skip(1).map(|commit| commit.end)
    }

    /// Tests every moment with every outcome. `grid[e][o]` is a power failure
    /// after event `e` with outcome `Outcome::ALL[o]`.
    pub fn test_all(&self) -> Vec<Vec<Verdict>> {
        let workers = thread::available_parallelism().map_or(1, usize::from);
        // Some moments take much longer than others, so workers take the next
        // one whenever they are free.
        let next = AtomicUsize::new(0);
        let work = || {
            let mut done = Vec::new();
            loop {
                let event = next.fetch_add(1, Ordering::Relaxed);
                if event >= self.events.len() {
                    return done;
                }
                done.push((event, self.test_moment(event)));
            }
        };
        let mut grid = vec![Vec::new(); self.events.len()];
        thread::scope(|scope| {
            let handles: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
            for handle in handles {
                for (event, verdicts) in handle.join().expect("a test does not panic") {
                    grid[event] = verdicts;
                }
            }
        });
        grid
    }

    fn test_moment(&self, event: usize) -> Vec<Verdict> {
        // Different outcomes often leave the same bytes. Test those only once.
        let mut tested: Vec<(Files, Verdict)> = Vec::new();
        Outcome::ALL
            .map(|outcome| {
                let files = self.files_after(event, outcome);
                if let Some((_, verdict)) = tested.iter().find(|(seen, _)| *seen == files) {
                    return verdict.clone();
                }
                let verdict = self.test(&files, self.allowed(event));
                tested.push((files, verdict.clone()));
                verdict
            })
            .into()
    }

    /// Looks closely at one square of the grid.
    pub fn inspect(&self, event: usize, outcome: Outcome) -> Inspection {
        let allowed = self.allowed(event);
        let crashed = self.files_after(event, outcome);
        let verdict = self.test(&crashed, allowed.clone());

        let mut broken = crashed.clone();
        if let Verdict::Failed(Failure {
            during_recovery: Some((changes, outcome)),
            ..
        }) = verdict
        {
            let events = recover(&crashed, self.rules).0.events();
            broken = left_after_power_loss(&crashed, &events[..changes], outcome);
        }
        let recovered = recover(&broken, self.rules).0.files();
        let log = Log::new(crashed.log.clone()).read(true).ok().flatten();

        Inspection {
            verdict,
            finished: *allowed.start(),
            under_way: allowed.start() != allowed.end(),
            pages_after_crash: self.compare(&crashed.database.bytes, &allowed),
            pages_after_recovery: self.compare(&recovered.database.bytes, &allowed),
            log_pages: log.map(|pages| pages.len()),
            log_size: crashed.log.bytes.len(),
        }
    }

    /// How many commits the database may hold after a crash following `event`.
    fn allowed(&self, event: usize) -> RangeInclusive<usize> {
        let happened = event + 1;
        let finished = self
            .commits
            .iter()
            .rposition(|commit| commit.end <= happened)
            .unwrap_or(0);
        let under_way = self.commits[finished].end < happened && finished + 1 < self.commits.len();
        finished..=finished + usize::from(under_way)
    }

    fn files_after(&self, event: usize, outcome: Outcome) -> Files {
        left_after_power_loss(&Files::default(), &self.events[..=event], outcome)
    }

    /// Recovers from `files` and checks the result. Then does it again with a
    /// second power failure after each change that recovery makes.
    fn test(&self, files: &Files, allowed: RangeInclusive<usize>) -> Verdict {
        let failed = |problem, during_recovery| {
            Verdict::Failed(Failure {
                problem,
                during_recovery,
            })
        };
        let (machine, entries) = recover(files, self.rules);
        let survived = match self.check(entries, &allowed) {
            Ok(commits) => commits,
            Err(problem) => return failed(problem, None),
        };

        let events = machine.events();
        let mut tested = vec![files.clone()];
        for changes in 1..=events.len() {
            for outcome in Outcome::ALL {
                let files = left_after_power_loss(files, &events[..changes], outcome);
                if tested.contains(&files) {
                    continue;
                }
                let (_, entries) = recover(&files, self.rules);
                if let Err(problem) = self.check(entries, &allowed) {
                    return failed(problem, Some((changes, outcome)));
                }
                tested.push(files);
            }
        }
        Verdict::Survived(survived)
    }

    /// Returns the number of commits in `found`, if that is allowed.
    fn check(
        &self,
        found: Result<Entries>,
        allowed: &RangeInclusive<usize>,
    ) -> std::result::Result<usize, Problem> {
        let found = found.map_err(|error| Problem::CannotRead(error.to_string()))?;
        if let Some(commits) = allowed
            .clone()
            .rev()
            .find(|&count| self.commits[count].entries == found)
        {
            return Ok(commits);
        }

        let finished = *allowed.start();
        if let Some(count) = (0..finished).rfind(|&count| self.commits[count].entries == found) {
            return Err(Problem::LostCommits {
                finished,
                found: count,
            });
        }

        let before = &self.commits[finished].entries;
        let after = &self.commits[*allowed.end()].entries;
        let has = |entries: &Entries, entry| entries.binary_search(entry).is_ok();
        // The found entries may be out of order if the tree is damaged.
        let changes = after.iter().filter(|entry| !has(before, entry));
        let (mut arrived, mut total) = (0, 0);
        for entry in changes {
            total += 1;
            arrived += usize::from(found.contains(entry));
        }
        let lost = before
            .iter()
            .filter(|entry| !found.contains(entry))
            .filter(|(key, _)| {
                // An entry replaced by the commit under way is not lost.
                !found
                    .iter()
                    .any(|entry| entry.0 == *key && has(after, entry))
            })
            .count();
        Err(Problem::PartOfCommit {
            commit: *allowed.end(),
            changes: arrived,
            of: total,
            lost,
        })
    }

    fn compare(&self, database: &[u8], allowed: &RangeInclusive<usize>) -> Vec<PageState> {
        let before = &self.commits[*allowed.start()].database;
        let after = &self.commits[*allowed.end()].database;
        // Pages of the new commit are only missing if some of it is there.
        let has_new = (0..after.len().div_ceil(PAGE_SIZE)).any(|id| {
            let page = page_at(database, id);
            page.is_some() && page == page_at(after, id) && page != page_at(before, id)
        });
        let expected = if has_new { after } else { before };
        let count = database.len().max(expected.len()).div_ceil(PAGE_SIZE);
        (0..count)
            .map(|id| {
                let page = page_at(database, id);
                let is_old = page == page_at(before, id);
                let is_new = page == page_at(after, id);
                match page {
                    _ if is_old && is_new => PageState::Fine,
                    None => PageState::Missing,
                    Some(_) if is_old => PageState::Old,
                    Some(_) if is_new => PageState::New,
                    Some(bytes) if bytes.try_into().ok().and_then(Page::from_bytes).is_none() => {
                        PageState::Damaged
                    }
                    Some(_) => PageState::Wrong,
                }
            })
            .collect()
    }
}

fn page_at(database: &[u8], id: usize) -> Option<&[u8]> {
    let start = id * PAGE_SIZE;
    let end = database.len().min(start + PAGE_SIZE);
    database.get(start..end).filter(|bytes| !bytes.is_empty())
}

fn open(machine: &Machine, rules: Rules) -> Result<Tree<SimDisk>> {
    Tree::open_with_rules(machine.disk(File::Database), machine.disk(File::Log), rules)
}

/// Opens the database in `files`, which recovers it, and reads all of it.
fn recover(files: &Files, rules: Rules) -> (Machine, Result<Entries>) {
    let machine = Machine::new(files.clone());
    let entries = open(&machine, rules).and_then(|mut tree| entries_of(&mut tree));
    (machine, entries)
}

fn entries_of(tree: &mut Tree<SimDisk>) -> Result<Entries> {
    let mut entries = Vec::new();
    tree.scan(|key, value| entries.push((key, value)))?;
    Ok(entries)
}
