//! Runs the real program several times, so each step is a separate process.

use std::path::Path;
use std::process::{Command, Output};

fn run(command: &str, file: &Path, rest: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_crashgrid"))
        .arg(command)
        .arg(file)
        .args(rest)
        .output()
        .unwrap()
}

#[test]
fn data_survives_a_program_restart() {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("restart.db");
    let _ = std::fs::remove_file(&file);

    assert!(run("fill", &file, &["1000"]).status.success());
    assert!(run("put", &file, &["500", "7"]).status.success());

    assert_eq!(run("get", &file, &["500"]).stdout, b"7\n");
    assert_eq!(run("get", &file, &["1000"]).stdout, b"1000\n");
    assert!(!run("get", &file, &["1001"]).status.success());

    let list = String::from_utf8(run("list", &file, &[]).stdout).unwrap();
    assert_eq!(list.lines().count(), 1000);
    assert!(list.starts_with("1 = 1\n2 = 2\n"));
}
