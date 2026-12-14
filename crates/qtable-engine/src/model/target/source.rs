//! What an imported entry remembers about where it came from, and how a zero-argument event
//! goes on the wire. Stored beside the entry in its definition, apart from the fields a user
//! edits, so a later refresh can tell what the receiver said from what someone changed.
use super::*;
use std::sync::Arc;

/// How an event with no editable arguments is sent.
///
/// OSC's `N` (nil) and `I` (impulse) are argument tags, not an empty argument list: a receiver
/// that wants `/go I` does not answer `/go` with nothing after it. Only an event without
/// arguments can carry one, since a mixed signature such as `fI` is a different message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerEncoding {
    /// No argument at all: an empty type tag string.
    #[default]
    Bare,
    /// One `N` argument.
    Nil,
    /// One `I` argument.
    Impulse,
}

impl TriggerEncoding {
    pub fn is_bare(&self) -> bool {
        *self == Self::Bare
    }

    /// The OSC type tag a signature shows for it: `N` or `I`, or None for a bare event.
    pub fn letter(self) -> Option<char> {
        match self {
            Self::Bare => None,
            Self::Nil => Some('N'),
            Self::Impulse => Some('I'),
        }
    }
}

/// Where an entry came from on the receiver: the OSCQuery node's `FULL_PATH` and its canonical
/// `TYPE` (each `T` and `F` written `B`). A refresh matches by these, never by name or key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceOrigin {
    pub full_path: String,
    pub form: String,
}

/// Who chose an entry's category (event or parameter).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CategorySource {
    /// Inferred from the receiver's own attributes.
    #[default]
    Import,
    /// Chosen by the user, which a refresh must keep.
    User,
}

/// What an imported entry records about its source, none of which the user edits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntrySource {
    pub origin: SourceOrigin,
    /// The `TYPE` as the receiver spelled it.
    pub source_type: String,
    #[serde(default, skip_serializing_if = "is_import")]
    pub category: CategorySource,
}

fn is_import(category: &CategorySource) -> bool {
    *category == CategorySource::Import
}

/// Where a whole definition came from. Only what the entries' own records can't say lives here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefinitionSource {
    /// The receiver path the definition's relative entries sit under, when the definition was
    /// made a template (`DefinitionEdit::MakeRelative`): `/strings`, say, for entries imported
    /// as `/strings/p/gain` and now stored as `/p/gain`. An entry with a relative path and an
    /// origin holds its origin's `full_path` relative to this too, so a later refresh can read
    /// any sibling with the same shape (`/winds`) and match entries by the path under it. Empty
    /// while no entry was made relative.
    #[serde(default, skip_serializing_if = "Path::is_empty")]
    pub mount: Path,
    /// What the receiver said when the definition was imported, kept whole: the reply texts as
    /// received, with every attribute the mapping didn't use. Shared by every copy of the
    /// definition (an edit that renames it or adds an entry doesn't copy the text). Format 20.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "shared_snapshot"
    )]
    pub snapshot: Option<Arc<SourceSnapshot>>,
}

/// What an import read from the receiver, as the receiver sent it. It is a record of one moment
/// ("as of the fetch at `fetched_at`"), not the receiver's current state: a later refresh asks
/// again and compares. Nothing edits it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSnapshot {
    /// The URL the tree was requested from, as written (`http://host:port/path`). Its path is the
    /// subtree the server was asked for; `HOST_INFO` came from `/?HOST_INFO` on the same server.
    pub url: String,
    /// The subtree of the fetched tree the user picked to import, as its `FULL_PATH` (`/strings`),
    /// or empty when the tree was imported whole.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pick: String,
    /// The tree reply's text exactly as received, a leading byte order mark included.
    pub tree: String,
    /// The `HOST_INFO` reply's text exactly as received, or None when that request failed (a
    /// missing answer, which is not the same as a valid `{}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_info: Option<String>,
    /// When the tree was fetched, in seconds since the Unix epoch, when the client knew.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<u64>,
}

/// Serde for an optional snapshot held behind an `Arc` (serde's own `rc` support is not enabled).
mod shared_snapshot {
    use super::SourceSnapshot;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::sync::Arc;

    pub fn serialize<S: Serializer>(
        value: &Option<Arc<SourceSnapshot>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.as_deref().serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Arc<SourceSnapshot>>, D::Error> {
        Ok(Option::<SourceSnapshot>::deserialize(deserializer)?.map(Arc::new))
    }
}

/// An end of a numeric range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RangeEnd {
    Min,
    Max,
}

/// How an imported argument's starting value came about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeedSource {
    /// The receiver reported it (an OSCQuery `VALUE`).
    Observed,
    /// qtable chose it, so it says nothing about the receiver.
    Synthesized,
}

/// What an imported argument records about its source, none of which the user edits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldSource {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extended_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipmode: Option<String>,
    /// The ends of `range` that qtable supplied, because the receiver gave none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub synthetic_bounds: Vec<RangeEnd>,
    pub seed_source: SeedSource,
}
