//! Context menus, after Live 12's clip menu: the commands qtable supports, a shortcut column on the
//! right, then the colour palette. A clip gets Cut to Rename; an empty slot gets Insert Clip
//! and Paste; both get Toggle Stop Button. A track title gets Rename, Delete, Insert Track and
//! Group Tracks; a group header gets Rename and Ungroup; a scene in Main gets Rename and
//! Insert Scene. These entries, with their shortcuts, replace the Detail View's old button row.
use crate::app::App;
use crate::control::menu::{self, Anchor, Item};
use crate::control::swatches;
use crate::device_chain::surface_face::entry_menu;
use crate::header_actions;
use crate::info::{Help, Id};
use crate::messages::{EditMessage, Message, OutputMessage};
use crate::style::detail::MENU_SWATCH_WIDTH;
use iced::widget::{column, container, scrollable};
use iced::{Element, Length, Point, Size};
use qtable_engine::model::TrackId;
use qtable_engine::model::{Capabilities, Colour, Region, SceneId};

pub(crate) const MENU_W: f32 = 262.0;
/// A menu taller than the window scrolls in it.
pub(crate) const SCROLL: &str = "context-menu";
const PALETTE_PAD: f32 = 6.0;

/// What a menu acts on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MenuTarget {
    /// The selected clip slot.
    Slot,
    /// The selected slot of a group, for its tracks' slots in that scene.
    GroupSlot,
    Argument {
        subject: crate::info::Subject,
        revision: u64,
    },
    /// A chip of a colour's palette, by its place.
    Chip {
        key: crate::device_chain::surface_face::FaceField,
        place: usize,
        revision: u64,
    },
    /// A point, a hit, lane space or a time selection in a clip-editor canvas.
    Content(crate::inspector::event_editor::menu::ContentTarget),
    Header(TrackId),
    Lane(crate::inspector::event_editor::lanes::Target),
    /// An event or parameter on a Surface's face, by its name, its pad or the ground of its cell.
    SurfaceEntry(
        qtable_engine::model::DeviceId,
        qtable_engine::model::EntryKey,
    ),
    /// A row of a Triggers device.
    TriggerRow(
        qtable_engine::model::DeviceId,
        qtable_engine::model::EntryKey,
    ),
    /// A row of a Remap, by the argument it takes.
    RemapRow(qtable_engine::model::DeviceId, u8),
    /// A row of an LFO, by its id.
    LfoRow(qtable_engine::model::DeviceId, u32),
    Device(qtable_engine::model::DeviceId),
    /// A Surface's Use Definition… list.
    UseDefinition(qtable_engine::model::DeviceId),
    Scene(SceneId),
    /// A receiver's row in the Browser: a server's or a node's.
    Receiver(crate::browser::receivers::NodeRef),
    /// The Browser row of an app that takes OSC and serves no namespace.
    ReceiverApp(crate::browser::receivers::apps::AppRef),
    /// A device's row in the Browser, a folder or a preset under one, or a row of the scripts.
    Preset(crate::browser::Item),
    /// A row of the Browser's Reference.
    Reference(&'static qtable_engine::script::reference::Entry),
    /// The text of a clip's script.
    Script(
        qtable_engine::model::ClipId,
        Option<crate::control::tall_text::Letter>,
    ),
    /// The grid's empty ground: under the clips, right of the tracks and round the outputs.
    Ground,
}

/// The open menu: where it appears and what it acts on. GUI session state.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OpenMenu {
    pub at: Point,
    pub target: MenuTarget,
}

