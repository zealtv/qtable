//! Map a parsed OSCQuery tree onto a proposed Surface definition and a proposed Output.
//!
//! Pure functions: nothing here edits a project or sends OSC. The result is a proposal a person
//! inspects before an import commits it, with a report of every form that was left out
//! (`skipped`) and every policy fact worth knowing (`notices`).
//!
//! The rules were accepted on 2026-12-06. In short: one entry per
//! representable form, at its absolute `FULL_PATH`; since 2026-12-09 a node's `OVERLOADS` import
//! only when the user ticks them, as events, unless the node has no usable form of its own, when
//! its first usable overload stands in for it; access and the presence of a value decide
//! event against parameter, unless the user chose (since 2026-12-08 a form with no usable value,
//! none or one outside its domain, is an event, whatever its access: a parameter starts from what
//! its receiver reported, never from a value made up from its range); numeric bounds a receiver leaves out come
//! from the wire type and are marked as qtable's; nothing is narrowed, truncated or flattened;
//! one parameter per address, with other value forms kept as alternatives; readable keys from
//! the path, in document order, and names from as many of its last segments as tell it apart.

mod domain;
mod output;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};

use crate::model::{
    CategorySource, Control, CurrentValue, DEVICE_ON, DefinitionData, DefinitionId, Destination,
    EntryKey, EntrySource, EventDef, FieldDef, FieldType, OscAddress, OscArgument, ParameterDef,
    Rgba, SeedSource, SendMode, SourceOrigin, TARGET_PATH, TriggerEncoding, validate_address,
};

use super::json::Json;
use super::{HostInfo, HttpUrl, SourceNode, SourceTree};
use domain::Signature;

/// The HTTP endpoint a tree was read from: the OSC destination's fallback when `HOST_INFO`
/// names none, and the path the tree was requested at. The host is as a [`Destination`] takes it
/// (an IPv6 literal without brackets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    /// The path the tree was requested at (`/` for the whole tree). A server may leave the root
    /// of a subtree reply without a `FULL_PATH`, and what its children's addresses are built
    /// from is then this path: `http://host/foo/bar` returns the subtree at `/foo/bar`.
    pub path: String,
}

impl Endpoint {
    /// An endpoint for a whole-tree request.
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Endpoint {
            host: host.into(),
            port,
            path: "/".to_owned(),
        }
    }

    /// The endpoint a URL names, host and path as written: an IPv6 literal loses its brackets
    /// (a [`Destination`] holds it bare), and the server address a connection reached is never
    /// used, since a name such as `localhost` can connect over IPv6 where qtable sends over IPv4.
    pub fn from_url(url: &HttpUrl) -> Self {
        let host = url
            .host
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
            .unwrap_or(&url.host);
        Endpoint {
            host: host.to_owned(),
            port: url.port,
            path: url.path.clone(),
        }
    }
}

/// How qtable plays an entry: as an event (a timed hit) or a parameter (a held value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Event,
    Parameter,
}

/// A user's choice of category for one source form, which wins over inference. It names the
/// form by its origin: `FULL_PATH` and `TYPE` (`T` and `F` match each other).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryOverride {
    pub full_path: String,
    pub form: String,
    pub category: Category,
}

/// An overload the user ticked, to import beside its node's own form. It names the form by its
/// origin: `FULL_PATH` and `TYPE` (`T` and `F` match each other). A ticked form is an event unless
/// a [`CategoryOverride`] says otherwise; naming the node's own form changes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormChoice {
    pub full_path: String,
    pub form: String,
}

/// The proposal for one tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Mapping {
    /// The receiver's definition: entries in document order, events and parameters each.
    /// Its id is a placeholder; placing it in a project gives it one.
    pub definition: DefinitionData,
    /// Source forms that made no entry, in document order.
    pub skipped: Vec<Skipped>,
    /// Facts about the mapping a person should see, in document order.
    pub notices: Vec<Notice>,
    /// The Output to send to, or None when `HOST_INFO` gives no usable UDP destination.
    pub output: Option<ProposedOutput>,
    /// Every form of each address that has `OVERLOADS`, in document order: what a person can
    /// tick to import an overload, and what each form came to.
    pub forms: Vec<AddressForms>,
}

/// The forms at one address with `OVERLOADS`: its own first (when it has a `TYPE`), then each
/// overload as listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressForms {
    pub path: String,
    pub forms: Vec<FormReport>,
}

/// One form at an address, and what the mapping made of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormReport {
    /// The `TYPE` as written, or None when it is absent or not a string.
    pub source_type: Option<String>,
    /// The form's `DESCRIPTION`, else its owner's; empty when neither has one.
    pub description: String,
    /// An entry of `OVERLOADS`, not the node's own form.
    pub overload: bool,
    pub status: FormStatus,
}

/// What became of a form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormStatus {
    /// It makes an entry.
    Imported,
    /// An overload nobody ticked: ticking it ([`FormChoice`]) imports it as an event.
    Offered,
    /// A value form kept in the source only, because the user chose another form at its
    /// address as the parameter.
    Alternate,
    /// It can make no entry (ticked or not), and why.
    Unusable(SkipReason),
}

/// A source form that made no entry, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// The form's address (an overload's own `FULL_PATH` when it names a different one).
    pub path: String,
    /// The `TYPE` as written, or None when it is absent or not a string.
    pub source_type: Option<String>,
    pub reason: SkipReason,
}

