//! The selected track's devices.
use crate::{app::App, control_focus::View, messages::Message, style::detail};
use iced::widget::{container, row, scrollable, text};
use iced::{Element, Length};
use qtable_engine::model::Track;

#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) mod capture;
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) use capture::{capture, hold_drag, monitor_phase, particles_phase, reveal_phase};
mod face;
pub(crate) use face::width;
pub(crate) mod delivery_face;
mod entry_menu;
pub(crate) mod foot_line;
mod frame;
mod hover;
pub(crate) mod lfo_face;
pub(crate) mod modulate;
pub(crate) mod monitor_face;
pub(crate) mod particles_face;
pub(crate) mod remap_face;
pub(crate) mod reorder;
pub(crate) mod surface_face;
pub(crate) mod triggers_face;
pub(crate) mod typed_value;
pub(crate) const SCROLL: &str = "device-chain";

/// A device's Device On argument on `track`, which every kind answers in the parameter seam
/// (generators included, decided 2026-12-11): what a clip envelope, a mapping and the device's
/// switch set.
pub(crate) fn device_on_field(
    track: qtable_engine::model::TrackId,
    device: &qtable_engine::model::Device,
) -> qtable_engine::model::FieldRef {
    use qtable_engine::model::{
        DEVICE_ON, DEVICE_ON_FIELD, DeviceRef, FieldKey, FieldRef, ParameterKey, ParameterRef,
    };
    FieldRef {
        parameter: ParameterRef {
            track,
            device: DeviceRef::Chain(device.id),
            key: ParameterKey(DEVICE_ON.into()),
        },
        field: FieldKey(DEVICE_ON_FIELD.into()),
    }
}

/// Whether `device` shows as on: its Device On as playback has it while an envelope or a hand
/// drives it (`parameter_gesture::shown_value`, as any automated control shows its value), else
/// its stored switch. The switch, the face's inactive look and a Monitor's reads follow it.
pub(crate) fn shown_on(app: &App, device: &qtable_engine::model::Device) -> bool {
    app.project()
        .device(device.id)
        .map(|(track, _)| device_on_field(track.id, device))
        .and_then(|field| crate::parameter_gesture::shown_value(app, &field))
        .map_or(device.active, |value| value >= 0.5)
}

/// Whether what the device `id` sends goes out now: it is on, and its track reaches an output.
pub(crate) fn goes_out(app: &App, id: qtable_engine::model::DeviceId) -> bool {
    (app.project().device(id)).is_some_and(|(track, device)| {
        shown_on(app, device) && app.project().reaches_an_output(track.id)
    })
}

/// What an empty chain says, on any kind of track.
pub(crate) const EMPTY_CHAIN: &str = "Drop a device here from the Browser";

pub(crate) fn view<'a>(app: &'a App, track: &'a Track, location: View) -> Element<'a, Message> {
    let chain: Element<'a, Message> = if track.devices.is_empty() {
        row![crate::browser::chain(
            app,
            track,
            container(
                // Every chain takes a Monitor, so every empty chain says the same.
                text(EMPTY_CHAIN)
                    .size(detail::TEXT_SIZE)
                    .color(app.theme.surface_hint),
            )
            .center(Length::Fill)
            .into(),
        ),]
        .spacing(detail::CHAIN_GAP)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    } else {
        let devices = row(track
            .devices
            .iter()
            .map(|device| frame::device(app, device, location)))
        .spacing(detail::CHAIN_GAP)
        .height(Length::Fill);
        let scrolling = crate::control::viewport::scrolled(
            app.theme.pixels,
            row![crate::browser::chain(
                app,
                track,
                host::region(
                    devices,
                    track,
                    &app.project().definitions,
                    &app.device_chain,
                    app.cursor,
                    app.theme
                ),
            )]
            .spacing(detail::CHAIN_GAP)
            .height(Length::Fill),
            |shown| {
                scrollable(shown)
                    .id(iced::widget::Id::new(SCROLL))
                    .direction(scrollable::Direction::Horizontal(detail::scrollbar()))
                    .width(Length::Fill)
                    .height(Length::Fill)
            },
        );
        let dragging = app
            .device_chain
            .drag
            .as_ref()
            .filter(|drag| drag.moved)
            .map(|_| app.cursor)
            .or_else(|| {
                // An entry dragged along a wide face scrolls the chain too.
                app.device_chain
                    .entry_drag
                    .as_ref()
                    .filter(|drag| drag.moved)
                    .map(|_| app.cursor)
            })
            .or_else(|| {
                app.device_drag
                    .as_ref()
                    .filter(|drag| drag.scrolls())
                    .map(|drag| drag.cursor)
            });
        crate::control::drag_scroll::horizontal(
            scrolling,
            iced::widget::Id::new(SCROLL),
            dragging,
            std::time::Duration::ZERO,
            app.device_chain.scroll_offset.clone(),
        )
    };
    container(
        container(chain)
            .padding(detail::CHAIN_INSET)
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_| container::Style {
        background: Some(app.theme.chain_background.into()),
        ..Default::default()
    })
    .into()
}

