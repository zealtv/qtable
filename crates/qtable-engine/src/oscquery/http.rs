//! A minimal blocking HTTP/1.1 GET over `std::net`, enough to read an OSCQuery server.
//!
//! One request per connection (`Connection: close`), plain `http://` only, no redirects, no
//! compression, no keep-alive, no TLS. Every step is bounded: name resolution, connecting, reading
//! and writing share one deadline ([`Limits::timeout`], at most a day), the status line and headers
//! are bounded by [`Limits::max_head`], and the body by [`Limits::max_body`] (a longer
//! `Content-Length` is refused before reading it). Replies it cannot trust are refused with a named
//! error rather than guessed at: a bad status line, a header without a colon, conflicting
//! `Content-Length`s, an unknown `Transfer-Encoding`, a body that ends before its declared length.
//! A non-200 status is reported as that status even when its headers are odd, and `1xx` interim
//! replies are skipped.

use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use super::Limits;

/// The longest time one request may take, whatever [`Limits::timeout`] says. It keeps the
/// deadline arithmetic from overflowing on a huge caller value.
const MAX_TIMEOUT: Duration = Duration::from_secs(24 * 60 * 60);

/// The longest piece of server text an error message quotes.
const SHOWN: usize = 80;

/// `text` cut to [`SHOWN`] characters, for an error message.
fn shown(text: &str) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(SHOWN).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// A parsed `http://host[:port][/path]` URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpUrl {
    /// The host as written, with `[` `]` around an IPv6 literal.
    pub host: String,
    /// The port, 80 when the URL gives none.
    pub port: u16,
    /// The path, `/` when the URL gives none. Sent as written.
    pub path: String,
}

impl HttpUrl {
    /// Parse a URL. Only `http://` is supported, and a query or fragment is refused: the importer
    /// adds `?HOST_INFO` itself, and a server reads the path as an OSC address.
    pub fn parse(text: &str) -> Result<HttpUrl, HttpError> {
        let bad = |why: &str| HttpError::BadUrl(format!("{:?}: {why}", shown(text)));
        let text_trimmed = text.trim();
        if text_trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(bad("spaces and control characters are not allowed"));
        }
        let Some((scheme, rest)) = text_trimmed.split_once("://") else {
            return Err(bad("expected http://host:port/"));
        };
        if scheme.eq_ignore_ascii_case("https") {
            return Err(bad("https is not supported (no TLS); use an http:// URL"));
        }
        if !scheme.eq_ignore_ascii_case("http") {
            return Err(bad("only http:// URLs are supported"));
        }
        if rest.contains(['?', '#']) {
            return Err(bad("a query or fragment is not allowed"));
        }
        let (authority, path) = match rest.find('/') {
            Some(slash) => (&rest[..slash], &rest[slash..]),
            None => (rest, "/"),
        };
        if authority.contains('@') {
            return Err(bad("credentials in a URL are not supported"));
        }
        let (host, port) = split_authority(authority).map_err(bad)?;
        Ok(HttpUrl {
            host: host.to_string(),
            port,
            path: path.to_string(),
        })
    }

    /// The `Host` header value: the port is left out when it is 80.
    fn host_header(&self) -> String {
        if self.port == 80 {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    /// The host without the brackets of an IPv6 literal, for name resolution.
    fn bare_host(&self) -> &str {
        self.host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .unwrap_or(&self.host)
    }
}

impl fmt::Display for HttpUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "http://{}:{}{}", self.host, self.port, self.path)
    }
}

const BAD_PORT: &str = "the port is not a number from 1 to 65535";

fn split_authority(authority: &str) -> Result<(&str, u16), &'static str> {
    let (host, port_text) = if let Some(after) = authority.strip_prefix('[') {
        let Some(close) = after.find(']') else {
            return Err("an IPv6 address needs a closing ]");
        };
        check_ipv6(&after[..close])?;
        let host = &authority[..close + 2];
        match &after[close + 1..] {
            "" => (host, None),
            tail => match tail.strip_prefix(':') {
                Some(port) => (host, Some(port)),
                None => return Err("unexpected text after the IPv6 address"),
            },
        }
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    if host.is_empty() || host == "[]" {
        return Err("the host is missing");
    }
    if !host.starts_with('[') && host.contains(['[', ']']) {
        return Err("brackets are only for an IPv6 address");
    }
    let port = match port_text {
        None => 80,
        Some(text) => parse_port(text)?,
    };
    Ok((host, port))
}

/// The inside of `[...]`: an IPv6 address with an optional `%zone`.
fn check_ipv6(inside: &str) -> Result<(), &'static str> {
    let (address, zone) = match inside.split_once('%') {
        Some((address, zone)) => (address, Some(zone)),
        None => (inside, None),
    };
    if address.parse::<Ipv6Addr>().is_err() {
        return Err("the brackets must hold an IPv6 address");
    }
    let zone_ok = |zone: &str| {
        !zone.is_empty()
            && zone
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    };
    if zone.is_some_and(|zone| !zone_ok(zone)) {
        return Err("the IPv6 zone is not a name");
    }
    Ok(())
}

