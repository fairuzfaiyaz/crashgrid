//! Talks to the window's web server the way a browser does.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;

use crashgrid::script::EXAMPLE;
use crashgrid::window;

fn start() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || window::serve(&listener));
    address
}

fn send(address: SocketAddr, first_line: &str, headers: &str, body: &str) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    let length = body.len();
    write!(
        stream,
        "{first_line} HTTP/1.1\r\n{headers}Content-Length: {length}\r\n\r\n{body}"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
fn the_page_and_its_data_are_served() {
    let address = start();
    let host = format!("Host: {address}\r\n");

    let page = send(address, "GET /", &host, "");
    assert!(page.starts_with("HTTP/1.1 200") && page.contains("<title>crashgrid"));
    let example = EXAMPLE.replace('\n', "\\n");
    assert!(page.contains(&example), "the page starts with the example");

    let safe = send(address, "POST /run", &host, EXAMPLE);
    assert!(safe.contains("\"grid\":[[0,") && !safe.contains(",1,0"));

    let look = "POST /inspect?event=2&outcome=1&without=write-log";
    let broken = send(address, look, &host, EXAMPLE);
    assert!(broken.contains("\"survived\":"));

    let mistake = send(address, "POST /run", &host, "drop everything");
    assert!(mistake.contains("{\"error\":\"line 1:"));
    let nowhere = send(address, "POST /inspect?event=99999&outcome=0", &host, "");
    assert!(nowhere.contains("no such crash"));
    assert!(send(address, "GET /other", &host, "").starts_with("HTTP/1.1 404"));
}

#[test]
fn other_websites_are_refused() {
    let address = start();
    let foreign_origin = format!("Host: {address}\r\nOrigin: http://example.com\r\n");
    for headers in ["Host: example.com\r\n", &foreign_origin] {
        let answer = send(address, "POST /run", headers, "commit");
        assert!(answer.starts_with("HTTP/1.1 403"), "{headers}");
    }
}
