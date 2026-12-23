//! From a fetched receiver to one engine edit.
//!
//! [`plan`] reads what [`fetch`](super::fetch) returned and what the user chose (which subtree,
//! whether to use it as a template, which tracks, which Output) and builds the
//! [`ProjectEdit::ImportReceiver`] that commits it, with the mapping's report beside it. It reads
//! the project but changes nothing, sends nothing and asks the receiver nothing, so a client can
//! run it on any thread, show the report, and hand the edit to the engine as one command.

mod variable;

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use crate::edit::{ImportOutput, ImportReceiver, ImportSurface, ProjectEdit};
use crate::model::{
    ChainGap, CurrentValue, DefinitionData, DefinitionSource, EntryKey, EntrySource, FieldDef,
    FieldKey, ModelError, Path, Project, SeedSource, SourceSnapshot, TrackId, validate_address,
    validate_variable_name,
};

use super::map::{
    CategoryOverride, Endpoint, FormChoice, Mapping, current, holds, map, map_template,
};
use super::{Fetched, HostInfo, SourceNode, SourceTree};

pub use variable::{ImportVariable, variable_name};

/// One track the import places a Surface on.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportTrack {
    pub track: TrackId,
    /// The Target Path this track drives (`/strings`), or None for the default: empty for an
    /// absolute import, the picked subtree for a template.
    pub path: Option<String>,
    /// The chain gap the Surface goes in, or none chosen: then after the track's last source.
    pub gap: Option<ChainGap>,
}

impl ImportTrack {
    /// `track`, with the default path, where an unplaced source lands.
    pub fn new(track: TrackId) -> Self {
        ImportTrack {
            track,
            path: None,
            gap: None,
        }
    }

    /// `track`, driving the receiver's target at `path`.
    pub fn at(track: TrackId, path: impl Into<String>) -> Self {
        ImportTrack {
            path: Some(path.into()),
            ..Self::new(track)
        }
    }
}

/// Which Output the import sends to.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum OutputChoice {
    /// A new Output from the receiver's `HOST_INFO`, or none when it gave no usable UDP
    /// destination (the mapping's notices say why).
    #[default]
    New,
    /// An Output already in the set; its destination stays as it is.
    Existing(TrackId),
    /// No Output; the tracks' routes stay as they are.
    None,
}

/// What the user chose.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportRequest {
    /// The tracks to place a Surface on; at least one.
    pub tracks: Vec<ImportTrack>,
    /// The subtree to import, as its address (`/strings`); None imports the tree whole.
    pub pick: Option<String>,
    /// A relative import: the entries under the picked subtree become relative to it, and each
    /// Surface's Target Path says which of the receiver's targets it drives. Needs `pick`.
    pub relative: bool,
    /// A path variable of this name in place of the picked node's own name in the Target Path,
    /// holding the names of its like siblings and resting on the picked one (`variable_name`
    /// gives the usual name). Needs `relative`, and one track with no path of its own.
    pub variable: Option<String>,
    /// The user's event-against-parameter choices.
    pub overrides: Vec<CategoryOverride>,
    /// The overloads the user ticked, each imported as an event beside its node's own form
    /// (the mapping's `forms` lists what can be ticked).
    pub forms: Vec<FormChoice>,
    /// The Output, to which the tracks route (none leaves their routes as they are).
    pub output: OutputChoice,
    /// When the tree was fetched, in seconds since the Unix epoch, for the snapshot.
    pub fetched_at: Option<u64>,
}

impl Default for ImportRequest {
    fn default() -> Self {
        ImportRequest {
            tracks: Vec::new(),
            pick: None,
            relative: false,
            variable: None,
            overrides: Vec::new(),
            forms: Vec::new(),
            output: OutputChoice::New,
            fetched_at: None,
        }
    }
}

/// What [`plan`] proposes.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportPlan {
    /// The one edit that commits the import: send it as `Command::Edit`.
    pub edit: ProjectEdit,
    /// The mapping behind it: the definition, what was left out and why, notices, and the
    /// proposed Output (which an existing Output's destination can be compared with).
    pub mapping: Mapping,
    /// What the picked node's siblings gave, when the request named a variable.
    pub variable: Option<ImportVariable>,
}

