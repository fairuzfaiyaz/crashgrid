//! A small command for trying the database by hand. Keys and values are numbers.

use std::process::ExitCode;

use crashgrid::disk::FileDisk;
use crashgrid::tree::Tree;

const USAGE: &str = "usage:
  crashgrid put <file> <key> <value>
  crashgrid get <file> <key>
  crashgrid list <file>
  crashgrid fill <file> <count>    store keys 1 to <count>";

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
        _ => return Err(USAGE.into()),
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
