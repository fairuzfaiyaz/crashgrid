//! Tiny command for trying the page layer by hand: one note per page.

use std::process::ExitCode;

use crashgrid::disk::FileDisk;
use crashgrid::page::{PAYLOAD_SIZE, Page};
use crashgrid::pager::Pager;

const USAGE: &str = "usage:\n  crashgrid add <file> <text>\n  crashgrid list <file>";

/// A note is stored as a 2-byte length followed by UTF-8 text.
const MAX_NOTE: usize = PAYLOAD_SIZE - 2;

type AnyError = Box<dyn std::error::Error>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["add", path, text] => add(path, text),
        ["list", path] => list(path),
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn add(path: &str, text: &str) -> Result<(), AnyError> {
    if text.len() > MAX_NOTE {
        return Err(format!("a note can be at most {MAX_NOTE} bytes").into());
    }
    let mut page = Page::default();
    page.payload_mut()[..2].copy_from_slice(&(text.len() as u16).to_le_bytes());
    page.payload_mut()[2..2 + text.len()].copy_from_slice(text.as_bytes());

    let mut pager = Pager::open(FileDisk::open(path)?)?;
    let id = pager.allocate()?;
    pager.write(id, &page)?;
    pager.sync()?;
    println!("saved on page {id}");
    Ok(())
}

fn list(path: &str) -> Result<(), AnyError> {
    if !std::path::Path::new(path).exists() {
        return Err(format!("{path} does not exist").into());
    }
    let mut pager = Pager::open(FileDisk::open(path)?)?;
    for id in pager.page_ids()? {
        let page = pager.read(id)?;
        let payload = page.payload();
        let length = usize::from(u16::from_le_bytes([payload[0], payload[1]]));
        let text = payload.get(2..2 + length).ok_or("bad note length")?;
        println!("page {id}: {}", std::str::from_utf8(text)?);
    }
    Ok(())
}