/// A port written as plain decimal digits, 1 to 65535, with no sign and no leading zero.
fn parse_port(text: &str) -> Result<u16, &'static str> {
    if text.is_empty()
        || text.len() > 5
        || text.starts_with('0')
        || !text.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(BAD_PORT);
    }
    text.parse::<u16>().map_err(|_| BAD_PORT)
}

/// What a successful GET gave back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    /// The server address the connection reached, for "the HTTP server's network address".
    pub peer: SocketAddr,
    pub body: String,
}

/// Why a GET failed.
#[derive(Debug)]
pub enum HttpError {
    BadUrl(String),
    /// The host name did not resolve.
    Resolve(String, io::Error),
    /// No address of the host accepted a connection.
    Connect(String, io::Error),
    /// A read or write failed partway.
    Io(&'static str, io::Error),
    /// The exchange took longer than the time limit.
    TimedOut(Duration),
    /// The reply is not valid HTTP/1.x, or says something this client cannot follow.
    Malformed(String),
    /// A status other than 200.
    Status(u16, String),
    /// The reply body is longer than the limit.
    TooLarge(usize),
    /// The body ended before its declared length.
    Truncated,
    /// The body is not UTF-8 text.
    NotUtf8,
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HttpError::BadUrl(why) => write!(f, "bad URL {why}"),
            HttpError::Resolve(host, e) => write!(f, "cannot find host {host}: {e}"),
            HttpError::Connect(host, e) => write!(f, "cannot connect to {host}: {e}"),
            HttpError::Io(stage, e) => write!(f, "network error while {stage}: {e}"),
            HttpError::TimedOut(limit) => {
                write!(f, "the server took longer than {} s", limit.as_secs_f32())
            }
            HttpError::Malformed(why) => write!(f, "malformed HTTP reply: {why}"),
            HttpError::Status(code, reason) if reason.is_empty() => {
                write!(f, "the server answered HTTP {code}")
            }
            HttpError::Status(code, reason) => {
                write!(f, "the server answered HTTP {code} {reason}")
            }
            HttpError::TooLarge(limit) => {
                write!(f, "the reply is larger than the {limit}-byte limit")
            }
            HttpError::Truncated => write!(f, "the reply ended before its declared length"),
            HttpError::NotUtf8 => write!(f, "the reply is not UTF-8 text"),
        }
    }
}

impl std::error::Error for HttpError {}

/// Whether `address` is one of this machine's own, so a server advertised there can be asked at
/// the loopback instead: a socket can be bound to it. Binding to another host's address fails,
/// and so does any bind where sockets are refused (a sandbox), which leaves the address as it is.
/// Nothing is sent.
pub fn is_own_address(address: std::net::Ipv4Addr) -> bool {
    address.is_loopback() || std::net::UdpSocket::bind((address, 0)).is_ok()
}

/// `GET <path>` from `url`'s server, where `target` is the request target (the URL's path, or the
/// path with a query). A 200 reply gives its body as text.
pub fn get(url: &HttpUrl, target: &str, limits: &Limits) -> Result<Response, HttpError> {
    if target.is_empty()
        || !target.starts_with('/')
        || target.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(HttpError::BadUrl(format!(
            "{:?}: not a request target",
            shown(target)
        )));
    }
    let timeout = limits.timeout.min(MAX_TIMEOUT);
    let deadline = Instant::now() + timeout;
    let stream = connect(url, limits, deadline)?;
    let peer = stream
        .peer_addr()
        .map_err(|e| HttpError::Io("reading the peer address", e))?;
    let mut stream = Deadline {
        stream,
        deadline,
        limit: timeout,
    };
    let request = format!(
        "GET {target} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nUser-Agent: qtable\r\n\
         Connection: close\r\n\r\n",
        url.host_header()
    );
    stream
        .write_all(request.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|e| classify("sending the request", e, limits))?;
    let mut reader = BufReader::new(stream);
    let body = decode_body(read_response(&mut reader, limits)?)?;
    Ok(Response { peer, body })
}

/// The body as text; HTTP gives it no charset this client honours, and JSON is UTF-8.
fn decode_body(body: Vec<u8>) -> Result<String, HttpError> {
    String::from_utf8(body).map_err(|_| HttpError::NotUtf8)
}

/// Run `work` on its own thread and wait at most `within` for its answer. `None` when time ran
/// out; the thread is left to finish by itself. Name lookups can block far past any socket
/// timeout, which is why they run here.
fn run_within<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    within: Duration,
) -> Option<io::Result<T>> {
    let (send, receive) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("oscquery-resolve".into())
        .spawn(move || {
            let _ = send.send(work());
        });
    if let Err(error) = spawned {
        return Some(Err(error));
    }
    receive.recv_timeout(within).ok().map(Ok)
}