use crate::clip_actions::GridClipboard;
use crate::clip_shortcuts::Shortcut;
use crate::focus::Focus;
use crate::inspector_panel::Tab;
use iced::{Point, Task};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{ChainGap, Device, DeviceId, DeviceRef, DeviceRole, EntryKey, TrackId};
use std::collections::HashMap;

pub(crate) mod gaps;
mod host;
mod placed;

#[derive(Default)]
pub(crate) struct State {
    pub scroll_offset: crate::control::drag_scroll::Offset,
    track: Option<TrackId>,
    /// The name being edited in place, whose text is `draft`.
    pub renaming: Option<Renaming>,
    pub draft: String,
    pub drag: Option<Drag>,
    /// Each Surface's selected entry (`surface_face`).
    pub entry: HashMap<DeviceId, EntryKey>,
    /// Each Surface's selected variable, the editor's third kind of selection: a Surface
    /// holds either this or an entry selection, never both (`surface_face`).
    pub variable: HashMap<DeviceId, qtable_engine::model::VariableKey>,
    /// The part of its selected entry's message each Surface's editor shows, where one was chosen
    /// (`surface_face::display::part`).
    pub part: HashMap<DeviceId, surface_face::display::Part>,
    pub face: surface_face::collapsed::State,
    /// What was last touched on each Surface's or Triggers' face, which the line at its foot shows
    /// (`foot_line`). View state: it outlasts a change of track, and is never saved.
    pub touched: HashMap<DeviceId, foot_line::Touched>,
    /// What the session remembers of each colour (`surface_face::colour`); it too outlasts a change of
    /// track.
    pub colours: surface_face::colour::Memory,
    /// The entry or variable whose module on a closed face the pointer is on (`hover`).
    pub hovered: Option<(DeviceId, foot_line::Touched)>,
    /// An entry dragged by its name on an expanded Surface's face.
    pub entry_drag: Option<reorder::Drag>,
    /// The braces + Var last wrote in a Target Path, which flash there.
    pub placed: Option<surface_face::Placed>,
    /// What each Delivery on the track last met.
    pub delivery: delivery_face::State,
    pub particles: particles_face::State,
    /// What each Remap on the track last met.
    pub remap: remap_face::State,
    pub lfo: lfo_face::State,
    /// Each Triggers device's selected row, and the Enter after an added row.
    pub triggers: triggers_face::State,
}

/// What an open name field in the chain renames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Renaming {
    Device(DeviceId),
    /// An entry of a Surface, by the name on its face.
    Entry(DeviceId, EntryKey),
}

pub(crate) struct Drag {
    pub device: DeviceId,
    origin: Point,
    pub moved: bool,
    /// The gap under the pointer (`gaps::gap_at`), where a release drops the device.
    pub over: Option<ChainGap>,
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    Select(DeviceId),
    Begin(DeviceId, Point),
    Over(Option<ChainGap>),
    Finish,
    Menu(DeviceId, Point),
    Toggle(DeviceId),
    /// A command of the menu opened on this device's title bar.
    MenuCommand(DeviceId, Shortcut),
    Draft(String),
    CommitRename,
    RenameFocusChecked(Renaming, String, u64, bool),
    /// Open the face of a Surface or a Triggers device, or close it.
    Fold(DeviceId),
    /// The pointer came onto a module of a closed face, or left it (`hover`).
    Hover(DeviceId, foot_line::Touched, bool),
    Surface(surface_face::Action),
    Delivery(delivery_face::Action),
    Monitor(monitor_face::Action),
    Particles(particles_face::Action),
    Triggers(triggers_face::Action),
    Remap(remap_face::Action),
    Lfo(lfo_face::Action),
    /// A row under Modulate with, in a control's menu.
    Modulate(modulate::Action),
    /// The title bar menu's Capture to New Clip, acting on the device selection.
    CaptureToNewClip(DeviceId),
    /// A click on a source in the meter popup or the Monitor: reveal what sent.
    RevealSource(qtable_engine::source::Source),
}

/// A device's width in the chain, in logical px: what the status bar's thumbnail scales.
pub(crate) fn device_width(
    device: &qtable_engine::model::Device,
    definitions: &qtable_engine::model::Definitions,
) -> f32 {
    face::width(device, definitions)
}

