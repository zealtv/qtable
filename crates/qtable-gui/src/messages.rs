//! Typed message domains keep the update router exhaustive.
use crate::drafts::DraftKey;
use crate::files::Intent;
use crate::files::SaveStamp;
use crate::{grid, inspector};
use qtable_engine::model::{Colour, SceneId, TrackId};
use rfd::MessageDialogResult;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub(crate) enum Message {
    Tick,
    Remote(crate::remote::Action),
    Settings(crate::settings_pane::Action),
    Receivers(crate::browser::receivers::Action),
    Presets(crate::browser::presets::Action),
    /// The left column's own controls: its view tabs.
    Sidebar(crate::sidebar::Action),
    CheckFieldFocus,
    /// Whether the name open on the grid has the keyboard, in the project of this generation.
    NameFocusChecked(u64, bool),
    /// A pointer button went down or a finger touched. Heard only by the undo gesture
    /// bookkeeping, which skips key-release boundaries while the pointer is down.
    PointerPressed,
    /// The user moved on (the window lost focus): commit the pending draft as a step of its own.
    CommitField,
    /// A number box applied one step of a drag, a nudge or a reset: commit the draft inside the
    /// current undo step, so a whole drag stays one.
    CommitNumber,
    /// Enter submitted a text field (published right after the field's own submit message):
    /// release the keyboard unless that submit was rejected.
    FieldEntered,
    /// Last window position of the mouse; the clip menu opens there.
    CursorMoved(iced::Point),
    /// Close whichever popover is open (a click away from it).
    CloseOverlay,
    FieldFocusChecked(crate::drafts::DraftKey, String, u64, bool),
    CancelField,
    TabField(bool),
    DismissStatus,
    ToggleRegion(crate::chrome::Region),
    /// A click on the status bar's clip or device thumbnail: show that view in the Detail View.
    ShowDetailView(crate::detail_switch::View),
    /// Open or close the sections menu above the status bar's mixer icon.
    ToggleSectionsMenu,
    ToggleDetailSection(crate::inspector_panel::Tab, crate::detail_layout::SectionId),
    SetFocus(crate::focus::Focus),
    /// A press in Clip View or Device View: the Detail View takes focus, and that view the keys.
    FocusDetailView(crate::detail_switch::View),
    /// Shift+Tab with no field focused: Live's Toggle Clip/Device View.
    SwitchDetailView,
    /// Press on a divider between window regions; the drag follows the cursor until release.
    BeginDrag(crate::dividers::Divider),
    WindowResized(iced::Size),
    /// The window is on the screen, at this size.
    WindowOpened(iced::Size),
    /// The size of the screen the window opened on, in qtable's points.
    ScreenMeasured(iced::Size),
    /// How many pixels a point has on the screen the window is on: at opening, and when it moves to another.
    ScreenScale(f32),
    GridKey(crate::focus::GridKey),
    KeyPressed {
        key: iced::keyboard::Key,
        modifiers: iced::keyboard::Modifiers,
        repeat: bool,
        ignored: bool,
    },
    MappedKey(crate::control::key_gate::KeyInput),
    KeyReleased(iced::keyboard::Key),
    ReleaseKeys,
    /// The pointer left the window: every drag ends there without dropping.
    PointerLeft,
    RouteAnchored(TrackId, u64, Option<iced::Rectangle>),
    /// A clip editor chooser's closed face was measured: its list can open beside it.
    ChooserAnchored(
        TrackId,
        usize,
        crate::inspector::lane_view::chooser::Which,
        Option<iced::Rectangle>,
    ),
    ClipShortcut(crate::clip_shortcuts::Shortcut),
    Info(crate::info::Hover),
    ControlFocused(crate::drafts::ControlId),
    /// A press left this control, a number box: it is no longer the selected one, unless the press
    /// selected another.
    ControlLeft(crate::drafts::ControlId),
    /// A digit, a minus or a point typed at this selected slider or dial, which opens a field over it.
    NumberTyped(crate::drafts::ControlId, String),
    ReEnableAutomation(Option<Vec<qtable_engine::model::FieldRef>>),
    /// Put a Surface argument's reference (`{target.opacity}`) on the clipboard.
    CopyReference(String),
    AutomationMenu(crate::info::Subject),
    /// Open the argument's one-lane view in the selected clip.
    ShowEnvelope(qtable_engine::model::FieldRef),
    /// A control's Capture to Clip: its argument into the selected clip on its track, or a new one.
    CaptureToClip(qtable_engine::model::FieldRef),
    Play,
    Stop,
    GlobalQuantisation(qtable_engine::model::GlobalQuantisation),
    SignatureChanged(crate::drafts::DraftKey, String),
    SignatureSubmitted(crate::drafts::DraftKey),
    TempoChanged(String),
    TempoSubmitted,
    ModifiersChanged(iced::keyboard::Modifiers),
    /// The Draw Mode switch in the transport bar.
    ToggleDrawMode,
    /// B went up: ends a held (temporary) Draw Mode.
    DrawKeyReleased,
    Grid(grid::Action),
    Inspector(inspector::Message),
    Edit(EditMessage),
    Files(FileMessage),
    Outputs(OutputMessage),
    Mixer(crate::mixer_band::MixerMessage),
    Device(crate::device_chain::Action),
    Browser(crate::browser::Action),
    Map(crate::map_mode::Action),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum EditMessage {
    AddTrack,
    AddScene,
    DeleteSelectedClip,
    DeleteScenes(SceneId),
    CreateSelectedClip,
    ToggleSelectedStop,
    /// The slot menu's Activate or Deactivate Clip: what `0` does on the grid.
    ToggleSelectedActive,
    PathChanged(TrackId, String),
    PathSubmitted(TrackId, String),
    /// A press on a field's dim part: focus its input with the cursor at the start.
    FocusField(crate::drafts::DraftKey),
    ReorderTrack(isize),
    ReorderScene(isize),
    DuplicateSelectedClip,
    CutSelectedClip,
    CopySelectedClip,
    PasteClip,
    CopyTracks,
    PasteTracks,
    DuplicateTracks,
    BeginRenameClip,
    RenameDraftChanged(String),
    CommitRenameClip(String),
    BeginRenameHeader(TrackId),
    BeginRenameScene(SceneId),
    RenameHeaderDraftChanged(String),
    CommitRenameHeader(String),
    RecolourHeader(TrackId, Colour),
    DeleteTrack(TrackId),
    ToggleMoveClipMode,
    RecolourSelected(Colour),
}

impl EditMessage {
    /// Whether it is made on the grid, which then has the keys: by a key, a row of a menu there, or typing in
    /// a name or a Path. Only a press on the dim part of a device's field is made in the Detail View.
    pub(crate) fn on_grid(&self) -> bool {
        use crate::drafts::DraftKey;
        !matches!(self, Self::FocusField(key) if !matches!(key, DraftKey::Track(..)))
    }
}

#[derive(Debug, Clone)]
pub(crate) enum FileMessage {
    New,
    Open,
    Save,
    SaveAs,
    CloseRequested(iced::window::Id),
    /// macOS was told to quit the app and something would be lost (`quit`).
    QuitRequested,
    DiscardChoice(Intent, MessageDialogResult),
    OpenPicked(Option<PathBuf>),
    /// macOS hands over files to open (`handed`).
    Handed(Vec<PathBuf>),
    /// Take the next hand-over.
    TakeHanded,
    /// What its files held.
    HandedRead(crate::handed::Read),
    SavePicked(Option<PathBuf>, Option<Intent>),
    ProjectLoaded(crate::files::NewSet),
    ProjectSaved(Result<PathBuf, String>, SaveStamp, Option<Intent>),
}

/// Who owns a route: a track, or a group whose tracks may follow it.

#[derive(Debug, Clone)]
pub(crate) enum OutputMessage {
    /// Click on a row of the route list: choose a destination or Group for the owner's targets.
    ChooseRoute(TrackId, crate::output_band::RouteChoice),
    /// Open the route list (the multi-select dropdown) from the face.
    OpenRouteDropdown(TrackId),
    AddOutput,
    TrackDelayChanged(TrackId, String),
    TrackDelaySubmitted(TrackId, String),
    Ungroup(TrackId),
    CreateGroupAroundSelected,
    OutputHostChanged(TrackId, String),
    OutputHostSubmitted(TrackId, String),
    OutputPortChanged(TrackId, String),
    OutputPortSubmitted(TrackId, String),
    ToggleOutputMode(TrackId),
    OutputLatencyChanged(TrackId, String),
    OutputLatencySubmitted(TrackId, String),
    ToggleOutputEnabled(TrackId),
    StageDraft(DraftKey, String),
    StageSubmit(DraftKey),
    ToggleBudget(TrackId),
    ToggleRefresh(TrackId),
    ToggleBundle(TrackId),
}

impl OutputMessage {
    /// Whether it is made on the grid, which then has the keys, as `EditMessage::on_grid`: the columns, and
    /// the Output and delay on their strips. The rest are an Output's settings in the Detail View.
    pub(crate) fn on_grid(&self) -> bool {
        matches!(
            self,
            Self::ChooseRoute(..)
                | Self::OpenRouteDropdown(_)
                | Self::AddOutput
                | Self::TrackDelayChanged(..)
                | Self::TrackDelaySubmitted(..)
                | Self::OutputLatencyChanged(..)
                | Self::OutputLatencySubmitted(..)
                | Self::Ungroup(_)
                | Self::CreateGroupAroundSelected
        )
    }
}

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
