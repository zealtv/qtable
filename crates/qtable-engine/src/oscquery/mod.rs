//! OSCQuery input: fetch a receiver's namespace over HTTP and read it into a typed source tree.
//!
//! This is the input side only. [`fetch`] asks an OSCQuery server for its tree and for
//! `?HOST_INFO`; [`SourceTree`] and [`HostInfo`] hold what came back with every raw attribute, so
//! a later step can map it onto Targets and a snapshot stored with a set can keep the server's
//! own words. Nothing here touches the project model, and nothing sends OSC.
//!
//! The reader follows the OSCQuery proposal as the import mapping rules read it on 2026-12-06 (commit
//! `e3d8e3b9` of Vidvox/OSCQueryProposal): a plain node request returns the subtree, `?HOST_INFO`
//! returns the host-info object itself, and every node attribute is optional. Servers differ in
//! what they send, so this code keeps unknown attributes and attributes of an unexpected shape
//! rather than failing on them; it refuses only what it cannot read at all (broken HTTP, text
//! that is not JSON, JSON that is not a tree).

mod fetch;
mod http;
mod import;
pub mod json;
mod map;
mod source;

use std::time::Duration;

pub use fetch::{FetchError, Fetched, fetch};
pub use http::{HttpError, HttpUrl, is_own_address};
pub use import::{ImportError, ImportPlan, ImportRequest, ImportTrack, OutputChoice, plan};
pub use json::{Json, JsonError, JsonErrorKind};
pub use map::{
    AddressForms, Category, CategoryOverride, Endpoint, FormChoice, FormReport, FormStatus,
    Mapping, Notice, NoticeCode, ProposedOutput, SkipReason, Skipped, map, map_template,
};
pub use source::{
    HostInfo, KNOWN_ATTRIBUTES, SourceError, SourceNode, SourceTree, TreeError, TreeErrorKind, Walk,
};

/// Bounds on what one fetch will read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The longest reply body, in bytes, for the tree and for `HOST_INFO` each.
    pub max_body: usize,
    /// The longest status line plus headers, in bytes.
    pub max_head: usize,
    /// The deepest nesting of JSON arrays and objects, at most [`json::MAX_DEPTH`] whatever is
    /// asked. Each level of the tree adds two (the node and its `CONTENTS`), so the default
    /// allows a tree about 30 levels deep.
    pub max_depth: usize,
    /// The time allowed for one request: resolving the name, connecting and reading, together.
    /// A request never runs past a day.
    pub timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            // The biggest tree a person would import from a receiver is well under a megabyte;
            // two keeps a runaway server from filling memory (a body of small numbers takes
            // some forty times its size once parsed).
            max_body: 2 * 1024 * 1024,
            max_head: 16 * 1024,
            max_depth: 64,
            timeout: Duration::from_secs(10),
        }
    }
}
