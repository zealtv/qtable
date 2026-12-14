//! Fetching an OSCQuery server's tree and `HOST_INFO` by URL.

use std::fmt;
use std::net::SocketAddr;

use super::Limits;
use super::http::{self, HttpError, HttpUrl};
use super::source::{HostInfo, SourceError, SourceTree};

/// What [`fetch`] read from a server.
#[derive(Debug)]
pub struct Fetched {
    /// The URL that was asked for, parsed.
    pub url: HttpUrl,
    /// The server address the connection reached: the OSC destination's fallback when
    /// `HOST_INFO` names none.
    pub server: SocketAddr,
    /// The tree at the URL's path. For a path below the root this is that subtree, whose nodes
    /// still carry their full absolute addresses.
    pub tree: SourceTree,
    /// The reply text of the tree request, exactly as received (a leading byte order mark
    /// included, which the reader skips).
    pub tree_text: String,
    /// The `?HOST_INFO` answer, or why there is none. A failed `HOST_INFO` leaves the tree
    /// readable but the endpoint unresolved: it is never replaced by an empty object, because a
    /// valid `{}` and a missing answer mean different things.
    pub host_info: Result<HostInfo, FetchError>,
    /// The `?HOST_INFO` reply text exactly as received, or None when that request failed.
    pub host_info_text: Option<String>,
}

/// Why a request failed, and at which step.
#[derive(Debug)]
pub enum FetchError {
    /// The URL could not be used.
    Url(HttpError),
    /// The HTTP exchange failed: connecting, a bad reply, a status other than 200, a size limit.
    Http {
        /// What was being asked for: `"the tree"` or `"HOST_INFO"`.
        request: &'static str,
        error: HttpError,
    },
    /// The reply arrived but is not a readable tree or `HOST_INFO` object.
    Reply {
        request: &'static str,
        error: SourceError,
    },
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FetchError::Url(error) => error.fmt(f),
            FetchError::Http { request, error } => write!(f, "{request}: {error}"),
            FetchError::Reply { request, error } => write!(f, "{request}: {error}"),
        }
    }
}

impl std::error::Error for FetchError {}

/// Read the OSCQuery tree at `url` and the server's `HOST_INFO`.
///
/// `url` is `http://host[:port][/path]`; the path selects the node whose subtree to read
/// (default `/`, the whole tree). `HOST_INFO` is always requested at `/?HOST_INFO`, since the
/// proposal gives the path no meaning for that query. The call blocks, makes two requests and
/// never sends OSC. It fails when the tree cannot be read; a `HOST_INFO` failure is reported in
/// [`Fetched::host_info`] instead.
pub fn fetch(url: &str, limits: &Limits) -> Result<Fetched, FetchError> {
    let url = HttpUrl::parse(url).map_err(FetchError::Url)?;
    let tree_reply = http::get(&url, &url.path, limits).map_err(|error| FetchError::Http {
        request: "the tree",
        error,
    })?;
    let tree =
        SourceTree::parse(without_bom(&tree_reply.body), limits.max_depth).map_err(|error| {
            FetchError::Reply {
                request: "the tree",
                error,
            }
        })?;
    let (host_info, host_info_text) = match fetch_host_info(&url, limits) {
        Ok((info, text)) => (Ok(info), Some(text)),
        Err(error) => (Err(error), None),
    };
    Ok(Fetched {
        server: tree_reply.peer,
        tree,
        tree_text: tree_reply.body,
        host_info,
        host_info_text,
        url,
    })
}

fn fetch_host_info(url: &HttpUrl, limits: &Limits) -> Result<(HostInfo, String), FetchError> {
    let reply = http::get(url, "/?HOST_INFO", limits).map_err(|error| FetchError::Http {
        request: "HOST_INFO",
        error,
    })?;
    let info = HostInfo::parse(without_bom(&reply.body), limits.max_depth).map_err(|error| {
        FetchError::Reply {
            request: "HOST_INFO",
            error,
        }
    })?;
    Ok((info, reply.body))
}

/// `text` without one leading UTF-8 byte order mark. JSON forbids it, but some servers and
/// editors write one, and refusing a tree over three invisible bytes helps nobody.
fn without_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}
