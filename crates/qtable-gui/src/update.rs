//! Update loop: maps every Message onto engine commands and app state.
use crate::app::App;
use crate::edit_actions::execute;
use crate::fields::{format_tempo, parse_tempo};
use crate::grid;
use crate::inspector_update::handle_inspector;
use crate::messages::Message;
use crate::typing::Draft;
use iced::Task;
use qtable_engine::engine::Command;

mod edit;
pub(crate) mod grid_actions;
mod grid_keys;
mod mixer;
pub(crate) mod outputs;
mod project_files;
mod remote;
mod scene_actions;

#[cfg(test)]
mod blur_tests;
#[cfg(test)]
mod clip_action_tests;
#[cfg(test)]
mod delay_tests;
#[cfg(test)]
mod detail_follow_tests;
#[cfg(test)]
mod field_enter_tests;
#[cfg(test)]
mod float_display_tests;
#[cfg(test)]
mod follow_toggle_tests;
#[cfg(test)]
mod gesture_tests;
#[cfg(test)]
mod grid_key_tests;
#[cfg(test)]
mod header_action_tests;
#[cfg(test)]
mod insert_scene_anywhere_tests;
#[cfg(test)]
mod insert_scene_tests;
#[cfg(test)]
mod legato_tests;
#[cfg(test)]
mod mixer_tests;
#[cfg(test)]
mod output_tests;
#[cfg(test)]
mod overlay_tests;
#[cfg(test)]
mod parameter_send_tests;
#[cfg(test)]
mod path_validation_tests;
#[cfg(test)]
mod route_tests;
#[cfg(test)]
mod select_on_launch_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod time_field_tests;
#[cfg(test)]
mod typed_slot_tests;

pub(crate) fn update(app: &mut App, message: Message) -> Task<Message> {
    let message = match message {
        Message::Inspector(crate::inspector::Message::FieldEntered) => Message::FieldEntered,
        other => other,
    };
    let entered = matches!(message, Message::FieldEntered);
    let reported = app.status.errors_reported();
    let context = app.engine.command_context(qtable_engine::engine::Receipt {
        received_at: std::time::Instant::now(),
        sequence: None,
    });
    let previous = app.command_context.replace(context);
    let ends_span = crate::gesture_steps::ends_span(app, &message);
    crate::gesture_steps::track_pointer(app, &message);
    let listed = shows_browser(app);
    let task = if matches!(message, Message::PointerPressed) {
        // Only the gesture bookkeeping hears of a press; no widget or draft acts on it.
        Task::none()
    } else {
        update_received(app, message)
    };
    app.command_context = previous;
    crate::script_tab::follow(app);
    crate::device_chain::particles_face::points::follow_selection(app);
    if !entered {
        // Enter's `FieldEntered` follows the field's submit message: it reads how that went.
        app.last_message_rejected = app.status.errors_reported() != reported
            || app
                .pending_field
                .is_some_and(|key| app.drafts.errors.contains_key(&key));
    }
    // After the message's own work: a release's edits belong to the span it ends.
    if ends_span {
        crate::gesture_steps::boundary(app);
    }
    crate::sidebar::remembered::follow(app);
    crate::quit::publish(app);
    // However the Browser came to show, its presets are listed as they are now.
    let task = if !listed && shows_browser(app) {
        Task::batch([task, crate::browser::presets::rescan(app)])
    } else {
        task
    };
    let reads = crate::browser::presets::read_wanted(app);
    let handed = crate::handed::next(app);
    if reads.is_none() && handed.is_none() {
        return task;
    }
    Task::batch([Some(task), reads, handed].into_iter().flatten())
}

fn shows_browser(app: &App) -> bool {
    crate::sidebar::shows(app, crate::sidebar::ColumnView::Browser)
}