/// One line of the menu.
#[derive(Debug, Clone)]
pub(crate) enum Entry {
    Command {
        label: &'static str,
        shortcut: &'static str,
        message: Message,
        info: Id,
        /// What the item acts on, when the Info View says more of it than its entry's text.
        subject: Option<crate::info::Subject>,
        enabled: bool,
        /// A tick in the check column, as Live marks a mode that is on.
        checked: bool,
        /// An icon between the check column and the label.
        glyph: Option<crate::control::Glyph>,
    },
    /// A row whose label is data (a definition's name): a command with an owned label.
    Choice {
        label: String,
        message: Message,
        info: Id,
    },
    /// A label row that names the rows beneath it: no press, no hover, never reached by keys.
    Heading(&'static str),
    Separator,
    /// The colour grid, with the current colour outlined. A swatch recolours the header
    /// `owner`, or the selected clip when it is `None`.
    Palette {
        current: Colour,
        owner: Option<TrackId>,
        info: Id,
    },
}

pub(crate) fn command(
    label: &'static str,
    shortcut: &'static str,
    message: Message,
    info: Id,
    enabled: bool,
) -> Entry {
    Entry::Command {
        label,
        shortcut,
        message,
        info,
        subject: None,
        enabled,
        checked: false,
        glyph: None,
    }
}

impl Entry {
    /// A command whose Info View also tells of `about`.
    pub(crate) fn about(mut self, about: crate::info::Subject) -> Self {
        if let Entry::Command { subject, .. } = &mut self {
            *subject = Some(about);
        }
        self
    }