fn resolve(
    url: &HttpUrl,
    limits: &Limits,
    deadline: Instant,
) -> Result<Vec<SocketAddr>, HttpError> {
    let host = url.bare_host().to_string();
    let port = url.port;
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let remaining = deadline.saturating_duration_since(Instant::now());
    let lookup = {
        let host = host.clone();
        move || {
            (host.as_str(), port)
                .to_socket_addrs()
                .map(Iterator::collect::<Vec<_>>)
        }
    };
    match run_within(lookup, remaining) {
        None => Err(HttpError::TimedOut(limits.timeout)),
        Some(Err(spawn_error)) => Err(HttpError::Resolve(url.host.clone(), spawn_error)),
        Some(Ok(Err(error))) => Err(HttpError::Resolve(url.host.clone(), error)),
        Some(Ok(Ok(addrs))) => Ok(addrs),
    }
}

fn connect(url: &HttpUrl, limits: &Limits, deadline: Instant) -> Result<TcpStream, HttpError> {
    let addrs = resolve(url, limits, deadline)?;
    let mut last = None;
    for (index, addr) in addrs.iter().enumerate() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(HttpError::TimedOut(limits.timeout));
        }
        // Each address gets an equal share of what is left, so a first address that never
        // answers cannot use the whole budget.
        let left = u32::try_from(addrs.len() - index).unwrap_or(u32::MAX);
        let share = (remaining / left)
            .max(Duration::from_millis(1))
            .min(remaining);
        match TcpStream::connect_timeout(addr, share) {
            Ok(stream) => {
                // Small request, small replies: send at once.
                let _ = stream.set_nodelay(true);
                return Ok(stream);
            }
            Err(e) => last = Some(e),
        }
    }
    let error = last.unwrap_or_else(|| io::Error::other("the host has no addresses"));
    if error.kind() == io::ErrorKind::TimedOut {
        return Err(HttpError::TimedOut(limits.timeout));
    }
    Err(HttpError::Connect(
        format!("{}:{}", url.host, url.port),
        error,
    ))
}

fn classify(stage: &'static str, error: io::Error, limits: &Limits) -> HttpError {
    match error.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => HttpError::TimedOut(limits.timeout),
        _ => HttpError::Io(stage, error),
    }
}

/// A stream whose every read and write is cut off at one deadline for the whole exchange, so a
/// server that trickles bytes cannot hold the caller past it.
struct Deadline {
    stream: TcpStream,
    deadline: Instant,
    limit: Duration,
}

impl Deadline {
    fn remaining(&self) -> io::Result<Duration> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("past the {} s limit", self.limit.as_secs_f32()),
            ))
        } else {
            Ok(remaining)
        }
    }
}

impl Read for Deadline {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(Some(self.remaining()?))?;
        self.stream.read(buf)
    }
}

impl Write for Deadline {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(Some(self.remaining()?))?;
        self.stream.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// How the headers say the body is framed.
#[derive(Default)]
struct Framing {
    content_length: Option<u64>,
    chunked: bool,
}

/// Read one HTTP response from `reader`; a 200 gives its body.
pub(super) fn read_response<R: BufRead>(
    reader: &mut R,
    limits: &Limits,
) -> Result<Vec<u8>, HttpError> {
    const HEAD: &str = "the status line and headers";
    let mut head_budget = limits.max_head;
    let (code, reason, framing) = loop {
        let status_line = read_line(reader, &mut head_budget, limits, HEAD, limits.max_head)?
            .ok_or_else(|| HttpError::Malformed("the connection closed before any reply".into()))?;
        let (code, reason) = parse_status_line(&status_line)?;
        let framing = read_headers(reader, &mut head_budget, limits);
        // An interim reply (100 Continue and the like) is followed by the real one.
        if (100..200).contains(&code) && code != 101 {
            framing?;
            continue;
        }
        break (code, reason, framing);
    };
    // The status says more than a header problem does: report a 503 as a 503.
    if code != 200 {
        return Err(HttpError::Status(code, reason));
    }
    let Framing {
        content_length,
        chunked,
    } = framing?;
    if chunked {
        // A message with both is ambiguous (RFC 9112 6.1): refuse rather than pick one.
        if content_length.is_some() {
            return Err(HttpError::Malformed(
                "both Transfer-Encoding: chunked and Content-Length".into(),
            ));
        }
        return read_chunked(reader, limits);
    }
    match content_length {
        Some(length) => {
            if length > limits.max_body as u64 {
                return Err(HttpError::TooLarge(limits.max_body));
            }
            let mut body = Vec::with_capacity(length.min(64 * 1024) as usize);
            let got = reader
                .by_ref()
                .take(length)
                .read_to_end(&mut body)
                .map_err(|e| classify("reading the reply", e, limits))?;
            if (got as u64) < length {
                return Err(HttpError::Truncated);
            }
            Ok(body)
        }
        None => read_to_close(reader, limits),
    }
}

/// The headers after a status line, up to the blank line.
fn read_headers<R: BufRead>(
    reader: &mut R,
    budget: &mut usize,
    limits: &Limits,
) -> Result<Framing, HttpError> {
    let mut framing = Framing::default();
    loop {
        let line = read_line(
            reader,
            budget,
            limits,
            "the status line and headers",
            limits.max_head,
        )?
        .ok_or_else(|| HttpError::Malformed("the headers end without a blank line".into()))?;
        if line.is_empty() {
            return Ok(framing);
        }
        if line.starts_with([' ', '\t']) {
            return Err(HttpError::Malformed("a folded header line".into()));
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(HttpError::Malformed(format!(
                "header without a colon: {:?}",
                shown(&line)
            )));
        };
        let value = value.trim();
        if name.is_empty() || name.contains(|c: char| c.is_whitespace()) {
            return Err(HttpError::Malformed(format!(
                "bad header name {:?}",
                shown(name)
            )));
        }
        if name.eq_ignore_ascii_case("content-length") {
            let length: u64 = value
                .parse()
                .ok()
                .filter(|_| value.bytes().all(|b| b.is_ascii_digit()))
                .ok_or_else(|| {
                    HttpError::Malformed(format!("bad Content-Length {:?}", shown(value)))
                })?;
            if framing
                .content_length
                .is_some_and(|earlier| earlier != length)
            {
                return Err(HttpError::Malformed(
                    "conflicting Content-Length headers".into(),
                ));
            }
            framing.content_length = Some(length);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            if value.eq_ignore_ascii_case("chunked") {
                framing.chunked = true;
            } else if !value.eq_ignore_ascii_case("identity") {
                return Err(HttpError::Malformed(format!(
                    "unsupported Transfer-Encoding {:?}",
                    shown(value)
                )));
            }
        } else if name.eq_ignore_ascii_case("content-encoding")
            && !value.eq_ignore_ascii_case("identity")
        {
            return Err(HttpError::Malformed(format!(
                "unsupported Content-Encoding {:?}",
                shown(value)
            )));
        }
    }
}

fn parse_status_line(line: &str) -> Result<(u16, String), HttpError> {
    let bad = || HttpError::Malformed(format!("bad status line {:?}", shown(line)));
    let mut parts = line.splitn(3, ' ');
    let version = parts.next().ok_or_else(bad)?;
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err(bad());
    }
    let code = parts.next().ok_or_else(bad)?;
    if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let code: u16 = code.parse().map_err(|_| bad())?;
    if !(100..=599).contains(&code) {
        return Err(bad());
    }
    Ok((code, shown(parts.next().unwrap_or("").trim())))
}

