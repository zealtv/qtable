//! `ProjectEdit::LoadPreset`: a preset placed on a track, as one edit and so one undo step
//! (decided 2026-12-21).
//!
//! The device lands as a paste from another set does: as saved, under a fresh id, a Surface with
//! its own copy of its definition (`devices::paste`). Then the Output rule: for each Output the
//! preset names, the track routes to the set's Output with that name, else to the one that sends
//! where it does, else to a new one made from the preset. Main stands for one no Output has the
//! name of, where the track sends to Main already and Main sends there: a second Output would send
//! everything twice. A preset that names none leaves the track's route alone. A Path set on the track, a group or an Output doesn't refuse a load, as it
//! does an import used as a template: an import promises the addresses a receiver published, and
//! a preset is a device like one made by hand.
use super::{devices, import};
use crate::model::*;

/// A device saved whole, with what it points at: what a preset file holds (`crate::library`).
/// It leaves out what lives elsewhere in a set (clips, envelopes, hits, mappings) and the
/// OSCQuery snapshot of an imported definition.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    /// The device as it was stored: its name, Device On and whether its editor shows included.
    /// Its id is the one it had where it came from; a load gives it a fresh one.
    pub device: Device,
    /// The definition a Surface uses; empty for any other kind.
    pub definitions: Definitions,
    /// The Outputs its track sent to, in route order. Main is never one: every set has its own.
    pub outputs: Vec<PresetOutput>,
}

/// An Output a preset names, with what a new one needs to send as it did. The Output's colour,
/// switches and devices belong to the set it was in, and stay there.
#[derive(Clone, Debug, PartialEq)]
pub struct PresetOutput {
    pub name: String,
    pub path: Path,
    /// The Output's latency.
    pub delay_ms: f64,
    /// Its destination and output stage.
    pub output: Output,
}

impl Preset {
    /// The preset `device` makes as it stands in `project`. Refused for a kind that has none.
    pub fn of(project: &Project, device: DeviceId) -> Result<Self, ModelError> {
        let (track, device) = project
            .device(device)
            .ok_or_else(|| ModelError("unknown device".into()))?;
        if !device.kind.has_presets() {
            return Err(ModelError(format!(
                "{} has no presets",
                device.kind.default_name()
            )));
        }
        let mut definitions = project.definitions.used_by([device]);
        if let Some(definition) = device
            .definition_id()
            .and_then(|id| definitions.entry_mut(id))
            && definition
                .source
                .as_ref()
                .is_some_and(|source| source.snapshot.is_some())
        {
            // The receiver's whole reply, with one machine's URL in it. The mount and each
            // entry's origin stay, so a refresh can still match the entries.
            let source = &mut definition.make_mut().source;
            *source = source
                .take()
                .map(|source| DefinitionSource {
                    snapshot: None,
                    ..source
                })
                .filter(|source| *source != DefinitionSource::default());
        }
        let outputs = project
            .resolved_route(track.id)
            .iter()
            .filter_map(|id| project.output(*id))
            .filter_map(|output| {
                Some(PresetOutput {
                    name: output.name.clone(),
                    path: output.path.clone(),
                    delay_ms: output.delay_ms,
                    output: output.output.clone()?,
                })
            })
            .collect();
        Ok(Self {
            device: device.clone(),
            definitions,
            outputs,
        })
    }

    /// Where a load onto `track`, or onto a new one, would send for each Output the preset names, in
    /// order: an Output of `project`, or Main where it stands for one; None for one the load would add.
    pub fn outputs_in(&self, project: &Project, track: Option<TrackId>) -> Vec<Option<TrackId>> {
        outputs_in(&self.outputs, project, track)
    }
}

/// Every name and destination is looked up in the set as it is, so two Outputs a preset names
/// never land on one the load added itself.
fn outputs_in(
    outputs: &[PresetOutput],
    project: &Project,
    track: Option<TrackId>,
) -> Vec<Option<TrackId>> {
    outputs
        .iter()
        .map(|output| output_for(project, track, output))
        .collect()
}

pub(super) fn load(
    project: &mut Project,
    track: TrackId,
    preset: Preset,
    at: Option<ChainGap>,
) -> Result<(), ModelError> {
    let Preset {
        device,
        definitions,
        outputs,
    } = preset;
    // The kind's own refusal first: a track that can't take the device gets no Output either.
    devices::paste(project, track, vec![device], &definitions, at)?;
    let found = outputs_in(&outputs, project, Some(track));
    // Main alone is where the track sends already, through its group too, so the route stays.
    if found.iter().all(|found| *found == Some(project.main.id)) {
        return Ok(());
    }
    for (output, found) in outputs.into_iter().zip(found) {
        let id = match found {
            Some(id) => id,
            None => add(project, output)?,
        };
        import::add_to_routes(project, vec![track], id)?;
    }
    Ok(())
}

/// The Output of the set a preset's Output stands for: the first with its name, else the first
/// that sends where it does. The name goes first, so an Output moved to another host is reused.
/// Main comes between the two, where `track` sends to it, as a new one does, and it sends there.
fn output_for(project: &Project, track: Option<TrackId>, wanted: &PresetOutput) -> Option<TrackId> {
    let main = &project.main;
    project
        .outputs
        .iter()
        .find(|output| !wanted.name.is_empty() && output.name == wanted.name)
        .map(|output| output.id)
        .or_else(|| {
            let stands = main.sends_to(&wanted.output.destination)
                && track.is_none_or(|track| project.resolved_route(track).contains(&main.id));
            stands.then_some(main.id)
        })
        .or_else(|| project.output_sending_to(&wanted.output.destination))
}

fn add(project: &mut Project, preset: PresetOutput) -> Result<TrackId, ModelError> {
    let id = import::add_output(project, preset.name, preset.output.destination.clone())?;
    let output = project.outputs.last_mut().expect("just added");
    output.output = Some(preset.output);
    output.path = preset.path;
    output.delay_ms = preset.delay_ms;
    Ok(id)
}
