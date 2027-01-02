//! Pure edits to the project grid. Callers apply these to a clone and submit
//! the validated result through the engine command layer.
use crate::model::{
    BeatTime, Clip, ClipFollowActions, Colour, Event, LaunchQuantisation, ModelError, Project,
    Route, SceneId, Slot, Track, TrackId,
};

mod argument_variable;
pub use argument_variable::FieldVariable;
mod capture;
pub use capture::{CaptureDestination, device_arguments, new_clip_slot, whole_controls};
mod clips;
pub use clips::PastedClip;
mod definition;
mod envelopes;
pub use envelopes::EnvelopeEdit;
mod devices;
mod duplicate;
mod groups;
pub use groups::grouping_plan;
mod import;
mod joint;
mod joint_lanes;
pub use import::{ImportOutput, ImportReceiver, ImportSurface};
mod label;
pub use label::silent;
mod lane_list;
mod lane_row;
pub use lane_row::RowWrite;
mod lanes;
mod mappings;
mod membership;
mod messages;
mod placement;
pub use mappings::MappingEdit;
pub(crate) use mappings::{deleted_mappings, remove_deleted_controls, restore_ranges};
pub use placement::{PlacementPlan, placement_plan};
mod mixer;
mod modulation;
pub use modulation::ModulationEdit;
mod new_track;
pub use new_track::NewTrackLoad;
mod paste_tracks;
mod preset;
pub use preset::{Preset, PresetOutput};
mod rehome;
mod relative;
mod remap;
pub use remap::{PickedNumber, RemapEdit};
mod replace_range;
mod report;
mod routes;
mod scenes;
mod script_controls;
pub use script_controls::missing_controls;
mod surface;
mod triggers;
use groups::get_group;

pub use definition::{DefinitionEdit, NewSurface, PlacedDefinition};
pub use lanes::{LaneContent, LaneEdit, LaneKey, PointReplacement};
pub use rehome::{Carried, CarriedVariable};
pub use report::EditReport;
pub use surface::SurfaceEdit;
pub use triggers::{NewTriggerRow, TriggersEdit};

/// One clip of `ProjectEdit::MoveClipsAcross`: the (track, slot) it leaves and the one it
/// lands on.
pub type ClipMove = ((TrackId, usize), (TrackId, usize));

