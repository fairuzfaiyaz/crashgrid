//! A small command for trying the database by hand. Keys and values are numbers.

use std::net::TcpListener;
use std::process::{Command, ExitCode, Stdio};

use crashgrid::crash::{Failure, Recording, Verdict};
use crashgrid::disk::FileDisk;
use crashgrid::rules::Rules;
use crashgrid::script;
use crashgrid::sim::{Change, File, Outcome};
use crashgrid::tree::Tree;

const USAGE: &str = "usage:
  crashgrid put <file> <key> <value>
  crashgrid get <file> <key>
  crashgrid list <file>
  crashgrid fill <file> <count>    store keys 1 to <count>
  crashgrid crash [<script>] [--without <rule>]...
      Tests a script with the power failing at every moment. Uses a built-in
      script if none is given. Rules: write-log, sync-log, check-log,
      sync-database
  crashgrid window                 open the crash tester in your browser";

type AnyError = Box<dyn std::error::Error>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[&str]) -> Result<(), AnyError> {
    match args {
        ["put", path, key, value] => {
            let (key, value) = (number(key)?, number(value)?);
            let mut tree = open(path)?;
            tree.put(key, value)?;
            tree.commit()?;
            println!("saved");
        }
        ["fill", path, count] => {
            let count = number(count)?;
            let mut tree = open(path)?;
            for key in 1..=count {
                tree.put(key, key)?;
            }
            tree.commit()?;
            println!("saved {count} keys, tree height {}", tree.height()?);
        }
        ["get", path, key] => match open_existing(path)?.get(number(key)?)? {
            Some(value) => println!("{value}"),
            None => return Err("key not found".into()),
        },
        ["list", path] => {
            open_existing(path)?.scan(|key, value| println!("{key} = {value}"))?;
        }
        ["window"] => window()?,
        ["crash", options @ ..] => return crash(options),
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn window() -> std::io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}", listener.local_addr()?);
    println!("crashgrid is open at {url}");
    println!("Press Ctrl+C to stop it.");
    open_browser(&url);
    crashgrid::window::serve(&listener)
}

/// If this does not work, the address is still on the screen.
fn open_browser(url: &str) {
    let (program, args): (_, &[&str]) = if cfg!(windows) {
        ("cmd", &["/C", "start", url])
    } else if cfg!(target_os = "macos") {
        ("open", &[url])
    } else {
        ("xdg-open", &[url])
    };
    let _ = Command::new(program)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn crash(mut options: &[&str]) -> Result<(), AnyError> {
    let mut text = script::EXAMPLE.to_string();
    let mut rules = Rules::default();
    if let [path, rest @ ..] = options
        && !path.starts_with("--")
    {
        text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        options = rest;
    }
    while let ["--without", rule, rest @ ..] = options {
        if !rules.switch_off(rule) {
            let known = Rules::NAMES.join(", ");
            return Err(format!("no rule is called {rule}; there are {known}").into());
        }
        options = rest;
    }
    if !options.is_empty() {
        return Err(USAGE.into());
    }

    let recording = Recording::new(&script::parse(&text)?, rules, |_, _| Ok(()))?;
    let grid = recording.test_all();
    println!("Each column is a moment, each row is what reached the disk.");
    println!("L log write, D database write, S sync, C log emptied\n");

    let events = recording.events.iter().map(|event| match event.change {
        Change::Sync => 'S',
        Change::Resize(_) => 'C',
        Change::Write { .. } if event.file == File::Log => 'L',
        Change::Write { .. } => 'D',
    });
    println!("{:>14} {}", "", events.collect::<String>());
    for (row, outcome) in Outcome::ALL.iter().enumerate() {
        let squares = grid.iter().map(|column| match column[row] {
            Verdict::Survived(_) => '.',
            Verdict::Failed(_) => 'X',
        });
        println!("{:>14} {}", outcome.name(), squares.collect::<String>());
    }

    let failures: Vec<&Failure> = grid
        .iter()
        .flatten()
        .filter_map(|verdict| match verdict {
            Verdict::Failed(failure) => Some(failure),
            Verdict::Survived(_) => None,
        })
        .collect();
    let total = grid.len() * Outcome::ALL.len();
    match failures.first() {
        None => println!("\nAll {total} crashes survived."),
        Some(first) => {
            println!("\nFirst failure: {}", first.problem);
            return Err(format!("{} of {total} crashes lost data", failures.len()).into());
        }
    }
    Ok(())
}

/// Reading should not create a file, so a mistyped name is an error here.
fn open_existing(path: &str) -> Result<Tree<FileDisk>, AnyError> {
    if !std::path::Path::new(path).exists() {
        return Err(format!("{path} does not exist").into());
    }
    open(path)
}

fn open(path: &str) -> Result<Tree<FileDisk>, AnyError> {
    let disk = FileDisk::open(path).map_err(|error| format!("cannot open {path}: {error}"))?;
    let log = FileDisk::open(format!("{path}-wal"))?;
    Ok(Tree::open(disk, log)?)
}

fn number(text: &str) -> Result<u64, AnyError> {
    text.parse()
        .map_err(|_| format!("{text:?} is not a whole number from 0 to {}", u64::MAX).into())
}
