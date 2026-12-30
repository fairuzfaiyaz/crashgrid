//! A list of commands to run against the database, written as text.
//!
//! ```text
//! put 5 500       store one key
//! fill 1 300      store keys 1 to 300, each with itself as the value
//! fill 1 300 9    the same, but each value is its key plus 9
//! commit
//! # a comment
//! ```

use crate::disk::Disk;
use crate::pager::Result;
use crate::tree::Tree;

/// Limits that keep a full crash test fast enough to wait for.
const MAX_COMMANDS: usize = 60;
const MAX_PUTS: u64 = 5_000;

/// Creates a database, makes its tree split, then changes every value.
pub const EXAMPLE: &str = "\
fill 1 200
commit
fill 201 600
commit
fill 1 600 1000
commit
";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Put { key: u64, value: u64 },
    Fill { first: u64, last: u64, add: u64 },
    Commit,
}

impl Command {
    /// The keys and values this command stores.
    pub fn puts(&self) -> impl Iterator<Item = (u64, u64)> {
        let (keys, value_of): (_, Box<dyn Fn(u64) -> u64>) = match *self {
            Self::Put { key, value } => (Some(key..=key), Box::new(move |_| value)),
            Self::Fill { first, last, add } => (Some(first..=last), Box::new(move |key| key + add)),
            Self::Commit => (None, Box::new(|key| key)),
        };
        keys.into_iter()
            .flatten()
            .map(move |key| (key, value_of(key)))
    }

    pub fn run<D: Disk>(&self, tree: &mut Tree<D>) -> Result<()> {
        if *self == Self::Commit {
            return tree.commit();
        }
        self.puts()
            .try_for_each(|(key, value)| tree.put(key, value))
    }
}

/// One command, with the number of the line it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub number: usize,
    pub command: Command,
}

/// Reads a script. An error says which line is wrong and why.
pub fn parse(text: &str) -> std::result::Result<Vec<Line>, String> {
    let mut lines = Vec::new();
    let mut puts = 0_u64;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let line = line.split('#').next().unwrap_or_default();
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        let command = parse_command(&words).map_err(|why| format!("line {number}: {why}"))?;
        if let Command::Fill { first, last, .. } = command {
            puts = puts.saturating_add(last - first).saturating_add(1);
        } else if command != Command::Commit {
            puts = puts.saturating_add(1);
        }
        if puts > MAX_PUTS {
            return Err(format!(
                "line {number}: a script can store at most {MAX_PUTS} keys"
            ));
        }
        lines.push(Line { number, command });
        if lines.len() > MAX_COMMANDS {
            return Err(format!("a script can have at most {MAX_COMMANDS} commands"));
        }
    }
    Ok(lines)
}

fn parse_command(words: &[&str]) -> std::result::Result<Command, String> {
    match words {
        ["put", key, value] => Ok(Command::Put {
            key: number(key)?,
            value: number(value)?,
        }),
        ["fill", first, last] => fill(first, last, "0"),
        ["fill", first, last, add] => fill(first, last, add),
        ["commit"] => Ok(Command::Commit),
        _ => Err("expected `put KEY VALUE`, `fill FIRST LAST` or `commit`".into()),
    }
}

fn fill(first: &str, last: &str, add: &str) -> std::result::Result<Command, String> {
    let (first, last, add) = (number(first)?, number(last)?, number(add)?);
    if first > last {
        return Err(format!("{first} is after {last}"));
    }
    if last.checked_add(add).is_none() {
        return Err("the values would be too large".into());
    }
    Ok(Command::Fill { first, last, add })
}

fn number(word: &str) -> std::result::Result<u64, String> {
    word.parse()
        .map_err(|_| format!("`{word}` is not a whole number"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_is_read_line_by_line() {
        let lines = parse("put 1 10 # ten\n\n  fill 2 4 5\ncommit").unwrap();
        let numbers: Vec<usize> = lines.iter().map(|line| line.number).collect();
        assert_eq!(numbers, [1, 3, 4]);
        let puts: Vec<_> = lines.iter().flat_map(|line| line.command.puts()).collect();
        assert_eq!(puts, [(1, 10), (2, 7), (3, 8), (4, 9)]);
    }

    #[test]
    fn mistakes_name_the_line() {
        let too_big = format!("fill 1 1 {}", u64::MAX);
        for bad in [
            "drop",
            "put 1",
            "put x 1",
            "fill 5 1",
            "fill 0 9999999",
            &too_big,
        ] {
            let error = parse(&format!("commit\n{bad}")).unwrap_err();
            assert!(error.starts_with("line 2:"), "{bad}: {error}");
        }
        assert!(parse(&"commit\n".repeat(MAX_COMMANDS + 1)).is_err());
        parse(&format!("fill 0 {}", u64::MAX)).unwrap_err();
    }

    #[test]
    fn the_example_is_valid() {
        assert_eq!(parse(EXAMPLE).unwrap().len(), 6);
    }
}