#[derive(Clone, Debug, PartialEq)]
pub enum ProjectEdit {
    EditMapping(MappingEdit),
    EditEnvelope {
        track: TrackId,
        slot: usize,
        edit: EnvelopeEdit,
    },
    /// Insert in the gap `at` names, as given; with no gap chosen (None), where
    /// `Track::default_index` places the kind's role.
    AddDevice {
        track: TrackId,
        kind: crate::model::NewDevice,
        at: Option<crate::model::ChainGap>,
    },
    /// Each pasted Surface gets its own copy of its definition from `definitions` (what
    /// `Definitions::used_by` gives for the copied devices), under a fresh id.
    PasteDevices {
        track: TrackId,
        devices: Vec<crate::model::Device>,
        definitions: crate::model::Definitions,
        /// As `AddDevice`'s: all in this gap, or with none each where its role lands.
        at: Option<crate::model::ChainGap>,
    },
    /// Place a preset: its device as `PasteDevices` places one, and the track routed to each Output
    /// it names, one the set already has or a new one (`Preset`). Boxed: it carries a whole
    /// definition.
    LoadPreset {
        track: TrackId,
        preset: Box<Preset>,
        /// As `AddDevice`'s.
        at: Option<crate::model::ChainGap>,
    },
    /// Add a track at the end, as `AddTrack` does, and load a device, a preset or a receiver's import on
    /// it. One edit, so that its undo and its redo are that load's, and as silent (`silent`).
    LoadOnNewTrack {
        name: String,
        load: NewTrackLoad,
    },
    /// Copies in chain order, directly after the last selected device. Each copied Surface gets
    /// its own copy of its definition (fresh id, same keys).
    DuplicateDevices {
        devices: Vec<crate::model::DeviceId>,
    },
    /// Move into the gap before `before`, or the end when None, as given: any order is valid.
    MoveDevice {
        device: crate::model::DeviceId,
        before: Option<crate::model::DeviceId>,
    },
    /// Also removes the lanes and hits that play these devices on their track.
    RemoveDevices {
        devices: Vec<crate::model::DeviceId>,
    },
    /// Also rewrites the messages on its track that name a Surface by the old name.
    RenameDevice {
        device: crate::model::DeviceId,
        name: String,
    },
    SetDeviceExpanded {
        device: crate::model::DeviceId,
        expanded: bool,
    },
    SetDevicesActive {
        devices: Vec<crate::model::DeviceId>,
        active: bool,
    },
    /// Replace a Monitor's stored settings (its view and address filter).
    SetMonitor {
        device: crate::model::DeviceId,
        settings: crate::model::MonitorDevice,
    },
    /// Replace a Delivery's settings (its pick, Hits and Key Arguments). Its parameter values stay;
    /// `SetParameter` sets those.
    SetDelivery {
        device: crate::model::DeviceId,
        settings: crate::model::DeliverySettings,
    },
    /// Replace a Particles device's stored settings (seed, id offset, bounds, units, form and its
    /// message templates). Its parameter values stay; `SetParameter` sets those.
    SetParticles {
        device: crate::model::DeviceId,
        settings: crate::model::ParticlesSettings,
    },
    /// Change what a Remap picks, or its rows (`RemapEdit`). Its rows' Out Start, Out End and Curve are
    /// parameters too: `SetParameter` moves them within their range.
    EditRemap {
        device: crate::model::DeviceId,
        edit: RemapEdit,
    },
    /// Change a modulator's rows, or what it keeps time with (`ModulationEdit`). Its other values are
    /// parameters: `SetParameter` sets those.
    EditModulation {
        device: crate::model::DeviceId,
        edit: ModulationEdit,
    },
    /// Add a modulator of this kind straight after the control's device, with a row on that control.
    AddModulator {
        target: crate::model::FieldRef,
        kind: crate::model::NewDevice,
    },
    EditSurface {
        device: crate::model::DeviceId,
        edit: SurfaceEdit,
    },
    /// Add, change, rename, move or remove a Triggers device's rows, or set its Path
    /// (`TriggersEdit`). Removing rows removes their lanes, hits and mappings too.
    EditTriggers {
        device: crate::model::DeviceId,
        edit: TriggersEdit,
    },
    /// Change a definition's entries or arguments: every Surface that uses it sees the change,
    /// and each one's values, hits, lanes, envelopes and mappings conform in the same edit.
    EditDefinition {
        definition: crate::model::DefinitionId,
        edit: DefinitionEdit,
    },
    /// Add definitions and Surfaces that use them in one step: what an import commits. Several
    /// Surfaces may share one definition, each on its own track with its own Target Path.
    PlaceSurfaces {
        definitions: Vec<crate::model::DefinitionData>,
        surfaces: Vec<NewSurface>,
    },
    /// Commit an OSCQuery import in one step: the receiver's definition and a Surface using it on
    /// each chosen track, optionally as a template, with the Output its `HOST_INFO` proposed and
    /// the tracks routed to it (`ImportReceiver`). Boxed: it carries a whole definition.
    ImportReceiver(Box<ImportReceiver>),
    /// Replace a whole definition in one step (an import's refresh, a pasted definition),
    /// conforming every Surface that uses it by entry and argument key: entries that went take
    /// their lanes, hits, envelopes, values and mappings with them; entries in both carry their
    /// hits and values across, converted where an argument changed. The definition keeps its id.
    ReplaceDefinition {
        definition: crate::model::DefinitionId,
        with: crate::model::DefinitionData,
    },
    SetParameter {
        target: crate::model::ParameterRef,
        values: Vec<(crate::model::FieldKey, f64)>,
    },
    /// Set stored values across parameters atomically. Each field may appear only once.
    SetParameters(
        Vec<(
            crate::model::ParameterRef,
            Vec<(crate::model::FieldKey, f64)>,
        )>,
    ),
    /// Only with `test-kinds`: see `ParameterHost::output_mut`.
    #[cfg(feature = "test-kinds")]
    SetParameterOutput {
        target: crate::model::ParameterRef,
        output: crate::model::ParameterOutput,
    },
    SetTrackPath {
        track: TrackId,
        path: String,
    },
    AddOutput {
        name: String,
        host: String,
        port: u16,
    },
    /// Set an output or Main's optional destination component, including its stage settings.
    SetDestination {
        output: TrackId,
        destination: Option<crate::model::Output>,
    },
    /// Set the delay of any track kind (output latency uses the same model field).
    SetTrackDelay {
        track: TrackId,
        delay_ms: f64,
    },
    /// Replace the output stage of an output track or Main, which must have a destination.
    SetOutputStage {
        output: TrackId,
        stage: crate::model::OutputStage,
    },
    /// Set every listed route atomically, rejecting the whole edit if any entry is invalid.
    SetTrackRoutes {
        routes: Vec<(TrackId, Route)>,
    },
    /// Untick a destination only when every listed track explicitly routes to it; otherwise
    /// tick it on all tracks, replacing Group inheritance. Keep Main, then project output order.
    ToggleOutputInRoute {
        tracks: Vec<TrackId>,
        output: TrackId,
    },
    /// Add the Output at `destination` to the track's or group's route, keeping what the route holds: one
    /// the set has, else a new one called `name`, with a number after it when that is taken. A track that
    /// sent where its group does sends to that Output alone from then on, as when it is ticked by hand.
    RouteTrackTo {
        track: TrackId,
        name: String,
        destination: crate::model::Destination,
    },
    AddTrack {
        name: String,
    },
    /// Remove columns and group members together, or reject the whole edit.
    RemoveTracks {
        tracks: Vec<TrackId>,
    },
    RenameTrack {
        track: TrackId,
        name: String,
    },
    RecolourTrack {
        track: TrackId,
        colour: Colour,
    },
    /// Give several tracks one colour as one edit; the whole edit is rejected if any of them
    /// cannot be recoloured.
    RecolourTracks {
        tracks: Vec<TrackId>,
        colour: Colour,
    },
    MoveTrack {
        from: usize,
        to: usize,
    },
    /// Drag a track: before `before` (last when None), a member of `group` or of none.
    PlaceTrack {
        track: TrackId,
        before: Option<TrackId>,
        group: Option<TrackId>,
    },
    /// Move selected subtree roots together in project order, atomically.
    PlaceTracks {
        tracks: Vec<TrackId>,
        before: Option<TrackId>,
        group: Option<TrackId>,
    },
    /// Paste copies of `tracks` (one family, a group followed by its members) with fresh
    /// ids, placed as `PlaceTrack` places a track. Each Surface on them gets its own copy of its
    /// definition from `definitions` (`Definitions::used_by` their devices).
    PasteTracks {
        tracks: Vec<Track>,
        definitions: crate::model::Definitions,
        before: Option<TrackId>,
        group: Option<TrackId>,
    },
    CreateGroup {
        tracks: Vec<TrackId>,
    },
    Ungroup {
        group: TrackId,
    },
    /// Ungroup selected headers atomically, including overlapping ancestors.
    UngroupTracks {
        groups: Vec<TrackId>,
    },
    SetGroupFolded {
        group: TrackId,
        folded: bool,
    },
    /// Give these tracks (clip tracks, groups, outputs or Main) one Session View column width;
    /// None returns them to the default. View state: no undo step.
    SetTrackWidths {
        tracks: Vec<TrackId>,
        width: Option<u16>,
    },
    /// The clip editor's lane-name column width for the whole set; None returns it to the
    /// default. View state: no undo step.
    SetLaneLabelWidth {
        width: Option<u16>,
    },
    AddScene {
        at: usize,
        name: String,
    },
    /// Insert a scene one row below `below`, as Live's Insert Scene does (observed in Live 12.1 on
    /// 2026-12-11): the new scene takes the tempo and time signature of the scene above it,
    /// but not its colour.
    AddSceneBelow {
        below: SceneId,
        name: String,
    },
    RemoveScene {
        scene: SceneId,
    },
    /// Remove a selection atomically, including its slots and remote mappings.
    RemoveScenes {
        scenes: Vec<SceneId>,
    },
    RenameScene {
        scene: SceneId,
        name: String,
    },
    SetSceneFollowActions {
        scene: SceneId,
        follow_actions: crate::model::SceneFollowActions,
    },
    /// The tempo the scene sets when it launches; None leaves the tempo alone.
    SetSceneTempo {
        scene: SceneId,
        tempo: Option<crate::model::Tempo>,
    },
    /// The signature the scene sets when it launches; None leaves it alone. Refused outside
    /// Live's scene range (numerator 1–99, denominator 1, 2, 4, 8 or 16).
    SetSceneTimeSignature {
        scene: SceneId,
        time_signature: Option<crate::model::TimeSignature>,
    },
    /// Move stable scene IDs in project order to a boundary in the original list.
    MoveScenes {
        scenes: Vec<SceneId>,
        boundary: usize,
    },
    MoveScene {
        from: usize,
        to: usize,
    },
    CreateClip {
        track: TrackId,
        slot: usize,
        length: crate::model::BeatTime,
    },
    /// Make a clip in an empty slot from one typed message (`LaneEdit::AddMessage`'s syntax):
    /// one bar with Loop off, no name, one message lane and one hit at its start.
    CreateMessageClip {
        track: TrackId,
        slot: usize,
        text: String,
    },
    /// Make a clip in an empty slot that holds `script`, as a script preset dropped there does: one bar
    /// with Loop on, called `name`. Any text is taken, as `SetClipScript` takes it.
    CreateScriptClip {
        track: TrackId,
        slot: usize,
        name: String,
        script: String,
    },
    /// Capture to Clip: each argument of `track`'s devices, at the value given (a client
    /// passes the value in force: `Command::CaptureToClip` resolves it), becomes a one-point
    /// envelope in a new clip or an existing one (`CaptureDestination`). The report names the
    /// clip's slot and how many envelopes were replaced. One undo step; it sends nothing.
    CaptureToClip {
        track: TrackId,
        values: Vec<(crate::model::ArgumentRef, f64)>,
        destination: CaptureDestination,
    },
    DeleteClip {
        track: TrackId,
        slot: usize,
    },
    /// Empties several clip slots (track, slot), in any tracks, as one step: the slots, their
    /// stop buttons and every other clip stay where they are, as Live 12 deleted a selection on
    /// 2026-12-16. `cut` only names the step ("Cut Clips"): a client that copied the clips
    /// first. The whole edit is refused if the list is empty, names a slot twice, or names an
    /// empty slot.
    DeleteClips {
        clips: Vec<(TrackId, usize)>,
        cut: bool,
    },
    /// Copies the clip directly below it, replacing what is there; a scene is added at the end
    /// only if the copy runs past the last one (Live 12, 2026-10-11 and 2026-12-16).
    DuplicateClip {
        track: TrackId,
        slot: usize,
    },
    /// Copies several clips (track, slot) `rows` scenes down their own tracks as one step, each
    /// replacing what is there, as `DuplicateClip` does for one: a client sends the height of
    /// the selection's bounding box, so the block lands directly below itself, keeping its
    /// layout (Live 12, 2026-12-16). Scenes are added at the end only if a copy runs past the
    /// last. The whole edit is refused if the list is empty, `rows` is 0, a slot is named twice
    /// or a source holds no clip.
    DuplicateClips {
        clips: Vec<(TrackId, usize)>,
        rows: usize,
    },
    /// Puts a copy of `clip` (fresh id) into the slot, replacing any clip already there.
    /// Refs that don't resolve on `track` are adopted from `carried` (`Carried::from_clip`).
    PasteClip {
        track: TrackId,
        slot: usize,
        clip: Box<Clip>,
        carried: Vec<Carried>,
    },
    /// Puts copies of several clips (fresh ids) into slots of any clip tracks as one step, each
    /// replacing any clip already there and leaving every other slot as it is: a copied block's
    /// empty slots are see-through, as Live 12 pasted them on 2026-12-16. Each clip that lands
    /// on a track it doesn't resolve on adopts what it plays from its `carried`, as `PasteClip`
    /// does; the report sums them. A slot past the last scene adds scenes at the end to hold it.
    /// The whole edit is refused if the list is empty, names a slot twice, or names a track
    /// that holds no clips.
    PasteClips {
        clips: Vec<PastedClip>,
    },
    /// Moves to an existing slot, replacing its clip and retaining both stop flags. A clip
    /// moved to another track brings the definitions it plays.
    MoveClip {
        from: (TrackId, usize),
        to: (TrackId, usize),
    },
    /// Moves several clips of one track by `offset` rows as one step, keeping their spacing.
    /// Each lands `offset` slots away, replacing any clip there; clips passed over stay, and
    /// every slot keeps its stop flag. With `copy`, the sources stay and the copies get fresh
    /// ids. Every destination must be an existing slot: the edit adds no scenes.
    MoveClips {
        track: TrackId,
        slots: Vec<usize>,
        offset: isize,
        copy: bool,
    },
    /// Moves (or, with `copy`, copies) several clips, each from its slot to its own destination
    /// in any clip track, as one step: a selection dragged across tracks and scenes (decided
    /// 2026-12-16). Every source is read before any slot changes, so clips may land on one
    /// another's old slots. Each lands replacing any clip there; slots passed over and every
    /// stop flag stay. A clip landing on another track brings the definitions it plays, by
    /// `MoveClip`'s rule, and the report sums them. Copies get fresh ids. The whole edit is
    /// refused if the list is empty, names a source or a destination twice, a source is empty,
    /// or a destination is not an existing slot of a clip track: the edit adds no scenes.
    MoveClipsAcross {
        moves: Vec<ClipMove>,
        copy: bool,
    },
    RecolourClip {
        track: TrackId,
        slot: usize,
        colour: Colour,
    },
    /// Give several clips (track, slot) one colour as one edit; the whole edit is rejected if
    /// any slot is empty.
    RecolourClips {
        clips: Vec<(TrackId, usize)>,
        colour: Colour,
    },
    RenameClip {
        track: TrackId,
        slot: usize,
        name: String,
    },
    /// Give several clips (track, slot) one name as one edit, as Live's Rename does over a
    /// selection; the whole edit is refused if any slot is empty.
    RenameClips {
        clips: Vec<(TrackId, usize)>,
        name: String,
    },
    /// Gives the clip this script in place of the one it has; empty takes it away. Any text is taken
    /// and kept word for word, one that can't be read too (`clip_script::unplayable` says why). In a clip with no
    /// lanes, the first that has anything to play turns Loop on.
    SetClipScript {
        track: TrackId,
        slot: usize,
        script: String,
    },
    /// Gives a track those of `controls`, the `control` lines of a script, that none of its Surfaces has
    /// (`missing_controls`): on its first Surface, or on a new one, at Send Mode Off. No control that is
    /// there changes. Refused if none is missing, and if an event of the Surface has the name of one.
    AddControls {
        track: TrackId,
        controls: Vec<crate::script::ControlLine>,
    },
    SetClipMarkers {
        track: TrackId,
        slot: usize,
        markers: crate::model::region::Region,
    },
    SetClipLength {
        track: TrackId,
        slot: usize,
        length: BeatTime,
    },
    /// Half Speed or Double Speed: scale every time in the clip about beat 0, its Unlinked
    /// envelopes included. Double Speed rounds a hit or point on an odd tick down (the report
    /// counts them); it is refused where a marker wouldn't halve exactly or two points of a lane
    /// would meet.
    ChangeClipSpeed {
        track: TrackId,
        slot: usize,
        change: crate::model::SpeedChange,
    },
    SetClipLooping {
        track: TrackId,
        slot: usize,
        looping: bool,
    },
    SetClipLegato {
        track: TrackId,
        slot: usize,
        legato: bool,
    },
    /// Turn the Clip Activator of one or more clips (track, slot) on or off as one edit; the
    /// whole edit is rejected if the list is empty or any slot is empty.
    SetClipsActive {
        clips: Vec<(TrackId, usize)>,
        active: bool,
    },
    SetClipQuantisation {
        track: TrackId,
        slot: usize,
        quantisation: LaunchQuantisation,
    },
    SetClipFollowActions {
        track: TrackId,
        slot: usize,
        follow_actions: ClipFollowActions,
    },
    /// The hit must play an event on the clip's track, with its signature; a hit pasted
    /// from another track carries its definition to adopt (boxed: an entry's definition is
    /// larger than every other edit).
    AddEvent {
        track: TrackId,
        slot: usize,
        event: Event,
        carried: Option<Box<Carried>>,
    },
    RemoveEvent {
        track: TrackId,
        slot: usize,
        event: usize,
    },
    UpdateEvent {
        track: TrackId,
        slot: usize,
        event: usize,
        value: Event,
    },
    /// Pin one path variable's value on several hits of a clip at once, or clear it (`None`)
    /// so they follow the Surface: the hit row's multi-select. Each hit's Surface must declare
    /// the variable, and a value must be in its set; otherwise nothing changes.
    SetHitsVariable {
        track: TrackId,
        slot: usize,
        events: Vec<usize>,
        variable: crate::model::VariableKey,
        value: Option<crate::model::PathValue>,
    },
    /// Edit event paths, type message lanes, or move, remove and paste mixed clip lanes
    /// (`LaneEdit`).
    EditLane {
        track: TrackId,
        slot: usize,
        edit: LaneEdit,
    },
    SetSlotStopButton {
        track: TrackId,
        slot: usize,
        enabled: bool,
    },
    /// Turn the stop button of several slots (track, slot) on or off as one edit; the whole edit
    /// is refused if any slot is missing.
    SetSlotStopButtons {
        slots: Vec<(TrackId, usize)>,
        enabled: bool,
    },
    /// Track Activator on or off for every listed strip with switches, including outputs.
    SetActive {
        strips: Vec<TrackId>,
        active: bool,
    },
    /// Solo tracks routed to this output, preserving routed member solos.
    SetOutputSolo {
        output: TrackId,
        solo: bool,
        exclusive: bool,
    },
    /// Solo on or off for every listed strip; `exclusive` clears other solos.
    SetSolo {
        strips: Vec<TrackId>,
        solo: bool,
        exclusive: bool,
    },
}

