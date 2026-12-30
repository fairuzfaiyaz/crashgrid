//! The crash tester as a page in your browser.
//!
//! A tiny web server that only this computer can reach. Every request carries
//! the whole script, and everything runs on pretend disks, so the server keeps
//! nothing in memory between requests and never touches a file.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use crate::crash::{Inspection, PageState, Recording, Verdict};
use crate::log;
use crate::node::{Kind, Node};
use crate::page::PAGE_SIZE;
use crate::pager::PageId;
use crate::rules::Rules;
use crate::script;
use crate::sim::{Change, Event, File, Outcome, SimDisk};
use crate::tree::Tree;

const PAGE: &str = include_str!("window.html");
const MAX_HEADERS: u64 = 16 * 1024;
const MAX_BODY: usize = 64 * 1024;

/// Answers requests until the program is stopped.
pub fn serve(listener: &TcpListener) -> io::Result<()> {
    let host = listener.local_addr()?.to_string();
    for stream in listener.incoming() {
        let host = host.clone();
        // A browser may open connections that it does not use yet, so each one
        // gets its own thread. A broken connection only affects itself.
        thread::spawn(move || {
            if let Ok(stream) = stream {
                let _ = answer(stream, &host);
            }
        });
    }
    Ok(())
}

struct Request {
    method: String,
    path: String,
    query: String,
    host: String,
    origin: Option<String>,
    body: String,
}

fn answer(mut stream: TcpStream, host: &str) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let Some(request) = read_request(&stream)? else {
        return Ok(());
    };
    // Other websites open in the same browser must not use this server.
    let same_origin = request
        .origin
        .as_ref()
        .is_none_or(|origin| *origin == format!("http://{host}"));
    let (status, kind, body) = if request.host != host || !same_origin {
        ("403 Forbidden", "text/plain", "not allowed".to_string())
    } else {
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/") => ("200 OK", "text/html", PAGE.to_string()),
            ("POST", "/run") => json_answer(run(&request)),
            ("POST", "/inspect") => json_answer(inspect(&request)),
            _ => ("404 Not Found", "text/plain", "not found".to_string()),
        }
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}; charset=utf-8\r\n\
         Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Returns `None` if the connection was closed without a request.
fn read_request(stream: &TcpStream) -> io::Result<Option<Request>> {
    let mut reader = BufReader::new(stream);
    let mut lines = Vec::new();
    let mut headers = reader.by_ref().take(MAX_HEADERS);
    loop {
        let mut line = String::new();
        if headers.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        lines.push(line.to_string());
    }
    let header = |name: &str| {
        lines.iter().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name)
                .then(|| value.trim().to_string())
        })
    };
    let length = header("content-length").map_or(Ok(0), |length| length.parse::<usize>());
    let length = length.map_err(io::Error::other)?;
    if length > MAX_BODY {
        return Err(io::Error::other("the script is too long"));
    }

    let mut words = lines.first().map_or("", String::as_str).split(' ');
    let method = words.next().unwrap_or_default().to_string();
    let target = words.next().unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (path, query) = (path.to_string(), query.to_string());
    let (host, origin) = (header("host").unwrap_or_default(), header("origin"));

    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let body = String::from_utf8(body).map_err(io::Error::other)?;
    Ok(Some(Request {
        method,
        path,
        query,
        host,
        origin,
        body,
    }))
}

fn json_answer(result: Result<String, String>) -> (&'static str, &'static str, String) {
    let body = result.unwrap_or_else(|error| format!("{{\"error\":{}}}", quote(&error)));
    ("200 OK", "application/json", body)
}

/// The values of `name` in a query like `without=a&without=b`.
fn values<'a>(query: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(move |(key, _)| *key == name)
        .map(|(_, value)| value)
}

fn record(
    request: &Request,
    after_each: impl FnMut(&script::Line, &mut Tree<SimDisk>) -> crate::pager::Result<()>,
) -> Result<Recording, String> {
    let mut rules = Rules::default();
    for name in values(&request.query, "without") {
        if !rules.switch_off(name) {
            return Err("unknown rule".into());
        }
    }
    let script = script::parse(&request.body)?;
    Recording::new(&script, rules, after_each).map_err(|error| error.to_string())
}

/// Runs the script and tests every crash.
fn run(request: &Request) -> Result<String, String> {
    let mut steps = Vec::new();
    let recording = record(request, |line, tree| {
        let changed: Vec<PageId> = tree.changed_ids().collect();
        let mut nodes = Vec::new();
        tree.walk(|id, level, node| {
            nodes.push(node_json(id, level, node, changed.contains(&id)));
        })?;
        steps.push(format!(
            "{{\"line\":{},\"nodes\":{}}}",
            line.number,
            list(nodes)
        ));
        Ok(())
    })?;

    let events = recording.events.iter().map(event_json);
    let ends = recording.commit_ends().map(|end| end.to_string());
    let outcomes = Outcome::ALL.iter().map(|outcome| quote(&outcome.name()));
    let grid = recording.test_all();
    let columns = grid.iter().map(|column| {
        list(column.iter().map(|verdict| match verdict {
            Verdict::Survived(_) => "0".into(),
            Verdict::Failed(_) => "1".into(),
        }))
    });
    Ok(format!(
        "{{\"steps\":{},\"events\":{},\"commits\":{},\"outcomes\":{},\"grid\":{}}}",
        list(steps),
        list(events),
        list(ends),
        list(outcomes),
        list(columns)
    ))
}

