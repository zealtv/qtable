//! `ProjectEdit::LoadOnNewTrack`: a track added at the end with something loaded on it, as one edit and so
//! one undo step, named and as silent as the same load onto a track that was there. Sent as two edits, an
//! import's undo would send the values its load kept quiet, and a refused load would leave its track behind.
use super::{EditReport, ImportReceiver, Preset, add_track, devices, import, preset};
use crate::model::{ModelError, NewDevice, Project};

/// What a track is added for.
#[derive(Clone, Debug, PartialEq)]
pub enum NewTrackLoad {
    /// As `AddDevice`.
    Device(NewDevice),
    /// As `LoadPreset`.
    Preset(Box<Preset>),
    /// As `ImportReceiver`, every Surface of it on the new track, whichever track each names.
    Import(Box<ImportReceiver>),
}

pub(super) fn apply(
    project: &mut Project,
    name: String,
    load: NewTrackLoad,
) -> Result<EditReport, ModelError> {
    let track = add_track(project, name);
    match load {
        NewTrackLoad::Device(kind) => devices::add(project, track, kind, None)?,
        NewTrackLoad::Preset(preset) => preset::load(project, track, *preset, None)?,
        NewTrackLoad::Import(mut import) => {
            for surface in &mut import.surfaces {
                surface.track = track;
            }
            return import::apply(project, *import);
        }
    }
    Ok(EditReport::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{ProjectEdit, apply};
    use crate::model::Route;

    fn set() -> Project {
        let mut project = Project::default();
        let add = ProjectEdit::AddTrack { name: "A".into() };
        apply(&mut project, add).unwrap();
        let tracks = vec![project.tracks[0].id];
        apply(&mut project, ProjectEdit::CreateGroup { tracks }).unwrap();
        project
    }

    fn load(kind: NewDevice) -> ProjectEdit {
        ProjectEdit::LoadOnNewTrack {
            name: "New".into(),
            load: NewTrackLoad::Device(kind),
        }
    }

    /// Any kind of device, after a group that ends the set: a track with clips, outside the group, that
    /// sends to Main.
    #[test]
    fn every_kind_of_device_gets_a_track_with_clips_at_the_end() {
        for &kind in NewDevice::ALL {
            let mut project = set();
            apply(&mut project, load(kind)).unwrap();
            let added = project.tracks.last().unwrap();
            assert_eq!(project.tracks.len(), 3, "{kind:?}");
            assert_eq!(added.name, "New");
            assert!(added.capabilities().holds_clips);
            assert_eq!(added.group, None, "{kind:?}: outside the group");
            assert_eq!(added.route, Route::single(project.main.id));
            assert_eq!(added.devices.len(), 1, "{kind:?}");
            assert_eq!(added.devices[0].name, kind.name());
        }
    }

    /// Undo and redo name what was loaded, and are as silent as the same load onto a track.
    #[test]
    fn the_step_is_named_for_the_load() {
        let edit = load(NewDevice::Particles);
        assert_eq!((edit.label(), edit.silent()), ("Add Device", false));
        assert!(edit.makes_step());
    }
}