/// Apply `edit` to the project, or leave it untouched and say why not. The report names what
/// went or converted with it.
pub fn apply(project: &mut Project, edit: ProjectEdit) -> Result<EditReport, ModelError> {
    // Stored-value edits cannot change structure. The setter checks the entire
    // batch against its field specs before writing anything, so it is atomic
    // without a candidate clone or whole-project validation.
    let edit = match edit {
        ProjectEdit::SetParameter { target, values } => {
            project.set_parameter_values(&target, values)?;
            return Ok(EditReport::default());
        }
        ProjectEdit::SetParameters(parameters) => {
            project.set_parameters_values(parameters)?;
            return Ok(EditReport::default());
        }
        edit => edit,
    };
    let mut candidate = project.clone();
    candidate.skip_issued_devices(project);
    let conform = matches!(
        edit,
        ProjectEdit::EditSurface { .. }
            | ProjectEdit::EditTriggers { .. }
            | ProjectEdit::EditRemap { .. }
            | ProjectEdit::EditModulation { .. }
            | ProjectEdit::EditDefinition { .. }
            | ProjectEdit::ReplaceDefinition { .. }
            | ProjectEdit::RemoveDevices { .. }
    );
    let mut report = apply_inner(&mut candidate, edit)?;
    // A row that goes takes the lanes on its Depth, on whichever track.
    let rows_went = modulation::conform(project, &mut candidate, &mut report);
    if conform || rows_went {
        envelopes::conform(project, &mut candidate, &mut report);
        mappings::conform_ranges(project, &mut candidate);
        // Event and envelope cleanup can affect the same clip; count it once.
        report.removed_in_clips = project
            .tracks
            .iter()
            .flat_map(|t| {
                t.slots
                    .iter()
                    .filter_map(|s| s.clip.as_ref())
                    .map(move |c| (t, c))
            })
            .filter(|(was, old)| {
                candidate
                    .track(was.id)
                    .and_then(|t| {
                        let mut clips = t.slots.iter().filter_map(|s| s.clip.as_ref());
                        Some((t, clips.find(|c| c.id == old.id)?))
                    })
                    .is_some_and(|(now, new)| {
                        new.lanes.len() < old.lanes.len()
                            || new.lane_refs().len() < old.lane_refs().len()
                            || new.events.len() < old.events.len()
                            // A control's lane can come apart into more lanes than went.
                            || report.removed_lanes > 0
                                && envelopes::driven(now, &candidate.definitions, new)
                                    < envelopes::driven(was, &project.definitions, old)
                    })
            })
            .count();
    }
    mappings::remove_deleted_controls(project, &mut candidate, &mut report);
    report.shared_definition_users = shared_users_changed(project, &candidate);
    report.stranded_messages = stranded_messages(project, &candidate);
    // A definition goes with its last Surface: the registry keeps only definitions in use
    // (decided 2026-12-06).
    candidate.remove_unused_definitions();
    // `project` passed the same check when it was stored, so only what the edit changed is
    // checked again (decided 2026-12-06).
    candidate.validate_stored_since(project)?;
    *project = candidate;
    Ok(report)
}

