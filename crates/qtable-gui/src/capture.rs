//! Capture hooks for unattended screenshots (`tools/gui-capture.sh`) and the tests that share
//! their fixtures. Everything here exists only with the `dev-hooks` feature (and in test builds);
//! a release build has none of it and reads none of these variables.
//!
//! One entry point sets the app up at boot ([`apply`]), one runs every tick ([`on_tick`]), and
//! [`window_size`] and [`fixture_project`] choose the window and the starting set. The setup for
//! each area sits beside the code whose private items it needs (`<area>::capture`); this module
//! calls them in order. Code that must consult a hook while drawing or building state asks a named
//! predicate below, which is `false` or `None` without the feature.
#![cfg_attr(not(any(test, feature = "dev-hooks")), allow(dead_code))]

#[cfg(any(test, feature = "dev-hooks"))]
#[cfg(any(test, feature = "dev-hooks"))]
use crate::*;

/// The value of a capture variable, if set and valid text.
#[cfg(any(test, feature = "dev-hooks"))]
fn var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Whether a capture variable is set at all.
#[cfg(any(test, feature = "dev-hooks"))]
fn is_set(name: &str) -> bool {
    std::env::var_os(name).is_some()
}

// Named predicates for hooks that sit in drawing or state code.

/// `QTABLE_CAPTURE_ALL_OUTPUTS`: show every output column, not just the capped number.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn all_outputs() -> bool {
    is_set("QTABLE_CAPTURE_ALL_OUTPUTS")
}

/// `QTABLE_CAPTURE_BRACE=drag`: draw the loop brace's body dragged a beat right.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn brace_drag() -> bool {
    var("QTABLE_CAPTURE_BRACE").as_deref() == Some("drag")
}

/// `QTABLE_CAPTURE_LANE_TRAITS=drag`: draw the lane list mid-drag.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn lane_drag() -> bool {
    var("QTABLE_CAPTURE_LANE_TRAITS").as_deref() == Some("drag")
}

/// `QTABLE_CAPTURE_HOVER=segment`: place the pointer on an envelope segment's band.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn hover_segment() -> bool {
    var("QTABLE_CAPTURE_HOVER").as_deref() == Some("segment")
}

/// `QTABLE_CAPTURE_SESSION`: the Session header scenario to replay.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn session() -> Option<String> {
    var("QTABLE_CAPTURE_SESSION")
}

#[cfg(not(any(test, feature = "dev-hooks")))]
pub(crate) fn all_outputs() -> bool {
    false
}

#[cfg(not(any(test, feature = "dev-hooks")))]
pub(crate) fn brace_drag() -> bool {
    false
}

#[cfg(not(any(test, feature = "dev-hooks")))]
pub(crate) fn lane_drag() -> bool {
    false
}

#[cfg(not(any(test, feature = "dev-hooks")))]
pub(crate) fn hover_segment() -> bool {
    false
}

#[cfg(not(any(test, feature = "dev-hooks")))]
pub(crate) fn session() -> Option<String> {
    None
}

/// The window size: `QTABLE_CAPTURE_WINDOW=<width>x<height>` in points, else the layout the
/// capture asks for, else `None` for the ordinary default.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn window_size() -> Option<iced::Size> {
    if let Some(text) = var("QTABLE_CAPTURE_WINDOW")
        && let Some((width, height)) = text.split_once('x')
        && let (Ok(width), Ok(height)) = (width.trim().parse(), height.trim().parse())
    {
        return Some(iced::Size::new(width, height));
    }
    // The hit-argument and lane captures match the maintainer's window (about 900 pt tall) so rows wrap.
    (is_set("QTABLE_CAPTURE_HIT_ARGUMENTS")
        || is_set("QTABLE_CAPTURE_LANES")
        || is_set("QTABLE_CAPTURE_MARKERS"))
    .then(|| iced::Size::new(1100.0, 900.0))
}

#[cfg(not(any(test, feature = "dev-hooks")))]
pub(crate) fn window_size() -> Option<iced::Size> {
    None
}

/// The starting set a capture wants when no project path was given.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn fixture_project() -> Option<qtable_engine::model::Project> {
    if var("QTABLE_CAPTURE_CLIP").as_deref() == Some("route-dropdown") {
        Some(output_band::capture_project())
    } else if let Some(project) = browser::receivers::capture::project() {
        Some(project)
    } else if mixer_band::capture_wants_states_fixture() {
        Some(mixer_band::states_fixture())
    } else if track_clipboard::capture_wants_fixture() {
        Some(track_clipboard::capture_project())
    } else {
        None
    }
}

#[cfg(not(any(test, feature = "dev-hooks")))]
pub(crate) fn fixture_project() -> Option<qtable_engine::model::Project> {
    None
}