/// Explains one square of the grid.
fn inspect(request: &Request) -> Result<String, String> {
    let number = |name| {
        let value = values(&request.query, name).next()?;
        value.parse::<usize>().ok()
    };
    let recording = record(request, |_, _| Ok(()))?;
    let event = number("event").filter(|&event| event < recording.events.len());
    let outcome = number("outcome").and_then(|index| Outcome::ALL.get(index));
    let (Some(event), Some(&outcome)) = (event, outcome) else {
        return Err("there is no such crash".into());
    };

    let Inspection {
        verdict,
        finished,
        under_way,
        pages_after_crash,
        pages_after_recovery,
        log_pages,
        log_size,
    } = recording.inspect(event, outcome);

    let should = match (finished, under_way) {
        (0, false) => "No commit had started, so the database should be empty.".to_string(),
        (0, true) => {
            "Commit 1 was under way, so it should be there completely or not at all.".to_string()
        }
        (1, false) => "Commit 1 had finished, so all of it should be there.".to_string(),
        (n, false) => format!(
            "{} had finished, so all of them should be there.",
            commits(n)
        ),
        (n, true) => format!(
            "{} had finished. Commit {} was under way, so it should be there completely \
             or not at all.",
            commits(n),
            n + 1
        ),
    };
    let log = match (log_size, log_pages) {
        (0, _) => "The log was empty.".to_string(),
        (_, None) => "The log was incomplete.".to_string(),
        (_, Some(1)) => "The log held a complete commit with 1 page.".to_string(),
        (_, Some(pages)) => format!("The log held a complete commit with {pages} pages."),
    };
    let (survived, result, again) = match verdict {
        Verdict::Survived(0) => (true, "The database is empty, which is right.".into(), None),
        Verdict::Survived(n) => (true, format!("{} there, all complete.", are(n)), None),
        Verdict::Failed(failure) => {
            let again = failure.during_recovery.map(|(changes, outcome)| {
                format!(
                    "The first recovery worked, but it was not safe against a second power \
                     failure. The damage shown here comes from one after {changes} of its \
                     changes. {}",
                    outcome.explain()
                )
            });
            (false, failure.problem.to_string(), again)
        }
    };
    Ok(format!(
        "{{\"survived\":{survived},\"happened\":{},\"arrived\":{},\"log\":{},\"should\":{},\
         \"result\":{},\"again\":{},\"crashed\":{},\"recovered\":{}}}",
        quote(&describe(&recording.events[event])),
        quote(outcome.explain()),
        quote(&log),
        quote(&should),
        quote(&result),
        again.map_or("null".into(), |text| quote(&text)),
        list(pages_after_crash.into_iter().map(page_json)),
        list(pages_after_recovery.into_iter().map(page_json)),
    ))
}

fn commits(count: usize) -> String {
    match count {
        1 => "Commit 1".into(),
        2 => "Commits 1 and 2".into(),
        n => format!("Commits 1 to {n}"),
    }
}

fn are(count: usize) -> String {
    match count {
        1 => "Commit 1 is".into(),
        n => format!("{} are", commits(n)),
    }
}

fn node_json(id: PageId, level: usize, node: &Node, changed: bool) -> String {
    let len = node.len();
    // Keys can be larger than JavaScript's numbers allow, so send them as text.
    let key = |position: Option<usize>| match position {
        Some(position) if position < len => quote(&node.entry(position).0.to_string()),
        _ => "null".into(),
    };
    let children = match node.kind() {
        Kind::Leaf => "null".into(),
        Kind::Inner => list(node.entries().map(|(_, child)| child.to_string())),
    };
    format!(
        "{{\"id\":{id},\"level\":{level},\"len\":{len},\"first\":{},\"last\":{},\
         \"changed\":{changed},\"children\":{children}}}",
        key(Some(0)),
        key(len.checked_sub(1)),
    )
}

fn event_json(event: &Event) -> String {
    let kind = match (&event.change, event.file) {
        (Change::Sync, File::Log) => "log-sync",
        (Change::Sync, File::Database) => "database-sync",
        (Change::Resize(_), _) => "clear",
        (Change::Write { .. }, File::Log) => "log",
        (Change::Write { .. }, File::Database) => "database",
    };
    format!(
        "{{\"kind\":\"{kind}\",\"text\":{}}}",
        quote(&describe(event))
    )
}

fn describe(event: &Event) -> String {
    match (&event.change, event.file) {
        (Change::Sync, File::Log) => "The log was synced".into(),
        (Change::Sync, File::Database) => "The database was synced".into(),
        (Change::Resize(_), _) => "The log was emptied".into(),
        (Change::Write { offset, .. }, File::Database) => {
            format!(
                "Page {} was written to the database",
                offset / PAGE_SIZE as u64
            )
        }
        (Change::Write { offset: 0, .. }, File::Log) => "A new log was started".into(),
        (Change::Write { data, .. }, File::Log) => match log::page_id_of_record(data) {
            Some(id) => format!("Page {id} was copied to the log"),
            None => "The log's checksum was written".into(),
        },
    }
}

fn page_json(state: PageState) -> String {
    let name = match state {
        PageState::Fine => "fine",
        PageState::Old => "old",
        PageState::New => "new",
        PageState::Damaged => "damaged",
        PageState::Missing => "missing",
        PageState::Wrong => "wrong",
    };
    format!("\"{name}\"")
}

/// Joins JSON values into a JSON list.
fn list(items: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(","))
}

/// Writes text as a JSON string.
fn quote(text: &str) -> String {
    let mut quoted = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            c if c.is_control() => quoted.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_safe_inside_json() {
        assert_eq!(quote("a \"b\" \\ \n"), r#""a \"b\" \\ \u000a""#);
    }
}
