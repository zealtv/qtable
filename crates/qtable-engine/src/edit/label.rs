//! Names for the undo history: what the status bar says an undo or redo took back.
use super::{
    DefinitionEdit, LaneEdit, ModulationEdit, NewTrackLoad, ProjectEdit, RemapEdit, SurfaceEdit,
    TriggersEdit,
};

/// The steps that bring in Surfaces with values of their own and send none of them: an import
/// (decided 2026-12-08) and a preset's load (decided 2026-12-22). The edit, its undo and its redo
/// send nothing, so a value goes out only once the user, or playback, changes it, or at Play.
const SILENT: [&str; 3] = ["Import Receiver", "Place Surfaces", "Load Preset"];

/// Whether applying a step with this label, or undoing or redoing it, sends nothing.
pub fn silent(label: &str) -> bool {
    SILENT.contains(&label)
}

impl ProjectEdit {
    /// Whether this edit sends nothing (`silent`): an import or a preset's load, which place
    /// devices, and perhaps an Output.
    pub fn silent(&self) -> bool {
        silent(self.label())
    }

    /// A short imperative name for the edit, shown as "Undo: <label>".
    ///
    /// One exhaustive match with no catch-all, so a new edit can't ship without a name.
    pub fn label(&self) -> &'static str {
        match self {
            // Never shown: a mapping edit makes no undo step (`makes_step`).
            ProjectEdit::EditMapping(_) => "Edit Mapping",
            ProjectEdit::EditEnvelope { .. } => "Edit Envelope",
            ProjectEdit::AddDevice { .. } => "Add Device",
            ProjectEdit::PasteDevices { .. } => "Paste Devices",
            ProjectEdit::LoadPreset { .. } => "Load Preset",
            // What the user loaded, which the track came with.
            ProjectEdit::LoadOnNewTrack { load, .. } => match load {
                NewTrackLoad::Device(_) => "Add Device",
                NewTrackLoad::Preset(_) => "Load Preset",
                NewTrackLoad::Import(_) => "Import Receiver",
            },
            ProjectEdit::DuplicateDevices { .. } => "Duplicate Devices",
            ProjectEdit::MoveDevice { .. } => "Move Device",
            ProjectEdit::RemoveDevices { .. } => "Delete Devices",
            ProjectEdit::RenameDevice { .. } => "Rename Device",
            ProjectEdit::SetDeviceExpanded { .. } => "Expand Device",
            ProjectEdit::SetDevicesActive { .. } => "Set Device Activator",
            // The switch sets Device On through the parameter seam.
            ProjectEdit::SetParameter { target, .. } if target.key.0 == crate::model::DEVICE_ON => {
                "Set Device Activator"
            }
            ProjectEdit::SetMonitor { .. } => "Set Monitor",
            ProjectEdit::SetDelivery { .. } => "Set Delivery",
            ProjectEdit::SetParticles { .. } => "Set Particles",
            ProjectEdit::EditRemap { edit, .. } => match edit {
                RemapEdit::SetMessages(_) | RemapEdit::Pick { .. } => "Set Messages",
                RemapEdit::SetOutside(_) => "Set Outside",
                RemapEdit::SetSendAs(_) => "Set Send As",
                RemapEdit::SetVariableValues(_) => "Set Variable Values",
                RemapEdit::AddRow(_) => "Add Number",
                RemapEdit::SetRow { .. } => "Set Number",
                RemapEdit::RemoveRow { .. } => "Delete Number",
            },
            ProjectEdit::EditModulation { edit, .. } => match edit {
                ModulationEdit::AddRow(_) => "Modulate Control",
                ModulationEdit::AddRows(_) => "Modulate Controls",
                ModulationEdit::SetRow { .. } => "Set Modulation",
                ModulationEdit::RemoveRow(_) => "Remove Modulation",
                ModulationEdit::SetSync(_) => "Set Sync",
            },
            ProjectEdit::AddModulator { .. } => "Add Device",
            ProjectEdit::EditSurface { edit, .. } => match edit {
                SurfaceEdit::AddVariable { .. } => "Add Variable",
                SurfaceEdit::RemoveVariable(_) => "Delete Variable",
                SurfaceEdit::TakeVariableOutOfPath(_) => "Remove Variable from Path",
                SurfaceEdit::RenameVariable { .. } => "Rename Variable",
                SurfaceEdit::SetVariableValues { .. } => "Set Variable Values",
                SurfaceEdit::SetSendAtPlay(_) => "Set Send at Play",
                _ => "Edit Surface",
            },
            ProjectEdit::EditTriggers { edit, .. } => match edit {
                TriggersEdit::Add { rows, .. } if rows.len() == 1 => "Add Trigger",
                TriggersEdit::Add { .. } => "Add Triggers",
                TriggersEdit::Change { .. } => "Change Trigger",
                TriggersEdit::Rename { .. } => "Rename Trigger",
                TriggersEdit::SetOnStop { .. } => "Fire on Stop",
                TriggersEdit::Move { .. } => "Move Trigger",
                TriggersEdit::Remove(rows) if rows.len() == 1 => "Delete Trigger",
                TriggersEdit::Remove(_) => "Delete Triggers",
                TriggersEdit::SetPath(_) => "Set Triggers Path",
            },
            ProjectEdit::EditDefinition {
                edit: DefinitionEdit::SetFieldVariable { .. },
                ..
            } => "Set Argument Variable",
            ProjectEdit::EditDefinition { .. } => "Edit Definition",
            ProjectEdit::ReplaceDefinition { .. } => "Replace Definition",
            ProjectEdit::PlaceSurfaces { .. } => "Place Surfaces",
            ProjectEdit::ImportReceiver(_) => "Import Receiver",
            ProjectEdit::SetParameter { .. } | ProjectEdit::SetParameters(_) => "Set Value",
            #[cfg(feature = "test-kinds")]
            ProjectEdit::SetParameterOutput { .. } => "Set Parameter Output",
            ProjectEdit::SetTrackPath { .. } => "Set Track Path",
            ProjectEdit::AddOutput { .. } => "Add Output",
            ProjectEdit::SetDestination { .. } => "Set Destination",
            ProjectEdit::SetTrackDelay { .. } => "Set Track Delay",
            ProjectEdit::SetOutputStage { .. } => "Set Output Stage",
            ProjectEdit::SetTrackRoutes { .. } => "Set Routes",
            ProjectEdit::ToggleOutputInRoute { .. } => "Toggle Output Route",
            ProjectEdit::RouteTrackTo { .. } => "Route Track",
            ProjectEdit::AddTrack { .. } => "Add Track",
            ProjectEdit::RemoveTracks { .. } => "Delete Tracks",
            ProjectEdit::RenameTrack { .. } => "Rename Track",
            ProjectEdit::RecolourTrack { .. } => "Recolour Track",
            ProjectEdit::RecolourTracks { .. } => "Recolour Tracks",
            ProjectEdit::MoveTrack { .. }
            | ProjectEdit::PlaceTrack { .. }
            | ProjectEdit::PlaceTracks { .. } => "Move Tracks",
            ProjectEdit::PasteTracks { .. } => "Paste Tracks",
            ProjectEdit::CreateGroup { .. } => "Group Tracks",
            ProjectEdit::Ungroup { .. } | ProjectEdit::UngroupTracks { .. } => "Ungroup Tracks",
            ProjectEdit::SetGroupFolded { .. } => "Fold Group",
            ProjectEdit::SetTrackWidths { .. } => "Resize Track",
            ProjectEdit::SetLaneLabelWidth { .. } => "Resize Lane Names",
            ProjectEdit::AddScene { .. } | ProjectEdit::AddSceneBelow { .. } => "Add Scene",
            ProjectEdit::RemoveScene { .. } | ProjectEdit::RemoveScenes { .. } => "Delete Scenes",
            ProjectEdit::RenameScene { .. } => "Rename Scene",
            ProjectEdit::SetSceneFollowActions { .. } => "Set Scene Follow Actions",
            ProjectEdit::SetSceneTempo { .. } => "Set Scene Tempo",
            ProjectEdit::SetSceneTimeSignature { .. } => "Set Scene Time Signature",
            ProjectEdit::MoveScenes { .. } | ProjectEdit::MoveScene { .. } => "Move Scenes",
            ProjectEdit::CreateClip { .. }
            | ProjectEdit::CreateMessageClip { .. }
            | ProjectEdit::CreateScriptClip { .. } => "Create Clip",
            ProjectEdit::CaptureToClip { .. } => "Capture to Clip",
            ProjectEdit::DeleteClip { .. } => "Delete Clip",
            ProjectEdit::DeleteClips { cut: false, .. } => "Delete Clips",
            ProjectEdit::DeleteClips { cut: true, .. } => "Cut Clips",
            ProjectEdit::DuplicateClip { .. } => "Duplicate Clip",
            ProjectEdit::DuplicateClips { clips, .. } if clips.len() == 1 => "Duplicate Clip",
            ProjectEdit::DuplicateClips { .. } => "Duplicate Clips",
            ProjectEdit::PasteClip { .. } => "Paste Clip",
            ProjectEdit::PasteClips { clips } if clips.len() == 1 => "Paste Clip",
            ProjectEdit::PasteClips { .. } => "Paste Clips",
            ProjectEdit::MoveClip { .. } => "Move Clip",
            ProjectEdit::MoveClips { copy: false, .. } => "Move Clips",
            ProjectEdit::MoveClips { copy: true, .. } => "Copy Clips",
            ProjectEdit::MoveClipsAcross { copy: false, .. } => "Move Clips",
            ProjectEdit::MoveClipsAcross { copy: true, .. } => "Copy Clips",
            ProjectEdit::RecolourClip { .. } => "Recolour Clip",
            ProjectEdit::RecolourClips { .. } => "Recolour Clips",
            ProjectEdit::RenameClip { .. } => "Rename Clip",
            ProjectEdit::SetClipScript { .. } => "Edit Script",
            ProjectEdit::AddControls { .. } => "Add Controls",
            ProjectEdit::RenameClips { clips, .. } if clips.len() == 1 => "Rename Clip",
            ProjectEdit::RenameClips { .. } => "Rename Clips",
            ProjectEdit::SetClipMarkers { .. } => "Set Clip Markers",
            ProjectEdit::SetClipLength { .. } => "Set Clip Length",
            ProjectEdit::ChangeClipSpeed { change, .. } => change.name(),
            ProjectEdit::SetClipLooping { .. } => "Set Clip Loop",
            ProjectEdit::SetClipLegato { .. } => "Set Clip Legato",
            ProjectEdit::SetClipsActive { .. } => "Set Clip Activator",
            ProjectEdit::SetClipQuantisation { .. } => "Set Clip Quantisation",
            ProjectEdit::SetClipFollowActions { .. } => "Set Clip Follow Actions",
            ProjectEdit::AddEvent { .. } => "Add Hit",
            ProjectEdit::RemoveEvent { .. } => "Delete Hit",
            ProjectEdit::UpdateEvent { .. } => "Edit Hit",
            ProjectEdit::SetHitsVariable { value: Some(_), .. } => "Set Variable Value",
            ProjectEdit::SetHitsVariable { value: None, .. } => "Clear Variable Value",
            ProjectEdit::EditLane { edit, .. } => match edit {
                LaneEdit::AddMessage(_) => "Add Message",
                LaneEdit::SetMessage { .. } => "Edit Message",
                _ => "Edit Lane",
            },
            ProjectEdit::SetSlotStopButton { .. } => "Set Stop Button",
            ProjectEdit::SetSlotStopButtons { slots, .. } if slots.len() == 1 => "Set Stop Button",
            ProjectEdit::SetSlotStopButtons { .. } => "Set Stop Buttons",
            ProjectEdit::SetActive { .. } => "Set Activator",
            ProjectEdit::SetOutputSolo { .. } | ProjectEdit::SetSolo { .. } => "Set Solo",
        }
    }

    /// Whether the edit makes an undo step. Mapping edits don't: Live keeps them out of its
    /// history (decided 2026-11-12), and an undo or redo leaves the mappings as they
    /// stand. View-state edits don't either.
    pub fn makes_step(&self) -> bool {
        !self.is_view_state() && !matches!(self, ProjectEdit::EditMapping(_))
    }

    /// Whether the edit changes only what is shown, never what plays: a group's fold, a
    /// device's expanded flag, a column's width or the lane-name column's width. These make no
    /// undo step, and an undo carries them over.
    pub fn is_view_state(&self) -> bool {
        matches!(
            self,
            ProjectEdit::SetGroupFolded { .. }
                | ProjectEdit::SetDeviceExpanded { .. }
                | ProjectEdit::SetTrackWidths { .. }
                | ProjectEdit::SetLaneLabelWidth { .. }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_variable_edits_are_named_for_the_undo_history() {
        use crate::model::{DeviceId, VariableKey, VariableValues};
        let named = |edit| {
            ProjectEdit::EditSurface {
                device: DeviceId(1),
                edit,
            }
            .label()
        };
        let key = || VariableKey("box".into());
        assert_eq!(
            named(SurfaceEdit::AddVariable {
                name: "box".into(),
                values: VariableValues::range(0, 3)
            }),
            "Add Variable"
        );
        assert_eq!(named(SurfaceEdit::RemoveVariable(key())), "Delete Variable");
        assert_eq!(
            named(SurfaceEdit::RenameVariable {
                variable: key(),
                name: "seat".into()
            }),
            "Rename Variable"
        );
        assert_eq!(
            named(SurfaceEdit::SetVariableValues {
                variable: key(),
                values: VariableValues::range(0, 48)
            }),
            "Set Variable Values"
        );
        assert_eq!(named(SurfaceEdit::SetSendAtPlay(false)), "Set Send at Play");
        assert_eq!(named(SurfaceEdit::SetPath("/a".into())), "Edit Surface");
    }

    #[test]
    fn mapping_and_view_state_edits_make_no_step() {
        use crate::edit::MappingEdit;
        use crate::model::{DeviceId, MappingId, TrackId};
        assert!(
            !ProjectEdit::EditMapping(MappingEdit::Remove {
                mapping: MappingId(1)
            })
            .makes_step()
        );
        assert!(
            !ProjectEdit::SetDeviceExpanded {
                device: DeviceId(1),
                expanded: true
            }
            .makes_step()
        );
        assert!(
            ProjectEdit::RenameTrack {
                track: TrackId(1),
                name: String::new()
            }
            .makes_step()
        );
    }

    #[test]
    fn view_state_edits_are_the_fold_expand_and_width_edits_only() {
        use crate::model::{DeviceId, TrackId};
        assert!(
            ProjectEdit::SetGroupFolded {
                group: TrackId(1),
                folded: true
            }
            .is_view_state()
        );
        assert!(
            ProjectEdit::SetDeviceExpanded {
                device: DeviceId(1),
                expanded: true
            }
            .is_view_state()
        );
        assert!(
            ProjectEdit::SetTrackWidths {
                tracks: vec![TrackId(1)],
                width: Some(208)
            }
            .is_view_state()
        );
        assert!(ProjectEdit::SetLaneLabelWidth { width: Some(300) }.is_view_state());
        assert!(
            !ProjectEdit::RenameTrack {
                track: TrackId(1),
                name: String::new()
            }
            .is_view_state()
        );
    }
}