/// The columns of cells a Surface's or Particles device's face lays out (none for any other kind or
/// an empty face).
pub(crate) fn device_columns(
    device: &qtable_engine::model::Device,
    definitions: &qtable_engine::model::Definitions,
) -> usize {
    if device.particles().is_some() {
        return particles_face::column_count();
    }
    device
        .surface_view(definitions)
        .map_or(0, surface_face::column_count)
}

/// Whether the chain takes the keys: Device View shows, alone or as the view last clicked.
pub(crate) fn shown(app: &App) -> bool {
    crate::detail_switch::has_focus(app, crate::detail_switch::View::Devices)
}

/// The track whose chain Device View holds: while the selection is on the device side, or while
/// Device View is open beside Clip View.
pub(crate) fn shown_track(app: &App) -> Option<TrackId> {
    use crate::detail_switch::{View, open, view_of};
    let on_side = view_of(app.selection.inspector_tab) == View::Devices;
    if !on_side && !(open(app, View::Devices) && open(app, View::Clip)) {
        return None;
    }
    match crate::detail_switch::device_tab(app) {
        Tab::Main => Some(app.project().main.id),
        Tab::Output => app.selection.anchor,
        Tab::Track => app.selection.track(),
        _ => None,
    }
}

/// The track whose chain the state follows: the one the Detail View shows, else the selected
/// clip's or header's track, else Main when Main's column holds the selection (a selected scene
/// sits in it). The status bar's device thumbnail draws the same chain.
pub(crate) fn chain_track(app: &App) -> Option<TrackId> {
    shown_track(app).or_else(|| app.selection.track()).or_else(|| {
        matches!(app.selection.owner, Some(crate::selection::ColumnOwner::Track(id)) if id == app.project().main.id)
            .then_some(app.project().main.id)
    })
}

pub(crate) fn reconcile(app: &mut App) {
    // Device View alone keeps its one height: a divider drag ends when Clip View goes.
    if !crate::detail_switch::shows(app, crate::detail_switch::View::Clip) {
        app.dividers.lock_detail();
    }
    let track = chain_track(app);
    if app.device_chain.track != track {
        app.selection.devices.clear();
        app.selection.device_anchor = None;
        app.device_chain = State {
            track,
            touched: std::mem::take(&mut app.device_chain.touched),
            colours: std::mem::take(&mut app.device_chain.colours),
            ..Default::default()
        };
    }
    let valid: Vec<_> = track
        .and_then(|id| app.project().track(id))
        .map(|track| track.devices.iter().map(|d| d.id).collect())
        .unwrap_or_default();
    app.selection.devices.retain(|id| valid.contains(id));
    if app
        .selection
        .device_anchor
        .is_some_and(|id| !valid.contains(&id))
    {
        app.selection.device_anchor = None;
    }
    if app
        .device_chain
        .renaming
        .as_ref()
        .is_some_and(|renaming| match renaming {
            Renaming::Device(id) => !valid.contains(id),
            Renaming::Entry(id, key) => {
                !valid.contains(id) || surface_face::entry_name(app, *id, key).is_none()
            }
        })
    {
        app.device_chain.renaming = None;
    }
    surface_face::reconcile(app);
    triggers_face::reconcile(app);
    particles_face::reconcile(app);
    delivery_face::reconcile(app);
    remap_face::reconcile(app);
    lfo_face::reconcile(app);
    if !crate::detail_switch::shows(app, crate::detail_switch::View::Devices) {
        app.device_chain.drag = None;
        app.device_chain.entry_drag = None;
    }
    if app
        .device_chain
        .drag
        .as_ref()
        .is_some_and(|drag| !valid.contains(&drag.device))
    {
        app.device_chain.drag = None;
    }
}

/// A click on a device, `by_title` or on the ground of its face.
fn select(app: &mut App, id: DeviceId, by_title: bool) {
    let Some(track) = shown_track(app).and_then(|id| app.project().track(id)) else {
        return;
    };
    let ids: Vec<_> = track.devices.iter().map(|d| d.id).collect();
    let Some(index) = ids.iter().position(|d| *d == id) else {
        return;
    };
    app.device_chain.track = Some(track.id);
    if app.selection.shift_down {
        let anchor = app
            .selection
            .device_anchor
            .and_then(|id| ids.iter().position(|d| *d == id))
            .unwrap_or(index);
        app.selection.devices = ids[anchor.min(index)..=anchor.max(index)].to_vec();
    } else if app.selection.command_down {
        if app.selection.devices.contains(&id) {
            app.selection.devices.retain(|d| *d != id);
        } else {
            app.selection.devices.push(id);
        }
        app.selection.device_anchor = Some(id);
    } else {
        app.selection.devices = vec![id];
        app.selection.device_anchor = Some(id);
    }
    crate::sidebar::modulation::selected(app, id, by_title);
    crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
    app.control_focus.clear();
}