fn update_received(app: &mut App, message: Message) -> Task<Message> {
    // Handle shortcuts before blur commits or timeline focus tracking: editing a
    // text field must never turn a clipboard key into a project mutation.
    if let Message::ClipShortcut(shortcut) = message {
        return crate::clip_shortcuts::update(app, shortcut);
    }
    // Selecting on the grid moves the click outline there, so a fader's latched focus
    // must not keep taking Delete.
    if matches!(
        message,
        Message::Grid(
            grid::Action::Select(..)
                | grid::Action::OpenDetail(..)
                | grid::Action::OpenClip(..)
                | grid::Action::SelectTrack(..)
                | grid::Action::SelectScene(..)
                | grid::Action::ClickScene(..)
                | grid::Action::MoveScenes { .. }
                | grid::Action::SelectColumn(..)
                | grid::Action::SelectBlankColumn(..)
        )
    ) {
        app.control_focus.clear();
    }
    let changed = crate::field_focus::changed_field(&message);
    let submitted = crate::field_focus::submitted_field(&message);
    let refocus = matches!(message,
        Message::Edit(crate::messages::EditMessage::FocusField(key))
        if app.pending_field == Some(key));
    let passive = refocus
        || matches!(
            message,
            Message::Browser(crate::browser::Action::Release | crate::browser::Action::Cancel)
                | Message::PointerLeft
                | Message::Device(crate::device_chain::Action::RenameFocusChecked(..))
                | Message::Device(crate::device_chain::Action::Hover(..))
                | Message::Device(crate::device_chain::Action::Surface(
                    crate::device_chain::surface_face::Action::ExactFocusChecked(..)
                        | crate::device_chain::surface_face::Action::PickerAt(..)
                ))
                | Message::Inspector(
                    crate::inspector::Message::Info(_)
                        | crate::inspector::Message::Timeline(
                            crate::inspector::event_editor::Action::Hover(_)
                        )
                        | crate::inspector::Message::CommitNumber
                        | crate::inspector::Message::ControlFocused(_)
                )
                | Message::Remote(crate::remote::Action::Wake | crate::remote::Action::Error(_))
                | Message::Presets(
                    crate::browser::presets::Action::Rescan
                        | crate::browser::presets::Action::Scanned(..)
                        | crate::browser::presets::Action::Read(..)
                        | crate::browser::presets::Action::Shown(_)
                        | crate::browser::presets::Action::Saved(..)
                        | crate::browser::presets::Action::Script(
                            crate::browser::scripts::Action::Read(..)
                                | crate::browser::scripts::Action::Saved(_)
                        )
                )
                | Message::Tick
                | Message::Info(_)
                | Message::Sidebar(
                    crate::sidebar::Action::Scrolled(_)
                        | crate::sidebar::Action::Monitor(crate::sidebar::monitor::Action::Scrolled(_))
                        | crate::sidebar::Action::Modulation(
                            crate::sidebar::modulation::Action::Scrolled(_)
                                | crate::sidebar::modulation::Action::Pressed(_)
                        )
                )
                | Message::ControlFocused(_)
                | Message::ControlLeft(_)
                | Message::NumberTyped(..)
                | Message::Grid(grid::Action::ControlFocused(_))
                | Message::CursorMoved(_)
                | Message::WindowResized(_)
                | Message::WindowOpened(_)
                | Message::ScreenMeasured(_)
                | Message::ScreenScale(_)
                | Message::RouteAnchored(..)
                | Message::ChooserAnchored(..)
                | Message::KeyPressed { .. }
                | Message::MappedKey(_)
                | Message::KeyReleased(_)
                // B's release, which ends a held Draw Mode; typed into a field, it commits nothing.
                | Message::DrawKeyReleased
                | Message::ReleaseKeys
                | Message::Grid(grid::Action::Info(_))
                | Message::ModifiersChanged(_)
                | Message::CheckFieldFocus
                | Message::FieldFocusChecked(..)
                | Message::NameFocusChecked(..)
                | Message::CommitField
                | Message::CommitNumber
                | Message::FieldEntered
                | Message::CancelField
                | Message::TabField(_)
                | Message::SetFocus(_)
                | Message::FocusDetailView(_)
                | Message::Files(
                    crate::messages::FileMessage::ProjectSaved(..)
                        | crate::messages::FileMessage::ProjectLoaded(..)
                        | crate::messages::FileMessage::OpenPicked(..)
                        | crate::messages::FileMessage::Handed(_)
                        | crate::messages::FileMessage::HandedRead(crate::handed::Read {
                            set: Some(_),
                            ..
                        })
                        | crate::messages::FileMessage::SavePicked(..)
                        | crate::messages::FileMessage::DiscardChoice(..)
                )
        );
    let keeps_keys = launch_keeps_keys(app, &message);
    crate::inspector::event_editor::track_focus(app, &message, passive || keeps_keys);
    // A click elsewhere commits the typing as a step of its own, apart from the click.
    let mut commits = Vec::new();
    if !passive
        && !matches!(
            message,
            Message::Device(
                crate::device_chain::Action::Draft(_) | crate::device_chain::Action::CommitRename
            ) | Message::CancelField
        )
    {
        commits.push(Draft::DeviceRename);
    }
    if !passive
        && !matches!(
            message,
            Message::Device(crate::device_chain::Action::Surface(
                crate::device_chain::surface_face::Action::Exact(..)
                    | crate::device_chain::surface_face::Action::CommitExact(..)
                    | crate::device_chain::surface_face::Action::Reset(..)
            ))
        )
    {
        // A click that changes the view may remove the input before the release's
        // focus query runs. Commit its draft before applying that selection.
        commits.push(Draft::SurfaceFace);
    }
    if !passive && !matches!(message, Message::Browser(_) | Message::CloseOverlay) {
        crate::browser::reference::leave_field(app);
    }
    if let Some(key) = app.pending_field {
        if submitted == Some(key) {
            app.pending_field = None;
        } else if changed != Some(key) && (!passive || presses_face(&message, key)) {
            commits.push(Draft::Field);
        }
    }
    let rejected = crate::typing::commit(app, &commits)
        .rejected_message()
        .map(str::to_owned);
    if let Some(key) = changed {
        app.pending_field = Some(key);
        app.drafts.errors.remove(&key);
    }
    let revision = app.project_revision();
    let task = update_inner(app, message);
    // Leaving scenes clears their membership immediately. Reconcile identities only
    // after accepted edits: a cancelled/failed file operation preserves the entire UI.
    if app.selection.scene.is_none() || app.project_revision() != revision {
        app.selection.reconcile_scenes(&app.engine.project().scenes);
    }
    app.validate_overlay();
    crate::meter_popup::sync_focus(app);
    crate::detail_switch::reconcile(app);
    crate::device_chain::reconcile(app);
    let followed = crate::sidebar::follow(app);
    crate::browser::reference::follow_field(app);
    crate::inspector::event_editor::reconcile(app);
    if let Some(key) = submitted {
        if let Some(error) = crate::field_focus::error(app, key) {
            app.drafts.errors.insert(key, error.clone());
            app.status.show_error(error);
            app.pending_field = Some(key);
        } else if crate::field_focus::value(app, key).is_some()
            && (key != crate::drafts::DraftKey::Tempo
                || crate::fields::parse_tempo(&app.tempo_input).is_err())
            && let Some(error) = app.status.message().map(str::to_owned)
        {
            app.drafts.errors.insert(key, error);
            app.pending_field = Some(key);
        }
    }
    if let Some(error) = rejected {
        app.status.show_error(error);
    }
    Task::batch([
        task,
        followed,
        crate::browser::reveal(app),
        crate::device_chain::triggers_face::reveal(app),
    ])
}