/// A fact about the mapping at one address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub path: String,
    /// The canonical `TYPE` of the form the notice is about, when it is about one of several at
    /// its address (`f` against `fs` at `/p/x`).
    pub form: Option<String>,
    pub code: NoticeCode,
    /// Particulars, in words, where the code alone doesn't say them; often empty.
    pub detail: String,
}

/// A proposed Output: a track's name and its destination. Its Path is empty and Bundle off.
#[derive(Clone, Debug, PartialEq)]
pub struct ProposedOutput {
    pub name: String,
    pub destination: Destination,
}

macro_rules! codes {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident => $code:literal,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $($(#[$vmeta])* $variant,)*
        }

        impl $name {
            /// The stable code the import report uses.
            pub fn code(self) -> &'static str {
                match self {
                    $(Self::$variant => $code,)*
                }
            }
        }
    };
}

codes! {
    /// Why a source form made no entry.
    SkipReason {
        /// `FULL_PATH` disagrees with the path its `CONTENTS` names give.
        PathMismatch => "path_mismatch",
        /// A method without `FULL_PATH`.
        MissingFullPath => "missing_full_path",
        /// `FULL_PATH` that is not a slash-led OSC address qtable can send to.
        InvalidPath => "invalid_path",
        /// A second method at an address already described.
        DuplicatePath => "duplicate_path",
        /// An overload with `CONTENTS`.
        OverloadContents => "overload_contents",
        /// An overload with its own `OVERLOADS`.
        NestedOverloads => "nested_overloads",
        /// An overload whose `FULL_PATH` is not its owner's.
        OverloadPathMismatch => "overload_path_mismatch",
        /// A second form at one address with the same canonical `TYPE`.
        DuplicateForm => "duplicate_form",
        /// A method without `TYPE`: no signature is guessed.
        MissingType => "missing_type",
        /// `TYPE` that is not a string.
        InvalidType => "invalid_type",
        /// `ACCESS` that is not 0, 1, 2 or 3.
        InvalidAccess => "invalid_access",
        /// `ACCESS` 0: nothing to send.
        NoValueAccess => "no_value_access",
        /// `ACCESS` 1: the value can be read, not set.
        ReadOnly => "read_only",
        /// A bracketed OSC array in `TYPE`.
        UnsupportedArray => "unsupported_array",
        /// A tag qtable cannot send as written (`d`, `h`, `S`, `c`, `r`, `b`, `m`, `t`, unknown).
        UnsupportedType => "unsupported_type",
        /// `I` or `N` beside other tags: constant slots qtable has no argument for.
        UnsupportedConstantSlots => "unsupported_constant_slots",
        /// More than 16 arguments.
        ArityLimit => "arity_limit",
        /// A String parameter without `VALS`: qtable's String parameters are Enums.
        StringParameterNeedsOptions => "string_parameter_needs_options",
        /// A Bool restricted to one value, which a Toggle cannot keep to.
        BoolDomainUnsupported => "bool_domain_unsupported",
        /// String `MIN`/`MAX` without `VALS`: qtable has no ordered string bounds.
        StringBoundsUnsupported => "string_bounds_unsupported",
        /// A per-value attribute whose array has the wrong length, or a `RANGE` entry that is
        /// not an object.
        AttributeShape => "attribute_shape",
        /// A bound of the wrong kind, outside the wire type, or above the other.
        InvalidBounds => "invalid_bounds",
        /// `VALS` that is not an array, or holds a value of the wrong kind or outside the wire type.
        InvalidVals => "invalid_vals",
        /// `VALS` with a value outside the given bounds.
        InconsistentDomain => "inconsistent_domain",
        /// `VALS` with nothing in it.
        EmptyVals => "empty_vals",
        /// More than 64 distinct `VALS`.
        EnumLimit => "enum_limit",
        /// Distinct `VALS` that round to one 32-bit float.
        OptionRoundingCollision => "option_rounding_collision",
        /// A bare, Nil or Impulse trigger chosen as a parameter: it has no value to hold.
        TriggerCannotBeParameter => "trigger_cannot_be_parameter",
        /// A second form chosen as the parameter at an address that already has one.
        ParameterConflict => "parameter_conflict",
    }
}

codes! {
    /// What a notice says.
    NoticeCode {
        /// An event inferred because the form has no usable `VALUE` (none, or one no parameter
        /// here could hold) and `ACCESS` doesn't say write-only: the receiver may hold a value it
        /// didn't report, so the category is a guess.
        CategoryLowConfidence => "category_low_confidence",
        /// `ACCESS` 2 with a `VALUE`: read metadata on a write-only form.
        WriteOnlyValue => "write_only_value",
        /// A missing numeric bound came from the wire type.
        SynthesizedBounds => "synthesized_bounds",
        /// Repeated `VALS` were kept once.
        DuplicateValsRemoved => "duplicate_vals_removed",
        /// The observed `VALUE` was not a legal value here, so the seed is qtable's.
        ValueSeedReplaced => "value_seed_replaced",
        /// A per-value hint (`UNIT`, `EXTENDED_TYPE`, `CLIPMODE`) of the wrong shape was ignored.
        AttributeShape => "attribute_shape",
        /// `ARGUMENT_NAMES` of the wrong shape (not an array, the wrong length, or an entry that is
        /// neither a string nor `null`) was ignored, so the form's arguments keep qtable's names.
        ArgumentNamesShape => "argument_names_shape",
        /// `CRITICAL` asks for reliable delivery, which UDP cannot give.
        CriticalTransport => "critical_transport",
        /// The parameter is an overload, since the primary form could not be one.
        ParameterOverloadSelected => "parameter_overload_selected",
        /// Other value forms at the address were kept in the source, not as parameters: the
        /// node's own, when the user chose an overload as the parameter.
        AlternateValueFormRetained => "alternate_value_form_retained",
        /// `HOST_INFO` asks for TCP, which qtable does not send.
        TcpUnsupported => "tcp_unsupported",
        /// `HOST_INFO` names a destination qtable cannot send to.
        InvalidDestination => "invalid_destination",
        /// No `HOST_INFO` answer: the destination is unresolved.
        HostInfoUnavailable => "host_info_unavailable",
        /// The tree uses attributes `HOST_INFO`'s `EXTENSIONS` does not advertise.
        ExtensionsNotAdvertised => "extensions_not_advertised",
        /// A category choice names no form of the tree, so it changed nothing.
        OverrideUnmatched => "override_unmatched",
        /// A ticked form names no form of the tree, so it added nothing.
        FormUnmatched => "form_unmatched",
    }
}