/// The pointer's left button came up, anywhere in the window (the window subscription's
/// report, which follows the widgets' messages for the same events). It ends any drag still
/// armed: a device's by its title strip, an entry's on a Surface's face.
///
/// The chain and the face drop a moving drag themselves, on the release they see. They miss a
/// release that arrives in the same batch of events as its press, which a trackpad's tap often
/// does: iced hands the whole batch to the widget tree built before the press armed the drag, so
/// that tree knows no drag yet. Without this the armed drag outlived the click, and the pointer's
/// next moves, the button up, dragged the device or entry (tour of v4.4.0, 2026-12-19). A drag
/// ended here moves nothing: a click selects, as the press already did.
/// Drops the drags of the chain, landing nothing.
pub(crate) fn cancel_drags(app: &mut App) {
    app.device_chain.drag = None;
    reorder::cancel(app);
}

/// The pointer's release, wherever it is: no drag outlives it. An entry's name that was double-clicked
/// opens for renaming; else a name field that the press left commits.
pub(crate) fn released(app: &mut App) -> Task<Message> {
    app.device_chain.drag = None;
    match reorder::released(app) {
        Some((id, key)) => surface_face::rename(app, id, key),
        None => check_rename(app),
    }
}

pub(crate) fn drag_cursor(app: &mut App, cursor: Point) {
    if let Some(drag) = &mut app.device_chain.drag {
        drag.moved |= cursor.distance(drag.origin) >= 4.0;
    }
    reorder::cursor(app, cursor);
}

/// A test's press of a device's fold.
#[cfg(test)]
pub(crate) fn press_fold(app: &mut App, id: DeviceId) {
    let message = Message::Device(Action::Fold(id));
    let _ = crate::update::update(app, message);
}

/// Whether a device has an open part. A modulator's settings are in the Mod tab (decided 2027-01-01).
fn opens(device: &Device) -> bool {
    device.kind.capabilities().role != DeviceRole::Modulator
}

/// A device opens or closes: its face starts afresh.
fn fold(app: &mut App, id: DeviceId) -> Task<Message> {
    let held = app.project().device(id);
    let Some((_, device)) = held.filter(|(_, device)| opens(device)) else {
        return Task::none();
    };
    let expanded = !device.expanded;
    let fold = ProjectEdit::SetDeviceExpanded {
        device: id,
        expanded,
    };
    let command = Command::Edit(fold);
    if crate::edit_actions::run_edit_beside_definition(app, command, None).is_some() {
        crate::browser::request_editor_reveal(app, id, expanded);
    }
    surface_face::collapsed::reset_face(app);
    app.control_focus.clear();
    triggers_face::folded(app, id)
}

pub(crate) fn update(app: &mut App, action: Action) -> Task<Message> {
    match action {
        Action::Select(id) => select(app, id, false),
        Action::Fold(id) => return fold(app, id),
        Action::Hover(id, what, on) => hover::moved(app, id, what, on),
        Action::Surface(action) => return surface_face::update(app, action),
        Action::Delivery(action) => delivery_face::update(app, action),
        Action::Monitor(action) => return monitor_face::update(app, action),
        Action::Particles(action) => return particles_face::update(app, action),
        Action::Triggers(action) => return triggers_face::update(app, action),
        Action::Remap(action) => remap_face::update(app, action),
        Action::Lfo(action) => lfo_face::update(app, action),
        Action::Modulate(action) => modulate::update(app, action),
        Action::RevealSource(source) => {
            reveal_source(app, source);
        }
        Action::CaptureToNewClip(id) => crate::state_capture::capture_devices(app, id),
        Action::Begin(id, origin) => {
            if app.device_chain.renaming.is_some() {
                commit_rename(app);
            }
            select(app, id, true);
            surface_face::clear_entry(app, id);
            triggers_face::clear_row(app, id);
            particles_face::clear_part(app, id);
            app.close_overlay();
            app.device_chain.drag = Some(Drag {
                device: id,
                origin,
                moved: false,
                over: None,
            });
        }
        Action::Over(over) => {
            // Capture-only: the held drag keeps its gap whatever the real pointer does.
            #[cfg(any(test, feature = "dev-hooks"))]
            if std::env::var("QTABLE_CAPTURE_CHAIN").as_deref() == Ok("order-drag") {
                return Task::none();
            }
            if let Some(drag) = &mut app.device_chain.drag {
                drag.over = over;
            }
        }
        Action::Finish => {
            if let Some(drag) = app.device_chain.drag.take()
                && drag.moved
                && let Some(gap) = drag.over
            {
                crate::edit_actions::run_edit(
                    app,
                    Command::Edit(ProjectEdit::MoveDevice {
                        device: drag.device,
                        before: gap.device(),
                    }),
                );
            }
        }
        Action::Menu(id, at) => {
            if !app.selection.devices.contains(&id) {
                select(app, id, true);
            }
            crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
            app.open_overlay(crate::overlay::Overlay::Context(
                crate::context_menu::OpenMenu {
                    at,
                    target: crate::context_menu::MenuTarget::Device(id),
                },
            ));
        }
        Action::Toggle(id) => {
            crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
            if let Some((track, device)) = app.project().device(id) {
                // Device On is every device's parameter: the switch sets it as any control sets
                // its argument, so while an envelope drives it the click overrides the envelope
                // (Live's rule), and it flips what the switch shows.
                let field = device_on_field(track.id, device);
                let on = shown_on(app, device);
                crate::edit_actions::run_edit(
                    app,
                    Command::Edit(ProjectEdit::SetParameter {
                        target: field.parameter.clone(),
                        values: vec![(field.field.clone(), if on { 0.0 } else { 1.0 })],
                    }),
                );
                crate::parameter_gesture::submitted(app, &field);
            }
        }
        Action::MenuCommand(id, command) => {
            app.close_overlay();
            return menu_command(app, id, command);
        }
        Action::Draft(value) => app.device_chain.draft = value,
        Action::CommitRename => commit_rename(app),
        Action::RenameFocusChecked(renaming, draft, generation, focused) => {
            if !focused
                && app.project_generation == generation
                && app.device_chain.renaming == Some(renaming)
                && app.device_chain.draft == draft
            {
                // The user moved on: the commit is a step of its own, apart from whatever
                // the click that took the focus does next.
                crate::gesture_steps::isolated(app, commit_rename);
            }
        }
    }
    Task::none()
}