/// Why no edit could be made.
#[derive(Clone, Debug, PartialEq)]
pub enum ImportError {
    /// The request names no track.
    NoTracks,
    /// A track that is not in the set.
    UnknownTrack(TrackId),
    /// An Output that is not in the set.
    UnknownOutput(TrackId),
    /// A relative import without a picked subtree to be relative to, or of the whole tree.
    RelativeNeedsSubtree,
    /// A path variable for an import that isn't relative, whose addresses ignore the Target Path.
    VariableNeedsRelative,
    /// A path variable for several tracks, or for one with a Target Path of its own: the variable
    /// makes the Target Path, and reaches every sibling from one Surface.
    VariableTakesOneTrack,
    /// A path variable's name that is no such name.
    BadVariableName { name: String, error: ModelError },
    /// A path variable for a node none of whose siblings makes the entries it makes (the same
    /// addresses under it, in the same forms).
    NoLikeSibling(String),
    /// The picked path is no address, or the tree has no node there.
    NoSuchSubtree(String),
    /// A Target Path that is no path.
    BadPath { path: String, error: ModelError },
    /// Nothing in the chosen part of the tree became an entry; `skipped` in the mapping says why.
    NothingToImport { skipped: usize },
    /// A template's Target Path whose node doesn't make the entries the picked subtree makes
    /// (the same addresses under it, in the same forms), or any Target Path of a template
    /// picked at a single node, which has nothing under it to share: `sibling` is the first
    /// such path, None when a lone node was picked with no other path.
    UnlikeSibling {
        pick: String,
        sibling: Option<String>,
    },
    /// The mapped definition is one the model refuses (a mapping fault, not the user's).
    Invalid(ModelError),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::NoTracks => write!(f, "choose a track to place the Surface on"),
            ImportError::UnknownTrack(track) => write!(f, "unknown track with id {}", track.0),
            ImportError::UnknownOutput(output) => write!(f, "unknown output with id {}", output.0),
            ImportError::RelativeNeedsSubtree => {
                write!(f, "the whole tree has nothing to be relative to")
            }
            ImportError::VariableNeedsRelative => {
                write!(f, "a variable needs a relative import")
            }
            ImportError::VariableTakesOneTrack => write!(
                f,
                "a variable goes on one track, and makes its Target Path itself"
            ),
            ImportError::BadVariableName { name, error } => write!(f, "{name:?}: {error}"),
            ImportError::NoLikeSibling(pick) => write!(f, "no sibling is shaped like {pick}"),
            ImportError::NoSuchSubtree(path) => {
                write!(f, "the receiver's tree has no node at {path}")
            }
            ImportError::BadPath { path, error } => write!(f, "{path:?}: {error}"),
            ImportError::NothingToImport { skipped: 0 } => {
                write!(f, "nothing to import: the tree has no method")
            }
            ImportError::NothingToImport { skipped } => write!(
                f,
                "nothing to import: all {skipped} form(s) were left out (see the report)"
            ),
            ImportError::UnlikeSibling {
                pick,
                sibling: Some(sibling),
            } => write!(f, "{sibling} isn't shaped like {pick}: import it by itself"),
            ImportError::UnlikeSibling {
                pick,
                sibling: None,
            } => write!(f, "nothing under {pick} to be relative to"),
            ImportError::Invalid(error) => {
                write!(f, "the receiver's definition is invalid: {error}")
            }
        }
    }
}

impl std::error::Error for ImportError {}