/// Map `tree` onto a proposal. `host_info` is None when `HOST_INFO` could not be read;
/// `endpoint` is where the tree came from; `overrides` are the user's category choices and
/// `forms` the overloads they ticked. A form an override names is imported as if ticked.
pub fn map(
    tree: &SourceTree,
    host_info: Option<&HostInfo>,
    endpoint: &Endpoint,
    overrides: &[CategoryOverride],
    forms: &[FormChoice],
) -> Mapping {
    map_under(tree, host_info, endpoint, overrides, forms, None)
}

/// [`map`] for a tree that will be used as a template relative to `mount`: keys come from each
/// address's path under the mount (`p_gain` for `/strings/p/gain`), since `strings` names one
/// target and not the shape the others share. The entries themselves stay absolute; making them
/// relative is `DefinitionEdit::MakeRelative`'s step. Entries outside the mount keep keys from
/// their whole path.
pub fn map_template(
    tree: &SourceTree,
    host_info: Option<&HostInfo>,
    endpoint: &Endpoint,
    overrides: &[CategoryOverride],
    forms: &[FormChoice],
    mount: &str,
) -> Mapping {
    map_under(tree, host_info, endpoint, overrides, forms, Some(mount))
}

fn map_under(
    tree: &SourceTree,
    host_info: Option<&HostInfo>,
    endpoint: &Endpoint,
    overrides: &[CategoryOverride],
    forms: &[FormChoice],
    mount: Option<&str>,
) -> Mapping {
    // The root's own FULL_PATH is the mount of everything below; without one, the path the tree
    // was requested at is (a subtree reply may leave its root bare).
    let root = tree
        .root
        .full_path()
        .filter(|path| path.starts_with('/'))
        .or(Some(endpoint.path.as_str()).filter(|path| validate_address(path).is_ok()))
        .unwrap_or("/")
        .to_owned();
    // The first choice for a form wins, as a list read in order would give.
    let mut chosen = HashMap::new();
    for o in overrides {
        chosen
            .entry((o.full_path.as_str(), domain::canonical(&o.form)))
            .or_insert(o.category);
    }
    // A form the user chose a category for is one they want: it imports as a ticked one does.
    let ticked = (forms
        .iter()
        .map(|f| (f.full_path.as_str(), domain::canonical(&f.form))))
    .chain(chosen.keys().cloned())
    .collect();
    let mut walker = Walker {
        overrides: chosen,
        ticked,
        seen: HashSet::new(),
        root: root.clone(),
        mount: mount.map(str::to_owned),
        skipped: Vec::new(),
        notices: Vec::new(),
        events: Vec::new(),
        parameters: Vec::new(),
        addresses: HashSet::new(),
        keys: HashSet::new(),
        next_suffix: HashMap::new(),
        forms: Vec::new(),
    };
    walker.node(&tree.root, None);
    // A choice that names no form of the tree did nothing, which the user should hear.
    let choices = (overrides.iter())
        .map(|o| (&o.full_path, &o.form, NoticeCode::OverrideUnmatched))
        .chain((forms.iter()).map(|f| (&f.full_path, &f.form, NoticeCode::FormUnmatched)));
    let mut reported = HashSet::new();
    for (full_path, source_type, code) in choices {
        let form = domain::canonical(source_type);
        if !walker.seen.contains(&(full_path.clone(), form.clone()))
            && reported.insert((full_path.as_str(), form.clone(), code.code()))
        {
            walker.notices.push(Notice {
                path: full_path.clone(),
                form: Some(form),
                code,
                detail: format!("no form with TYPE {source_type} at this address"),
            });
        }
    }
    let mut notices = walker.notices;
    if let Some(info) = host_info {
        unadvertised(tree, info, &root, &mut notices);
    }
    let output = output::output(host_info, endpoint, &root, &mut notices);
    let mut definition =
        DefinitionData::new(DefinitionId(0), output::receiver_name(host_info, endpoint));
    definition.description = tree.root.description().unwrap_or("").to_owned();
    definition.events = walker.events;
    definition.parameters = walker.parameters;
    names_apart(&mut definition);
    Mapping {
        definition,
        skipped: walker.skipped,
        notices,
        output,
        forms: walker.forms,
    }
}