/// A command of a device's menu means the device, whatever is selected in it, where Delete by the key takes
/// that first. Of several selected devices, one of them this, it means them all; a name is this one's.
fn menu_command(app: &mut App, id: DeviceId, command: Shortcut) -> Task<Message> {
    match command {
        Shortcut::Delete => remove(app, app.selection.devices.clone()),
        Shortcut::Rename => return rename(app, id),
        command => return shortcut(app, command),
    }
    Task::none()
}

fn rename(app: &mut App, id: DeviceId) -> Task<Message> {
    let Some((_, device)) = app.project().device(id) else {
        return Task::none();
    };
    let name = device.name.clone();
    begin_rename(app, Renaming::Device(id), name)
}

pub(crate) fn shortcut(app: &mut App, key: Shortcut) -> Task<Message> {
    let devices = app.selection.devices.clone();
    match key {
        Shortcut::Copy if !devices.is_empty() => {
            if let Some(track) = shown_track(app).and_then(|id| app.project().track(id)) {
                let copied: Vec<_> = track
                    .devices
                    .iter()
                    .filter(|d| devices.contains(&d.id))
                    .cloned()
                    .collect();
                let definitions = app.project().definitions.used_by(&copied);
                app.clip_actions.clipboard = Some(GridClipboard::Devices {
                    devices: copied,
                    definitions,
                });
            }
        }
        Shortcut::Paste => paste(app, true),
        Shortcut::Duplicate if !devices.is_empty() => {
            copies(app, ProjectEdit::DuplicateDevices { devices });
        }
        Shortcut::Delete if surface_face::remove_selected(app) => {}
        Shortcut::Delete if triggers_face::remove_selected(app) => {}
        Shortcut::Delete if particles_face::messages::remove_selected(app) => {}
        Shortcut::Delete if !devices.is_empty() => remove(app, devices),
        Shortcut::Rename if !devices.is_empty() => return rename(app, devices[0]),
        _ => {}
    }
    Task::none()
}

/// The arrows move what is selected inside the selected device, when no text is being edited.
pub(crate) fn keyboard(
    app: &mut App,
    key: &iced::keyboard::Key,
    ignored: bool,
) -> Option<Task<Message>> {
    use iced::keyboard::{Key, key::Named};
    if !ignored || app.focus != Focus::Detail || !shown(app) || app.pending_field.is_some() {
        return None;
    }
    // Left, Right and Return are the display's, unless a control of the face was clicked last. Particles' whole
    // display goes by that, up and down too.
    let clicked = app.control_focus.current().and_then(|id| id.of_field());
    if clicked.is_none() {
        use particles_face::messages;
        let moved = match key {
            Key::Named(Named::ArrowLeft) => messages::step(app, -1),
            Key::Named(Named::ArrowRight) => messages::step(app, 1),
            Key::Named(Named::ArrowUp) => messages::move_line(app, -1),
            Key::Named(Named::ArrowDown) => messages::move_line(app, 1),
            Key::Named(Named::Enter) => {
                if let Some(field) = messages::first_field(app) {
                    return Some(crate::field_focus::focus_at_start(field));
                }
                false
            }
            _ => false,
        };
        if moved {
            return Some(Task::none());
        }
    }
    let display = !matches!(
        clicked,
        Some(crate::drafts::DraftKey::Surface(
            _,
            crate::drafts::SurfaceField::Face(..) | crate::drafts::SurfaceField::Variable(_)
        ))
    );
    let moved = match key {
        Key::Named(Named::ArrowLeft) if display => surface_face::display::step(app, -1),
        Key::Named(Named::ArrowRight) if display => surface_face::display::step(app, 1),
        Key::Named(Named::Enter) if display => {
            return surface_face::display::first_field(app).map(crate::field_focus::focus_at_start);
        }
        Key::Named(Named::ArrowUp) => {
            surface_face::move_selection(app, -1) || triggers_face::move_selection(app, -1)
        }
        Key::Named(Named::ArrowDown) => {
            surface_face::move_selection(app, 1) || triggers_face::move_selection(app, 1)
        }
        _ => false,
    };
    moved.then(Task::none)
}