/// What `edit` would do to `project`, without doing it: the report `apply` would give, or why
/// it would be refused. A dry run for a client to show the consequences (lanes, hits and mappings
/// that would go, values that would convert, how many Surfaces share the change) before the user
/// confirms, as an import's refresh does before its `ReplaceDefinition`.
pub fn preview(project: &Project, edit: ProjectEdit) -> Result<EditReport, ModelError> {
    apply(&mut project.clone(), edit)
}

/// The most Surfaces that use any one definition the edit changed, counting only definitions
/// that were already there and have more than one user; 0 when there is none.
fn shared_users_changed(before: &Project, after: &Project) -> usize {
    after
        .definitions
        .iter()
        .filter(|d| {
            before
                .definitions
                .get(d.id)
                .is_some_and(|old| !old.ptr_eq(d))
        })
        .map(|d| after.users_of(d.id).len())
        .filter(|users| *users > 1)
        .max()
        .unwrap_or(0)
}

/// How many message lanes and Triggers rows read a reference that names nothing on their track
/// after the edit and didn't before (a lane or row new to its track counts if it dangles there). Only the tracks the edit
/// changed are read: a track the edit left shared, whose Surfaces' definitions it left shared too,
/// resolves as it did.
pub(crate) fn stranded_messages(before: &Project, after: &Project) -> usize {
    let definitions_same = |track: &crate::model::Track| {
        track.devices.iter().all(|device| {
            device.definition_id().is_none_or(|id| {
                match (before.definitions.get(id), after.definitions.get(id)) {
                    (Some(old), Some(new)) => old.ptr_eq(new),
                    _ => false,
                }
            })
        })
    };
    after
        .tracks
        .iter()
        .map(|track| {
            let old = before.track(track.id);
            if old.is_some_and(|old| old.ptr_eq(track)) && definitions_same(track) {
                return 0;
            }
            let lanes = track
                .dangling_lanes(&after.definitions)
                .filter(|(clip, key)| {
                    !old.is_some_and(|old| {
                        old.dangling_lanes(&before.definitions)
                            .any(|(c, k)| c == *clip && k == *key)
                    })
                })
                .count();
            let rows = track
                .dangling_rows(&after.definitions)
                .filter(|(device, key)| {
                    !old.is_some_and(|old| {
                        old.dangling_rows(&before.definitions)
                            .any(|(d, k)| d == *device && k == *key)
                    })
                })
                .count();
            lanes + rows
        })
        .sum()
}