/// The walk's state: what it has found so far, in document order.
struct Walker<'a> {
    /// The user's category choices by `FULL_PATH` and canonical `TYPE`.
    overrides: HashMap<(&'a str, String), Category>,
    /// The forms the user ticked (or chose a category for), by `FULL_PATH` and canonical `TYPE`.
    ticked: HashSet<(&'a str, String)>,
    /// The `FULL_PATH` and canonical `TYPE` of every form reached, when there are choices to
    /// check against them.
    seen: HashSet<(String, String)>,
    /// The path the root sits at: its own `FULL_PATH`, else the path the tree was requested at.
    root: String,
    /// The template mount keys are made relative to.
    mount: Option<String>,
    skipped: Vec<Skipped>,
    notices: Vec<Notice>,
    events: Vec<EventDef>,
    parameters: Vec<ParameterDef>,
    /// Addresses already described by a node.
    addresses: HashSet<String>,
    /// Entry keys already allocated.
    keys: HashSet<String>,
    /// For each key base that has clashed, the suffix to try next: every smaller one is taken.
    next_suffix: HashMap<String, usize>,
    /// The forms of each address with `OVERLOADS`.
    forms: Vec<AddressForms>,
}

/// How a form is weighed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
    /// The node's own form, or the overload standing in for it: its category is inferred.
    Own,
    /// An overload, as it imports when ticked: an event unless the user chose otherwise.
    Ticked,
}

/// A form that can be an entry, before its address chooses one parameter.
struct Candidate {
    source_type: String,
    /// The owner's own form, not an overload.
    primary: bool,
    category: Category,
    category_source: CategorySource,
    description: String,
    trigger: TriggerEncoding,
    fields: Vec<FieldDef>,
    /// What it earns if it becomes an entry.
    notices: Vec<NoticeCode>,
}

/// A node's address, or where to report it and why it is unusable.
type Address = Result<String, (String, SkipReason)>;

fn join(base: &str, name: &str) -> String {
    if base.ends_with('/') {
        format!("{base}{name}")
    } else {
        format!("{base}/{name}")
    }
}