pub(crate) fn check_rename(app: &App) -> Task<Message> {
    let Some(renaming) = app.device_chain.renaming.clone() else {
        return Task::none();
    };
    let draft = app.device_chain.draft.clone();
    let generation = app.project_generation;
    crate::field_focus::check_widget_focus(rename_id(&renaming)).map(move |focused| {
        Message::Device(Action::RenameFocusChecked(
            renaming.clone(),
            draft.clone(),
            generation,
            focused,
        ))
    })
}

/// Opens the name field of `renaming` on `name`, all of it selected.
fn begin_rename(app: &mut App, renaming: Renaming, name: String) -> Task<Message> {
    let id = rename_id(&renaming);
    app.device_chain.draft = name;
    app.device_chain.renaming = Some(renaming);
    app.control_focus.clear();
    iced::widget::operation::focus(id.clone()).chain(iced::widget::operation::select_all(id))
}

pub(crate) fn rename_id(renaming: &Renaming) -> iced::widget::Id {
    iced::widget::Id::from(match renaming {
        Renaming::Device(id) => format!("device-name-{}", id.0),
        Renaming::Entry(id, key) => format!("entry-name-{}-{}", id.0, key.0),
    })
}

pub(crate) fn commit_rename(app: &mut App) {
    let name = app.device_chain.draft.clone();
    let landed = match app.device_chain.renaming.clone() {
        None => return,
        Some(Renaming::Device(device)) => crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::RenameDevice { device, name }),
        ),
        Some(Renaming::Entry(device, key)) => surface_face::rename_entry(app, device, key, name),
    };
    if landed {
        app.device_chain.renaming = None;
    }
}

fn grid_target(app: &App) -> Option<TrackId> {
    use crate::selection::ColumnOwner;
    if app.selection.clip.is_some()
        || app.selection.scene.is_some()
        || app.selection.cell.is_some_and(|c| c.active)
    {
        return None;
    }
    match app.selection.owner? {
        ColumnOwner::Track(id) if id == app.project().main.id => Some(id),
        ColumnOwner::Track(id) if app.selection.tracks == [id] => Some(id),
        ColumnOwner::Group(id) if app.selection.tracks == [id] => Some(id),
        _ => None,
    }
}

pub(crate) fn can_paste_grid(app: &App) -> bool {
    matches!(
        app.clip_actions.clipboard,
        Some(GridClipboard::Devices { .. })
    ) && grid_target(app).is_some()
}

pub(crate) fn paste(app: &mut App, detail: bool) {
    let Some(GridClipboard::Devices {
        devices,
        definitions,
    }) = app.clip_actions.clipboard.clone()
    else {
        return;
    };
    let track = if detail {
        shown_track(app)
    } else if can_paste_grid(app) {
        grid_target(app)
    } else {
        None
    };
    let Some(track) = track else {
        return;
    };
    // After the selection in the chain, as given; with none selected, or onto a header, where
    // each device's role lands.
    let at = if detail {
        app.project().track(track).and_then(|t| {
            t.devices
                .iter()
                .rposition(|d| app.selection.devices.contains(&d.id))
                .map(|index| ChainGap::before(t.devices.get(index + 1).map(|d| d.id)))
        })
    } else {
        None
    };
    copies(
        app,
        ProjectEdit::PasteDevices {
            track,
            definitions,
            devices,
            at,
        },
    );
}