/// Build the edit that imports `fetched` as `request` says, into `project`.
///
/// Checks what it can without the engine: the request names tracks, a template has its subtree,
/// every path reads as a path, the pick exists, something becomes an entry, the definition
/// validates, each of a template's Target Paths that the tree has makes the same entries as
/// the picked subtree, and a path variable has at least one like sibling to reach. Like siblings
/// that don't fit a variable refuse nothing: the import is then relative with no variable, and
/// `ImportPlan::variable` says why. What only the set can answer (an unknown or unsuitable track, a path set on a track
/// that a template would make move an address) comes back when the edit is applied, in full, with
/// the set untouched.
pub fn plan(
    project: &Project,
    fetched: &Fetched,
    request: &ImportRequest,
) -> Result<ImportPlan, ImportError> {
    if request.tracks.is_empty() {
        return Err(ImportError::NoTracks);
    }
    asks_for_what_fits(request)?;
    if let Some(t) = request
        .tracks
        .iter()
        .find(|t| project.track(t.track).is_none())
    {
        return Err(ImportError::UnknownTrack(t.track));
    }
    if let OutputChoice::Existing(output) = &request.output
        && project.output(*output).is_none()
    {
        return Err(ImportError::UnknownOutput(*output));
    }
    let Read {
        mapping,
        variable,
        mount,
        picked_shape,
        endpoint,
        root,
    } = read(fetched, request)?;
    let host_info = fetched.host_info.as_ref().ok();
    let declared = variable.as_ref().and_then(|v| v.variable.as_ref().ok());

    let surfaces = request
        .tracks
        .iter()
        .map(|t| {
            let path = match &t.path {
                Some(path) => target_path(path)?,
                None => Path::default(),
            };
            // A template Surface that drives another of the receiver's targets starts from that
            // target's own values, not the picked one's (which the definition's defaults hold).
            // A sibling the tree lacks has nothing to compare or start from: it keeps the
            // definition's defaults.
            let values = match (&mount, &picked_shape) {
                (Some(mount), Some(picked)) if !path.is_empty() && path != *mount => {
                    match find(&fetched.tree.root, root, path.as_str()) {
                        Some(node) => {
                            let at = Sibling {
                                node,
                                at: path.as_str(),
                                mount: mount.as_str(),
                            };
                            let own = at.own(host_info, &endpoint, request);
                            // Paths named together are taken as like nodes (identical siblings);
                            // unlike ones would each get the picked subtree's entries, at
                            // addresses the receiver may not have, and lose their own.
                            if shape(&own, path.as_str()) != *picked {
                                return Err(ImportError::UnlikeSibling {
                                    pick: mount.as_str().to_owned(),
                                    sibling: Some(path.as_str().to_owned()),
                                });
                            }
                            at.values(&own, &mapping.definition)
                        }
                        None => Vec::new(),
                    }
                }
                _ => Vec::new(),
            };
            // The variable's one Surface takes no path of its own (checked above).
            let path = match (declared, &mount) {
                (Some(declared), Some(mount)) => {
                    Path::checked_by_caller(variable::braced(mount.as_str(), &declared.name))
                }
                _ => path,
            };
            Ok(ImportSurface {
                track: t.track,
                path,
                variables: declared.cloned().into_iter().collect(),
                at: t.gap,
                values,
            })
        })
        .collect::<Result<Vec<_>, ImportError>>()?;
    let output = match &request.output {
        OutputChoice::None => ImportOutput::None,
        OutputChoice::New => match &mapping.output {
            Some(proposed) => ImportOutput::New {
                name: proposed.name.clone(),
                destination: proposed.destination.clone(),
            },
            None => ImportOutput::None,
        },
        OutputChoice::Existing(output) => ImportOutput::Existing(*output),
    };
    let edit = ProjectEdit::ImportReceiver(Box::new(ImportReceiver {
        output,
        definition: mapping.definition.clone(),
        surfaces,
        template: mount,
    }));
    Ok(ImportPlan {
        edit,
        mapping,
        variable,
    })
}

/// What an import would bring in, as far as the receiver's tree alone tells.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportCheck {
    /// The definition it would place, what was left out and why.
    pub mapping: Mapping,
    /// What the picked node's siblings gave, when the request named a variable.
    pub variable: Option<ImportVariable>,
}

/// Whether the tree lets `request` be made, for a client that offers it before any track is
/// chosen: the refusals are [`plan`]'s own, from the same reading of the tree. It leaves out what
/// the set decides (`request.tracks` may be empty, and its Output isn't looked up).
pub fn check(fetched: &Fetched, request: &ImportRequest) -> Result<ImportCheck, ImportError> {
    asks_for_what_fits(request)?;
    let Read {
        mapping, variable, ..
    } = read(fetched, request)?;
    Ok(ImportCheck { mapping, variable })
}

/// Refuse a request whose parts don't go together, whatever the tree and the set hold.
fn asks_for_what_fits(request: &ImportRequest) -> Result<(), ImportError> {
    if request.relative && request.pick.is_none() {
        return Err(ImportError::RelativeNeedsSubtree);
    }
    if let Some(name) = &request.variable {
        if !request.relative {
            return Err(ImportError::VariableNeedsRelative);
        }
        validate_variable_name(name).map_err(|error| ImportError::BadVariableName {
            name: name.clone(),
            error,
        })?;
        let own_path = |t: &ImportTrack| t.path.as_ref().is_some_and(|path| !path.is_empty());
        if request.tracks.len() > 1 || request.tracks.iter().any(own_path) {
            return Err(ImportError::VariableTakesOneTrack);
        }
    }
    Ok(())
}

fn target_path(path: &str) -> Result<Path, ImportError> {
    Path::new(path).map_err(|error| ImportError::BadPath {
        path: path.to_owned(),
        error,
    })
}