    /// A command with a tick in the check column while `on`.
    pub(crate) fn ticked(mut self, on: bool) -> Self {
        if let Entry::Command { checked, .. } = &mut self {
            *checked = on;
        }
        self
    }
}

fn edit(
    label: &'static str,
    shortcut: &'static str,
    message: EditMessage,
    info: Id,
    enabled: bool,
) -> Entry {
    command(label, shortcut, Message::Edit(message), info, enabled)
}

/// Go to Device, after a separator that is left out when nothing precedes it. It sits at the
/// bottom, as Show Envelope does in the Argument menu: navigation after the edit commands.
pub(super) fn go_to_device_entry(
    track: TrackId,
    definition: Option<qtable_engine::model::EventRef>,
    enabled: bool,
    separated: bool,
) -> Vec<Entry> {
    let Some(reference) = definition else {
        return Vec::new();
    };
    let go = command(
        "Go to Device",
        "",
        Message::Inspector(crate::inspector::Message::GoToDevice(track, reference)),
        Id::GoToDevice,
        enabled,
    );
    if separated {
        vec![Entry::Separator, go]
    } else {
        vec![go]
    }
}

/// Paste, for a slot's menu.
fn paste_entry(clipboard: bool, tracks: bool) -> Entry {
    let (label, info) = if tracks {
        ("Paste Tracks", Id::PasteTrack)
    } else {
        ("Paste", Id::PasteClip)
    };
    edit(label, "⌘V", EditMessage::PasteClip, info, clipboard)
}

/// Toggle Stop Button, for a slot's menu.
fn stop_entry(enabled: bool) -> Entry {
    edit(
        "Toggle Stop Button",
        "⌘E",
        EditMessage::ToggleSelectedStop,
        Id::ToggleSlotStop,
        enabled,
    )
}

/// Cut, Copy, Paste, Duplicate and Delete, for the menu of a slot that holds a clip.
fn clip_edits(paste: Entry) -> Vec<Entry> {
    use EditMessage as Send;
    vec![
        edit("Cut", "⌘X", Send::CutSelectedClip, Id::CutClip, true),
        edit("Copy", "⌘C", Send::CopySelectedClip, Id::CopyClip, true),
        paste,
        edit(
            "Duplicate",
            "⌘D",
            Send::DuplicateSelectedClip,
            Id::DuplicateClip,
            true,
        ),
        edit(
            "Delete",
            "Del",
            Send::DeleteSelectedClip,
            Id::DeleteClip,
            true,
        ),
        Entry::Separator,
    ]
}

/// The Clip Activator, for a slot's menu. Live's manual (Clip View, Clip Activator Toggle, read
/// 2026-12-16): a clip "can also be deactivated ... through the clip's context menu".
fn active_entry(label: &'static str) -> Entry {
    edit(
        label,
        "0",
        EditMessage::ToggleSelectedActive,
        Id::ClipActivator,
        true,
    )
}

/// The colours, for a slot's menu.
fn clip_palette(current: Colour) -> Entry {
    Entry::Palette {
        current,
        owner: None,
        info: Id::ClipColour,
    }
}

/// The menu for a filled slot (`clip` is the clip's colour and whether it is active) or an empty one
/// (`None`).
pub(crate) fn slot_entries(
    clip: Option<(Colour, bool)>,
    clipboard: bool,
    tracks: bool,
) -> Vec<Entry> {
    let paste = paste_entry(clipboard, tracks);
    let Some((current, active)) = clip else {
        return vec![
            edit(
                "Insert Clip",
                "⇧⌘M",
                EditMessage::CreateSelectedClip,
                Id::CreateClip,
                true,
            ),
            paste,
            stop_entry(true),
        ];
    };
    let mut entries = clip_edits(paste);
    entries.extend([
        edit(
            "Rename",
            "⌘R",
            EditMessage::BeginRenameClip,
            Id::ClipName,
            true,
        ),
        edit(
            "Move Clip…",
            "",
            EditMessage::ToggleMoveClipMode,
            Id::MoveClip,
            true,
        ),
        active_entry(if active {
            "Deactivate Clip"
        } else {
            "Activate Clip"
        }),
        stop_entry(true),
    ]);
    entries.extend([Entry::Separator, clip_palette(current)]);
    entries
}

/// The menu for a group's slot, which acts on its tracks' slots in that scene: what Live 12.1.1 listed on
/// 2026-12-30, less what qtable has nothing for. Rename is left out, since ⌘R there names the group.
fn group_slot_entries(app: &App) -> Vec<Entry> {
    let paste = paste_entry(
        crate::clip_actions::can_paste(app),
        crate::track_clipboard::holds_tracks(app),
    );
    let project = app.project();
    let slots = app.selection.selected_clips(project);
    let clip = |at: &crate::grid::Selection| project.clip(at.track, at.slot);
    let count = slots.iter().filter_map(clip).count();
    let stop = stop_entry(count < slots.len());
    // The first clip sets the direction, as `0` takes it.
    let Some(first) = slots.iter().find_map(clip) else {
        return vec![paste, stop];
    };
    let mut entries = clip_edits(paste);
    entries.extend([
        active_entry(match (first.active, count) {
            (true, 1) => "Deactivate Clip",
            (true, _) => "Deactivate Clips",
            (false, 1) => "Activate Clip",
            (false, _) => "Activate Clips",
        }),
        stop,
        Entry::Separator,
        clip_palette(first.colour),
    ]);
    entries
}

/// The menu for a column header, built from what its kind can do (`TrackKind::capabilities`):
/// entries differ by omission, so an output's menu is a track's without grouping.
/// `can_group` comes from the engine's consecutive sibling subtree planner; `can_paste` when the clipboard
/// holds copied tracks of the matching family. Main's caps leave out Copy, Paste and Duplicate.
pub(crate) fn header_entries(
    owner: TrackId,
    caps: Capabilities,
    current: Colour,
    can_group: bool,
    can_paste: bool,
) -> Vec<Entry> {
    let (rename_info, palette_info, delete_info) = if caps.foldable {
        (Id::GroupName, Id::GroupColour, Id::DeleteTrack)
    } else if caps.destination {
        (Id::OutputName, Id::OutputColour, Id::DeleteOutput)
    } else {
        (Id::TrackName, Id::TrackColour, Id::DeleteTrack)
    };
    let mut entries = Vec::new();
    if caps.renamable {
        entries.push(edit(
            "Rename",
            "⌘R",
            EditMessage::BeginRenameHeader(owner),
            rename_info,
            true,
        ));
    }
    if caps.copyable {
        entries.extend(clipboard_entries(
            [
                Message::Edit(EditMessage::CopyTracks),
                Message::Edit(EditMessage::PasteTracks),
                Message::Edit(EditMessage::DuplicateTracks),
            ],
            [Id::CopyTrack, Id::PasteTrack, Id::DuplicateTrack],
            can_paste,
        ));
    }
    if caps.removable {
        entries.push(edit(
            "Delete",
            "Del",
            EditMessage::DeleteTrack(owner),
            delete_info,
            true,
        ));
    }
    entries.push(Entry::Separator);
    entries.extend(region_entries(caps.region));
    if caps.groupable {
        entries.push(command(
            "Group Tracks",
            "⌘G",
            Message::Outputs(OutputMessage::CreateGroupAroundSelected),
            Id::GroupTracks,
            can_group,
        ));
    }
    // A group can be ungrouped or wrapped in another group.
    if caps.foldable {
        entries.push(command(
            "Ungroup Tracks",
            "⇧⌘G",
            Message::Outputs(OutputMessage::Ungroup(owner)),
            Id::Ungroup,
            true,
        ));
    }
    if caps.recolourable {
        entries.extend([
            Entry::Separator,
            Entry::Palette {
                current,
                owner: Some(owner),
                info: palette_info,
            },
        ]);
    }
    entries
}

/// What the grid's empty ground offers: all that can be added with nothing chosen to add it to, as Live's menu
/// there does (seen 2027-01-01). A group is made of the tracks selected, so it isn't among them.
pub(crate) fn ground_entries() -> Vec<Entry> {
    let mut entries = region_entries(Region::Tracks);
    entries.extend(region_entries(Region::Outputs));
    entries.extend([Entry::Separator, insert_scene_entry()]);
    entries
}

fn insert_scene_entry() -> Entry {
    edit(
        "Insert Scene",
        "⌘I",
        EditMessage::AddScene,
        Id::AddScene,
        true,
    )
}

/// What a title's menu inserts beside it: Insert Track, or Insert Output.
fn region_entries(region: Region) -> Vec<Entry> {
    match region {
        Region::Outputs => vec![command(
            "Insert Output",
            "⌘⌥T",
            Message::Outputs(OutputMessage::AddOutput),
            Id::AddOutput,
            true,
        )],
        Region::Tracks | Region::Main => vec![edit(
            "Insert Track",
            "⌘T",
            EditMessage::AddTrack,
            Id::AddTrack,
            true,
        )],
    }
}

/// The menu for a scene in Main.
pub(crate) fn scene_entries(scene: SceneId) -> Vec<Entry> {
    vec![
        edit(
            "Delete",
            "⌫",
            EditMessage::DeleteScenes(scene),
            Id::SceneSelect,
            true,
        ),
        edit(
            "Rename",
            "⌘R",
            EditMessage::BeginRenameScene(scene),
            Id::SceneName,
            true,
        ),
        insert_scene_entry(),
    ]
}

fn palette_h() -> f32 {
    2.0 * PALETTE_PAD + swatches::height()
}

fn height(pixels: crate::control::pixels::Pixels, entries: &[Entry]) -> f32 {
    menu::panel_height(pixels, content_height(entries))
}

fn content_height(entries: &[Entry]) -> f32 {
    let height = |entry: &Entry| match entry {
        Entry::Command { .. } | Entry::Choice { .. } | Entry::Heading(_) => {
            menu::content_height(1, 0)
        }
        Entry::Separator => menu::content_height(0, 1),
        Entry::Palette { .. } => palette_h(),
    };
    entries.iter().map(height).sum()
}

/// Whether the keyboard reaches the entry.
fn reachable(entry: &Entry) -> bool {
    matches!(
        entry,
        Entry::Command { enabled: true, .. } | Entry::Choice { .. }
    )
}

/// Scrolls an open menu that is taller than the window just far enough to show the keyboard's row.
pub(crate) fn reveal(app: &App) -> iced::Task<Message> {
    let (Some(crate::overlay::Overlay::Context(open)), Some(row)) =
        (&app.overlay, app.menu_highlight)
    else {
        return iced::Task::none();
    };
    let entries = current_entries(app, open.target.clone());
    let numbered = entries.iter().enumerate();
    let Some((place, _)) = numbered.filter(|(_, entry)| reachable(entry)).nth(row) else {
        return iced::Task::none();
    };
    iced::advanced::widget::operate(crate::control::viewport::reveal_vertical(
        iced::widget::Id::new(SCROLL),
        content_height(&entries[..place]),
        menu::content_height(1, 0),
    ))
}

/// *Show Envelope* for an automatable control, after a rule decided 2026-10-21: it opens the
/// selected clip's lane, so it stays listed but disabled, its tooltip giving the reason, unless
/// that clip sits on the control's track. Tracks without clip slots don't offer it.
fn show_envelope_entry(
    app: &App,
    subject: &crate::info::Subject,
    field: Option<qtable_engine::model::FieldRef>,
) -> Option<Entry> {
    use crate::inspector::lane_view::{Unavailable, envelope_slot};
    let track = crate::parameter_gesture::subject_track(subject)?;
    if !app
        .project()
        .track_capabilities(track)
        .is_some_and(|caps| caps.holds_clips)
    {
        return None;
    }
    let slot = envelope_slot(app, track);
    let (info, message) = match (&slot, field) {
        (Ok(_), Some(field)) => (Id::ShowEnvelope, Message::ShowEnvelope(field)),
        (Err(Unavailable::OtherTrack), _) => (Id::ShowEnvelopeOtherTrack, Message::CloseOverlay),
        // Nothing selected, or the project moved on under the open menu.
        _ => (Id::ShowEnvelopeNoClip, Message::CloseOverlay),
    };
    Some(command(
        "Show Envelope",
        "",
        message,
        info,
        info == Id::ShowEnvelope,
    ))
}

/// The entries for what the open menu acts on.
pub(crate) fn current_entries(app: &App, target: MenuTarget) -> Vec<Entry> {
    match target {
        MenuTarget::Argument { subject, revision } => {
            let field = (revision == app.engine.project_revision())
                .then(|| crate::parameter_gesture::subject_field(app, &subject))
                .flatten();
            // A control over several arguments gives them all back together.
            let played =
                (field.as_ref()).map(|field| crate::parameter_gesture::played_with(app, field));
            let enabled = played
                .iter()
                .flatten()
                .any(|field| crate::parameter_gesture::automation_state(app, field).overridden());
            let mut entries = vec![command(
                "Re-Enable Automation",
                "",
                Message::ReEnableAutomation(played.clone()),
                Id::ReEnableAutomation,
                enabled,
            )];
            // A Surface parameter's argument or variable: the text a message reads it by.
            if let Some(reference) = field
                .as_ref()
                .and_then(|field| crate::surface_reference::of(app.project(), field))
            {
                let reads = reference.reads.is_ok();
                entries.push(command(
                    "Copy Reference",
                    "",
                    if reads {
                        Message::CopyReference(reference.text)
                    } else {
                        Message::CloseOverlay
                    },
                    if reads {
                        Id::CopyReference
                    } else {
                        Id::CopyReferenceUnavailable
                    },
                    reads,
                ));
            }
            // The clip rows: Capture, then Show Envelope last (navigation after the edits).
            // Both are left out on a track that holds no clips.
            let capture = crate::parameter_gesture::subject_track(&subject)
                .and_then(|track| crate::state_capture::control_entry(app, track, field.as_ref()));
            if let Some(capture) = capture {
                entries.push(Entry::Separator);
                entries.push(capture);
            }
            entries.extend(show_envelope_entry(app, &subject, field));
            // A Surface's control: what is done to its event or parameter, after what is done to its value.
            entries.extend(entry_menu::rows_of(app, &subject));
            // Last: a set can hold many modulators, and nothing else in the menu moves for them.
            let played = played.unwrap_or_default();
            entries.extend(crate::device_chain::modulate::block(app, &played));
            entries
        }
        MenuTarget::Chip {
            key,
            place,
            revision,
        } => crate::device_chain::surface_face::colour::chip_rows(app, &key, place, revision),
        MenuTarget::SurfaceEntry(id, key) => entry_menu::rows(app, id, &key),
        MenuTarget::TriggerRow(id, key) => {
            crate::device_chain::triggers_face::menu_rows(app, id, &key)
        }
        MenuTarget::RemapRow(id, argument) => {
            crate::device_chain::remap_face::menu_rows(app, id, argument)
        }
        MenuTarget::LfoRow(id, row) => crate::device_chain::lfo_face::menu_rows(app, id, row),
        MenuTarget::Device(id) => crate::device_chain::menu_entries(app, id),
        MenuTarget::UseDefinition(id) => {
            crate::device_chain::surface_face::shared::choice_entries(app, id)
        }
        MenuTarget::Lane(target) => lane_entries(app, target),
        MenuTarget::Content(target) => content::content_entries(app, &target),
        MenuTarget::Slot => {
            let clip = app.selection.clip.and_then(|sel| {
                let clip = app.project().clip(sel.track, sel.slot)?;
                Some((clip.colour, clip.active))
            });
            slot_entries(
                clip,
                crate::clip_actions::can_paste(app),
                crate::track_clipboard::holds_tracks(app),
            )
        }
        MenuTarget::GroupSlot => group_slot_entries(app),
        MenuTarget::Scene(scene) => scene_entries(scene),
        MenuTarget::Header(owner) => header_actions::name_and_colour(app, owner)
            .zip(app.project().track_capabilities(owner))
            .map(|((_, colour), caps)| {
                header_entries(
                    owner,
                    caps,
                    colour,
                    header_actions::can_group(app),
                    crate::track_clipboard::can_paste_region(app, caps.region),
                )
            })
            .unwrap_or_default(),
        MenuTarget::Receiver(node) => crate::browser::receivers::menu::entries(app, &node),
        MenuTarget::ReceiverApp(id) => crate::browser::receivers::apps::menu_entries(&id),
        MenuTarget::Preset(item) => crate::browser::presets::menu_entries(app, &item),
        MenuTarget::Reference(entry) => crate::browser::reference::menu_entries(app, entry),
        MenuTarget::Script(clip, letter) => crate::script_tab::menu::entries(app, clip, letter),
        MenuTarget::Ground => ground_entries(),
    }
}

/// The rows the keyboard reaches: the enabled commands, top to bottom (`menu_keys.rs`). The
/// colour swatches stay with the mouse.
pub(crate) fn rows(app: &App, open: &OpenMenu) -> crate::menu_keys::Rows {
    let presses = current_entries(app, open.target.clone())
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Command {
                message,
                enabled: true,
                ..
            }
            | Entry::Choice { message, .. } => Some(message),
            _ => None,
        })
        .collect();
    crate::menu_keys::Rows {
        presses,
        current: None,
    }
}

