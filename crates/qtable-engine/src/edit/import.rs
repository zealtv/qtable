//! `ProjectEdit::ImportReceiver`: what an OSCQuery import commits, as one edit and so one undo
//! step (decided 2026-12-08: `AddOutput` then `PlaceSurfaces` sent as two edits leaves an Output
//! behind when the placing is refused, and costs two history steps).
//!
//! The edit adds or updates the Output the receiver's `HOST_INFO` proposed, adds the receiver's
//! definition and a Surface using it on each chosen track (`definition::place_surfaces`), routes
//! the tracks to the Output, and optionally makes the definition a template relative to the
//! picked subtree (`relative::make_relative`) and gives each Surface the path its track drives.
//! Routing comes before the template, so the template's proof that no address moves sees every
//! destination the tracks will send to. `edit::apply` works on a copy of the set and keeps it
//! only if all of that and the final validation pass.
use super::definition::{NewSurface, PlacedDefinition, instance_mut, place_surfaces};
use super::{EditReport, relative, routes};
use crate::model::*;

fn err(message: impl Into<String>) -> ModelError {
    ModelError(message.into())
}

/// The Output an import sends to.
#[derive(Clone, Debug, PartialEq)]
pub enum ImportOutput {
    /// No Output: the receiver gave no usable destination, or the user will set one by hand.
    /// The tracks' routes stay as they are.
    None,
    /// A new Output with this destination, named `name` (made unique among the Outputs by a
    /// number after it when another Output already has the name).
    New {
        name: String,
        destination: Destination,
    },
    /// An Output already in the set, whose destination stays as it is (an import never
    /// overwrites one; an Output's destination has one home, its own strip).
    Existing(TrackId),
}

/// One Surface the import places.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportSurface {
    pub track: TrackId,
    /// The Target Path: which of the receiver's targets this track drives (`/strings`). Empty
    /// for an absolute import, whose entries ignore it. For a template, the path each track
    /// drives, applied after the template's mount (which the placing would otherwise give them).
    /// It may place `variables` in braces (`/seat/{seat}`).
    pub path: Path,
    /// The path variables the Surface declares, each resting on its own value.
    pub variables: Vec<PathVariable>,
    /// The gap it goes in, or none chosen, as `NewSurface`'s.
    pub at: Option<ChainGap>,
    /// Current values by entry and argument key that replace the definition's defaults on this
    /// Surface: for a template, what the receiver reports at the target this Surface drives, where
    /// that differs from the picked one whose values the defaults hold. Empty otherwise.
    pub values: Vec<(EntryKey, FieldKey, CurrentValue)>,
}

/// An import's commit. Its `definition` carries its own source record, snapshot included.
///
/// An entry the user types into a clip later joins the definition of the track's first Surface
/// (`Track::ensure_event`), so on an imported, shared definition it joins every user, as for any
/// shared definition (decided 2026-12-06); it holds no `source`, which is how a refresh built on
/// the snapshot can tell it from an imported entry and carry it across.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportReceiver {
    pub output: ImportOutput,
    pub definition: DefinitionData,
    /// At least one: a definition no Surface uses doesn't stay.
    pub surfaces: Vec<ImportSurface>,
    /// "Use as template": the subtree the definition's entries are made relative to, which every
    /// Surface takes as its Path until `ImportSurface::path` says otherwise. The definition's
    /// entries must lie under it, and no track, group or destination Path may change an address
    /// by it (`MakeRelative`'s refusal, which names the addresses).
    pub template: Option<Path>,
}

