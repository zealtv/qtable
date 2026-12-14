//! A stub HTTP server for the OSCQuery fetch tests: it listens on 127.0.0.1 port 0, answers each
//! request from a table of canned replies, and records every request it saw. It speaks just enough
//! HTTP for the reader, and deliberately breaks the protocol when a test asks it to.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// How the stub answers one request target.
#[derive(Clone)]
pub enum Reply {
    /// `200 OK` with a `Content-Length` body.
    Json(String),
    /// `200 OK`, the body in chunks of this many bytes.
    Chunked(String, usize),
    /// `200 OK` with no length: the body ends when the connection closes.
    UntilClose(String),
    /// A status other than 200, with an empty body.
    Status(u16, &'static str),
    /// Exactly these bytes, whatever they are, then close.
    Raw(Vec<u8>),
    /// Accept the request, send nothing, and hold the connection open this long.
    Silent(Duration),
    /// Send the head and the first bytes of the body, then hold the connection open this long.
    Stall(String, Duration),
    /// A correct reply sent one byte at a time with this pause between bytes: every read gets
    /// data soon, and only a limit on the whole exchange stops it.
    Drip(String, Duration),
    /// A correct reply preceded by a `100 Continue` and with a byte order mark before the body.
    Interim(String),
}

/// One request the stub received.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub request_line: String,
    pub headers: Vec<(String, String)>,
}

impl Seen {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub struct Stub {
    pub addr: SocketAddr,
    seen: Arc<Mutex<Vec<Seen>>>,
    replies: Arc<Mutex<HashMap<String, Reply>>>,
    _server: JoinHandle<()>,
}

impl Stub {
    /// Start a stub with no replies; a request for a target it has no reply for gets `404`.
    pub fn start() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the stub server");
        let addr = listener.local_addr().expect("the stub's address");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let replies: Arc<Mutex<HashMap<String, Reply>>> = Arc::new(Mutex::new(HashMap::new()));
        let server = {
            let (seen, replies) = (seen.clone(), replies.clone());
            thread::spawn(move || {
                // One thread per connection, so a stalled reply never blocks the next request.
                for stream in listener.incoming().flatten() {
                    let (seen, replies) = (seen.clone(), replies.clone());
                    thread::spawn(move || serve(stream, &seen, &replies));
                }
            })
        };
        Stub {
            addr,
            seen,
            replies,
            _server: server,
        }
    }

    /// The root URL, `http://127.0.0.1:<port>/`.
    pub fn url(&self) -> String {
        format!("http://{}/", self.addr)
    }

    /// The URL of another path.
    pub fn url_at(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    pub fn reply(&self, target: &str, reply: Reply) -> &Stub {
        self.replies
            .lock()
            .unwrap()
            .insert(target.to_string(), reply);
        self
    }

    /// Serve a tree at `/` and a `HOST_INFO` object at `/?HOST_INFO`.
    pub fn serve_server(&self, tree: &str, host_info: &str) -> &Stub {
        self.reply("/", Reply::Json(tree.to_string()))
            .reply("/?HOST_INFO", Reply::Json(host_info.to_string()))
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    /// The request lines seen, in order.
    pub fn request_lines(&self) -> Vec<String> {
        self.seen().into_iter().map(|s| s.request_line).collect()
    }
}

fn serve(stream: TcpStream, seen: &Mutex<Vec<Seen>>, replies: &Mutex<HashMap<String, Reply>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut reader = BufReader::new(stream.try_clone().expect("clone the stream"));
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let request_line = request_line.trim_end().to_string();
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.to_string(), value.trim().to_string()));
        }
    }
    let target = request_line.split(' ').nth(1).unwrap_or("").to_string();
    seen.lock().unwrap().push(Seen {
        request_line,
        headers,
    });
    let reply = replies
        .lock()
        .unwrap()
        .get(&target)
        .cloned()
        .unwrap_or(Reply::Status(404, "Not Found"));
    let mut out = stream;
    let _ = respond(&mut out, reply);
    let _ = out.flush();
}

fn respond(out: &mut TcpStream, reply: Reply) -> std::io::Result<()> {
    match reply {
        Reply::Json(body) => {
            write!(
                out,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n",
                body.len()
            )?;
            out.write_all(body.as_bytes())
        }
        Reply::Chunked(body, size) => {
            write!(
                out,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                 Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
            )?;
            for chunk in body.as_bytes().chunks(size) {
                write!(out, "{:x}\r\n", chunk.len())?;
                out.write_all(chunk)?;
                out.write_all(b"\r\n")?;
            }
            out.write_all(b"0\r\n\r\n")
        }
        Reply::UntilClose(body) => {
            out.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")?;
            out.write_all(body.as_bytes())
        }
        Reply::Status(code, reason) => write!(
            out,
            "HTTP/1.1 {code} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ),
        Reply::Raw(bytes) => out.write_all(&bytes),
        Reply::Silent(hold) => {
            thread::sleep(hold);
            Ok(())
        }
        Reply::Drip(body, pause) => {
            write!(
                out,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )?;
            for byte in body.bytes() {
                out.write_all(&[byte])?;
                out.flush()?;
                thread::sleep(pause);
            }
            Ok(())
        }
        Reply::Interim(body) => {
            let body = format!("\u{feff}{body}");
            write!(
                out,
                "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n",
                body.len()
            )?;
            out.write_all(body.as_bytes())
        }
        Reply::Stall(body, hold) => {
            write!(
                out,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len() + 100
            )?;
            out.write_all(body.as_bytes())?;
            out.flush()?;
            thread::sleep(hold);
            Ok(())
        }
    }
}