pub(super) fn copies(app: &mut App, edit: ProjectEdit) {
    let track = match &edit {
        ProjectEdit::PasteDevices { track, .. } => Some(*track),
        _ => shown_track(app),
    };
    let Some(track) = track else {
        return;
    };
    let old: Vec<_> = app
        .project()
        .track(track)
        .map(|t| t.devices.iter().map(|d| d.id).collect())
        .unwrap_or_default();
    if crate::edit_actions::run_edit(app, Command::Edit(edit)) {
        app.selection.devices = app
            .project()
            .track(track)
            .unwrap()
            .devices
            .iter()
            .filter(|d| !old.contains(&d.id))
            .map(|d| d.id)
            .collect();
        app.selection.device_anchor = app.selection.devices.first().copied();
        app.device_chain.track = Some(track);
    }
}

fn remove(app: &mut App, devices: Vec<DeviceId>) {
    let name = if devices.len() == 1 {
        app.project()
            .device(devices[0])
            .map(|(_, d)| d.name.clone())
            .unwrap_or_default()
    } else {
        format!("{} devices", devices.len())
    };
    if let Some(report) = crate::edit_actions::run_edit_report(
        app,
        Command::Edit(ProjectEdit::RemoveDevices { devices }),
        None,
    ) {
        app.drafts.clear_inspector();
        crate::edit_actions::notify_removal(app, &report, &name);
        reconcile(app);
        app.validate_overlay();
    }
}

pub(crate) fn menu_entries(app: &App, device: DeviceId) -> Vec<crate::context_menu::Entry> {
    use crate::context_menu::Entry;
    use crate::info::Id;
    let mut entries: Vec<Entry> = [
        ("Rename", "⌘R", Shortcut::Rename, Id::DeviceName),
        ("Copy", "⌘C", Shortcut::Copy, Id::CopyDevice),
        ("Paste", "⌘V", Shortcut::Paste, Id::PasteDevice),
        ("Duplicate", "⌘D", Shortcut::Duplicate, Id::DuplicateDevice),
        ("Delete", "Del", Shortcut::Delete, Id::DeleteDevice),
    ]
    .into_iter()
    .map(|(label, key, action, info)| {
        crate::context_menu::command(
            label,
            key,
            Message::Device(Action::MenuCommand(device, action)),
            info,
            action != Shortcut::Paste
                || matches!(
                    app.clip_actions.clipboard,
                    Some(GridClipboard::Devices { .. })
                ),
        )
    })
    .collect();
    entries.push(Entry::Separator);
    entries.push(crate::state_capture::device_entry(app, device));
    // What the device is made from, after the rest: a Surface's definition commands, then saving
    // it as a preset.
    let definition = surface_face::shared::menu_entries(app, device);
    let kept: Vec<Entry> = (definition.into_iter().flatten())
        .chain(crate::browser::presets::save_entry(app, device))
        .collect();
    if !kept.is_empty() {
        entries.push(Entry::Separator);
        entries.extend(kept);
    }
    entries
}

/// Go to Device: selects the Surface device that defines `reference` and reveals that
/// definition's entry in the Track tab. The reference names its device, so two Surfaces on
/// the track that define events with the same name stay apart.
pub(crate) fn go_to_event(
    app: &mut App,
    track: TrackId,
    reference: qtable_engine::model::EventRef,
) {
    select_event(app, track, reference, true);
}

fn select_event(
    app: &mut App,
    track: TrackId,
    reference: qtable_engine::model::EventRef,
    scroll: bool,
) {
    if app.project().event(track, &reference).is_none() || !reveal(app, reference.device, scroll) {
        return;
    }
    // Only a Surface's face has entries: on another device this selects nothing, and the device
    // is revealed alone.
    surface_face::select_entry(app, reference.device, reference.key);
}

/// Go to Device for a parameter row: the Surface device that defines the parameter an envelope
/// automates, with its entry and the automated field selected in the Track tab. The argument
/// carries its device, so two Surfaces that define the same parameter name stay apart.
pub(crate) fn go_to_argument(
    app: &mut App,
    track: TrackId,
    argument: &qtable_engine::model::ArgumentRef,
) {
    select_argument(app, track, argument, true);
}

fn select_argument(
    app: &mut App,
    track: TrackId,
    argument: &qtable_engine::model::ArgumentRef,
    scroll: bool,
) {
    let DeviceRef::Chain(device) = argument.device;
    if !parameter_defined(app, track, device, argument) || !reveal(app, device, scroll) {
        return;
    }
    // Only a Surface has an entry and an argument tab to select; any other kind is revealed as it is.
    let is_surface = app
        .project()
        .device(device)
        .is_some_and(|(_, d)| d.is_surface());
    if is_surface {
        let key = EntryKey(argument.parameter.0.clone());
        surface_face::select_entry(app, device, key.clone());
        surface_face::select_argument(app, device, &key, &argument.field);
    }
}