pub(super) fn apply(
    project: &mut Project,
    import: ImportReceiver,
) -> Result<EditReport, ModelError> {
    let ImportReceiver {
        output,
        definition,
        surfaces,
        template,
    } = import;
    if surfaces.is_empty() {
        return Err(err("choose a track to place the Surface on"));
    }
    definition.validate()?;
    let id = project.definitions.next_id();

    let output = match output {
        ImportOutput::None => None,
        ImportOutput::New { name, destination } => Some(add_output(project, name, destination)?),
        ImportOutput::Existing(output) => {
            project
                .destination(output)
                .ok_or_else(|| err("unknown output"))?;
            Some(output)
        }
    };

    let at_mount = |surface: &ImportSurface| match &template {
        Some(mount) => mount.clone(),
        None => surface.path.clone(),
    };
    // Checked here, with the variables beside it: a brace needs its variable in place, and the
    // set's own validation takes the looser rules a stored path follows.
    for surface in &surfaces {
        let mut declared = SurfaceDevice::new(id);
        declared.path = surface.path.clone();
        declared.variables = surface.variables.clone();
        declared.validate_path(validate_address)?;
    }
    let placing = surfaces
        .iter()
        .map(|surface| NewSurface {
            track: surface.track,
            definition: PlacedDefinition::New(0),
            path: at_mount(surface),
            at: surface.at,
        })
        .collect();
    let devices = place_surfaces(project, vec![definition], placing)?;
    // An imported Surface opens collapsed: its face is the receiver's controls, and the editor
    // beside it isn't needed to use them (decided 2026-12-09). A relative import opens with the
    // editor showing: it holds the Target Path, the point of that import (decided 2026-12-21).
    for device in &devices {
        if let Some(device) = project.device_mut(*device) {
            device.expanded = template.is_some();
        }
    }
    for (surface, device) in surfaces.iter().zip(&devices) {
        if surface.values.is_empty() {
            continue;
        }
        let (track, definitions) = project
            .track_and_definitions_mut(surface.track)
            .expect("just placed");
        let values = &mut instance_mut(track, definitions, *device).values;
        for (entry, field, value) in &surface.values {
            values.set(entry, field, value.clone());
        }
    }

    // Each of the Surfaces' tracks routes to the Output, as ticking it in the track's route does
    // (decided 2026-12-08: choosing an Output routes, choosing none doesn't).
    if let Some(output) = output {
        let mut tracks: Vec<TrackId> = Vec::new();
        for surface in &surfaces {
            if !tracks.contains(&surface.track) {
                tracks.push(surface.track);
            }
        }
        add_to_routes(project, tracks, output)?;
    }

    for (surface, device) in surfaces.iter().zip(&devices) {
        if !surface.variables.is_empty() {
            let (track, definitions) = project
                .track_and_definitions_mut(surface.track)
                .expect("just placed");
            instance_mut(track, definitions, *device).variables = surface.variables.clone();
        }
    }

    let mut report = EditReport::default();
    if let Some(mount) = template {
        // Absolute at first, so the picked subtree addresses what it did; `make_relative` then
        // proves no address moved, and refuses (naming them) if one would.
        for (surface, device) in surfaces.iter().zip(&devices) {
            let (track, definitions) = project
                .track_and_definitions_mut(surface.track)
                .expect("just placed");
            instance_mut(track, definitions, *device).path = Path::default();
        }
        report = relative::make_relative(project, id, mount.clone())?;
        // Each Surface now drives the path its track chose, which moves the addresses by exactly
        // what the user asked for. A path with braces waits until here too: `make_relative`
        // refuses one, since it compares addresses at one value of each variable.
        for (surface, device) in surfaces.iter().zip(&devices) {
            if surface.path != mount && !surface.path.is_empty() {
                let (track, definitions) = project
                    .track_and_definitions_mut(surface.track)
                    .expect("just placed");
                instance_mut(track, definitions, *device).path = surface.path.clone();
            }
        }
    }
    Ok(report)
}

/// A new Output, its name made unique among the Outputs.
pub(super) fn add_output(
    project: &mut Project,
    name: String,
    destination: Destination,
) -> Result<TrackId, ModelError> {
    let name = name.trim();
    let base = if name.is_empty() { "Output" } else { name };
    let taken = |candidate: &str| project.outputs.iter().any(|o| o.name == candidate);
    let mut unique = base.to_owned();
    let mut number = 2;
    while taken(&unique) {
        unique = format!("{base} {number}");
        number += 1;
    }
    routes::add_output(project, unique, destination.host, destination.port)?;
    let output = project.outputs.last_mut().expect("just added");
    output
        .output
        .as_mut()
        .expect("an output has a destination")
        .destination
        .mode = destination.mode;
    Ok(output.id)
}

/// Add `output` to each track's route, keeping the others it has. A track that inherited its
/// route from a group takes the Output alone, as ticking an Output does.
pub(super) fn add_to_routes(
    project: &mut Project,
    tracks: Vec<TrackId>,
    output: TrackId,
) -> Result<(), ModelError> {
    let new_routes = tracks
        .into_iter()
        .map(|id| {
            let track = project.track(id).ok_or_else(|| err("unknown track"))?;
            let route = match &track.route {
                Route::Group => Route::single(output),
                Route::Outputs(ids) => Route::Outputs(
                    project
                        .destinations()
                        .map(|d| d.id)
                        .filter(|d| *d == output || ids.contains(d))
                        .collect(),
                ),
            };
            Ok((id, route))
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    routes::set_routes(project, new_routes)
}