/// The part of the tree a request picks, read as its import would place it.
struct Read<'a> {
    mapping: Mapping,
    variable: Option<ImportVariable>,
    /// The picked subtree a relative import's entries are relative to.
    mount: Option<Path>,
    /// What lies under `mount` (`shape`).
    picked_shape: Option<HashSet<(String, String)>>,
    endpoint: Endpoint,
    /// The address of the tree's root.
    root: &'a str,
}

fn read<'a>(fetched: &'a Fetched, request: &ImportRequest) -> Result<Read<'a>, ImportError> {
    let mut endpoint = Endpoint::from_url(&fetched.url);
    let root = fetched
        .tree
        .root
        .full_path()
        .filter(|path| path.starts_with('/'))
        .unwrap_or(&fetched.url.path);
    let picked;
    let tree = match request.pick.as_deref() {
        None => &fetched.tree,
        Some(pick) => {
            validate_address(pick).map_err(|_| ImportError::NoSuchSubtree(pick.to_owned()))?;
            let node = find(&fetched.tree.root, root, pick)
                .ok_or_else(|| ImportError::NoSuchSubtree(pick.to_owned()))?;
            picked = SourceTree { root: node.clone() };
            endpoint.path = pick.to_owned();
            &picked
        }
    };
    let host_info = fetched.host_info.as_ref().ok();
    let mount = match (request.relative, request.pick.as_deref()) {
        // The whole tree is nothing to be relative to.
        (true, Some("/")) => return Err(ImportError::RelativeNeedsSubtree),
        (true, Some(pick)) => Some(target_path(pick)?),
        _ => None,
    };
    let mut mapping = match &mount {
        Some(mount) => map_template(
            tree,
            host_info,
            &endpoint,
            &request.overrides,
            &request.forms,
            mount.as_str(),
        ),
        None => map(
            tree,
            host_info,
            &endpoint,
            &request.overrides,
            &request.forms,
        ),
    };
    if mapping.definition.events.is_empty() && mapping.definition.parameters.is_empty() {
        return Err(ImportError::NothingToImport {
            skipped: mapping.skipped.len(),
        });
    }
    mapping.definition.source = Some(DefinitionSource {
        snapshot: Some(Arc::new(SourceSnapshot {
            url: fetched.url.to_string(),
            pick: request.pick.clone().unwrap_or_default(),
            tree: fetched.tree_text.clone(),
            host_info: fetched.host_info_text.clone(),
            fetched_at: request.fetched_at,
        })),
        ..DefinitionSource::default()
    });
    mapping
        .definition
        .validate()
        .map_err(ImportError::Invalid)?;

    // A template's Surfaces share what lies under the pick, so a pick with nothing under it (a
    // single method) would make Surfaces that all send to the picked address.
    let others = |mount: &Path| {
        (request.tracks.iter())
            .filter_map(|t| t.path.clone())
            .find(|path| !path.is_empty() && path != mount.as_str())
    };
    if let Some(mount) = &mount
        && shape(&mapping.definition, mount.as_str()).is_empty()
    {
        return Err(ImportError::UnlikeSibling {
            pick: mount.as_str().to_owned(),
            sibling: others(mount),
        });
    }
    let picked_shape = mount
        .as_ref()
        .map(|mount| shape(&mapping.definition, mount.as_str()));

    let variable = match (&request.variable, &mount, &picked_shape) {
        (Some(name), Some(mount), Some(picked)) => Some(variable::from_siblings(
            name,
            mount.as_str(),
            picked,
            (fetched, root),
            (host_info, &endpoint),
            request,
        )?),
        _ => None,
    };
    Ok(Read {
        mapping,
        variable,
        mount,
        picked_shape,
        endpoint,
        root,
    })
}

/// Another of the receiver's targets, with the same shape as the picked one: the node at `at`,
/// standing where the picked subtree stands at `mount`.
struct Sibling<'a> {
    node: &'a SourceNode,
    at: &'a str,
    mount: &'a str,
}