impl Walker<'_> {
    /// Visit `node`, whose `CONTENTS` names put it at `implied` (None for the root): its own
    /// form, then its overloads, then its children, depth first.
    fn node(&mut self, node: &SourceNode, implied: Option<&str>) {
        let declared = node.attribute("FULL_PATH");
        let declared_text = declared.and_then(Json::as_str);
        let fallback = implied.unwrap_or(&self.root).to_owned();
        let address: Address = match declared_text {
            None if declared.is_none() => Err((fallback, SkipReason::MissingFullPath)),
            None => Err((fallback, SkipReason::InvalidPath)),
            Some(path) if validate_address(path).is_err() => {
                Err((path.to_owned(), SkipReason::InvalidPath))
            }
            // A path that disagrees with its CONTENTS names is reported, never silently
            // rewritten (decided 2026-12-06).
            Some(path) if implied.is_some_and(|p| p != path) => {
                Err((path.to_owned(), SkipReason::PathMismatch))
            }
            Some(path) => Ok(path.to_owned()),
        };
        let method = node.attribute("TYPE").is_some() || node.contents().is_none();
        let overloads = node.overloads().unwrap_or_default();
        if method || !overloads.is_empty() {
            let duplicate = match &address {
                Ok(path) => !self.addresses.insert(path.clone()),
                Err(_) => false,
            };
            let mut claimed = HashSet::new();
            let mut candidates = Vec::new();
            let mut report = Vec::new();
            // Whether a form already stands for the node: its own, else its first usable
            // overload (decided 2026-12-09: overloads import only when ticked, so that any
            // conformant tree still imports where a node's own form can't).
            let mut standing = false;
            if method {
                let judged = self.form(node, None, &address, duplicate, &mut claimed, Pick::Own);
                standing = judged.is_ok();
                report.push(self.settle(node, None, judged, true, &mut candidates));
            }
            for overload in overloads {
                let ticked = self.ticked(&address, overload);
                let mut judge = |walker: &mut Self, pick| {
                    walker.form(
                        overload,
                        Some(node),
                        &address,
                        duplicate,
                        &mut claimed,
                        pick,
                    )
                };
                let (judged, tried) = if standing {
                    let pick = Pick::Ticked;
                    (judge(self, pick), ticked)
                } else {
                    let judged = match judge(self, Pick::Own) {
                        Err(_) if ticked => judge(self, Pick::Ticked),
                        judged => judged,
                    };
                    standing = judged.is_ok();
                    (judged, true)
                };
                report.push(self.settle(overload, Some(node), judged, tried, &mut candidates));
            }
            if let (Ok(path), false) = (&address, duplicate) {
                for (source_type, status) in self.resolve(path, candidates) {
                    let left_out = report.iter_mut().find(|r| {
                        r.status == FormStatus::Imported
                            && r.source_type.as_deref() == Some(source_type.as_str())
                    });
                    if let Some(report) = left_out {
                        report.status = status;
                    }
                }
                if !overloads.is_empty() {
                    self.forms.push(AddressForms {
                        path: path.clone(),
                        forms: report,
                    });
                }
            }
        } else if let Err((path, reason)) = &address
            && *reason != SkipReason::MissingFullPath
        {
            // A container may omit FULL_PATH; a wrong one is reported.
            self.skipped.push(Skipped {
                path: path.clone(),
                source_type: None,
                reason: *reason,
            });
        }
        // Below the root, a child's address is what the `CONTENTS` names spell, whatever a
        // container's own FULL_PATH says: each method under a wrong container reports its own
        // mismatch, and one that agrees with the names is kept. The root's FULL_PATH is the mount.
        let base = match (implied, declared_text) {
            (Some(implied), _) => implied.to_owned(),
            (None, Some(path)) if path.starts_with('/') => path.to_owned(),
            (None, _) => self.root.clone(),
        };
        for (name, child) in node.contents().unwrap_or_default() {
            self.node(child, Some(&join(&base, name)));
        }
    }

    /// Whether the user ticked `overload` at `address`, or chose a category for it.
    fn ticked(&self, address: &Address, overload: &SourceNode) -> bool {
        match (address, overload.type_tag()) {
            (Ok(path), Some(tag)) => self
                .ticked
                .contains(&(path.as_str(), domain::canonical(tag))),
            _ => false,
        }
    }

    /// Settle a judged form: `tried` (the node's own, standing in for it, or ticked), it joins
    /// `candidates` or is reported skipped; otherwise it is only offered. Returns its report.
    fn settle(
        &mut self,
        form: &SourceNode,
        owner: Option<&SourceNode>,
        judged: Result<Candidate, Skipped>,
        tried: bool,
        candidates: &mut Vec<Candidate>,
    ) -> FormReport {
        let status = match &judged {
            Ok(_) if tried => FormStatus::Imported,
            Ok(_) => FormStatus::Offered,
            Err(skip) => FormStatus::Unusable(skip.reason),
        };
        match judged {
            Ok(candidate) if tried => candidates.push(candidate),
            Err(skip) if tried => self.skipped.push(skip),
            _ => {}
        }
        FormReport {
            source_type: form.type_tag().map(str::to_owned),
            description: describe(form, owner).to_owned(),
            overload: owner.is_some(),
            status,
        }
    }

    /// Judge one form of the node at `address`: the node's own (`owner` None) or an overload,
    /// weighed as `pick` says. A form that can be an entry is a candidate; any other is a skip.
    fn form(
        &mut self,
        form: &SourceNode,
        owner: Option<&SourceNode>,
        address: &Address,
        duplicate: bool,
        claimed: &mut HashSet<String>,
        pick: Pick,
    ) -> Result<Candidate, Skipped> {
        let tag = form.type_tag();
        let skip = |path: &str, reason| {
            Err(Skipped {
                path: path.to_owned(),
                source_type: tag.map(str::to_owned),
                reason,
            })
        };
        let path = match address {
            Ok(path) => path.as_str(),
            Err((path, reason)) => return skip(path, *reason),
        };
        if duplicate {
            return skip(path, SkipReason::DuplicatePath);
        }
        if owner.is_some() {
            if form.contents().is_some() {
                return skip(path, SkipReason::OverloadContents);
            }
            if form.overloads().is_some() {
                return skip(path, SkipReason::NestedOverloads);
            }
            match form.attribute("FULL_PATH").map(Json::as_str) {
                None => {}
                Some(Some(own)) if own == path => {}
                Some(Some(own)) => return skip(own, SkipReason::OverloadPathMismatch),
                Some(None) => return skip(path, SkipReason::InvalidPath),
            }
        }
        let Some(tag) = tag else {
            let reason = if form.attribute("TYPE").is_some() {
                SkipReason::InvalidType
            } else {
                // A missing TYPE does not prove a zero-argument event: no signature is guessed.
                SkipReason::MissingType
            };
            return skip(path, reason);
        };
        // A form claims its canonical TYPE only on becoming a candidate (below), so an unusable
        // form doesn't block a usable one with the same TYPE.
        let form_key = domain::canonical(tag);
        if !self.ticked.is_empty() {
            self.seen.insert((path.to_owned(), form_key.clone()));
        }
        if claimed.contains(&form_key) {
            return skip(path, SkipReason::DuplicateForm);
        }
        // An overload without ACCESS takes its owner's; neither means writable.
        let access = match form
            .attribute("ACCESS")
            .or_else(|| owner.and_then(|o| o.attribute("ACCESS")))
        {
            None => None,
            Some(value) => match value.as_i64() {
                Some(access @ 0..=3) => Some(access),
                _ => return skip(path, SkipReason::InvalidAccess),
            },
        };
        match access {
            Some(0) => return skip(path, SkipReason::NoValueAccess),
            Some(1) => return skip(path, SkipReason::ReadOnly),
            _ => {}
        }
        let signature = match domain::signature(tag) {
            Ok(signature) => signature,
            Err(reason) => return skip(path, reason),
        };
        // Event against parameter: a usable VALUE makes a parameter (with a notice if ACCESS
        // says write-only); without one it is an event, a guess unless ACCESS says write-only.
        // A parameter is a value qtable holds and Play sends again, so it must start from the
        // receiver's own, never from one made up from the range (decided 2026-12-08); a VALUE
        // the parameter's domain can't hold counts as none (below, once the domain is built).
        // A T or F tag is itself the value, so a boolean form is a parameter and no guess.
        let mut notices = Vec::new();
        let observed = match &signature {
            Signature::Trigger(_) => false,
            Signature::Arguments(letters) => domain::observed_all(letters, form),
        };
        let inferred = match &signature {
            Signature::Trigger(_) => Category::Event,
            Signature::Arguments(letters) => {
                let tagged = letters.iter().all(|c| matches!(c, 'T' | 'F'));
                match (access == Some(2), observed || tagged) {
                    (true, _) if observed => {
                        notices.push(NoticeCode::WriteOnlyValue);
                        Category::Parameter
                    }
                    (true, _) => Category::Event,
                    (false, true) => Category::Parameter,
                    (false, false) => {
                        notices.push(NoticeCode::CategoryLowConfidence);
                        Category::Event
                    }
                }
            }
        };
        // The user's choice wins; a ticked overload is otherwise an event, as they asked for it
        // (decided 2026-12-09), which a refresh keeps as theirs.
        let chosen = (self.overrides.get(&(path, form_key.clone())).copied())
            .or((pick == Pick::Ticked).then_some(Category::Event));
        let (mut category, category_source) = match chosen {
            Some(category) => {
                notices.clear();
                (category, CategorySource::User)
            }
            None => (inferred, CategorySource::Import),
        };
        let (trigger, fields) = match signature {
            Signature::Trigger(_) if category == Category::Parameter => {
                return skip(path, SkipReason::TriggerCannotBeParameter);
            }
            Signature::Trigger(trigger) => (trigger, Vec::new()),
            Signature::Arguments(letters) => {
                let mut built = domain::arguments(&letters, category == Category::Parameter, form);
                // A VALUE the parameter can't hold (outside its RANGE, a value not among its
                // VALS) leaves it nothing of the receiver's to start from, as no VALUE does:
                // inferred, it is an event too (decided 2026-12-08, `ranges-and-seeds`'
                // `/outside`). The VALUE stays in the source, and the notice says it was
                // replaced.
                let unheld = |built: &Result<domain::Arguments, SkipReason>| {
                    built
                        .as_ref()
                        .is_ok_and(|a| a.notices.contains(&NoticeCode::ValueSeedReplaced))
                };
                if category == Category::Parameter && chosen.is_none() && observed && unheld(&built)
                {
                    category = Category::Event;
                    notices.retain(|code| *code != NoticeCode::WriteOnlyValue);
                    if access != Some(2) {
                        notices.push(NoticeCode::CategoryLowConfidence);
                    }
                    built = domain::arguments(&letters, false, form);
                }
                match built {
                    Ok(arguments) => {
                        notices.extend(arguments.notices);
                        (TriggerEncoding::Bare, arguments.fields)
                    }
                    Err(reason) => return skip(path, reason),
                }
            }
        };
        // An owner's CRITICAL holds for every form; an overload can add it, not take it away.
        if form.critical() == Some(true) || owner.and_then(SourceNode::critical) == Some(true) {
            notices.push(NoticeCode::CriticalTransport);
        }
        claimed.insert(form_key);
        Ok(Candidate {
            source_type: tag.to_owned(),
            primary: owner.is_none(),
            category,
            category_source,
            description: describe(form, owner).to_owned(),
            trigger,
            fields,
            notices,
        })
    }

    /// Make the entries of one address: every event, and one parameter (the user's choice, else
    /// the first in document order); another value form stays in the source as an alternative.
    /// Returns what became of each candidate that made no entry, by `TYPE`.
    fn resolve(&mut self, path: &str, mut candidates: Vec<Candidate>) -> Vec<(String, FormStatus)> {
        let parameter = |c: &Candidate| c.category == Category::Parameter;
        let chosen = candidates
            .iter()
            .position(|c| parameter(c) && c.category_source == CategorySource::User)
            .or_else(|| candidates.iter().position(parameter));
        if let Some(index) = chosen {
            let reported = candidates[index].fields.clone();
            for candidate in &mut candidates {
                if candidate.category == Category::Event {
                    seed_from(&mut candidate.fields, &reported);
                }
            }
        }
        let selected_overload = chosen
            .filter(|&index| !candidates[index].primary)
            .map(|index| candidates[index].source_type.clone());
        let mut left_out = Vec::new();
        let mut alternates = Vec::new();
        let mut entries = Vec::new();
        for (index, candidate) in candidates.into_iter().enumerate() {
            if parameter(&candidate) && Some(index) != chosen {
                if candidate.category_source == CategorySource::User {
                    self.skipped.push(Skipped {
                        path: path.to_owned(),
                        source_type: Some(candidate.source_type.clone()),
                        reason: SkipReason::ParameterConflict,
                    });
                    let refused = FormStatus::Unusable(SkipReason::ParameterConflict);
                    left_out.push((candidate.source_type, refused));
                } else {
                    alternates.push(candidate.source_type.clone());
                    left_out.push((candidate.source_type, FormStatus::Alternate));
                }
                continue;
            }
            entries.push(candidate);
        }
        for (index, candidate) in entries.into_iter().enumerate() {
            for code in &candidate.notices {
                self.notice(path, Some(&candidate.source_type), *code, String::new());
            }
            // The first entry (the node's own form, or the form standing for it) keeps the bare
            // key and name, so ticking another form later doesn't rename it: a key that changed
            // would cost the entry's envelopes, values and mappings at Use Definition.
            let later = index > 0;
            let key = EntryKey(self.key(path, &candidate.source_type, later));
            let name = entry_name(path, &candidate.source_type, later);
            let source = Some(EntrySource {
                origin: SourceOrigin {
                    full_path: path.to_owned(),
                    form: domain::canonical(&candidate.source_type),
                },
                source_type: candidate.source_type,
                category: candidate.category_source,
            });
            let address = OscAddress::Absolute(path.to_owned());
            match candidate.category {
                Category::Event => self.events.push(EventDef {
                    key,
                    name,
                    path: address,
                    description: candidate.description,
                    fields: candidate.fields,
                    trigger_encoding: candidate.trigger,
                    source,
                }),
                Category::Parameter => self.parameters.push(ParameterDef {
                    key,
                    name,
                    path: address,
                    description: candidate.description,
                    fields: candidate.fields,
                    send_mode: SendMode::Continuous,
                    source,
                }),
            }
        }
        if let Some(source_type) = selected_overload {
            self.notice(
                path,
                Some(&source_type),
                NoticeCode::ParameterOverloadSelected,
                format!("TYPE {source_type}"),
            );
        }
        if !alternates.is_empty() {
            self.notice(
                path,
                None,
                NoticeCode::AlternateValueFormRetained,
                format!("TYPE {}", alternates.join(", ")),
            );
        }
        left_out
    }

    /// A notice at `path`, about the form with this `TYPE` when it names one.
    fn notice(&mut self, path: &str, form: Option<&str>, code: NoticeCode, detail: String) {
        self.notices.push(Notice {
            path: path.to_owned(),
            form: form.map(domain::canonical),
            code,
            detail,
        });
    }

    /// A readable key from the path: with the form's TYPE for an address's later entries (the
    /// first keeps the bare key), and the smallest free `_2`, `_3`, … on a clash, in document order.
    fn key(&mut self, path: &str, source_type: &str, suffixed: bool) -> String {
        // A template's keys name the shape, not the target: the path under its mount.
        let under = self
            .mount
            .as_deref()
            .and_then(|mount| path.strip_prefix(mount))
            .filter(|rest| rest.starts_with('/'))
            .unwrap_or(path);
        let mut base = match slug(under) {
            slug if slug.is_empty() => "p_entry".to_owned(),
            slug if slug == DEVICE_ON => format!("p_{DEVICE_ON}"),
            slug if slug == TARGET_PATH => format!("p_{TARGET_PATH}"),
            slug => slug,
        };
        if suffixed {
            let form = slug(&domain::canonical(source_type));
            base = format!("{base}_{}", if form.is_empty() { "bare" } else { &form });
        }
        if self.keys.insert(base.clone()) {
            return base;
        }
        // Keys are never freed, so the search resumes where the last clash on this base ended.
        let suffix = self.next_suffix.entry(base.clone()).or_insert(2);
        loop {
            let key = format!("{base}_{suffix}");
            *suffix += 1;
            if self.keys.insert(key.clone()) {
                return key;
            }
        }
    }
}