/// The menu layer over the whole window: a click anywhere outside it closes it. The menu opens
/// on the side of the click with room (`menu::Anchor`), and one taller than the window scrolls.
pub(crate) fn view<'a>(app: &App, open: OpenMenu) -> Element<'a, Message> {
    let entries = current_entries(app, open.target);
    let whole = height(app.theme.pixels, &entries);
    let theme = app.theme;
    let highlight = app.menu_highlight;
    menu::layer_in(
        Anchor::point(open.at),
        Message::CloseOverlay,
        move |window| {
            // The keyboard's row counts the enabled commands only, as `rows` does.
            let mut before = 0;
            let views = entries.iter().map(|entry| {
                let reached = reachable(entry);
                let highlighted = reached && highlight == Some(before);
                before += usize::from(reached);
                entry_view(&theme, entry, highlighted)
            });
            let size = Size::new(MENU_W, whole.min(window.height));
            let lines = column(views);
            let lines: Element<'a, Message> = if whole > window.height {
                crate::control::viewport::scrolled(theme.pixels, lines, |shown| {
                    scrollable(shown)
                        .id(iced::widget::Id::new(SCROLL))
                        .height(Length::Fill)
                })
            } else {
                lines.into()
            };
            let panel = menu::panel(lines, size.width, &theme).height(Length::Fixed(size.height));
            (panel.into(), size)
        },
    )
}

