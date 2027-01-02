use crate::drafts::{ClipField, DraftKey, SceneField};
use qtable_engine::model::{FollowAction, SceneId, TrackId};

pub(crate) mod argument_cycle;
mod clip;
pub(crate) mod clip_markers;
pub(crate) mod clip_panel_update;
pub(crate) mod clip_panels;
pub(crate) mod clip_speed;
pub(crate) mod draw;
pub(crate) mod event_editor;
mod event_strip;
mod event_timeline;
mod event_timeline_math;
mod follow_controls;
pub(crate) mod follow_edit;
pub(crate) mod hit_colour;
pub(crate) mod hit_path;
pub(crate) mod label_width;
pub(crate) mod lane_kind;
pub(crate) mod lane_model;
pub(crate) mod lane_row;
pub(crate) mod lane_update;
pub(crate) mod lane_view;
pub(crate) mod message_field;
pub(crate) mod message_line;
pub(crate) mod musical_time;
pub(crate) mod pad_gesture;
mod pad_stroke;
mod parse;
pub(crate) mod point_gesture;
mod scene;
pub(crate) mod scene_update;
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) use clip::LANE_SCROLL;
pub(crate) use clip::view;
pub(crate) use parse::parse_argument;
pub(crate) use scene::scene_view;
mod beats;
mod choices;
#[cfg(test)]
pub(crate) use beats::parse_beats;
pub use choices::{ArgKind, LaunchQuantChoice};

#[derive(Debug, Clone)]
pub enum Message {
    Info(crate::info::Hover),
    CommitNumber,
    /// Enter submitted a text field in the Detail View; the window handles it as `Message::FieldEntered`.
    FieldEntered,
    /// A Clip or Scene control was clicked; it takes the window's focus outline.
    ControlFocused(crate::drafts::ControlId),
    Timeline(event_editor::Action),
    SceneDraft(DraftKey, String),
    SceneName(SceneId, String),
    /// The scene's Tempo field submitted: empty clears it.
    SceneTempo(SceneId, String),
    /// The scene's Signature field submitted (`7/8`): empty clears it.
    SceneSignature(SceneId, String),
    Draft(DraftKey, String),
    ClipName(TrackId, usize, String),
    ToggleSection(crate::inspector_panel::Tab, crate::detail_layout::SectionId),
    TogglePalette,
    Length(TrackId, usize, String),
    Marker(TrackId, usize, ClipField, String),
    SetMarker(TrackId, usize, ClipField),
    /// Reveals the Surface device that defines an event, and its entry, in the Track tab.
    GoToDevice(TrackId, qtable_engine::model::EventRef),
    /// Reveals the Surface device that defines a parameter, and its entry, in the Track
    /// tab.
    GoToParameter(TrackId, qtable_engine::model::ArgumentRef),
    /// Opens the Device or the Control chooser at the cursor.
    OpenChooser(TrackId, usize, lane_view::chooser::Which),
    /// A press on the bar of a colour's lane, which opens its picker; then where the bar stands.
    OpenLanePicker(event_editor::PointTarget, crate::drafts::ControlId),
    LanePickerAt(Option<iced::Rectangle>),
    /// A press on a hit's swatch: its picker, which opens once the swatch's place is known.
    OpenHitPicker(hit_colour::Place, crate::drafts::ControlId),
    HitPickerAt(Option<iced::Rectangle>),
    HitPicked(crate::control::colour::Picked),
    /// In the Script tab of the clip named.
    Script(qtable_engine::model::ClipId, crate::script_tab::Action),
    /// A clip editor tab's press: Events, Envelopes, Overview or Script.
    ChooseTab(TrackId, usize, lane_view::EditorTab),
    /// The Device chooser's pick.
    ChooseDevice(TrackId, usize, qtable_engine::model::DeviceRef),
    /// The Control chooser's pick: an argument to edit on the Envelopes tab.
    ChooseControl(TrackId, usize, qtable_engine::model::ArgumentRef),
    /// Toggles *Only show adjusted envelopes* in the Control chooser.
    OnlyAdjusted(TrackId, usize),
    /// Toggles *Show other envelopes* in the Control chooser: one choice for every clip, saved
    /// on this computer.
    OtherEnvelopes,
    /// Typed text for the selected point's Position, Value or Curve.
    PointText(TrackId, usize, ClipField, String),
    /// A level chosen for the selected point's Value (a Toggle press or an Enum option).
    PointValue(TrackId, usize, f64),
    /// How the lane goes through the selected point.
    PointWay(TrackId, usize, qtable_engine::model::Way),
    /// Removes one hit.
    RemoveEvent(TrackId, usize, usize),
    ToggleLoop(TrackId, usize),
    ToggleLegato(TrackId, usize),
    /// The Speed row: Half Speed or Double Speed, on the whole clip.
    Speed(TrackId, usize, qtable_engine::model::SpeedChange),
    /// The Clip Activator: turns this clip, or the selected clips it is one of, on or off.
    ToggleActive(TrackId, usize),
    Quantisation(TrackId, usize, LaunchQuantChoice),
    /// Follow-action edits, one message per field, for a clip or a scene (`follow_edit`).
    FollowEnabled(follow_edit::Owner, bool),
    /// An action picked for A (`true`) or B.
    FollowPick(follow_edit::Owner, bool, FollowAction),
    FollowTime(follow_edit::Owner, String),
    FollowChance(follow_edit::Owner, bool, String),
    FollowPercent(follow_edit::Owner, bool, String),
    /// The chance slider: the B share in per cent.
    FollowSplit(follow_edit::Owner, u8),
    /// The clip-only Follow Action settings: the multiplier, and Linked.
    Multiplier(TrackId, usize, String),
    FollowLinked(TrackId, usize, bool),
    Colour(TrackId, usize, qtable_engine::model::Colour),
    Argument(TrackId, usize, usize, usize, String, String),
    /// The Chance field's text for one hit: a whole percentage from 0 to 100.
    HitChance(TrackId, usize, usize, String),
    /// A Variables field's text for the hits it edits: a value pins it on every one, empty clears it.
    HitPath(TrackId, usize, Vec<usize>, hit_path::FieldRef, String),
    /// The Message field's text: retypes the selected message lane, or adds one.
    TypedLane(TrackId, usize, String),
    /// A line key in a block's stack: the field's whole new text, and the line the keyboard
    /// goes to (`block_lines`).
    Lines(DraftKey, String, usize),
    /// ⌘? in the Message field.
    Ask(crate::browser::reference::Asked),
}

pub(crate) fn scene_key(scene: SceneId, field: SceneField) -> DraftKey {
    DraftKey::scene(scene, field)
}

pub(crate) fn field_key(track: TrackId, slot: usize, field: ClipField) -> DraftKey {
    DraftKey::clip(track, slot, field)
}

#[cfg(test)]
mod tests;

impl crate::control::widgets::ControlMessage<crate::drafts::DraftKey> for Message {
    fn info(hover: crate::info::Hover) -> Self {
        Self::Info(hover)
    }
    fn commit_number() -> Self {
        Self::CommitNumber
    }
    fn field_entered() -> Self {
        Self::FieldEntered
    }
    fn focused(id: crate::drafts::ControlId) -> Self {
        Self::ControlFocused(id)
    }
}