/// Every tick: hold the illustrative state some captures keep through native window activation.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn on_tick(app: &mut crate::app::App) {
    throughput::capture(app);
    mixer_band::capture(app);
    crate::meter_popup::capture::hold(app);
    device_chain::hold_drag(app);
    device_chain::monitor_phase(app);
    device_chain::particles_phase(app);
    device_chain::reveal_phase(app);
    browser::hold_capture(app);
    inspector::event_editor::content::hold_marker_capture(app);
}

#[cfg(not(any(test, feature = "dev-hooks")))]
pub(crate) fn on_tick(_app: &mut crate::app::App) {}

/// The one boot entry: set the freshly built app up as the capture environment asks, and return
/// the startup task (focus and scroll operations) that goes with it.
#[cfg(not(any(test, feature = "dev-hooks")))]
pub(crate) fn apply(
    app: crate::app::App,
) -> (crate::app::App, iced::Task<crate::messages::Message>) {
    (app, iced::Task::none())
}

#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn apply(
    mut app: crate::app::App,
) -> (crate::app::App, iced::Task<crate::messages::Message>) {
    let mut capture_task = iced::Task::none();
    // `QTABLE_CAPTURE_THEME=sentinel` draws every token in a loud colour of its own, so a colour
    // chosen outside the theme stands out.
    if var("QTABLE_CAPTURE_THEME").as_deref() == Some("sentinel") {
        app.theme = crate::control::Theme::sentinel(0);
        crate::zoom::fit(&mut app);
    }
    // `QTABLE_CAPTURE_SETTINGS=display` opens the Display tab; any other value, the MIDI tab.
    if let Some(tab) = std::env::var_os("QTABLE_CAPTURE_SETTINGS") {
        if tab == "midi-ports" {
            app.remote.hold_midi_ports();
        }
        let tab = if tab == "display" {
            settings_pane::Tab::Display
        } else {
            settings_pane::Tab::Midi
        };
        app.open_overlay(overlay::Overlay::Settings(tab));
    }
    // `QTABLE_CAPTURE_RECEIVERS=empty|open|server|drag|imported` drives the Browser's Receivers
    // against a stub receiver started in this process (see `browser::receivers::capture`).
    browser::receivers::capture::apply(&mut app);
    // `QTABLE_CAPTURE_PRESETS=folded|open|unreadable|menu|drag|loaded|save-menu|saved|shipped-Song` shows the Browser's presets
    // over a library made for the capture (see `browser::presets::capture`).
    browser::presets::capture::apply(&mut app);
    // `QTABLE_CAPTURE_METER_BANDS=<scene>` draws Address bands on every meter (not saved).
    if meter_bands::capture::scene().is_some() {
        app.remote
            .hold_meter(crate::meter_setting::MeterChoice::AddressBands);
        settings_pane::apply_meter(&app);
    }
    // `QTABLE_CAPTURE_METER_SCORE=<scene>` draws Score on every meter (not saved).
    if crate::meter_score::capture::scene().is_some() {
        app.remote
            .hold_meter(crate::meter_setting::MeterChoice::RasterScope);
        settings_pane::apply_meter(&app);
    }
    // `QTABLE_CAPTURE_METER_KIND=bands|score` draws that kind on every meter over what the strips
    // really send, with no simulated traffic held (not saved).
    match std::env::var("QTABLE_CAPTURE_METER_KIND").as_deref() {
        Ok("bands") => app
            .remote
            .hold_meter(crate::meter_setting::MeterChoice::AddressBands),
        Ok("score") => app
            .remote
            .hold_meter(crate::meter_setting::MeterChoice::RasterScope),
        _ => {}
    }
    if std::env::var_os("QTABLE_CAPTURE_METER_KIND").is_some() {
        settings_pane::apply_meter(&app);
    }
    // `QTABLE_CAPTURE_OTHER_ENVELOPES=off` hides the Envelopes tab's other envelopes, as the
    // Control chooser's *Show other envelopes* does, without saving the choice.
    if std::env::var("QTABLE_CAPTURE_OTHER_ENVELOPES").as_deref() == Ok("off") {
        app.remote.hold_other_envelopes(false);
    }
    // `QTABLE_CAPTURE_METER_POPUP=<scene>` opens the meter popup on the first track (not saved).
    crate::meter_popup::capture::apply(&mut app);
    if std::env::var_os("QTABLE_CAPTURE_HIT_ARGUMENTS").is_some() {
        app.dividers.capture_hit_arguments();
    }
    if std::env::var_os("QTABLE_CAPTURE_LANES").is_some()
        || std::env::var_os("QTABLE_CAPTURE_MARKERS").is_some()
    {
        app.dividers.capture_lanes();
    }
    // `QTABLE_CAPTURE_DETAIL_HEIGHT=<points>` drags the Detail View to that height.
    if let Some(height) = std::env::var("QTABLE_CAPTURE_DETAIL_HEIGHT")
        .ok()
        .and_then(|height| height.parse().ok())
    {
        app.dividers.capture_detail_height(height);
    }
    if let Some(width) = std::env::var("QTABLE_CAPTURE_BROWSER_WIDTH")
        .ok()
        .and_then(|width| width.parse().ok())
    {
        app.dividers.capture_browser_width(width);
    }
    // `QTABLE_CAPTURE_SIDEBAR=table|log` opens the left column on its Monitor view;
    // `QTABLE_CAPTURE_SIDEBAR_FILTER=<text>` types that in its filter.
    if let Ok(view) = std::env::var("QTABLE_CAPTURE_SIDEBAR") {
        crate::sidebar::monitor::capture(&mut app, view == "log");
    }
    if app.chrome.start_with_sections_menu {
        app.open_overlay(overlay::Overlay::SectionsMenu);
    }
    // The unattended capture script can reveal a clip without desktop input.
    if std::env::var_os("QTABLE_CAPTURE_CLIP").is_some() {
        let selected = app.project().tracks.iter().find_map(|track| {
            track
                .slots
                .iter()
                .position(|slot| slot.clip.is_some())
                .map(|slot| grid::Selection {
                    track: track.id,
                    slot,
                })
        });
        if let Some(selected) = selected {
            let _ = update(
                &mut app,
                Message::Grid(grid::Action::Select(selected.track, selected.slot)),
            );
        }
        inspector::event_editor::reconcile(&mut app);
        if let Some(selected) = selected
            && let Some(clip) =
                inspector::clip_panel_update::clip(app.project(), selected.track, selected.slot)
            && !clip.events.is_empty()
        {
            let key = inspector::event_editor::ClipKey {
                track: selected.track,
                slot: selected.slot,
                id: clip.id,
                epoch: app.clip_view.editor.epoch,
            };
            let clip = clip.clone();
            // The second hit sits on the absolute lane of the paths fixture; `message` picks the
            // first hit of the clip's second message lane (the messages fixture, mockup 1).
            let second_message = clip
                .lanes
                .iter()
                .filter_map(|l| l.message())
                .nth(1)
                .map(|m| qtable_engine::model::HitRef::Message(m.key.clone()));
            let hit = match std::env::var("QTABLE_CAPTURE_CLIP").as_deref() {
                Ok("absolute-lane") => 1,
                Ok("message") => clip
                    .events
                    .iter()
                    .position(|e| Some(&e.definition) == second_message.as_ref())
                    .unwrap_or(0),
                _ => 0,
            };
            if std::env::var("QTABLE_CAPTURE_CLIP").as_deref() == Ok("message") {
                app.dividers.capture_lanes();
            }
            app.clip_view.editor.select_hit(&clip, key, Some(hit));
            // Capture-only: show the Info View on that hit's lane.
            let info = std::env::var("QTABLE_CAPTURE_INFO");
            let lane = &clip.events[hit].definition;
            let shown = match (info.as_deref(), lane) {
                (Ok("message"), qtable_engine::model::HitRef::Message(_)) => {
                    Some(info::Id::MessageLane)
                }
                (Ok("lane"), qtable_engine::model::HitRef::Event(reference)) => {
                    // A lane whose device holds the message (a Triggers row) reads as such.
                    let held = app
                        .project()
                        .track(selected.track)
                        .and_then(|t| t.event(&app.project().definitions, reference))
                        .is_some_and(|(_, e)| {
                            !matches!(e.values, qtable_engine::model::HitValues::OnHit(_))
                        });
                    Some(if held {
                        info::Id::HeldEventLane
                    } else {
                        info::Id::EventLane
                    })
                }
                _ => None,
            };
            if let Some(id) = shown {
                let subject = info::Subject::Line(inspector::message_line::Source {
                    track: selected.track,
                    slot: selected.slot,
                    lane: inspector::event_editor::lanes::Identity::of_hit(lane),
                    items: vec![hit],
                });
                app.info.show(id, subject);
            }
        }
        if std::env::var("QTABLE_CAPTURE_CLIP").as_deref() == Ok("launch") {
            app.detail_layout
                .toggle(inspector_panel::Tab::Clip, detail_layout::CLIP);
        }
        context_menu::capture(&mut app);
        capture_task = output_band::capture(&mut app);
    }
    // Capture-only: give a track, a group, an output and Main a path; "error" also
    // leaves a rejected draft on the first track.
    if let Ok(mode) = std::env::var("QTABLE_CAPTURE_PATHS") {
        if app.project().outputs.is_empty() {
            let _ = update(
                &mut app,
                Message::Outputs(crate::messages::OutputMessage::AddOutput),
            );
        }
        let ids = [
            (app.project().clip_tracks().next().map(|t| t.id), "/kick"),
            (app.project().group_tracks().next().map(|t| t.id), "/rhythm"),
            (app.project().outputs.first().map(|o| o.id), "/show"),
            (Some(app.project().main.id), "/main"),
        ];
        for (id, path) in ids {
            if let Some(id) = id {
                let _ = update(
                    &mut app,
                    Message::Edit(crate::messages::EditMessage::PathSubmitted(id, path.into())),
                );
            }
        }
        let first = app.project().clip_tracks().next().map(|t| t.id);
        if mode == "error"
            && let Some(id) = first
        {
            use crate::messages::EditMessage;
            for message in [
                EditMessage::PathChanged(id, "/bad/".into()),
                EditMessage::PathSubmitted(id, "/bad/".into()),
            ] {
                let _ = update(&mut app, Message::Edit(message));
            }
        }
    }
    // Select the first scene as a click on its name does, so its cell takes the selection fill.
    if std::env::var_os("QTABLE_CAPTURE_SCENE").is_some()
        && let Some(scene) = app.project().scenes.first().map(|scene| scene.id)
    {
        let _ = update(&mut app, Message::Grid(grid::Action::SelectScene(scene)));
    }
    // The lanes capture plays the clip it selected even when QTABLE_CAPTURE_TRACK then
    // selects the track, so the device chain shows automation marks.
    let lanes_clip = app.selection.clip;
    if std::env::var_os("QTABLE_CAPTURE_TRACK").is_some() {
        app.selection.clip = None;
        app.selection.scene = None;
        let first = if std::env::var("QTABLE_CAPTURE_TRACK").as_deref() == Ok("group") {
            app.project().group_tracks().next().map(|t| t.id)
        } else {
            app.project().clip_tracks().next().map(|t| t.id)
        };
        if let Some(track) = first {
            let action = if std::env::var("QTABLE_CAPTURE_TRACK").as_deref() == Ok("group") {
                grid::Action::SelectGroup(track, false)
            } else {
                grid::Action::SelectTrack(track, false)
            };
            let _ = update(&mut app, Message::Grid(action));
            // Capture the group's own Detail View, rather than its first member.
            // SelectGroup keeps the explicit header selected for the Session grid.
            app.selection.anchor = Some(track);
        }
        app.selection.inspector_tab = inspector_panel::Tab::Track;
        if std::env::var("QTABLE_CAPTURE_TRACK").as_deref() == Ok("single-group")
            || std::env::var("QTABLE_CAPTURE_TRACK").as_deref() == Ok("single-member")
        {
            let _ = update(
                &mut app,
                Message::Outputs(crate::messages::OutputMessage::CreateGroupAroundSelected),
            );
            if std::env::var("QTABLE_CAPTURE_TRACK").as_deref() == Ok("single-member")
                && let Some(member) = first
            {
                let _ = update(
                    &mut app,
                    Message::Grid(grid::Action::SelectTrack(member, false)),
                );
            }
        }
    }
    if std::env::var_os("QTABLE_CAPTURE_OUTPUT").is_some() {
        app.selection.clip = None;
        app.selection.scene = None;
        let first = app.project().outputs.first().map(|o| o.id);
        app.selection.tracks = first.into_iter().collect();
        app.selection.anchor = first;
        app.selection.inspector_tab = inspector_panel::Tab::Output;
    }
    track_clipboard::capture(&mut app);
    if std::env::var_os("QTABLE_CAPTURE_MAIN").is_some() {
        let main = app.project().main.id;
        let _ = update(
            &mut app,
            Message::Grid(grid::Action::SelectColumn(
                selection::ColumnOwner::Track(main),
                None,
            )),
        );
    }
    // The status bar's view switch, after the selection hooks above have chosen what is selected.
    if let Ok(scenario) = std::env::var("QTABLE_CAPTURE_DETAIL_VIEW") {
        detail_switch::capture(&mut app, &scenario);
    }
    // Exercise the ordinary cell-selection messages without desktop input.
    if let Ok(kind) = std::env::var("QTABLE_CAPTURE_COLUMN_CELL") {
        let row = 1;
        let action = match kind.as_str() {
            "track" => app
                .project()
                .clip_tracks()
                .next()
                .map(|t| grid::Action::Select(t.id, row)),
            "group" => app.project().group_tracks().next().map(|t| {
                grid::Action::SelectColumn(selection::ColumnOwner::Group(t.id), Some(row))
            }),
            "output" => app.project().outputs.first().map(|t| {
                grid::Action::SelectColumn(selection::ColumnOwner::Track(t.id), Some(row))
            }),
            "main" | "middle" => app
                .project()
                .scenes
                .get(row)
                .map(|s| grid::Action::SelectScene(s.id)),
            _ => None,
        };
        if let Some(action) = action {
            let _ = update(&mut app, Message::Grid(action));
        }
    }
    if let Ok(scenario) = std::env::var("QTABLE_CAPTURE_CLIPS") {
        multi_clip(&mut app, &scenario);
    }
    if std::env::var_os("QTABLE_CAPTURE_MIXER").is_some() {
        for tab in [
            inspector_panel::Tab::Track,
            inspector_panel::Tab::Output,
            inspector_panel::Tab::Main,
        ] {
            app.detail_layout.toggle(tab, detail_layout::OUTPUT);
        }
    }
    // Capture the real routing reminder without desktop input or a transient timer.
    if std::env::var("QTABLE_CAPTURE_STATUS").as_deref() == Ok("notice") {
        use crate::messages::OutputMessage;
        if app.project().outputs.is_empty() {
            let _ = update(&mut app, Message::Outputs(OutputMessage::AddOutput));
        }
        if let Some(output) = app.project().outputs.first()
            && output.mixer.active
        {
            let id = output.id;
            let _ = update(
                &mut app,
                Message::Outputs(OutputMessage::ToggleOutputEnabled(id)),
            );
        }
    }
    // Capture ⌘Z and ⇧⌘Z through the ordinary key message, with no desktop input: rename
    // the first track, undo it, and for `redo` redo it. The status bar names the step.
    let first_track = app.project().clip_tracks().next().map(|t| t.id);
    if let Ok(kind) = std::env::var("QTABLE_CAPTURE_UNDO")
        && let Some(track) = first_track
    {
        let _ = crate::edit_actions::run_edit(
            &mut app,
            qtable_engine::engine::Command::Edit(qtable_engine::edit::ProjectEdit::RenameTrack {
                track,
                name: "Edited".into(),
            }),
        );
        let key = |modifiers| Message::KeyPressed {
            key: iced::keyboard::Key::Character("z".into()),
            modifiers,
            repeat: false,
            ignored: true,
        };
        let _ = update(&mut app, key(iced::keyboard::Modifiers::COMMAND));
        if kind == "redo" {
            let shifted = iced::keyboard::Modifiers::COMMAND | iced::keyboard::Modifiers::SHIFT;
            let _ = update(&mut app, key(shifted));
        }
    }
    // Typing a message into an empty slot (design of 2026-12-13, mockup 2), on the third slot of
    // the first track: `open` presses `/` there and types, `made` then presses Return, and
    // `refused` types a message with an unclosed quote and presses Return. The ordinary
    // messages, as the key and the field send them; the field's own typing is tested headless.
    if let Ok(kind) = std::env::var("QTABLE_CAPTURE_TYPED_SLOT")
        && let Some(track) = first_track
    {
        let _ = update(&mut app, Message::Grid(grid::Action::Select(track, 2)));
        capture_task = capture_task.chain(update(
            &mut app,
            Message::ClipShortcut(clip_shortcuts::Shortcut::TypeMessage),
        ));
        // `QTABLE_CAPTURE_TYPED_TEXT` types that text instead (an expression, say).
        let typed = std::env::var("QTABLE_CAPTURE_TYPED_TEXT").unwrap_or_else(|_| {
            if kind == "refused" {
                "/trig/gain \"lfo sine 0.2".into()
            } else {
                "/trig/gain lfo sine 0.2 1 4s".into()
            }
        });
        let typed = typed.as_str();
        let _ = update(
            &mut app,
            Message::Edit(crate::messages::EditMessage::RenameDraftChanged(
                typed.into(),
            )),
        );
        if kind != "open" {
            let _ = update(
                &mut app,
                Message::Edit(crate::messages::EditMessage::CommitRenameClip(typed.into())),
            );
        }
    }
    // Capture ⌘, ⌘S and ⇧⌘S through the ordinary key message, with no desktop input.
    // `settings` opens the pane; `settings-typing` first types a tempo, which the key
    // commits; `save-rejected` types a tempo the engine refuses, then presses ⌘S (the
    // status bar shows the error and nothing saves); `save-as` opens the save dialog.
    // There is no plain `save`: ⌘S on a project with a path writes that file.
    if let Ok(kind) = std::env::var("QTABLE_CAPTURE_SHORTCUT") {
        let chord = |character: &str, modifiers| Message::KeyPressed {
            key: iced::keyboard::Key::Character(character.into()),
            modifiers,
            repeat: false,
            ignored: true,
        };
        let command = iced::keyboard::Modifiers::COMMAND;
        let message = match kind.as_str() {
            "settings" | "settings-typing" => chord(",", command),
            "save-rejected" => chord("s", command),
            "save-as" => chord("S", command | iced::keyboard::Modifiers::SHIFT),
            _ => Message::Tick,
        };
        match kind.as_str() {
            "settings-typing" => {
                let _ = update(&mut app, Message::TempoChanged("93".into()));
            }
            "save-rejected" => {
                let _ = update(&mut app, Message::TempoChanged("fast".into()));
            }
            _ => {}
        }
        capture_task = capture_task.chain(update(&mut app, message));
    }
    // Capture-only: show the Info View on the Path of the first track.
    let info_track = app.project().clip_tracks().next().map(|t| t.id);
    if std::env::var("QTABLE_CAPTURE_INFO").as_deref() == Ok("path")
        && let Some(track) = info_track
    {
        app.info.show(info::Id::Path, info::Subject::Path(track));
    }
    if std::env::var_os("QTABLE_CAPTURE_FOCUS_PATH").is_some()
        && let Some(track) = info_track
    {
        capture_task = capture_task.chain(iced::widget::operation::focus(
            drafts::DraftKey::Track(track, drafts::TrackField::Path).input_id(),
        ));
    }
    if std::env::var_os("QTABLE_CAPTURE_PLAY").is_some() {
        let _ = update(&mut app, Message::Play);
    }
    // Capture-only: play and launch the numbered scene (1-based), as a click on its launch
    // button would, so a screenshot shows real playback and the meters it lights.
    if let Some(scene) = std::env::var("QTABLE_CAPTURE_LAUNCH_SCENE")
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .and_then(|n| app.project().scenes.get(n.checked_sub(1)?).map(|s| s.id))
    {
        let _ = update(&mut app, Message::Play);
        let _ = update(&mut app, Message::Grid(grid::Action::LaunchScene(scene)));
        // A launch selects the scene, as a click on its button does; with a clip flag the
        // capture selects that clip again, so the Detail View shows it during playback.
        if std::env::var_os("QTABLE_CAPTURE_CLIP").is_some()
            && let Some(clip) = lanes_clip
        {
            let _ = update(
                &mut app,
                Message::Grid(grid::Action::Select(clip.track, clip.slot)),
            );
        }
    }
    // Capture-only: play the mixed-lanes fixture's clip and change its Level by hand, so
    // the engine reports that argument overridden and its lane shows a grey dot.
    if std::env::var_os("QTABLE_CAPTURE_LANES").is_some()
        && let Some(selected) = lanes_clip
    {
        let _ = update(&mut app, Message::Play);
        let _ = update(
            &mut app,
            Message::Grid(grid::Action::LaunchClip(selected.track, selected.slot)),
        );
        // The launch waits for its quantisation; once Level follows its envelope,
        // change it by hand so that lane shows the overridden (grey) look.
        let device = app
            .project()
            .track(selected.track)
            .and_then(|t| t.devices.first().map(|d| d.id));
        let level = device.map(|device| qtable_engine::model::FieldRef {
            parameter: qtable_engine::model::ParameterRef {
                track: selected.track,
                device: qtable_engine::model::DeviceRef::Chain(device),
                key: qtable_engine::model::ParameterKey("level".into()),
            },
            field: qtable_engine::model::FieldKey("value".into()),
        });
        for _ in 0..60 {
            let Some(level) = &level else {
                break;
            };
            app.snapshot = app.engine.snapshot();
            if app.snapshot.automation.iter().any(|a| {
                a.field == *level && a.state == qtable_engine::scheduler::AutomationState::Following
            }) {
                edit_actions::execute(
                    &mut app,
                    qtable_engine::engine::Command::Edit(
                        qtable_engine::edit::ProjectEdit::SetParameter {
                            target: level.parameter.clone(),
                            values: vec![(level.field.clone(), 0.4)],
                        },
                    ),
                );
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    if let Ok(scenario) = std::env::var("QTABLE_CAPTURE_VIEW") {
        // The track capture cleared the selection; this menu shows it kept.
        if scenario == "menu-enabled" {
            app.selection.clip = lanes_clip;
        }
        inspector::lane_view::capture(&mut app, &scenario);
        capture_task =
            capture_task.chain(inspector::lane_view::capture_chooser(&mut app, &scenario));
    }
    if let Ok(scenario) = std::env::var("QTABLE_CAPTURE_LINE") {
        inspector::message_field::capture(&mut app, &scenario);
    }
    if let Ok(ticks) = std::env::var("QTABLE_CAPTURE_GRID") {
        inspector::event_editor::capture_grid(&mut app, &ticks);
    }
    if std::env::var_os("QTABLE_CAPTURE_OPEN_GROUPS").is_some() {
        inspector::event_editor::capture_open_groups(&mut app);
    }
    if let Ok(window) = std::env::var("QTABLE_CAPTURE_ZOOM") {
        inspector::event_editor::capture_zoom(&mut app, &window);
    }
    if let Ok(scenario) = std::env::var("QTABLE_CAPTURE_POINTS") {
        inspector::event_editor::capture_points(&mut app, &scenario);
    }
    if let Ok(scenario) = std::env::var("QTABLE_CAPTURE_LANE_TRAITS") {
        inspector::event_editor::lanes::capture(&mut app, &scenario);
    }
    if let Ok(scenario) = std::env::var("QTABLE_CAPTURE_DRAW") {
        inspector::event_editor::drawing::capture(&mut app, &scenario);
    }
    if std::env::var_os("QTABLE_CAPTURE_CONTENT").is_some() {
        inspector::event_editor::content::capture(&mut app);
    }
    if let Ok(scenario) = std::env::var("QTABLE_CAPTURE_MARKERS") {
        inspector::event_editor::content::capture_markers(&mut app, &scenario);
    }
    if let Ok(scenario) = std::env::var("QTABLE_CAPTURE_MAP") {
        map_mode::capture(&mut app, &scenario);
    }
    throughput::capture(&mut app);
    mixer_band::capture(&mut app);
    // Unattended musical-field captures use the ordinary focus operation.
    if let Ok(field) = std::env::var("QTABLE_CAPTURE_FOCUS_TIME") {
        let key = if field == "scene" {
            app.project()
                .scenes
                .first()
                .map(|s| drafts::DraftKey::scene(s.id, drafts::SceneField::FollowTime))
        } else {
            app.selection.clip.map(|clip| {
                drafts::DraftKey::clip(
                    clip.track,
                    clip.slot,
                    match field.as_str() {
                        "point" => drafts::ClipField::PointPosition,
                        "region" => drafts::ClipField::LaneMarker(
                            inspector::lane_view::region::Field::Start,
                        ),
                        "start" => drafts::ClipField::Start,
                        _ => drafts::ClipField::Length,
                    },
                )
            })
        };
        if let Some(key) = key {
            app.control_focus.claim(drafts::ControlId::field(
                if field == "scene" {
                    control_focus::View::Scene
                } else {
                    control_focus::View::Clip
                },
                key,
            ));
            capture_task = capture_task.chain(iced::widget::operation::focus(key.input_id()));
        }
    }
    // QTABLE_CAPTURE_SCROLL=<points> scrolls the Events/Overview lane list down that far
    // (the ordinary scroll operation; the list clamps it to its end).
    if let Some(y) = std::env::var("QTABLE_CAPTURE_SCROLL")
        .ok()
        .and_then(|y| y.parse::<f32>().ok())
    {
        capture_task = capture_task.chain(iced::widget::operation::scroll_to(
            iced::widget::Id::new(inspector::LANE_SCROLL),
            iced::widget::scrollable::AbsoluteOffset {
                x: None,
                y: Some(y),
            },
        ));
    }
    device_chain::capture(&mut app);
    // Start a chain capture away from the left edge, before a later source reveal.
    if let Some(x) = var("QTABLE_CAPTURE_CHAIN_SCROLL").and_then(|x| x.parse::<f32>().ok()) {
        capture_task = capture_task.chain(iced::widget::operation::scroll_to(
            iced::widget::Id::new(device_chain::SCROLL),
            iced::widget::scrollable::AbsoluteOffset {
                x: Some(x),
                y: None,
            },
        ));
    }
    browser::capture(&mut app);
    // Native Session header captures use the ordinary update and scroll paths.
    if let Ok(scenario) = std::env::var("QTABLE_CAPTURE_SESSION") {
        grid::header::capture_session(&mut app, &scenario);
        let folds = match scenario.as_str() {
            "outer-fold" => 1,
            "outer-reopen" => 2,
            _ => 0,
        };
        let group = app.project().group_tracks().next().map(|group| group.id);
        if let Some(group) = group {
            if scenario == "group-slot" {
                let _ = update(
                    &mut app,
                    Message::Grid(grid::Action::SelectColumn(
                        selection::ColumnOwner::Group(group),
                        Some(1),
                    )),
                );
            }
            for _ in 0..folds {
                let _ = update(&mut app, Message::Grid(grid::Action::ToggleGroup(group)));
            }
        }
        if scenario == "scene-scroll-control" {
            if let Some(scene) = app.project().scenes.get(1).map(|s| s.id) {
                let _ = update(&mut app, Message::Grid(grid::Action::SelectScene(scene)));
            }
            capture_task = capture_task.chain(grid::scroll_scenes(189.));
        }
        if scenario == "scroll" {
            capture_task = capture_task.chain(grid::scroll_columns(
                qtable_engine::model::Region::Tracks,
                false,
                315,
            ));
        }
    }
    (app, capture_task)
}

/// `QTABLE_CAPTURE_CLIPS=selected|moved|block|pasted` (`block`: see `clip_block`; `pasted`: see
/// `clip_paste`): on the first clip track, clips A, B and C on rows 1, 2
/// and 4 and X and Y on rows 5 and 6 (made through ordinary edits), selected by a click on A, a
/// Shift-click on B and a Command-click on C; `moved` then drops them as a drag of B two rows
/// down publishes it. No pointer input.
#[cfg(any(test, feature = "dev-hooks"))]
fn multi_clip(app: &mut crate::app::App, scenario: &str) {
    if scenario == "block" {
        return clip_block(app);
    }
    if scenario == "pasted" {
        return clip_paste(app);
    }
    use qtable_engine::edit::ProjectEdit;
    use qtable_engine::engine::Command;
    use qtable_engine::model::BeatTime;
    let Some(track) = app.project().clip_tracks().next().map(|t| t.id) else {
        return;
    };
    for (slot, name) in [(0, "A"), (1, "B"), (3, "C"), (4, "X"), (5, "Y")] {
        if app.project().clip(track, slot).is_none() {
            edit_actions::execute_edit(
                app,
                Command::Edit(ProjectEdit::CreateClip {
                    track,
                    slot,
                    length: BeatTime::from_beats(4).unwrap_or(BeatTime(0)),
                }),
            );
        }
        edit_actions::execute_edit(
            app,
            Command::Edit(ProjectEdit::RenameClip {
                track,
                slot,
                name: name.into(),
            }),
        );
    }
    for action in [
        grid::Action::Select(track, 0),
        grid::Action::ClickClip {
            track,
            slot: 1,
            range: true,
        },
        grid::Action::ClickClip {
            track,
            slot: 3,
            range: false,
        },
    ] {
        let _ = update(app, Message::Grid(action));
    }
    if scenario == "moved" {
        let action = grid::Action::DropClips {
            from: grid::Selection { track, slot: 1 },
            slots: vec![0, 1, 3],
            offset: 2,
            copy: false,
        };
        let _ = update(app, Message::Grid(action));
    }
}

/// A block copied and pasted: a click on the first visible clip track's second scene and a
/// Shift-click on the second track's fourth select three scenes of two tracks, ⌘C copies them,
/// and ⌘V pastes them with their top-left on the third track's second-to-last scene, so the
/// block runs past the last scene and adds scenes. The pasted clips are left selected, with the
/// status bar's count.
#[cfg(any(test, feature = "dev-hooks"))]
fn clip_paste(app: &mut crate::app::App) {
    let tracks: Vec<_> = grid::layout::columns(app.project(), qtable_engine::model::Region::Tracks)
        .iter()
        .filter(|col| col.track().is_some())
        .map(|col| match col.key {
            grid::layout::ColumnKey::Track(id) => id,
        })
        .take(3)
        .collect();
    let [first, second, third] = tracks[..] else {
        return;
    };
    let last = app.project().scenes.len().saturating_sub(1);
    for action in [
        grid::Action::Select(first, 1),
        grid::Action::ClickClip {
            track: second,
            slot: 3,
            range: true,
        },
    ] {
        let _ = update(app, Message::Grid(action));
    }
    crate::clip_actions::copy(app);
    let _ = update(
        app,
        Message::Grid(grid::Action::Select(third, last.saturating_sub(1))),
    );
    crate::clip_actions::paste(app);
}

/// A block selected across the first four visible clip tracks, made 208, 24, 64 and 104 points
/// wide: a click on the first track's second scene, then a Shift-click on the fourth track's sixth.
#[cfg(any(test, feature = "dev-hooks"))]
fn clip_block(app: &mut crate::app::App) {
    let tracks: Vec<_> = grid::layout::columns(app.project(), qtable_engine::model::Region::Tracks)
        .iter()
        .filter(|col| col.track().is_some())
        .map(|col| match col.key {
            grid::layout::ColumnKey::Track(id) => id,
        })
        .take(4)
        .collect();
    let [first, .., last] = tracks[..] else {
        return;
    };
    for (&track, width) in tracks.iter().zip([208, 24, 64, 104]) {
        let action = grid::Action::ResizeColumns {
            tracks: vec![track],
            width,
        };
        let _ = update(app, Message::Grid(action));
    }
    for action in [
        grid::Action::Select(first, 1),
        grid::Action::ClickClip {
            track: last,
            slot: 5,
            range: true,
        },
    ] {
        let _ = update(app, Message::Grid(action));
    }
}

/// The ports the shipped presets send to: Live's with AbletonOSC, and Resolume's.
#[cfg(any(test, feature = "dev-hooks"))]
const SHIPPED_PORTS: [u16; 2] = [11000, 7000];

/// Discard, which nothing listens on.
#[cfg(any(test, feature = "dev-hooks"))]
const UNHEARD_PORT: u16 = 9;

/// Points every Output at one of those ports somewhere nothing listens. Whatever loads a shipped
/// preset into a running engine for a test or a capture calls this next: the engine's socket is a
/// real one, and a value set here would move a mixer in whatever Live or Resolume has open.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn turn_from_receivers(app: &mut crate::app::App) {
    use qtable_engine::edit::ProjectEdit;
    use qtable_engine::engine::Command;
    let at_theirs = |app: &crate::app::App| -> Vec<_> {
        let project = app.project();
        std::iter::once(&project.main)
            .chain(&project.outputs)
            .filter_map(|track| {
                let output = track.output.as_ref()?;
                SHIPPED_PORTS
                    .contains(&output.destination.port)
                    .then(|| (track.id, output.clone()))
            })
            .collect()
    };
    for (output, mut sends) in at_theirs(app) {
        sends.destination.port = UNHEARD_PORT;
        let edit = ProjectEdit::SetDestination {
            output,
            destination: Some(sends),
        };
        app.engine.execute(Command::Edit(edit)).unwrap();
    }
    assert!(at_theirs(app).is_empty(), "an Output still sends to one");
}