fn apply_inner(project: &mut Project, edit: ProjectEdit) -> Result<EditReport, ModelError> {
    let err = |s: &str| ModelError(s.to_owned());
    let mut report = EditReport::default();
    match edit {
        ProjectEdit::EditMapping(edit) => report = mappings::apply(project, edit)?,
        ProjectEdit::EditEnvelope { track, slot, edit } => {
            report = envelopes::apply(project, track, slot, edit)?
        }
        ProjectEdit::AddDevice { track, kind, at } => devices::add(project, track, kind, at)?,
        ProjectEdit::PasteDevices {
            track,
            devices,
            definitions,
            at,
        } => {
            devices::paste(project, track, devices, &definitions, at)?;
        }
        ProjectEdit::LoadPreset { track, preset, at } => {
            preset::load(project, track, *preset, at)?;
        }
        ProjectEdit::LoadOnNewTrack { name, load } => {
            report = new_track::apply(project, name, load)?;
        }
        ProjectEdit::DuplicateDevices { devices } => devices::duplicate(project, devices)?,
        ProjectEdit::MoveDevice { device, before } => {
            devices::move_device(project, device, before)?
        }
        ProjectEdit::RemoveDevices { devices } => report = devices::remove(project, devices)?,
        ProjectEdit::RenameDevice { device, name } => {
            report = devices::rename(project, device, name)?;
        }
        ProjectEdit::SetDeviceExpanded { device, expanded } => {
            project
                .device_mut(device)
                .ok_or_else(|| err("unknown device"))?
                .expanded = expanded;
        }
        ProjectEdit::SetMonitor { device, settings } => {
            let device = project
                .device_mut(device)
                .ok_or_else(|| err("unknown device"))?;
            let crate::model::DeviceKind::Monitor(monitor) = &mut device.kind else {
                return Err(err("not a Monitor"));
            };
            *monitor = settings;
        }
        ProjectEdit::SetDelivery { device, settings } => {
            let device = project
                .device_mut(device)
                .ok_or_else(|| err("unknown device"))?;
            let crate::model::DeviceKind::Delivery(delivery) = &mut device.kind else {
                return Err(err("not a Delivery"));
            };
            delivery.set(settings);
        }
        ProjectEdit::SetParticles { device, settings } => {
            report = devices::set_particles(project, device, settings)?;
        }
        ProjectEdit::SetDevicesActive { devices, active } => {
            devices::set_active(project, devices, active)?;
        }
        ProjectEdit::EditRemap { device, edit } => {
            report = remap::apply(project, device, edit)?;
        }
        ProjectEdit::EditModulation { device, edit } => modulation::apply(project, device, edit)?,
        ProjectEdit::AddModulator { target, kind } => modulation::add_for(project, target, kind)?,
        ProjectEdit::EditSurface { device, edit } => {
            report = surface::apply(project, device, edit)?
        }
        ProjectEdit::EditTriggers { device, edit } => {
            report = triggers::apply(project, device, edit)?
        }
        ProjectEdit::EditDefinition { definition, edit } => {
            report = definition::edit(project, definition, edit)?
        }
        ProjectEdit::PlaceSurfaces {
            definitions,
            surfaces,
        } => report = definition::place(project, definitions, surfaces)?,
        ProjectEdit::ImportReceiver(import) => report = import::apply(project, *import)?,
        ProjectEdit::ReplaceDefinition { definition, with } => {
            report = definition::replace(project, definition, with)?
        }
        ProjectEdit::SetParameter { target, values } => {
            project.set_parameter_values(&target, values)?;
        }
        ProjectEdit::SetParameters(parameters) => project.set_parameters_values(parameters)?,
        #[cfg(feature = "test-kinds")]
        ProjectEdit::SetParameterOutput { target, mut output } => {
            let previous = project
                .parameter(&target)
                .ok_or_else(|| err("parameter not found"))?;
            if output.stream_rate != previous.output.stream_rate {
                crate::model::STREAM_RATE
                    .check(output.stream_rate)
                    .map_err(ModelError)?;
            }
            output.address = crate::model::lead_with_slash(output.address);
            crate::model::validate_address(&output.address)?;
            *project
                .parameter_output_mut(&target)
                .ok_or_else(|| err("parameter not found"))? = output;
        }
        ProjectEdit::SetTrackPath { track, path } => {
            project
                .track_mut(track)
                .ok_or_else(|| err("track not found"))?
                .path = crate::model::Path::new(crate::model::lead_with_slash(path))?;
        }
        ProjectEdit::AddOutput { name, host, port } => {
            routes::add_output(project, name, host, port)?
        }
        ProjectEdit::SetDestination {
            output,
            destination,
        } => {
            routes::output_mut(project, output)?.output = destination;
        }
        ProjectEdit::SetTrackDelay { track, delay_ms } => {
            get_track(project, track)?.delay_ms = delay_ms;
        }
        ProjectEdit::SetOutputStage { output, stage } => {
            routes::set_output_stage(project, output, stage)?
        }
        ProjectEdit::SetTrackRoutes { routes } => routes::set_routes(project, routes)?,
        ProjectEdit::ToggleOutputInRoute { tracks, output } => {
            routes::toggle_output_in_route(project, tracks, output)?
        }
        ProjectEdit::RouteTrackTo {
            track,
            name,
            destination,
        } => {
            let output = match project.output_sending_to(&destination) {
                Some(output) => output,
                None => import::add_output(project, name, destination)?,
            };
            import::add_to_routes(project, vec![track], output)?;
        }
        ProjectEdit::AddTrack { name } => {
            add_track(project, name);
        }
        ProjectEdit::RemoveTracks { tracks } => groups::remove_tracks(project, tracks)?,
        ProjectEdit::RenameTrack { track, name } => routes::rename_track(project, track, name)?,
        ProjectEdit::RecolourTrack { track, colour } => {
            let found = get_track(project, track)?;
            if !found.capabilities().recolourable {
                return Err(ModelError("this track cannot be recoloured".into()));
            }
            found.colour = colour;
        }
        ProjectEdit::RecolourTracks { tracks, colour } => {
            if tracks.is_empty() {
                return Err(ModelError("no tracks to recolour".into()));
            }
            for track in tracks {
                let found = get_track(project, track)?;
                if !found.capabilities().recolourable {
                    return Err(ModelError("this track cannot be recoloured".into()));
                }
                found.colour = colour;
            }
        }
        ProjectEdit::PlaceTrack {
            track,
            before,
            group,
        } => membership::place_track(project, track, before, group)?,
        ProjectEdit::PlaceTracks {
            tracks,
            before,
            group,
        } => membership::place_tracks(project, &tracks, before, group)?,
        ProjectEdit::PasteTracks {
            tracks,
            definitions,
            before,
            group,
        } => paste_tracks::apply(project, tracks, &definitions, before, group)?,
        ProjectEdit::MoveTrack { from, to } => {
            // `apply` validates the result, as for every structural edit.
            groups::move_track(project, from, to)?;
        }
        ProjectEdit::CreateGroup { tracks } => groups::create_group(project, tracks)?,
        ProjectEdit::Ungroup { group } => groups::ungroup(project, group)?,
        ProjectEdit::UngroupTracks { groups } => groups::ungroup_tracks(project, groups)?,
        ProjectEdit::SetGroupFolded { group, folded } => {
            get_group(project, group)?.fold_state = folded
        }
        ProjectEdit::SetTrackWidths { tracks, width } => {
            if tracks.iter().any(|id| project.track(*id).is_none()) {
                return Err(err("unknown track"));
            }
            for id in tracks {
                // Read first: a track already at the width stays shared with the history.
                if project.track(id).is_some_and(|track| track.width != width) {
                    project.track_mut(id).expect("checked above").width = width;
                }
            }
        }
        ProjectEdit::SetLaneLabelWidth { width } => project.lane_label_width = width,
        ProjectEdit::AddScene { at, name } => scenes::add(project, at, name)?,
        ProjectEdit::AddSceneBelow { below, name } => scenes::add_below(project, below, name)?,
        ProjectEdit::RemoveScene { scene } => scenes::remove(project, &[scene])?,
        ProjectEdit::RemoveScenes { scenes } => scenes::remove(project, &scenes)?,
        ProjectEdit::RenameScene { scene, name } => scenes::rename(project, scene, name)?,
        ProjectEdit::SetSceneFollowActions {
            scene,
            follow_actions,
        } => scenes::set_follow_actions(project, scene, follow_actions)?,
        ProjectEdit::SetSceneTempo { scene, tempo } => scenes::set_tempo(project, scene, tempo)?,
        ProjectEdit::SetSceneTimeSignature {
            scene,
            time_signature,
        } => scenes::set_time_signature(project, scene, time_signature)?,
        ProjectEdit::MoveScenes { scenes, boundary } => {
            scenes::move_scenes(project, &scenes, boundary)?
        }
        ProjectEdit::MoveScene { from, to } => scenes::move_scene(project, from, to)?,
        ProjectEdit::CreateClip {
            track,
            slot,
            length,
        } => clips::create(project, track, slot, length)?,
        ProjectEdit::CreateMessageClip { track, slot, text } => {
            report = messages::create_clip(project, track, slot, &text)?
        }
        ProjectEdit::CreateScriptClip {
            track,
            slot,
            name,
            script,
        } => clips::create_scripted(project, track, slot, &name, script)?,
        ProjectEdit::CaptureToClip {
            track,
            values,
            destination,
        } => report = capture::apply(project, track, values, destination)?,
        ProjectEdit::DeleteClip { track, slot } => clips::delete(project, track, slot)?,
        ProjectEdit::DeleteClips { clips: targets, .. } => clips::delete_many(project, &targets)?,
        ProjectEdit::DuplicateClip { track, slot } => duplicate::apply(project, track, slot)?,
        ProjectEdit::DuplicateClips { clips, rows } => {
            duplicate::apply_many(project, &clips, rows)?
        }
        ProjectEdit::PasteClip {
            track,
            slot,
            clip,
            carried,
        } => report = clips::paste(project, track, slot, clip, carried)?,
        ProjectEdit::PasteClips { clips: pasted } => report = clips::paste_many(project, pasted)?,
        ProjectEdit::MoveClip { from, to } => report = clips::move_clip(project, from, to)?,
        ProjectEdit::MoveClips {
            track,
            slots,
            offset,
            copy,
        } => clips::move_clips(project, track, &slots, offset, copy)?,
        ProjectEdit::MoveClipsAcross { moves, copy } => {
            report = clips::move_clips_across(project, &moves, copy)?
        }
        ProjectEdit::RecolourClip {
            track,
            slot,
            colour,
        } => clips::recolour(project, track, slot, colour)?,
        ProjectEdit::RecolourClips {
            clips: targets,
            colour,
        } => {
            if targets.is_empty() {
                return Err(ModelError("no clips to recolour".into()));
            }
            for (track, slot) in targets {
                clips::recolour(project, track, slot, colour)?;
            }
        }
        ProjectEdit::RenameClip { track, slot, name } => clips::rename(project, track, slot, name)?,
        ProjectEdit::SetClipScript {
            track,
            slot,
            script,
        } => clips::set_script(project, track, slot, script)?,
        ProjectEdit::AddControls { track, controls } => {
            report = script_controls::add(project, track, &controls)?;
        }
        ProjectEdit::RenameClips {
            clips: targets,
            name,
        } => clips::rename_many(project, &targets, &name)?,
        ProjectEdit::SetClipMarkers {
            track,
            slot,
            markers,
        } => clips::set_markers(project, track, slot, markers)?,
        ProjectEdit::SetClipLength {
            track,
            slot,
            length,
        } => clips::set_length(project, track, slot, length)?,
        ProjectEdit::ChangeClipSpeed {
            track,
            slot,
            change,
        } => report = clips::change_speed(project, track, slot, change)?,
        ProjectEdit::SetClipLooping {
            track,
            slot,
            looping,
        } => clips::set_looping(project, track, slot, looping)?,
        ProjectEdit::SetClipLegato {
            track,
            slot,
            legato,
        } => clips::set_legato(project, track, slot, legato)?,
        ProjectEdit::SetClipsActive {
            clips: targets,
            active,
        } => {
            if targets.is_empty() {
                return Err(ModelError("no clips to activate or deactivate".into()));
            }
            for (track, slot) in targets {
                clips::set_active(project, track, slot, active)?;
            }
        }
        ProjectEdit::SetClipQuantisation {
            track,
            slot,
            quantisation,
        } => clips::set_quantisation(project, track, slot, quantisation)?,
        ProjectEdit::SetClipFollowActions {
            track,
            slot,
            follow_actions,
        } => clips::set_follow_actions(project, track, slot, follow_actions)?,
        ProjectEdit::AddEvent {
            track,
            slot,
            event,
            carried,
        } => report = clips::add_event(project, track, slot, event, carried.map(|c| *c))?,
        ProjectEdit::RemoveEvent { track, slot, event } => {
            clips::remove_event(project, track, slot, event)?
        }
        ProjectEdit::UpdateEvent {
            track,
            slot,
            event,
            value,
        } => clips::update_event(project, track, slot, event, value)?,
        ProjectEdit::SetHitsVariable {
            track,
            slot,
            events,
            variable,
            value,
        } => clips::set_hits_variable(project, track, slot, &events, variable, value)?,
        ProjectEdit::EditLane { track, slot, edit } => {
            report = lanes::apply(project, track, slot, edit)?
        }
        ProjectEdit::SetSlotStopButton {
            track,
            slot,
            enabled,
        } => clips::set_slot_stop_button(project, track, slot, enabled)?,
        ProjectEdit::SetSlotStopButtons { slots, enabled } => {
            clips::set_slot_stop_buttons(project, &slots, enabled)?
        }
        ProjectEdit::SetActive { strips, active } => mixer::set_active(project, &strips, active)?,
        ProjectEdit::SetOutputSolo {
            output,
            solo,
            exclusive,
        } => mixer::set_output_solo(project, output, solo, exclusive)?,
        ProjectEdit::SetSolo {
            strips,
            solo,
            exclusive,
        } => mixer::set_solo(project, &strips, solo, exclusive)?,
    }
    Ok(report)
}

