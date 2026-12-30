//! Surfaces placed on new or existing definitions: `PlaceSurfaces`, and an import's commit.
use super::err;
use crate::edit::{EditReport, argument_variable, devices};
use crate::model::*;

/// Which definition a Surface placed by `PlaceSurfaces` uses.
#[derive(Clone, Debug, PartialEq)]
pub enum PlacedDefinition {
    /// One of the definitions the same `PlaceSurfaces` adds, by its position in that list.
    New(usize),
    /// A definition already in the set.
    Existing(DefinitionId),
}

/// One Surface that `PlaceSurfaces` adds.
#[derive(Clone, Debug, PartialEq)]
pub struct NewSurface {
    pub track: TrackId,
    pub definition: PlacedDefinition,
    /// The Target Path: which of the receiver's targets this track drives (`/strings`).
    pub path: Path,
    /// The gap it goes in, as given; with none chosen, after the last source, as AddDevice's.
    pub at: Option<ChainGap>,
}

/// Add `definitions` to the registry, each under a fresh id, and the Surfaces in `targets`, in
/// one step. Several Surfaces may name one definition, each on its own track with its own Target
/// Path: placing a definition on several tracks is one of the deliberate ways to share it (decided
/// 2026-12-06), and how an import commits a receiver template. Each Surface is named after its
/// definition and seeded with its defaults. One that places an existing definition gets a copy of
/// each variable its arguments take. Refused when a new definition would have no Surface.
pub(in crate::edit) fn place(
    project: &mut Project,
    definitions: Vec<DefinitionData>,
    surfaces: Vec<NewSurface>,
) -> Result<EditReport, ModelError> {
    place_surfaces(project, definitions, surfaces)?;
    Ok(EditReport::default())
}

/// `place`, answering the id of each Surface it added, in the order of `surfaces`.
pub(in crate::edit) fn place_surfaces(
    project: &mut Project,
    definitions: Vec<DefinitionData>,
    surfaces: Vec<NewSurface>,
) -> Result<Vec<DeviceId>, ModelError> {
    if surfaces.is_empty() {
        return Err(err("no Surfaces to place"));
    }
    for index in 0..definitions.len() {
        if !surfaces
            .iter()
            .any(|t| t.definition == PlacedDefinition::New(index))
        {
            return Err(err("every placed definition needs a Surface"));
        }
    }
    let ids: Vec<DefinitionId> = definitions
        .into_iter()
        .map(|data| project.definitions.add(data))
        .collect();
    let mut placed = Vec::with_capacity(surfaces.len());
    for target in surfaces {
        let id = match target.definition {
            PlacedDefinition::New(index) => *ids
                .get(index)
                .ok_or_else(|| err("a Surface names a definition that isn't placed"))?,
            PlacedDefinition::Existing(id) => id,
        };
        let data = project
            .definitions
            .get(id)
            .ok_or_else(|| err("definition not found"))?;
        let name = if data.name.is_empty() {
            SURFACE_NAME.to_owned()
        } else {
            data.name.clone()
        };
        let mut instance = SurfaceDevice::new(id);
        instance.path = target.path;
        instance.values.seed_all(data);
        let device = Device::new_surface(DeviceId(0), name, instance);
        let device_id = project.next_device_id();
        devices::insert(project, target.track, vec![device], target.at)?;
        argument_variable::share_missing(project, id);
        placed.push(device_id);
    }
    Ok(placed)
}
