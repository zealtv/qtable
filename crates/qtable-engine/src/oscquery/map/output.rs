//! `HOST_INFO` into a proposed Output: the advertised OSC destination, or the HTTP endpoint's
//! where `HOST_INFO` names none, over UDP only. A destination qtable can't use is reported and
//! proposes no Output; it is never silently replaced (decided 2026-12-06).

use std::net::IpAddr;

use crate::model::{Destination, UdpMode};

use super::super::HostInfo;
use super::{Endpoint, Notice, NoticeCode, ProposedOutput};

/// The endpoint written as a label: `host:port`, an IPv6 literal in brackets.
fn label(endpoint: &Endpoint) -> String {
    if endpoint.host.contains(':') {
        format!("[{}]:{}", endpoint.host, endpoint.port)
    } else {
        format!("{}:{}", endpoint.host, endpoint.port)
    }
}

/// The most characters of `NAME` a receiver's name keeps.
const MAX_NAME: usize = 64;

/// The receiver's name, which names its definition and its Output: the first non-blank line of
/// `HOST_INFO`'s `NAME`, trimmed and cut to [`MAX_NAME`] characters, or the endpoint's label
/// without one.
pub(super) fn receiver_name(host_info: Option<&HostInfo>, endpoint: &Endpoint) -> String {
    host_info
        .and_then(HostInfo::name)
        .and_then(|name| name.lines().map(str::trim).find(|line| !line.is_empty()))
        .map_or_else(
            || label(endpoint),
            |line| {
                let cut: String = line.chars().take(MAX_NAME).collect();
                cut.trim_end().to_owned()
            },
        )
}

/// `text` as the host of a destination, or None with the reason added to `problems`. It must be a
/// name or an IPv4 address: qtable's sender socket is IPv4 and its resolver takes only IPv4
/// answers, so an IPv6 literal would give an Output that never resolves, and anything with a
/// scheme, path, port or space is a different kind of string that merely resembles a host.
fn usable_host(text: &str, what: &str, problems: &mut Vec<String>) -> Option<String> {
    let host = text.trim();
    let bare = host
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(host);
    let problem = if host.is_empty() {
        Some("is empty".to_owned())
    } else if let Ok(address) = bare.parse::<IpAddr>() {
        match address {
            IpAddr::V6(_) => Some("is an IPv6 address, and qtable sends over IPv4".to_owned()),
            address if address.is_unspecified() => Some("is no reachable address".to_owned()),
            _ => None,
        }
    } else if host.contains(['/', ':', '@', '?', '#', '[', ']', '\\'])
        || host.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        Some("is not a host name or IPv4 address".to_owned())
    } else {
        None
    };
    match problem {
        None => Some(bare.to_owned()),
        Some(problem) => {
            problems.push(format!("{what} {} {problem}", shown(text)));
            None
        }
    }
}

/// `text` for a message: quoted, with control characters escaped, and cut short.
fn shown(text: &str) -> String {
    let mut out: String = text
        .chars()
        .take(40)
        .flat_map(char::escape_default)
        .collect();
    if text.chars().count() > 40 {
        out.push('…');
    }
    format!("\"{out}\"")
}

/// The proposed Output, or None with a notice at `at` saying why.
pub(super) fn output(
    host_info: Option<&HostInfo>,
    endpoint: &Endpoint,
    at: &str,
    notices: &mut Vec<Notice>,
) -> Option<ProposedOutput> {
    let mut refuse = |code, detail: String| {
        notices.push(Notice {
            path: at.to_owned(),
            form: None,
            code,
            detail,
        });
        None
    };
    let Some(info) = host_info else {
        return refuse(NoticeCode::HostInfoUnavailable, String::new());
    };
    let mut problems = Vec::new();
    match info.attribute("OSC_TRANSPORT") {
        None => {}
        Some(value) => match value.as_str() {
            Some(t) if t.eq_ignore_ascii_case("UDP") => {}
            Some(t) if t.eq_ignore_ascii_case("TCP") => {
                return refuse(NoticeCode::TcpUnsupported, String::new());
            }
            _ => problems.push(format!("OSC_TRANSPORT {}", value.to_json_string())),
        },
    }
    let host = match info.attribute("OSC_IP") {
        None => usable_host(&endpoint.host, "the HTTP host", &mut problems),
        Some(value) => match value.as_str() {
            Some(text) => usable_host(text, "OSC_IP", &mut problems),
            None => {
                problems.push(format!("OSC_IP {}", value.to_json_string()));
                None
            }
        },
    };
    let port = match info.attribute("OSC_PORT") {
        None => Some(endpoint.port).filter(|p| *p > 0),
        Some(value) => {
            let port = value
                .as_i64()
                .and_then(|p| u16::try_from(p).ok())
                .filter(|p| *p > 0);
            if port.is_none() {
                problems.push(format!(
                    "OSC_PORT {} is outside 1–65535",
                    value.to_json_string()
                ));
            }
            port
        }
    };
    match (host, port) {
        (Some(host), Some(port)) if problems.is_empty() => Some(ProposedOutput {
            name: receiver_name(host_info, endpoint),
            destination: Destination {
                host,
                port,
                mode: UdpMode::Unicast,
            },
        }),
        _ => {
            if problems.is_empty() {
                problems.push(format!("the endpoint {} has no port", label(endpoint)));
            }
            refuse(NoticeCode::InvalidDestination, problems.join("; "))
        }
    }
}