/// Whether `device` on `track` still answers for the argument's parameter, whatever its kind.
pub(crate) fn parameter_defined(
    app: &App,
    track: TrackId,
    device: DeviceId,
    argument: &qtable_engine::model::ArgumentRef,
) -> bool {
    app.project()
        .track(track)
        .and_then(|t| {
            t.host(
                &app.project().definitions,
                qtable_engine::model::DeviceRef::Chain(device),
            )
        })
        .is_some_and(|host| host.parameter(&argument.parameter).is_some())
}

/// Reveals what sent a message (design item 3, 2026-12-02): selects its track, then opens the
/// clip in the Clip tab, or the Surface device in the Track tab with the control's entry and
/// argument selected, as Go to Device does. Within the shown chain, scrolls only far enough to
/// reveal the expanded source; opening another chain aligns the device. Never scrolls Session View.
/// A source that has gone, or an Output's own send, does nothing.
/// Returns whether anything was revealed.
pub(crate) fn reveal_source(app: &mut App, source: qtable_engine::source::Source) -> bool {
    use crate::{grid, update::grid_actions};
    use qtable_engine::model::{ArgumentRef, EventRef, ParameterKey};
    use qtable_engine::source::{KeyId, Source};
    let Some(track) = source.track() else {
        return false;
    };
    if !crate::source_name::Namer::for_strip(app.project(), track).exists(source) {
        return false;
    }
    // Keep the offset when the expanded source fits in the shown chain's viewport; otherwise
    // reveal it with the least movement. Explicit Go to Device and other chains still align it.
    let scroll = !app.chrome.detail_open || shown_track(app) != Some(track);
    app.close_overlay();
    match source {
        Source::Clip { clip, .. } | Source::Script { clip, .. } => {
            let Some(slot) = app.project().track(track).and_then(|t| {
                t.slots
                    .iter()
                    .position(|s| s.clip.as_ref().is_some_and(|c| c.id == clip))
            }) else {
                return false;
            };
            grid_actions::update(app, grid::Action::OpenClip(track, slot));
        }
        Source::Parameter {
            device: DeviceRef::Chain(device),
            key,
            ..
        } => {
            let Some(argument) = app
                .project()
                .track(track)
                .and_then(|t| t.host(&app.project().definitions, DeviceRef::Chain(device)))
                .and_then(|host| {
                    host.parameters()
                        .into_iter()
                        .find(|p| KeyId::of(&p.key.0) == key)
                        .and_then(|p| {
                            p.fields.iter().find(|f| f.variable.is_none()).map(|field| {
                                ArgumentRef {
                                    device: DeviceRef::Chain(device),
                                    parameter: ParameterKey(p.key.0.clone()),
                                    field: field.key.clone().into_owned(),
                                }
                            })
                        })
                })
            else {
                return false;
            };
            grid_actions::update(app, grid::Action::SelectTrack(track, false));
            select_argument(app, track, &argument, scroll);
        }
        Source::Control {
            device: DeviceRef::Chain(device),
            key,
            ..
        } => {
            let Some(event) = app
                .project()
                .track(track)
                .and_then(|t| t.host(&app.project().definitions, DeviceRef::Chain(device)))
                .and_then(|host| {
                    host.events()
                        .into_iter()
                        .find(|e| KeyId::of(&e.key.0) == key)
                })
                .map(|e| e.key.clone())
            else {
                return false;
            };
            grid_actions::update(app, grid::Action::SelectTrack(track, false));
            select_event(app, track, EventRef { device, key: event }, scroll);
        }
        // `exists` found the device and its declared output; the stream names no control, so the
        // device itself is what opens.
        Source::Generator { device, .. } => {
            grid_actions::update(app, grid::Action::SelectTrack(track, false));
            return reveal(app, device, scroll);
        }
        Source::Output(_) => return false,
    }
    true
}

fn open_track_tab(app: &mut App) {
    app.close_overlay();
    app.selection.inspector_tab = Tab::Track;
    app.chrome.detail_open = true;
    reconcile(app);
}

/// Opens the Track tab with `device` expanded. `scroll` aligns it to the left; otherwise only
/// scrolls as needed to reveal it, using its expanded width and the current widget viewport.
/// `false` when it cannot be expanded.
fn reveal(app: &mut App, device: DeviceId, scroll: bool) -> bool {
    open_track_tab(app);
    if app
        .project()
        .device(device)
        .is_some_and(|(_, device)| !device.expanded && opens(device))
        && !crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::SetDeviceExpanded {
                device,
                expanded: true,
            }),
        )
    {
        return false;
    }
    if scroll {
        crate::browser::request_reveal(app, device);
    } else {
        crate::browser::request_reveal_if_hidden(app, device);
    }
    true
}

#[cfg(test)]
mod order_tests;
#[cfg(test)]
mod reveal_tests;
#[cfg(test)]
mod scroll_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod autoscroll_tests;
#[cfg(test)]
pub(crate) mod typing_tests;