impl Sibling<'_> {
    /// The definition this target's own subtree maps to, as a template mounted at `at`.
    fn own(
        &self,
        host_info: Option<&HostInfo>,
        endpoint: &Endpoint,
        request: &ImportRequest,
    ) -> DefinitionData {
        let endpoint = Endpoint {
            path: self.at.to_owned(),
            ..endpoint.clone()
        };
        // The user's category choices and ticked forms hold for the same forms here.
        let overrides: Vec<CategoryOverride> = (request.overrides.iter())
            .filter_map(|o| {
                Some(CategoryOverride {
                    full_path: self.moved(&o.full_path)?,
                    ..o.clone()
                })
            })
            .collect();
        let forms: Vec<FormChoice> = (request.forms.iter())
            .filter_map(|f| {
                Some(FormChoice {
                    full_path: self.moved(&f.full_path)?,
                    ..f.clone()
                })
            })
            .collect();
        let tree = SourceTree {
            root: self.node.clone(),
        };
        map_template(&tree, host_info, &endpoint, &overrides, &forms, self.at).definition
    }

    /// The values this target reports for `definition` (the picked subtree's, its entries still
    /// absolute), from `own`, its own mapping: for each argument, the value the same form at the
    /// same path under `at` reports, where the picked argument can hold it. An argument whose
    /// counterpart reports no value, or one it can't hold, is left out, to keep the definition's
    /// default.
    fn values(
        &self,
        own: &DefinitionData,
        definition: &DefinitionData,
    ) -> Vec<(EntryKey, FieldKey, CurrentValue)> {
        let fields_at: HashMap<(&str, &str), &[FieldDef]> = entries(own)
            .filter_map(|(_, source, fields)| {
                let origin = &source?.origin;
                Some(((origin.full_path.as_str(), origin.form.as_str()), fields))
            })
            .collect();
        let mut values = Vec::new();
        for (key, source, fields) in entries(definition) {
            let Some(origin) = source.map(|s| &s.origin) else {
                continue;
            };
            let Some(path) = self.moved(&origin.full_path) else {
                continue;
            };
            let Some(theirs) = fields_at.get(&(path.as_str(), origin.form.as_str())) else {
                continue;
            };
            for field in fields {
                let observed = theirs.iter().find(|f| {
                    f.key == field.key
                        && f.source
                            .as_ref()
                            .is_some_and(|s| s.seed_source == SeedSource::Observed)
                });
                if let Some(observed) = observed
                    && holds(field, &observed.default)
                {
                    values.push((
                        key.clone(),
                        field.key.clone(),
                        current(field, &observed.default),
                    ));
                }
            }
        }
        values
    }

    /// `path` under the mount, moved to the same place under `at`; None outside the mount.
    fn moved(&self, path: &str) -> Option<String> {
        let rest = path.strip_prefix(self.mount)?;
        (rest.is_empty() || rest.starts_with('/')).then(|| format!("{}{rest}", self.at))
    }
}

/// What a template's Surfaces would share of `definition`: each entry that came from under `mount`,
/// as its address below the mount and its form. A node's own method (at `mount` itself) stays
/// absolute, so it is no part of it. Whether an entry is an event or a parameter is left out: a
/// sibling that reports no value for a parameter infers an event there, yet takes the same message,
/// and its Surface keeps the picked subtree's default.
fn shape(definition: &DefinitionData, mount: &str) -> HashSet<(String, String)> {
    entries(definition)
        .filter_map(|(_, source, _)| {
            let origin = &source?.origin;
            let rest = origin.full_path.strip_prefix(mount)?;
            rest.starts_with('/')
                .then(|| (rest.to_owned(), origin.form.clone()))
        })
        .collect()
}

/// Each entry's key, source and arguments, events then parameters.
fn entries(
    definition: &DefinitionData,
) -> impl Iterator<Item = (&EntryKey, Option<&EntrySource>, &[FieldDef])> {
    let events = (definition.events.iter()).map(|e| (&e.key, e.source.as_ref(), &e.fields[..]));
    let parameters =
        (definition.parameters.iter()).map(|p| (&p.key, p.source.as_ref(), &p.fields[..]));
    events.chain(parameters)
}

/// The node at `target`, found by following `CONTENTS` names from `root`, which sits at
/// `root_path`. The names decide where a node is, as they do for the mapping, whatever a
/// container's own `FULL_PATH` says.
fn find<'a>(root: &'a SourceNode, root_path: &str, target: &str) -> Option<&'a SourceNode> {
    if root_path == target {
        return Some(root);
    }
    let prefix = if root_path.ends_with('/') {
        root_path.to_owned()
    } else {
        format!("{root_path}/")
    };
    let rest = target.strip_prefix(&prefix)?;
    let (name, below) = rest
        .split_once('/')
        .map_or((rest, None), |(n, b)| (n, Some(b)));
    let child = root
        .contents()?
        .iter()
        .find(|(child, _)| child == name)
        .map(|(_, node)| node)?;
    match below {
        None => Some(child),
        Some(_) => find(child, &format!("{prefix}{name}"), target),
    }
}