fn entry_view<'a>(
    theme: &crate::control::Theme,
    entry: &Entry,
    highlighted: bool,
) -> Element<'a, Message> {
    match entry {
        Entry::Command {
            label,
            shortcut,
            message,
            info,
            subject,
            enabled,
            checked,
            glyph,
        } => menu::item(
            theme,
            Item::new(*label, *info)
                .shortcut(shortcut)
                .check(if *checked {
                    menu::Check::Tick
                } else {
                    menu::Check::None
                })
                .lead(glyph.map_or(menu::Lead::None, menu::Lead::Glyph))
                .highlighted(highlighted)
                .on_press_maybe(enabled.then(|| message.clone())),
            |row, info| match subject {
                Some(subject) => row.info_about(info, subject.clone(), Message::Info),
                None => row.info(info, Message::Info),
            },
        ),
        Entry::Choice {
            label,
            message,
            info,
        } => menu::item(
            theme,
            Item::new(label.clone(), *info)
                .highlighted(highlighted)
                .on_press_maybe(Some(message.clone())),
            |row, info| row.info(info, Message::Info),
        ),
        Entry::Heading(label) => menu::heading(theme, *label),
        Entry::Separator => menu::separator(theme),
        Entry::Palette {
            current,
            owner,
            info,
        } => palette_view(theme, *current, *owner, *info),
    }
}

