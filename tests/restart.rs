//! Runs the real program several times, so each step is a separate process.

use std::path::Path;
use std::process::{Command, Output};

fn run(args: &[&str], file: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_crashgrid"))
        .arg(args[0])
        .arg(file)
        .args(&args[1..])
        .output()
        .unwrap()
}

#[test]
fn data_survives_a_program_restart() {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("restart.db");
    let _ = std::fs::remove_file(&file);

    assert!(run(&["add", "first"], &file).status.success());
    assert!(run(&["add", "আমার সোনার বাংলা"], &file).status.success());

    let output = run(&["list"], &file);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "page 1: first\npage 2: আমার সোনার বাংলা\n"
    );
}