/// One line without its line ending, drawing its length from `budget`; `what` names the line, and
/// `total` the limit it counts against, in the error when it runs past the budget. Header text need not be UTF-8: invalid bytes read as
/// U+FFFD, since nothing here depends on them. `None` at a clean end of stream before any byte.
fn read_line<R: BufRead>(
    reader: &mut R,
    budget: &mut usize,
    limits: &Limits,
    what: &str,
    total: usize,
) -> Result<Option<String>, HttpError> {
    let allowed = *budget;
    let mut line = Vec::new();
    let read = reader
        // One byte past the budget tells "exactly full" from "too long".
        .by_ref()
        .take((allowed as u64).saturating_add(1))
        .read_until(b'\n', &mut line)
        .map_err(|e| classify("reading the reply", e, limits))?;
    if read == 0 {
        return Ok(None);
    }
    if read > allowed {
        return Err(HttpError::Malformed(format!(
            "{what}: over the {total}-byte limit"
        )));
    }
    *budget -= read;
    if line.pop() != Some(b'\n') {
        return Err(HttpError::Malformed("the reply ends inside a line".into()));
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    if line.iter().any(|&b| b == 0 || (b < 0x20 && b != b'\t')) {
        return Err(HttpError::Malformed(
            "a control character in the headers".into(),
        ));
    }
    Ok(Some(String::from_utf8_lossy(&line).into_owned()))
}

fn read_chunked<R: BufRead>(reader: &mut R, limits: &Limits) -> Result<Vec<u8>, HttpError> {
    let mut body = Vec::new();
    loop {
        let mut budget = 256; // the size line, with any extension
        let line = read_line(reader, &mut budget, limits, "a chunk size line", 256)?
            .ok_or(HttpError::Truncated)?;
        let size_text = line.split(';').next().unwrap_or("").trim();
        if size_text.is_empty() || !size_text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(HttpError::Malformed(format!(
                "bad chunk size {:?}",
                shown(size_text)
            )));
        }
        let size = u64::from_str_radix(size_text, 16)
            .map_err(|_| HttpError::Malformed(format!("bad chunk size {:?}", shown(size_text))))?;
        if size == 0 {
            break;
        }
        if (body.len() as u64).saturating_add(size) > limits.max_body as u64 {
            return Err(HttpError::TooLarge(limits.max_body));
        }
        let before = body.len();
        reader
            .by_ref()
            .take(size)
            .read_to_end(&mut body)
            .map_err(|e| classify("reading the reply", e, limits))?;
        if ((body.len() - before) as u64) < size {
            return Err(HttpError::Truncated);
        }
        let mut budget = 2;
        match read_line(reader, &mut budget, limits, "the end of a chunk", 2) {
            Ok(Some(rest)) if rest.is_empty() => {}
            Ok(None) => return Err(HttpError::Truncated),
            // Something other than a bare line ending after the data.
            Ok(Some(_)) | Err(HttpError::Malformed(_)) => {
                return Err(HttpError::Malformed(
                    "a chunk is not followed by CRLF".into(),
                ));
            }
            // A timeout or a failed read is what it is.
            Err(other) => return Err(other),
        }
    }
    // Trailers, up to the blank line.
    let mut budget = limits.max_head;
    loop {
        match read_line(reader, &mut budget, limits, "the trailers", limits.max_head)? {
            Some(line) if line.is_empty() => return Ok(body),
            Some(_) => {}
            None => return Err(HttpError::Truncated),
        }
    }
}