/// Move a contiguous block to its final start index, shared by tracks and lanes.
fn move_range<T>(
    items: &mut Vec<T>,
    from: std::ops::Range<usize>,
    to: usize,
) -> Result<(), ModelError> {
    if from.start >= from.end || from.end > items.len() || to > items.len() - from.len() {
        return Err(ModelError("move index out of range".into()));
    }
    let block: Vec<_> = items.drain(from).collect();
    items.splice(to..to, block);
    Ok(())
}

/// A new track at the end, sending to Main.
fn add_track(project: &mut Project, name: String) -> TrackId {
    let id = TrackId(project.next_strip_id());
    let mut track = Track::new(id, name, project.scenes.len());
    track.colour = project.take_next_colour();
    track.route = Route::single(project.main.id);
    project.tracks.push(track);
    id
}

fn get_track(project: &mut Project, id: TrackId) -> Result<&mut Track, ModelError> {
    project
        .track_mut(id)
        .ok_or_else(|| ModelError("unknown track".into()))
}
fn get_slot(project: &mut Project, id: TrackId, index: usize) -> Result<&mut Slot, ModelError> {
    get_track(project, id)?;
    project
        .clip_slot_mut(id, index)
        .ok_or_else(|| ModelError("slot index out of range".into()))
}
/// Places `clip` in the slot under a fresh clip ID, appending `suffix` to its name.
fn paste_clip(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    mut clip: Clip,
    suffix: &str,
) -> Result<(), ModelError> {
    clip.id = project.next_clip_id();
    clip.name.push_str(suffix);
    if clip.colour.is_unset() {
        clip.colour = get_track(project, track)?.colour;
    }
    get_slot(project, track, slot)?.clip = Some(clip);
    Ok(())
}
#[cfg(test)]
mod incremental_validation_tests;
#[cfg(test)]
mod tests;

impl ProjectEdit {
    /// `EditDefinition` for the definition that Surface `device` uses in `project`: how a client
    /// whose controls name a device (a Surface's editor) addresses its definition. None when the
    /// device isn't a Surface.
    pub fn edit_definition_of(
        project: &Project,
        device: crate::model::DeviceId,
        edit: DefinitionEdit,
    ) -> Option<Self> {
        Some(Self::EditDefinition {
            definition: project.device(device)?.1.definition_id()?,
            edit,
        })
    }

    /// Convenience for a newly created Surface's first field.
    pub fn set_value(target: crate::model::ParameterRef, value: f64) -> Self {
        Self::SetParameter {
            target,
            values: vec![(crate::model::FieldKey("f1".into()), value)],
        }
    }
}