fn palette_view<'a>(
    theme: &crate::control::Theme,
    current: Colour,
    owner: Option<TrackId>,
    info: Id,
) -> Element<'a, Message> {
    let recolour = move |colour| {
        Message::Edit(match owner {
            Some(owner) => EditMessage::RecolourHeader(owner, colour),
            None => EditMessage::RecolourSelected(colour),
        })
    };
    container(swatches::grid(
        *theme,
        MENU_SWATCH_WIDTH,
        current,
        recolour,
        |swatch| swatch.info(info, Message::Info),
    ))
    .padding(PALETTE_PAD)
    .into()
}

/// Unattended screenshots: `QTABLE_CAPTURE_CLIP=menu` opens the menu on the first clip,
/// `menu-empty` on the first empty slot, `menu-track` on the first track's title and
/// `menu-group` on the first group's header, `menu-output` on the first output's, `menu-main` on Main's, at a fixed window position, with no mouse input.
/// `QTABLE_CAPTURE_MENU_AT=edge` moves that position near the window's bottom right corner.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn capture(app: &mut App) {
    let target = match std::env::var("QTABLE_CAPTURE_CLIP").as_deref() {
        Ok("hit-menu" | "hit-copy") => {
            crate::inspector::event_editor::capture(
                app,
                std::env::var("QTABLE_CAPTURE_CLIP").as_deref() == Ok("hit-menu"),
            );
            return;
        }
        Ok("menu") => capture_slot(app, false),
        Ok("menu-empty") => capture_slot(app, true),
        Ok("menu-track") => app
            .project()
            .tracks
            .first()
            .map(|t| MenuTarget::Header(t.id)),
        Ok("menu-group") => app
            .project()
            .group_tracks()
            .next()
            .map(|g| MenuTarget::Header(g.id)),
        Ok("menu-main") => Some(MenuTarget::Header(app.project().main.id)),
        Ok("menu-argument") => capture_argument(app),
        Ok("menu-output") => app
            .project()
            .outputs
            .first()
            .map(|o| MenuTarget::Header(o.id)),
        _ => return,
    };
    // `QTABLE_CAPTURE_MENU_AT=edge` opens it near the bottom right corner of the 1024×768
    // capture window, to show the placement rule.
    let at = match std::env::var("QTABLE_CAPTURE_MENU_AT").as_deref() {
        Ok("edge") => Point::new(1000.0, 740.0),
        _ => Point::new(260.0, 120.0),
    };
    if let Some(target) = target {
        app.open_overlay(crate::overlay::Overlay::Context(OpenMenu { at, target }));
    }
}