/// Whether the message is a click on a launch square while Select on Launch is off: the keys stay where
/// they are. Text being typed is still committed, since its field lets go at a click anywhere outside it.
fn launch_keeps_keys(app: &App, message: &Message) -> bool {
    !app.remote.select_on_launch() && matches!(message, Message::Grid(action) if action.launches())
}

/// Whether the message is a press on another control of the face than `typed`'s, on the same Surface.
/// The press shows that control's argument in the panel, so what is typed there commits before it.
fn presses_face(message: &Message, typed: crate::drafts::DraftKey) -> bool {
    use crate::drafts::{DraftKey, SurfaceField};
    let (Message::ControlFocused(id) | Message::Grid(grid::Action::ControlFocused(id))) = message
    else {
        return false;
    };
    let DraftKey::Surface(device, _) = typed else {
        return false;
    };
    id.field_key().is_some_and(|key| {
        key != typed && matches!(key, DraftKey::Surface(on, SurfaceField::Face(..)) if on == device)
    })
}

fn update_inner(app: &mut App, message: Message) -> Task<Message> {
    match message {
        Message::Sidebar(action) => return crate::sidebar::update(app, action),
        Message::Browser(action) => {
            if matches!(action, crate::browser::Action::Release) {
                // The window-wide left release.
                app.dividers.end();
                let dropped = crate::browser::update(app, action);
                let renaming = crate::device_chain::released(app);
                return Task::batch([
                    dropped,
                    crate::field_focus::check(app),
                    crate::typing::check_name(app),
                    renaming,
                    crate::device_chain::surface_face::check_exact(app),
                ]);
            }
            return crate::browser::update(app, action);
        }
        Message::Device(action) => return crate::device_chain::update(app, action),
        Message::ToggleDetailSection(tab, section) => {
            app.toggle_detail_section(tab, section);
        }
        Message::CommitField => {
            app.device_chain.drag = None;
            app.device_chain.entry_drag = None;
            crate::browser::cancel(app);
            crate::typing::commit(app, &[Draft::Field, Draft::SurfaceFace]);
            app.info.update(crate::info::Hover::Clear);
        }
        Message::FieldEntered => {
            // Enter in a field commits it, then lets go of the keyboard so Space plays (tour,
            // 2026-11-15). A rejected value keeps the keyboard in the field to be put right.
            // Return that added a Triggers row keeps the keyboard, so a list types in line by line.
            if !app.last_message_rejected && !crate::device_chain::triggers_face::keeps_typing(app)
            {
                return crate::shortcuts::release_field();
            }
        }
        Message::CommitNumber => {
            // One step of a number box's drag, nudge or reset. It joins the span it belongs to:
            // `isolated` here would make every drag step an undo step of its own.
            if !crate::device_chain::remap_face::nudged(app) {
                crate::field_focus::commit(app);
            }
            crate::device_chain::surface_face::commit_exact(app);
        }
        Message::CheckFieldFocus => {
            // Any mouse release ends a divider drag.
            app.dividers.end();
            let mappings = crate::map_mode::follow(app);
            return Task::batch([
                mappings,
                crate::grid::scene_follow::follow(
                    &app.scene_follow,
                    app.selection.clip,
                    app.selection.scene,
                    app.selection.cell,
                    &app.project().scenes,
                ),
                crate::field_focus::check(app),
                crate::typing::check_name(app),
                crate::device_chain::check_rename(app),
                crate::device_chain::surface_face::check_exact(app),
            ]);
        }
        Message::NameFocusChecked(generation, focused) => {
            if !focused && app.project_generation == generation {
                crate::typing::commit(app, &[Draft::ClipRename, Draft::HeaderRename]);
            }
        }
        Message::FieldFocusChecked(key, value, generation, focused) => {
            if !focused
                && app.project_generation == generation
                && app.pending_field == Some(key)
                && crate::field_focus::value(app, key).as_ref() == Some(&value)
            {
                crate::typing::commit(app, &[Draft::Field]);
            }
        }
        Message::CursorMoved(position) => {
            app.cursor = position;
            app.dividers.drag_to(position);
            crate::device_chain::drag_cursor(app, position);
            crate::browser::cursor(app, position);
        }
        Message::BeginDrag(divider) => {
            // Only Clip View resizes: Device View alone keeps its one height.
            if divider != crate::dividers::Divider::Detail
                || crate::detail_switch::shows(app, crate::detail_switch::View::Clip)
            {
                app.dividers.begin(divider, app.cursor);
            }
        }
        Message::WindowResized(size) => app.dividers.resize_window(size),
        Message::WindowOpened(size) => {
            crate::handed::window_opened(app);
            return crate::zoom::opened(app, size);
        }
        Message::ScreenMeasured(size) => crate::zoom::screen_measured(app, size),
        Message::ScreenScale(scale) => crate::zoom::on_screen(app, scale),
        Message::CloseOverlay => app.close_overlay(),
        Message::CancelField => {
            let lets_go = crate::device_chain::surface_face::xy::lets_go(app);
            app.close_overlay();
            crate::device_chain::surface_face::reset_face(app);
            app.device_chain.renaming = None;
            app.device_chain.drag = None;
            app.device_chain.entry_drag = None;
            crate::browser::cancel(app);
            crate::clip_actions::cancel_rename(app);
            crate::header_actions::cancel_rename(app);
            crate::field_focus::cancel(app);
            if lets_go {
                return crate::shortcuts::release_field();
            }
        }
        Message::ControlFocused(id) | Message::Grid(grid::Action::ControlFocused(id)) => {
            if let Some(crate::drafts::DraftKey::Surface(
                device,
                crate::drafts::SurfaceField::Face(parameter, index, position),
            )) = id.field_key()
            {
                app.selection.devices = vec![device];
                app.selection.device_anchor = Some(device);
                crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
                crate::device_chain::surface_face::select_face_control(
                    app, device, parameter, index, position,
                );
            }
            crate::device_chain::surface_face::xy::pressed(app, id);
            crate::device_chain::surface_face::colour::pressed(app, id);
            if let Some(crate::drafts::DraftKey::Surface(device, field)) = id.field_key() {
                crate::device_chain::surface_face::message::pressed(app, device, field);
            }
            if let Some(crate::drafts::DraftKey::Particles(device, field)) = id.field_key() {
                crate::device_chain::particles_face::focused(app, device, field);
            }
            if let Some(crate::drafts::DraftKey::Delivery(device, _)) = id.field_key() {
                crate::device_chain::delivery_face::choose(app, device);
            }
            if let Some(crate::drafts::DraftKey::Remap(device, _)) = id.field_key() {
                crate::device_chain::remap_face::choose(app, device);
            }
            // The Mod tab changes a row without selecting its LFO, which would change what the tab shows.
            if let Some(crate::drafts::DraftKey::Lfo(device, _)) = id.field_key()
                && id.view() != crate::control_focus::View::Modulation
            {
                crate::device_chain::lfo_face::choose(app, device);
            }
            app.control_focus.claim(id)
        }
        Message::ControlLeft(id) => {
            if app.control_focus.has(id) {
                app.control_focus.clear();
            }
        }
        Message::NumberTyped(control, text) => {
            return crate::device_chain::typed_value::open(app, control, text);
        }
        Message::TabField(backwards) => {
            if let Some(figure) = crate::device_chain::surface_face::xy::next_figure(app) {
                return figure;
            }
            // Where Return let go of a field, its control is still the selected one.
            let left = app.control_focus.current();
            // A field typed over a slider closes as it commits, and Tab would then start from
            // nowhere: it commits at the window's next focus check, once Tab has left it.
            let over = app
                .pending_field
                .is_some_and(|key| crate::device_chain::typed_value::slides(app, key));
            if !over {
                crate::typing::commit(app, &[Draft::Field]);
            }
            app.control_focus.clear();
            // Now, not by way of an operation on the widgets: a key could come before its answer.
            let names = app.clip_actions.field == crate::clip_actions::CellField::Name;
            if names && app.clip_actions.renaming.is_some() {
                return grid_keys::rename_next(app, backwards);
            }
            if crate::menu_keys::is_open(app) {
                return crate::overlay::round::tab(left, backwards);
            }
            // The field Tab reaches is the selected control, as after a click.
            return crate::inspector::argument_cycle::tab(app, left, backwards)
                .chain(crate::control_focus::with_keyboard().map(Message::ControlFocused));
        }
        Message::FocusDetailView(view) => crate::detail_switch::focus(app, view),
        Message::SwitchDetailView => {
            app.close_overlay();
            crate::detail_switch::switch(app);
        }
        Message::SetFocus(focus) => {
            app.focus = focus;
            if focus == crate::focus::Focus::Browser {
                app.chrome.browser_open = true;
            }
        }
        Message::GridKey(key) => return grid_keys::update(app, key),
        Message::KeyPressed {
            key,
            modifiers,
            repeat,
            ignored,
        } => {
            // An open dropdown kept this key: not even Escape or Tab does more.
            if crate::control::picker::kept_key(&key, ignored) {
                return Task::none();
            }
            // Undo, redo, Save, Save As and Settings run wherever the focus is, even in a field
            // that took the key (`shortcuts.rs`).
            if let Some(shortcut) = crate::shortcuts::chord(&key, modifiers) {
                return if repeat {
                    Task::none()
                } else {
                    crate::shortcuts::update(app, shortcut)
                };
            }
            // What is open over the window holds the keyboard (`menu_keys.rs`).
            if let Some(task) = crate::menu_keys::keyboard(app, &key, modifiers, repeat, ignored) {
                return task;
            }
            // The Triggers new-row field fills from the lines of a paste (`triggers_face.rs`).
            if !repeat
                && let Some(task) =
                    crate::device_chain::triggers_face::paste_key(app, &key, modifiers, ignored)
            {
                return task;
            }
            if ignored && !repeat && modifiers == iced::keyboard::Modifiers::COMMAND {
                let action = match key.as_ref() {
                    iced::keyboard::Key::Character("k" | "K") => {
                        Some(crate::map_mode::Action::ToggleKey)
                    }
                    _ if crate::map_mode::shortcut(&key, modifiers, repeat) => {
                        Some(crate::map_mode::Action::Toggle)
                    }
                    _ => None,
                };
                if let Some(action) = action {
                    return update(app, Message::Map(action));
                }
            }
            // Map Mode owns Delete before any editing handler below can take it.
            if let Some(action) = crate::map_mode::keyboard(app, &key, modifiers, ignored) {
                return update(app, Message::Map(action));
            }
            if ignored && crate::chrome::insert_output_shortcut(&key, modifiers, repeat) {
                return update(
                    app,
                    Message::Outputs(crate::messages::OutputMessage::AddOutput),
                );
            }
            // B toggles Draw Mode; holding it makes the toggle temporary.
            if ignored
                && !repeat
                && app.pending_field.is_none()
                && key_modifiers_none(modifiers)
                && matches!(key.as_ref(), iced::keyboard::Key::Character("b" | "B"))
            {
                app.clip_view
                    .editor
                    .draw
                    .key_down(std::time::Instant::now());
                return Task::none();
            }
            if crate::inspector::event_editor::content::keyboard(
                app, &key, modifiers, repeat, ignored,
            ) {
                return Task::none();
            }
            if app.device_chain.renaming.is_some()
                && matches!(
                    key.as_ref(),
                    iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)
                )
            {
                app.device_chain.renaming = None;
                return Task::none();
            }
            if key_modifiers_none(modifiers)
                && let Some(task) = crate::sidebar::modulation::keyboard(app, &key, repeat, ignored)
            {
                return task;
            }
            if key_modifiers_none(modifiers)
                && let Some(task) = crate::browser::keyboard(app, &key, repeat, ignored)
            {
                return task;
            }
            if key_modifiers_none(modifiers)
                && let Some(task) = crate::device_chain::keyboard(app, &key, ignored)
            {
                return task;
            }
            if let Some(task) = crate::output_band::keyboard(app, &key, modifiers, ignored) {
                return task;
            }
            if let Some(message) = crate::focus::event_message(&key, modifiers, repeat, ignored) {
                return update(app, message);
            }
            // Space comes last: a field, a route list or a focused face takes it first.
            if crate::shortcuts::transport_key(app, &key, modifiers, repeat, ignored) {
                return crate::shortcuts::toggle_transport(app);
            }
        }
        Message::MappedKey(input) => crate::map_mode::keys::input(
            app,
            &input.key,
            &input.modified_key,
            input.modifiers,
            input.pressed,
            input.repeat,
        ),
        Message::KeyReleased(key) => {
            crate::map_mode::keys::release(app, &key);
            if matches!(key.as_ref(), iced::keyboard::Key::Character("b" | "B")) {
                return update(app, Message::DrawKeyReleased);
            }
        }
        Message::PointerLeft => {
            // As a blur does, but committing no field: a drag left armed after the pointer leaves
            // would move a device on a later release, now that every gap takes a drop.
            crate::device_chain::cancel_drags(app);
            crate::browser::cancel(app);
        }
        Message::ReleaseKeys => {
            crate::map_mode::keys::release_all(app);
            // A press and this blur in one batch leave a device drag armed that no widget saw
            // begin, and the cursor leaving doesn't end it either.
            return update(app, Message::CommitField);
        }
        Message::RouteAnchored(owner, generation, bounds) => {
            app.anchor_route_dropdown(owner, generation, bounds)
        }
        Message::ChooserAnchored(track, slot, which, bounds) => {
            crate::inspector::lane_view::anchor_chooser(app, track, slot, which, bounds)
        }
        Message::Inspector(crate::inspector::Message::OpenChooser(track, slot, which)) => {
            crate::detail_switch::focus(app, crate::detail_switch::View::Clip);
            return crate::inspector::lane_view::open_chooser(app, track, slot, which);
        }
        Message::Inspector(crate::inspector::Message::OpenLanePicker(target, bar)) => {
            return crate::inspector::lane_view::picker::open(app, target, bar);
        }
        Message::Inspector(crate::inspector::Message::LanePickerAt(bounds)) => {
            crate::inspector::lane_view::picker::anchor(app, bounds)
        }
        Message::Inspector(crate::inspector::Message::OpenHitPicker(place, bar)) => {
            return crate::inspector::hit_colour::open(app, place, bar);
        }
        Message::Inspector(crate::inspector::Message::HitPickerAt(bounds)) => {
            crate::inspector::hit_colour::anchor(app, bounds)
        }
        Message::Inspector(crate::inspector::Message::HitPicked(asked)) => {
            crate::inspector::hit_colour::pick(app, asked)
        }
        Message::ClipShortcut(shortcut) => return crate::clip_shortcuts::update(app, shortcut),
        Message::Inspector(crate::inspector::Message::Lines(key, text, line)) => {
            return crate::block_lines::update(app, key, text, line);
        }
        Message::Inspector(crate::inspector::Message::Ask(asked)) => {
            return crate::browser::reference::ask(app, asked);
        }
        Message::Inspector(crate::inspector::Message::Script(clip, action)) => {
            crate::detail_switch::focus(app, crate::detail_switch::View::Clip);
            return crate::script_tab::update(app, clip, action);
        }
        Message::Inspector(crate::inspector::Message::ControlFocused(id)) => {
            app.control_focus.claim(id)
        }
        Message::Inspector(message) => {
            // Hover help does not move focus; any other Detail View use does.
            if !matches!(message, crate::inspector::Message::Info(_)) {
                let view = match message {
                    crate::inspector::Message::ToggleSection(tab, _) => {
                        crate::detail_switch::view_of(tab)
                    }
                    _ => crate::detail_switch::View::Clip,
                };
                crate::detail_switch::focus(app, view);
            }
            handle_inspector(app, message);
        }
        Message::Map(action) => {
            let unfocus = matches!(
                action,
                crate::map_mode::Action::Pick(_)
                    | crate::map_mode::Action::Toggle
                    | crate::map_mode::Action::ToggleKey
            );
            let moved = matches!(action, crate::map_mode::Action::MoveSelection { .. });
            crate::map_mode::update(app, action);
            if moved {
                return crate::map_mode::follow(app);
            }
            // The overlay takes the click before the underlying field sees it.
            // Release that field's real widget focus so it cannot keep the learn key.
            if unfocus {
                return iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::unfocus(),
                );
            }
        }
        Message::DismissStatus => app.status.clear(),
        Message::ToggleRegion(region) => {
            app.close_overlay();
            if let crate::chrome::Region::View(view) = region {
                crate::detail_switch::toggle(app, view);
            } else {
                app.chrome.toggle(region);
            }
            crate::browser::cancel(app);
            if region != crate::chrome::Region::Info {
                app.info.update(crate::info::Hover::Clear);
            }
        }
        Message::ShowDetailView(view) => {
            app.close_overlay();
            crate::detail_switch::show(app, view);
            crate::browser::cancel(app);
            app.info.update(crate::info::Hover::Clear);
        }
        Message::ToggleSectionsMenu => {
            if app.overlay == Some(crate::overlay::Overlay::SectionsMenu) {
                app.close_overlay();
            } else {
                app.open_overlay(crate::overlay::Overlay::SectionsMenu);
            }
        }
        Message::Info(hover) | Message::Grid(grid::Action::Info(hover)) => app.info.update(hover),
        // `update` keeps a press to the gesture bookkeeping; nothing reaches here.
        Message::PointerPressed => {}
        Message::Tick => {
            crate::dock_icon::install_once();
            crate::quit::install_once();
            crate::help_key::install_once();
            app.engine.poll_events();
            // A launched scene's tempo moves the transport: the Tempo field follows, unless it
            // is being typed in. A command since the last Tick may have taken the change into
            // the set already, so compare with the tempo the field last followed.
            app.engine.follow_transport();
            let bpm = app.project().tempo.bpm();
            if bpm != app.tempo_shown && app.pending_field != Some(crate::drafts::DraftKey::Tempo) {
                app.tempo_input = crate::fields::format_tempo(bpm);
                app.tempo_shown = bpm;
            }
            app.snapshot = app.engine.snapshot();
            let now = std::time::Instant::now();
            app.meter_flows.update(&app.snapshot.meters, now);
            let (project, revision) = (app.engine.project(), app.engine.project_revision());
            if app.meters_draw_bands() {
                app.meter_bands
                    .update(project, revision, &app.snapshot.meters, now);
            } else {
                // Nobody draws the bands, so they cost nothing and hold nothing.
                app.meter_bands.reset();
            }
            if app.meters_draw_score() {
                app.meter_scores
                    .update(project, revision, &app.snapshot.meters, now);
            } else {
                // Nobody draws Score, so it costs nothing and holds nothing.
                app.meter_scores.reset();
            }
            app.scene_stop_feedback.prune(
                app.engine.project(),
                &app.snapshot,
                std::time::Instant::now(),
            );
            app.status
                .poll(&app.snapshot.status, std::time::Instant::now());
            crate::browser::follow(app);
            crate::script_tab::poll(app);
            crate::device_chain::triggers_face::poll(app);
            crate::device_chain::monitor_face::poll(app);
            crate::device_chain::delivery_face::poll(app);
            crate::device_chain::remap_face::poll(app);
            let monitor = crate::sidebar::monitor::poll(app);
            crate::device_chain::particles_face::points::poll(app);
            crate::capture::on_tick(app);
            app.tick_count = app.tick_count.wrapping_add(1);
            // A learn or a click on a mapped control selects a row; the list follows it here.
            let mappings = crate::map_mode::follow(app);
            return Task::batch([
                mappings,
                monitor,
                #[cfg(any(test, feature = "dev-hooks"))]
                crate::device_chain::monitor_face::inspection::capture(app),
                // Keys drain synchronously inside their adapter; their nested update's
                // Task is not scheduled. Follow on Tick for both keys and MIDI.
                crate::grid::scene_follow::follow(
                    &app.scene_follow,
                    app.selection.clip,
                    app.selection.scene,
                    app.selection.cell,
                    &app.project().scenes,
                ),
                crate::field_focus::check(app),
                crate::device_chain::check_rename(app),
                crate::device_chain::surface_face::check_exact(app),
            ]);
        }
        Message::ToggleDrawMode => {
            // The Draw Mode row of a content menu sends this too; choosing it closes the menu.
            app.close_overlay();
            app.clip_view.editor.draw.toggle()
        }
        Message::DrawKeyReleased => app.clip_view.editor.draw.key_up(std::time::Instant::now()),
        Message::ModifiersChanged(modifiers) => {
            app.clip_view.editor.alt_down = modifiers.alt();
            app.clip_view.editor.shift_down = modifiers.shift();
            app.clip_view.editor.command_down = modifiers.command();
            app.selection.shift_down = modifiers.shift();
            app.selection.command_down = modifiers.command();
        }
        Message::Grid(grid::Action::ScrollScenes { offset }) => {
            app.scene_follow.scrolled(offset as f32);
        }
        Message::Grid(grid::Action::DragScrollScenes { offset }) => {
            app.scene_follow.scrolled(offset as f32);
            return grid::scroll_scenes(offset as f32);
        }
        Message::Grid(grid::Action::DragScrollClips { columns, rows }) => {
            let mut tasks = Vec::new();
            if let Some(offset) = columns {
                app.grid_scroll_x = offset;
                let region = qtable_engine::model::Region::Tracks;
                tasks.push(grid::scroll_columns(region, false, offset));
            }
            if let Some(offset) = rows {
                app.scene_follow.scrolled(offset as f32);
                tasks.push(grid::scroll_scenes(offset as f32));
            }
            return Task::batch(tasks);
        }
        Message::Grid(grid::Action::ScrollColumns {
            region,
            footer,
            offset,
        }) => {
            if !app.header_gestures.accepts_scroll(region, offset) {
                return iced::Task::none();
            }
            let current = match region {
                qtable_engine::model::Region::Tracks => &mut app.grid_scroll_x,
                qtable_engine::model::Region::Outputs => &mut app.output_scroll_x,
                qtable_engine::model::Region::Main => return iced::Task::none(),
            };
            if *current != offset {
                *current = offset;
                // The columns moved under a still pointer: what a held drag is over may have changed.
                crate::browser::follow(app);
                return grid::scroll_columns(region, footer, offset);
            }
        }
        Message::Grid(action) => {
            if app.remote.select_on_launch() || !action.launches() {
                app.focus = crate::focus::Focus::Grid;
            }
            // Like Live, clicking elsewhere ends the in-grid rename by keeping the typed name.
            crate::clip_actions::commit_draft(app);
            crate::header_actions::commit_draft(app);
            grid_actions::update(app, action)
        }
        Message::ReEnableAutomation(fields) => {
            app.close_overlay();
            execute(app, Command::ReEnableAutomation { fields });
        }
        Message::CopyReference(text) => {
            app.close_overlay();
            return iced::clipboard::write(text);
        }
        Message::ShowEnvelope(field) => crate::inspector::lane_view::show_envelope(app, &field),
        Message::CaptureToClip(field) => crate::state_capture::capture_control(app, &field),
        Message::AutomationMenu(subject) => {
            app.open_overlay(crate::overlay::Overlay::Context(
                crate::context_menu::OpenMenu {
                    at: app.cursor,
                    target: crate::context_menu::MenuTarget::Argument {
                        subject,
                        revision: app.engine.project_revision(),
                    },
                },
            ));
        }
        Message::Remote(action) => remote::update(app, action),
        Message::Settings(action) => return crate::settings_pane::update(app, action),
        Message::Receivers(action) => return crate::browser::receivers::update(app, action),
        Message::Presets(action) => return crate::browser::presets::update(app, action),
        Message::Play => execute(app, Command::Play),
        Message::Stop => execute(app, Command::Stop),
        Message::GlobalQuantisation(value) => execute(app, Command::SetGlobalQuantisation(value)),
        Message::SignatureChanged(key, value) => {
            app.drafts.values.insert(key, value);
        }
        Message::SignatureSubmitted(key) => crate::transport::commit_signature(app, key),
        Message::TempoChanged(value) => {
            // The draft marks an explicit edit, so typing the shown text still applies it.
            app.drafts
                .values
                .insert(crate::drafts::DraftKey::Tempo, value.clone());
            app.tempo_input = value;
        }
        Message::TempoSubmitted => match parse_tempo(&app.tempo_input) {
            // An untouched two-decimal display must not round the precise model tempo.
            Ok(_)
                if !app
                    .drafts
                    .values
                    .contains_key(&crate::drafts::DraftKey::Tempo)
                    && crate::transport::TEMPO_FORMAT
                        .is_untouched_display(&app.tempo_input, app.project().tempo.bpm()) =>
            {
                app.status.clear_transient();
            }
            Ok(bpm) => {
                if let Err(error) = crate::edit_actions::submit(app, Command::SetTempo(bpm)) {
                    app.status.show_error(error.to_string());
                } else {
                    app.tempo_input = format_tempo(bpm);
                    app.drafts.forget(crate::drafts::DraftKey::Tempo);
                    app.status.clear_transient();
                    app.snapshot = app.engine.snapshot();
                }
            }
            Err(error) => app.status.show_error(error),
        },
        Message::Edit(message) => {
            app.focus = if message.on_grid() {
                crate::focus::Focus::Grid
            } else {
                crate::focus::Focus::Detail
            };
            app.close_overlay();
            return edit::update(app, message);
        }
        Message::Files(message) => return project_files::update(app, message),
        Message::Outputs(message) => {
            if message.on_grid() {
                app.focus = crate::focus::Focus::Grid;
            } else {
                crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
            }
            // Like a click in the grid, a click in the output columns keeps a typed name.
            crate::header_actions::commit_draft(app);
            return outputs::update(app, message);
        }
        Message::Mixer(message) => {
            app.close_overlay();
            crate::header_actions::commit_draft(app);
            mixer::update(app, message);
        }
    }
    Task::none()
}

fn key_modifiers_none(modifiers: iced::keyboard::Modifiers) -> bool {
    modifiers == iced::keyboard::Modifiers::NONE
}
