//! Checks what is left after the database is stopped in the middle of its work.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use crashgrid::crash::{PageState, Recording, Verdict};
use crashgrid::disk::{FileDisk, MemDisk};
use crashgrid::log::Log;
use crashgrid::page::Page;
use crashgrid::pager::{Error, Pager};
use crashgrid::rules::Rules;
use crashgrid::script;
use crashgrid::sim::Outcome;
use crashgrid::tree::Tree;

fn test_script(text: &str, rules: Rules) -> Vec<Vec<Verdict>> {
    let script = script::parse(text).unwrap();
    let recording = Recording::new(&script, rules, |_, _| Ok(())).unwrap();
    recording.test_all()
}

fn count_failures(grid: &[Vec<Verdict>]) -> usize {
    let verdicts = grid.iter().flatten();
    verdicts
        .filter(|verdict| matches!(verdict, Verdict::Failed(_)))
        .count()
}

#[test]
fn no_crash_loses_data() {
    let scripts = [
        script::EXAMPLE,
        "commit",
        "put 1 1\ncommit\nput 1 2\ncommit\nput 1 3\ncommit",
        // A large commit followed by a small one leaves an old log tail behind.
        "fill 1 1500\ncommit\nput 5 6\ncommit\nput 1499 0\ncommit\nfill 1 9",
    ];
    for text in scripts {
        let grid = test_script(text, Rules::default());
        assert!(!grid.is_empty());
        for (event, column) in grid.iter().enumerate() {
            for (verdict, outcome) in column.iter().zip(Outcome::ALL) {
                assert!(
                    matches!(verdict, Verdict::Survived(_)),
                    "{text:?}, event {event}, {outcome:?}: {verdict:?}"
                );
            }
        }
    }
}

#[test]
fn every_safety_rule_is_needed() {
    for name in Rules::NAMES {
        let mut rules = Rules::default();
        assert!(rules.switch_off(name));
        let failures = count_failures(&test_script(script::EXAMPLE, rules));
        assert!(failures > 0, "nothing broke without {name}");
    }
}

#[test]
fn a_commit_counts_from_the_moment_its_log_is_synced() {
    let grid = test_script("put 1 1\ncommit", Rules::default());
    // With nothing unsynced arriving, the only thing that matters is the sync.
    let survivors: Vec<&Verdict> = grid.iter().map(|column| &column[1]).collect();
    let sync = survivors
        .iter()
        .position(|verdict| **verdict == Verdict::Survived(1))
        .unwrap();
    // Four writes (header, two pages, checksum), then the sync.
    assert_eq!(sync, 4);
    assert!(
        survivors[sync..]
            .iter()
            .all(|v| **v == Verdict::Survived(1))
    );
}

#[test]
fn inspecting_a_square_agrees_with_the_grid() {
    let mut rules = Rules::default();
    rules.switch_off("sync-log");
    let script = script::parse(script::EXAMPLE).unwrap();
    let recording = Recording::new(&script, rules, |_, _| Ok(())).unwrap();
    for (event, column) in recording.test_all().iter().enumerate() {
        for (verdict, outcome) in column.iter().zip(Outcome::ALL) {
            assert_eq!(recording.inspect(event, outcome).verdict, *verdict);
        }
    }
}

#[test]
fn a_square_shows_which_pages_are_missing() {
    let mut rules = Rules::default();
    rules.switch_off("sync-log");
    let script = script::parse(script::EXAMPLE).unwrap();
    let recording = Recording::new(&script, rules, |_, _| Ok(())).unwrap();
    // Commit 2 has written pages 1 to 3 of its 5, and its log was lost.
    let crash = recording.inspect(17, Outcome::OnlyDatabase);
    let Verdict::Failed(failure) = crash.verdict else {
        panic!("this crash should lose data");
    };
    assert!(
        failure
            .problem
            .to_string()
            .contains("page 4 does not exist")
    );
    use PageState::{Fine, Missing, New};
    let expected = [Fine, New, New, New, Missing, Missing];
    assert_eq!(crash.pages_after_recovery, expected);
}

/// Opens the database normally and returns its keys.
fn keys_in((disk, log): (MemDisk, MemDisk)) -> Vec<u64> {
    let mut keys = Vec::new();
    let mut tree = Tree::open(disk, log).unwrap();
    tree.scan(|key, _| keys.push(key)).unwrap();
    keys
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
    let mut log = Log::new(MemDisk::default());
    log.write(&[(1, Page::default())].into()).unwrap();
    let hot_log = log.into_disk();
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