/// The Argument menu of the first Surface parameter's first argument, as a right-click on its
/// control opens it.
#[cfg(any(test, feature = "dev-hooks"))]
fn capture_argument(app: &App) -> Option<MenuTarget> {
    let project = app.project();
    let field = project.tracks.iter().find_map(|track| {
        track.devices.iter().find_map(|device| {
            let surface = device.surface_view(&project.definitions)?;
            let parameter = surface
                .parameters()
                .iter()
                .find(|p| p.key.0 != qtable_engine::model::TARGET_PATH)?;
            Some((
                qtable_engine::model::ParameterRef {
                    track: track.id,
                    device: qtable_engine::model::DeviceRef::Chain(device.id),
                    key: qtable_engine::model::ParameterKey(parameter.key.0.clone()),
                },
                parameter
                    .fields
                    .iter()
                    .find(|f| f.has_control())?
                    .key
                    .clone(),
            ))
        })
    })?;
    Some(MenuTarget::Argument {
        subject: crate::info::Subject::SurfaceField(
            crate::info::EntryRef::Parameter(field.0),
            field.1,
        ),
        revision: app.engine.project_revision(),
    })
}

/// Selects the first empty (or filled) slot and returns the slot menu target.
#[cfg(any(test, feature = "dev-hooks"))]
fn capture_slot(app: &mut App, empty: bool) -> Option<MenuTarget> {
    let selected = app.project().clip_tracks().find_map(|track| {
        let slot = track
            .slots
            .iter()
            .position(|slot| slot.clip.is_none() == empty)?;
        Some(crate::grid::Selection {
            track: track.id,
            slot,
        })
    });
    app.selection.clip = selected;
    selected.map(|_| MenuTarget::Slot)
}