/// A form's `DESCRIPTION`, else its owner's: an overload's falls back to the node it belongs to.
fn describe<'a>(form: &'a SourceNode, owner: Option<&'a SourceNode>) -> &'a str {
    form.description()
        .or_else(|| owner.and_then(SourceNode::description))
        .unwrap_or("")
}

/// Lowercase ASCII, each run of anything outside `[a-z0-9]` one `_`, none at either end.
fn slug(text: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in text.chars().map(|c| c.to_ascii_lowercase()) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap && !out.is_empty() {
                out.push('_');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}

/// The last segment of the path as written (`/` for the root); a second or later entry at one
/// address adds its TYPE, so the two read apart: "x (fs)". `names_apart` then lengthens a name
/// whose last segment another address shares.
fn entry_name(path: &str, source_type: &str, suffixed: bool) -> String {
    let last = if path == "/" {
        "/"
    } else {
        path.rsplit('/').next().unwrap_or(path)
    };
    if suffixed {
        let form = if source_type.is_empty() {
            "bare"
        } else {
            source_type
        };
        format!("{last} ({form})")
    } else {
        last.to_owned()
    }
}

/// An event at a parameter's address fires, from its defaults, what the receiver reported for
/// the parameter rather than numbers made up from its range: firing bopOS's `/bop/master [ff]`
/// from zeros set its master to silence (live smoke test, 2026-12-08). Each of the event's
/// leading arguments of the parameter's types whose seed was made up takes the parameter's
/// observed value where it can hold it; the rest keep their neutral seeds (zero brought inside
/// the range, the first option, empty text), as an argument with no counterpart has nothing
/// better to start from.
fn seed_from(fields: &mut [FieldDef], parameter: &[FieldDef]) {
    let seeded = |f: &FieldDef| f.source.as_ref().map(|s| s.seed_source);
    for (field, theirs) in fields.iter_mut().zip(parameter) {
        if field.value_type != theirs.value_type {
            break;
        }
        if seeded(field) == Some(SeedSource::Synthesized)
            && seeded(theirs) == Some(SeedSource::Observed)
            && holds(field, &theirs.default)
        {
            field.default = theirs.default.clone();
            if let Some(source) = &mut field.source {
                source.seed_source = SeedSource::Observed;
            }
        }
    }
}

/// Give each address whose last segment another entry's address also ends with as many of its
/// trailing segments as make it unique, so the face and the clip editor tell them apart:
/// bopOS's `/0/trig/gain` and `/0/tilt/gain` read "trig gain" and "tilt gain", not "gain" twice
/// (decided 2026-12-08, before names froze into saved sets). An entry's "(TYPE)" stays after it.
/// Names only: keys come from the whole path and are unique already.
fn names_apart(definition: &mut DefinitionData) {
    let paths: HashSet<String> = (definition.events.iter())
        .map(|e| &e.source)
        .chain(definition.parameters.iter().map(|p| &p.source))
        .filter_map(|source| Some(source.as_ref()?.origin.full_path.clone()))
        .collect();
    let labels = labels(&paths);
    if labels.is_empty() {
        return;
    }
    let rename = |name: &mut String, source: &Option<EntrySource>| {
        let Some(path) = source.as_ref().map(|s| &s.origin.full_path) else {
            return;
        };
        if let Some(label) = labels.get(path.as_str()) {
            let last = path.rsplit('/').next().unwrap_or(path);
            if let Some(rest) = name.strip_prefix(last) {
                *name = format!("{label}{rest}");
            }
        }
    };
    for event in &mut definition.events {
        rename(&mut event.name, &event.source);
    }
    for parameter in &mut definition.parameters {
        rename(&mut parameter.name, &parameter.source);
    }
}

/// For each of `paths` that needs more than its last segment to be told apart from the others,
/// the fewest trailing segments that no other path ends with, joined by spaces (or its whole
/// path's segments, when another path ends with all of them).
fn labels(paths: &HashSet<String>) -> HashMap<&str, String> {
    let split: Vec<(&str, Vec<&str>)> = paths
        .iter()
        .map(|path| {
            (
                path.as_str(),
                path.split('/').filter(|s| !s.is_empty()).collect(),
            )
        })
        .collect();
    fn tail<'a>(segments: &'a [&'a str], k: usize) -> &'a [&'a str] {
        &segments[segments.len().saturating_sub(k)..]
    }
    let deepest = split.iter().map(|(_, s)| s.len()).max().unwrap_or(0);
    let counts: Vec<HashMap<&[&str], usize>> = (1..=deepest)
        .map(|k| {
            let mut count = HashMap::new();
            for (_, segments) in &split {
                *count.entry(tail(segments, k)).or_insert(0) += 1;
            }
            count
        })
        .collect();
    let mut labels = HashMap::new();
    for (path, segments) in &split {
        let k = (1..=segments.len())
            .find(|&k| counts[k - 1][tail(segments, k)] == 1)
            .unwrap_or(segments.len());
        if k > 1 {
            labels.insert(*path, tail(segments, k).join(" "));
        }
    }
    labels
}

/// Whether `field` can hold `argument`: of its type, one of its options for an Enum, and inside
/// its span for a number (0 to 1 for a Toggle, its range otherwise).
pub(super) fn holds(field: &FieldDef, argument: &OscArgument) -> bool {
    if FieldType::of(argument) != field.value_type {
        return false;
    }
    if field.control == Control::Enum {
        return field.options.iter().any(|o| o.value == *argument);
    }
    if let (Control::Colour, OscArgument::String(text)) = (field.control, argument) {
        return Rgba::parse(text).is_some();
    }
    let number = match argument {
        OscArgument::Float(v) => f64::from(*v),
        OscArgument::Int(v) => f64::from(*v),
        OscArgument::Bool(_) | OscArgument::String(_) | OscArgument::Colour(_) => return true,
    };
    let spec = field.spec();
    spec.min <= number && number <= spec.max
}

/// The current value a Surface holds for `field` to send `argument`, which the field `holds`:
/// the text for a Text argument, an option's index for an Enum, the number for the rest.
pub(super) fn current(field: &FieldDef, argument: &OscArgument) -> CurrentValue {
    match (field.control, argument) {
        (Control::Text, OscArgument::String(text)) => CurrentValue::Text(text.clone()),
        (Control::Text, _) => CurrentValue::Text(String::new()),
        (Control::Colour, OscArgument::String(text)) => {
            CurrentValue::Number(Rgba::parse(text).unwrap_or(Rgba::BLACK).number())
        }
        (_, OscArgument::Colour(v)) => CurrentValue::Number(v.number()),
        (Control::Enum, _) => CurrentValue::Number(
            field
                .options
                .iter()
                .position(|o| o.value == *argument)
                .unwrap_or(0) as f64,
        ),
        (_, OscArgument::Float(v)) => CurrentValue::Number(f64::from(*v)),
        (_, OscArgument::Int(v)) => CurrentValue::Number(f64::from(*v)),
        (_, OscArgument::Bool(v)) => CurrentValue::Number(f64::from(*v)),
        (_, OscArgument::String(_)) => CurrentValue::Number(0.0),
    }
}

/// The optional node attributes `HOST_INFO`'s `EXTENSIONS` can advertise, `ARGUMENT_NAMES` among
/// them as drafted for the OSCQuery proposal on 2026-12-09.
const OPTIONAL: [&str; 11] = [
    "ACCESS",
    "VALUE",
    "RANGE",
    "DESCRIPTION",
    "TAGS",
    "EXTENDED_TYPE",
    "UNIT",
    "CRITICAL",
    "CLIPMODE",
    "OVERLOADS",
    "ARGUMENT_NAMES",
];

/// One notice naming the optional attributes the tree uses that `EXTENSIONS` doesn't advertise.
/// They are read all the same: a server's capability map can lag its tree (decided 2026-12-06).
/// Nothing when `HOST_INFO` has no `EXTENSIONS`.
fn unadvertised(tree: &SourceTree, info: &HostInfo, at: &str, notices: &mut Vec<Notice>) {
    if info
        .attribute("EXTENSIONS")
        .and_then(Json::as_object)
        .is_none()
    {
        return;
    }
    let mut used = HashSet::new();
    let mut stack = vec![&tree.root];
    while let Some(node) = stack.pop() {
        used.extend(node.attributes().iter().map(|(key, _)| key.as_str()));
        if let Some(forms) = node.overloads() {
            used.insert("OVERLOADS");
            stack.extend(forms);
        }
        stack.extend(node.contents().unwrap_or_default().iter().map(|(_, c)| c));
    }
    let missing: Vec<&str> = OPTIONAL
        .into_iter()
        .filter(|name| used.contains(name) && !info.supports(name))
        .collect();
    if !missing.is_empty() {
        notices.push(Notice {
            path: at.to_owned(),
            form: None,
            code: NoticeCode::ExtensionsNotAdvertised,
            detail: missing.join(", "),
        });
    }
}