fn read_to_close<R: BufRead>(reader: &mut R, limits: &Limits) -> Result<Vec<u8>, HttpError> {
    let mut body = Vec::new();
    reader
        .by_ref()
        .take((limits.max_body as u64).saturating_add(1))
        .read_to_end(&mut body)
        .map_err(|e| classify("reading the reply", e, limits))?;
    if body.len() > limits.max_body {
        return Err(HttpError::TooLarge(limits.max_body));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This machine's address on the network, as the route to a TEST-NET address picks it (a UDP
    /// `connect` sends nothing), or None on a machine with no route off it.
    fn network_address() -> Option<std::net::Ipv4Addr> {
        let socket = std::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        socket
            .connect((std::net::Ipv4Addr::new(192, 0, 2, 1), 9))
            .ok()?;
        match socket.local_addr().ok()?.ip() {
            IpAddr::V4(address) if !address.is_loopback() && !address.is_unspecified() => {
                Some(address)
            }
            _ => None,
        }
    }

    #[test]
    fn knows_this_machines_own_addresses() {
        assert!(is_own_address(std::net::Ipv4Addr::LOCALHOST));
        // TEST-NET-1 (RFC 5737): never one of this machine's addresses.
        assert!(!is_own_address(std::net::Ipv4Addr::new(192, 0, 2, 7)));
        match network_address() {
            Some(mine) => assert!(is_own_address(mine), "{mine}"),
            None => eprintln!("no route off this machine: its network address can't be tested"),
        }
    }

    fn url(text: &str) -> HttpUrl {
        HttpUrl::parse(text).unwrap_or_else(|e| panic!("{e}"))
    }

    fn parse_error(text: &str) -> String {
        HttpUrl::parse(text).expect_err(text).to_string()
    }

    #[test]
    fn parses_urls() {
        assert_eq!(
            url("http://receiver.local:9000/"),
            HttpUrl {
                host: "receiver.local".into(),
                port: 9000,
                path: "/".into()
            }
        );
        assert_eq!(url("http://10.0.0.2").port, 80);
        assert_eq!(url("http://10.0.0.2").path, "/");
        assert_eq!(url("HTTP://host:1/a/b").path, "/a/b");
        let v6 = url("http://[::1]:8080/x");
        assert_eq!(
            (v6.host.as_str(), v6.port, v6.bare_host()),
            ("[::1]", 8080, "::1")
        );
        assert_eq!(url("http://[fe80::1]/").port, 80);
        assert_eq!(url("http://h:9/").host_header(), "h:9");
        assert_eq!(url("http://h:80/").host_header(), "h");
        assert_eq!(url(" http://h:9/ ").port, 9);
    }

    #[test]
    fn refuses_urls_it_cannot_use() {
        assert!(parse_error("https://h/").contains("no TLS"));
        assert!(parse_error("ftp://h/").contains("only http://"));
        assert!(parse_error("h:9000").contains("expected http://"));
        assert!(parse_error("http://h:9/?HOST_INFO").contains("query"));
        assert!(parse_error("http://h:9/#x").contains("fragment"));
        assert!(parse_error("http://u:p@h/").contains("credentials"));
        assert!(parse_error("http:///").contains("host is missing"));
        assert!(parse_error("http://h:0/").contains("1 to 65535"));
        assert!(parse_error("http://h:70000/").contains("1 to 65535"));
        assert!(parse_error("http://h:x/").contains("1 to 65535"));
        assert!(parse_error("http://[::1/").contains("closing ]"));
        assert!(parse_error("http://[::1]x/").contains("after the IPv6"));
        assert!(parse_error("http://::1/").contains("host is missing"));
        assert!(parse_error("http://a:b:c/").contains("1 to 65535"));
        assert!(parse_error("http://h/a b").contains("spaces"));
        assert!(parse_error("http://h/a\r\nHost: x").contains("control"));
    }

    fn respond(bytes: &[u8]) -> Result<String, HttpError> {
        respond_with(bytes, &Limits::default())
    }

    fn respond_with(bytes: &[u8], limits: &Limits) -> Result<String, HttpError> {
        let mut reader = BufReader::new(bytes);
        read_response(&mut reader, limits).map(|b| String::from_utf8(b).unwrap())
    }

    fn malformed(bytes: &[u8]) -> String {
        match respond(bytes) {
            Err(HttpError::Malformed(why)) => why,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn reads_a_content_length_body() {
        assert_eq!(
            respond(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n{\"a\"").unwrap(),
            "{\"a\""
        );
        assert_eq!(
            respond(b"HTTP/1.0 200 OK\nContent-Length: 2\n\n{}").unwrap(),
            "{}"
        );
        assert_eq!(
            respond(b"HTTP/1.1 200 OK\r\ncontent-LENGTH:2\r\nX-Other: y\r\n\r\n{}").unwrap(),
            "{}"
        );
        assert_eq!(
            respond(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").unwrap(),
            ""
        );
        // Repeated, equal lengths are one length.
        assert_eq!(
            respond(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n{}")
                .unwrap(),
            "{}"
        );
    }

    #[test]
    fn reads_until_close_without_a_length() {
        assert_eq!(
            respond(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n[1,2]").unwrap(),
            "[1,2]"
        );
    }

    #[test]
    fn reads_chunked_bodies() {
        let reply = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\n{\"a\r\n4;ext=1\r\n\":1}\r\n0\r\nX-T: 1\r\n\r\n";
        assert_eq!(respond(reply).unwrap(), "{\"a\":1}");
        let hex =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: Chunked\r\n\r\nA\r\n0123456789\r\n0\r\n\r\n";
        assert_eq!(respond(hex).unwrap(), "0123456789");
    }

    #[test]
    fn refuses_non_200_statuses_with_their_reason() {
        let error = respond(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").unwrap_err();
        assert!(matches!(&error, HttpError::Status(404, reason) if reason == "Not Found"));
        assert_eq!(error.to_string(), "the server answered HTTP 404 Not Found");
        assert!(matches!(
            respond(b"HTTP/1.1 301 Moved\r\nLocation: http://x/\r\n\r\n").unwrap_err(),
            HttpError::Status(301, _)
        ));
        assert!(matches!(
            respond(b"HTTP/1.1 500\r\n\r\n").unwrap_err(),
            HttpError::Status(500, reason) if reason.is_empty()
        ));
        assert!(matches!(
            respond(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap_err(),
            HttpError::Status(204, _)
        ));
    }

    #[test]
    fn refuses_malformed_replies() {
        assert!(malformed(b"").contains("before any reply"));
        assert!(malformed(b"ICY 200 OK\r\n\r\n").contains("bad status line"));
        assert!(malformed(b"HTTP/2 200 OK\r\n\r\n").contains("bad status line"));
        assert!(malformed(b"HTTP/1.1 20 OK\r\n\r\n").contains("bad status line"));
        assert!(malformed(b"HTTP/1.1 abc OK\r\n\r\n").contains("bad status line"));
        assert!(malformed(b"HTTP/1.1 200 OK\r\nNoColon\r\n\r\n").contains("without a colon"));
        assert!(malformed(b"HTTP/1.1 200 OK\r\n Folded: x\r\n\r\n").contains("folded"));
        assert!(malformed(b"HTTP/1.1 200 OK\r\nContent-Length: 1").contains("ends inside a line"));
        assert!(
            malformed(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n").contains("without a blank line")
        );
        assert!(
            malformed(b"HTTP/1.1 200 OK\r\nContent-Length: x\r\n\r\n")
                .contains("bad Content-Length")
        );
        assert!(
            malformed(b"HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n")
                .contains("bad Content-Length")
        );
        assert!(
            malformed(b"HTTP/1.1 200 OK\r\nContent-Length: +1\r\n\r\n")
                .contains("bad Content-Length")
        );
        assert!(
            malformed(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nxx")
                .contains("conflicting")
        );
        assert!(
            malformed(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n")
                .contains("Transfer-Encoding")
        );
        assert!(
            malformed(b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 0\r\n\r\n")
                .contains("Content-Encoding")
        );
        assert!(
            malformed(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\n2\r\n{}\r\n0\r\n\r\n")
                .contains("both")
        );
        assert!(malformed(b"HTTP/1.1 200 OK\r\nX: a\0b\r\n\r\n").contains("control character"));
        assert!(
            malformed(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n")
                .contains("bad chunk size")
        );
        assert!(
            malformed(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\r\n")
                .contains("bad chunk size")
        );
        assert!(
            malformed(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}XX0\r\n\r\n")
                .contains("CRLF")
        );
    }

    #[test]
    fn refuses_truncated_bodies() {
        assert!(matches!(
            respond(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n{}").unwrap_err(),
            HttpError::Truncated
        ));
        assert!(matches!(
            respond(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n{}").unwrap_err(),
            HttpError::Truncated
        ));
        assert!(matches!(
            respond(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n")
                .unwrap_err(),
            HttpError::Truncated
        ));
        assert!(matches!(
            respond(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n")
                .unwrap_err(),
            HttpError::Truncated
        ));
    }

    #[test]
    fn bounds_the_body_however_it_is_framed() {
        let limits = Limits {
            max_body: 8,
            ..Limits::default()
        };
        assert_eq!(
            respond_with(
                b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\n12345678",
                &limits
            )
            .unwrap(),
            "12345678"
        );
        let too_large =
            |bytes: &[u8]| matches!(respond_with(bytes, &limits), Err(HttpError::TooLarge(8)));
        assert!(too_large(
            b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n123456789"
        ));
        // A declared length far past the limit is refused unread.
        assert!(too_large(
            b"HTTP/1.1 200 OK\r\nContent-Length: 99999999999999\r\n\r\n"
        ));
        assert!(too_large(b"HTTP/1.1 200 OK\r\n\r\n123456789"));
        assert!(too_large(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n12345\r\n4\r\n6789\r\n0\r\n\r\n"));
        assert!(too_large(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n"
        ));
    }

    #[test]
    fn bounds_the_headers() {
        let limits = Limits {
            max_head: 64,
            ..Limits::default()
        };
        let mut reply = b"HTTP/1.1 200 OK\r\nX-Pad: ".to_vec();
        reply.extend(std::iter::repeat_n(b'a', 200));
        reply.extend_from_slice(b"\r\nContent-Length: 0\r\n\r\n");
        assert!(matches!(
            respond_with(&reply, &limits),
            Err(HttpError::Malformed(why)) if why.contains("over the 64-byte limit")
        ));
        // Many short headers add up against the same budget.
        let mut many = b"HTTP/1.1 200 OK\r\n".to_vec();
        for _ in 0..40 {
            many.extend_from_slice(b"A: b\r\n");
        }
        many.extend_from_slice(b"\r\n");
        assert!(matches!(
            respond_with(&many, &limits),
            Err(HttpError::Malformed(_))
        ));
    }

    #[test]
    fn refuses_a_body_that_is_not_utf8() {
        assert!(matches!(
            decode_body(b"{\xff}".to_vec()),
            Err(HttpError::NotUtf8)
        ));
        assert_eq!(
            decode_body("{\"é\"}".as_bytes().to_vec()).unwrap(),
            "{\"é\"}"
        );
    }

    #[test]
    fn reads_header_text_that_is_not_utf8() {
        assert_eq!(
            respond(b"HTTP/1.1 200 OK\r\nServer: caf\xe9\r\nContent-Length: 2\r\n\r\n{}").unwrap(),
            "{}"
        );
        assert_eq!(
            respond(b"HTTP/1.1 200 caf\xe9\r\nContent-Length: 2\r\n\r\n{}").unwrap(),
            "{}"
        );
    }

    #[test]
    fn skips_interim_replies() {
        let reply = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 102 Processing\r\nX: y\r\n\r\n\
                      HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(respond(reply).unwrap(), "{}");
        assert!(matches!(
            respond(b"HTTP/1.1 101 Switching Protocols\r\n\r\n").unwrap_err(),
            HttpError::Status(101, _)
        ));
        // Interim replies draw on the same header budget, so they cannot go on for ever.
        let limits = Limits {
            max_head: 64,
            ..Limits::default()
        };
        let endless = b"HTTP/1.1 100 Continue\r\n\r\n".repeat(50);
        assert!(matches!(
            respond_with(&endless, &limits),
            Err(HttpError::Malformed(_))
        ));
    }

    #[test]
    fn reports_the_status_even_when_the_headers_are_odd() {
        assert!(matches!(
            respond(b"HTTP/1.1 503 Busy\r\nNoColon\r\nContent-Length: x\r\n\r\n").unwrap_err(),
            HttpError::Status(503, reason) if reason == "Busy"
        ));
        assert!(matches!(
            respond(b"HTTP/1.1 502 Bad Gateway\r\nTransfer-Encoding: gzip\r\n\r\n").unwrap_err(),
            HttpError::Status(502, _)
        ));
        // A 200 with the same headers is still refused.
        assert!(malformed(b"HTTP/1.1 200 OK\r\nNoColon\r\n\r\n").contains("colon"));
    }

    #[test]
    fn quotes_only_a_short_piece_of_what_the_server_said() {
        let long = "x".repeat(500);
        let reply = format!("HTTP/1.1 404 {long}\r\n\r\n");
        let Err(HttpError::Status(404, reason)) = respond(reply.as_bytes()) else {
            panic!("expected a status")
        };
        assert_eq!(reason.chars().count(), 81);
        assert!(reason.ends_with('…'));
        let reply = format!("HTTP/1.1 200 OK\r\n{long}\r\n\r\n");
        assert!(malformed(reply.as_bytes()).len() < 200);
        let reply = format!("HTTP/1.1 200 OK\r\nContent-Length: {long}\r\n\r\n");
        assert!(malformed(reply.as_bytes()).len() < 200);
        let reply = format!("{long}\r\n\r\n");
        assert!(malformed(reply.as_bytes()).len() < 200);
        assert!(parse_error(&format!("http://{long}:x/")).len() < 250);
    }

    #[test]
    fn refuses_status_codes_outside_100_to_599() {
        for line in [
            "HTTP/1.1 099 Low",
            "HTTP/1.1 600 High",
            "HTTP/1.1 000 Zero",
            "HTTP/1.1 999 Top",
        ] {
            let reply = format!("{line}\r\n\r\n");
            assert!(
                malformed(reply.as_bytes()).contains("bad status line"),
                "{line}"
            );
        }
        assert!(matches!(
            respond(b"HTTP/1.1 599 Edge\r\n\r\n").unwrap_err(),
            HttpError::Status(599, _)
        ));
    }

    #[test]
    fn accepts_identity_encodings() {
        let reply =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: Identity\r\nContent-Encoding: IDENTITY\r\n\
                      Content-Length: 2\r\n\r\n{}";
        assert_eq!(respond(reply).unwrap(), "{}");
    }

    #[test]
    fn bounds_the_trailers_and_the_chunk_size_line() {
        let limits = Limits {
            max_head: 64,
            ..Limits::default()
        };
        let mut reply =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n".to_vec();
        for _ in 0..40 {
            reply.extend_from_slice(b"X-Trailer: yes\r\n");
        }
        reply.extend_from_slice(b"\r\n");
        assert!(matches!(
            respond_with(&reply, &limits),
            Err(HttpError::Malformed(why)) if why.contains("the trailers") && why.contains("64-byte")
        ));

        let mut long_size = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2;".to_vec();
        long_size.extend(std::iter::repeat_n(b'a', 400));
        long_size.extend_from_slice(b"\r\n{}\r\n0\r\n\r\n");
        assert!(matches!(
            respond(&long_size),
            Err(HttpError::Malformed(why)) if why.contains("a chunk size line") && why.contains("256-byte")
        ));
    }

    #[test]
    fn chunk_sizes_cannot_overflow_the_total() {
        let reply =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nx\r\nffffffffffffffff\r\n";
        assert!(matches!(respond(reply), Err(HttpError::TooLarge(_))));
        let huge = Limits {
            max_body: usize::MAX,
            ..Limits::default()
        };
        assert!(matches!(
            respond_with(b"HTTP/1.1 200 OK\r\n\r\n{}", &huge),
            Ok(body) if body == "{}"
        ));
    }

    /// A reader that hands out its bytes, then times out as a stalled socket would.
    struct ThenStall(io::Cursor<Vec<u8>>);

    impl Read for ThenStall {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.read(buf)? {
                0 => Err(io::Error::new(io::ErrorKind::TimedOut, "stalled")),
                n => Ok(n),
            }
        }
    }

    fn stalls_after(bytes: &[u8]) -> HttpError {
        let mut reader = BufReader::new(ThenStall(io::Cursor::new(bytes.to_vec())));
        read_response(&mut reader, &Limits::default()).expect_err("a stall is an error")
    }

    #[test]
    fn a_stall_is_a_timeout_wherever_it_happens() {
        let head = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
        for (name, tail) in [
            ("in the status line", &b""[..]),
            ("after the chunk data", b"2\r\n{}"),
            ("inside the chunk size line", b"2"),
            ("before the trailers end", b"0\r\n"),
        ] {
            let bytes = if name == "in the status line" {
                b"HTTP/1.1 2".to_vec()
            } else {
                [&head[..], tail].concat()
            };
            assert!(
                matches!(stalls_after(&bytes), HttpError::TimedOut(_)),
                "{name}"
            );
        }
    }

    #[test]
    fn checks_the_request_target_before_connecting() {
        let target_url = url("http://127.0.0.1:9/");
        for target in [
            "",
            "x",
            "?HOST_INFO",
            "/a b",
            "/a\nb",
            "/a\u{a0}b",
            "/a\r\nHost: x",
        ] {
            assert!(
                matches!(
                    get(&target_url, target, &Limits::default()),
                    Err(HttpError::BadUrl(_))
                ),
                "{target:?}"
            );
        }
    }

    #[test]
    fn runs_a_lookup_within_its_time() {
        let started = Instant::now();
        let slow = run_within(
            || {
                thread::sleep(Duration::from_secs(5));
                1
            },
            Duration::from_millis(100),
        );
        assert!(slow.is_none());
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(
            run_within(|| 7, Duration::from_secs(5)).unwrap().unwrap(),
            7
        );
    }

    #[test]
    fn parses_ports_strictly() {
        for (text, ok) in [("80", Some(80)), ("65535", Some(65535)), ("1", Some(1))] {
            assert_eq!(parse_port(text).ok(), ok, "{text}");
        }
        for text in [
            "", "0", "00", "080", "+80", "-1", "65536", "123456", "8 0", "８０", "0x50", "8e1",
        ] {
            assert!(parse_port(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn refuses_looser_urls() {
        assert!(parse_error("http://h:+80/").contains("1 to 65535"));
        assert!(parse_error("http://h:080/").contains("1 to 65535"));
        assert!(parse_error("http://h:/").contains("1 to 65535"));
        assert!(parse_error("http://[abc]/").contains("IPv6 address"));
        assert!(parse_error("http://[example.com]:80/").contains("IPv6 address"));
        assert!(parse_error("http://a[b]/").contains("brackets"));
        assert!(parse_error("http://[::1%]/").contains("zone"));
        assert!(parse_error("http://h\u{a0}x/").contains("spaces"));
        assert!(parse_error("http://h\u{2028}x/").contains("spaces"));
        assert!(parse_error("http://h/a\u{3000}b").contains("spaces"));
        assert_eq!(url("http://[fe80::1%en0]:9/").port, 9);
        assert_eq!(url("http://[fe80::1%en0]:9/").bare_host(), "fe80::1%en0");
    }
}