mod content;

#[cfg(test)]
mod tests;

/// Track and lane headers share command order, shortcuts and enablement.
fn clipboard_entries<const N: usize>(
    messages: [Message; N],
    info: [Id; N],
    can_paste: bool,
) -> Vec<Entry> {
    [
        ("Copy", "⌘C", true),
        ("Paste", "⌘V", can_paste),
        ("Duplicate", "⌘D", true),
    ]
    .into_iter()
    .zip(messages)
    .zip(info)
    .map(|(((label, shortcut, enabled), message), info)| {
        command(label, shortcut, message, info, enabled)
    })
    .collect()
}

/// Lane headers share the track menu's commands, renderer and shortcut column.
fn lane_entries(app: &App, target: crate::inspector::event_editor::lanes::Target) -> Vec<Entry> {
    use crate::clip_shortcuts::Shortcut;
    use crate::inspector::event_editor::Action;
    let clipboard = app.clip_view.editor.lane_clipboard.is_some();
    let message = |action| {
        Message::Inspector(crate::inspector::Message::Timeline(Action::LaneCommand(
            target, action,
        )))
    };
    let structural = crate::inspector::event_editor::lanes::structural_selection(app, target);
    let mut entries = if structural {
        clipboard_entries(
            [message(Shortcut::Copy), message(Shortcut::Paste)],
            [Id::CopyLanes, Id::PasteLanes],
            clipboard,
        )
    } else {
        Vec::new()
    };
    if structural {
        entries.push(command(
            "Delete",
            "Del",
            message(Shortcut::Delete),
            Id::DeleteLanes,
            true,
        ));
    }
    // An event row's header: the device that answers for its event.
    if let Some(definition) = crate::inspector::event_editor::lanes::event_definition(app, target) {
        let defined = app.project().event(target.key.track, &definition).is_some();
        entries.extend(go_to_device_entry(
            target.key.track,
            Some(definition),
            defined,
            !entries.is_empty(),
        ));
    }
    // The clicked envelope lane's argument, as the Argument menu offers (design 3.4, section 8).
    if let Some(field) = crate::inspector::event_editor::lanes::envelope_field(app, target) {
        entries.push(Entry::Separator);
        entries.push(command(
            "Re-Enable Automation",
            "",
            Message::ReEnableAutomation(Some(vec![field.clone()])),
            Id::ReEnableAutomation,
            crate::parameter_gesture::automation_state(app, &field).overridden(),
        ));
    }
    // The same item as an event row's, last: the device that defines the automated parameter.
    if let Some(argument) = crate::inspector::event_editor::lanes::envelope_argument(app, target) {
        entries.push(Entry::Separator);
        entries.push(go_to_parameter_entry(app, target.key.track, argument));
    }
    entries
}

/// Go to Device for an automated parameter: the device that defines it, disabled once that
/// definition has gone.
pub(super) fn go_to_parameter_entry(
    app: &App,
    track: TrackId,
    argument: qtable_engine::model::ArgumentRef,
) -> Entry {
    // Defined while the device still answers for the argument's parameter.
    let defined = app
        .project()
        .track(track)
        .and_then(|t| t.host(&app.project().definitions, argument.device))
        .is_some_and(|host| host.parameter(&argument.parameter).is_some());
    command(
        "Go to Device",
        "",
        Message::Inspector(crate::inspector::Message::GoToParameter(track, argument)),
        Id::GoToDevice,
        defined,
    )
}
