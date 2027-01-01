use super::*;
use crate::drafts::TrackField;
use crate::selection::ColumnOwner;
use iced::advanced::{Layout, Shell, layout, widget::Tree};
use iced::{Event, Rectangle, Size, mouse};
use qtable_engine::engine::Engine;
use qtable_engine::model::{BeatTime, ChainGap, NewDevice};

fn app() -> App {
    let mut app = App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    );
    let track = app.project().tracks[0].id;
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    for _ in 0..3 {
        crate::edit_actions::run_edit(
            &mut app,
            Command::Edit(ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Surface,
                at: None,
            }),
        );
    }
    reconcile(&mut app);
    app
}

fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}

fn action(app: &mut App, action: Action) {
    send(app, Message::Device(action));
}

fn ids(app: &App) -> Vec<DeviceId> {
    app.project()
        .track(shown_track(app).unwrap())
        .unwrap()
        .devices
        .iter()
        .map(|d| d.id)
        .collect()
}

/// An empty Surface expanded: its face, as wide as the three add buttons under it, a 1 px divider and
/// the shared editor width.
const EXPANDED_EMPTY: f32 = 212.0 + 1.0 + surface_face::EDITOR_WIDTH;

#[test]
fn device_selection_uses_ranges_and_toggles_and_clears_on_track_change() {
    let mut app = app();
    let ids = ids(&app);
    action(&mut app, Action::Select(ids[0]));
    app.selection.shift_down = true;
    action(&mut app, Action::Select(ids[2]));
    assert_eq!(app.selection.devices, ids);
    app.selection.shift_down = false;
    app.selection.command_down = true;
    action(&mut app, Action::Select(ids[1]));
    assert_eq!(app.selection.devices, [ids[0], ids[2]]);
    action(&mut app, Action::Select(ids[1]));
    assert!(app.selection.devices.contains(&ids[1]));
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddTrack {
            name: "Other".into(),
        }),
    );
    let track = app.project().tracks[1].id;
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    assert!(app.selection.devices.is_empty());
    assert!(app.selection.device_anchor.is_none());
}

#[test]
fn device_keys_submit_one_edit_and_select_copies_in_chain_order() {
    let mut app = app();
    let original = ids(&app);
    action(&mut app, Action::Select(original[1]));
    let revision = app.project_revision();
    send(&mut app, Message::ClipShortcut(Shortcut::Duplicate));
    assert_eq!(app.project_revision(), revision + 1);
    let duplicate = app.selection.devices[0];
    assert_eq!(
        ids(&app),
        [original[0], original[1], duplicate, original[2]]
    );
    send(&mut app, Message::ClipShortcut(Shortcut::Copy));
    send(&mut app, Message::ClipShortcut(Shortcut::Paste));
    assert_eq!(app.project_revision(), revision + 2);
    let pasted = app.selection.devices[0];
    assert_eq!(
        ids(&app),
        [original[0], original[1], duplicate, pasted, original[2]]
    );
    app.selection.devices = vec![duplicate, pasted];
    send(&mut app, Message::ClipShortcut(Shortcut::Delete));
    assert_eq!(app.project_revision(), revision + 3);
    assert_eq!(ids(&app), original);
    assert!(app.selection.devices.is_empty());
    assert_eq!(app.status.severity(), crate::status::Severity::Notice);
}

#[test]
fn rename_and_pending_text_keep_precedence_and_escape_cancels() {
    let mut app = app();
    let id = ids(&app)[0];
    action(&mut app, Action::Select(id));
    send(&mut app, Message::ClipShortcut(Shortcut::Rename));
    assert_eq!(app.device_chain.renaming, Some(Renaming::Device(id)));
    action(&mut app, Action::Draft("Receiver".into()));
    let revision = app.project_revision();
    for shortcut in [
        Shortcut::Delete,
        Shortcut::Copy,
        Shortcut::Duplicate,
        Shortcut::Paste,
    ] {
        send(&mut app, Message::ClipShortcut(shortcut));
    }
    assert_eq!(app.project_revision(), revision);
    send(&mut app, Message::CancelField);
    assert_eq!(app.project().device(id).unwrap().1.name, "Control Surface");
    assert!(app.device_chain.renaming.is_none());
    send(&mut app, Message::ClipShortcut(Shortcut::Rename));
    action(&mut app, Action::Draft("Receiver".into()));
    action(&mut app, Action::CommitRename);
    assert_eq!(app.project().device(id).unwrap().1.name, "Receiver");
    assert_eq!(app.project_revision(), revision + 1);
    app.pending_field = Some(crate::drafts::DraftKey::Track(
        app.project().tracks[0].id,
        TrackField::Name,
    ));
    send(&mut app, Message::ClipShortcut(Shortcut::Delete));
    assert!(app.project().device(id).is_some());
}

#[test]
fn device_clipboard_survives_replacement_and_pastes_on_grid_columns() {
    let mut app = app();
    let id = ids(&app)[0];
    action(&mut app, Action::Select(id));
    send(&mut app, Message::ClipShortcut(Shortcut::Copy));
    app.mark_saved();
    send(&mut app, Message::Files(crate::messages::FileMessage::New));
    assert!(matches!(
        app.clip_actions.clipboard,
        Some(GridClipboard::Devices { .. })
    ));
    let track = app.project().tracks[0].id;
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    send(&mut app, Message::ClipShortcut(Shortcut::Paste));
    assert_eq!(app.project().track(track).unwrap().devices.len(), 1);
    let main = app.project().main.id;
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectColumn(
            ColumnOwner::Track(main),
            None,
        )),
    );
    assert!(can_paste_grid(&app));
    send(&mut app, Message::ClipShortcut(Shortcut::Paste));
    assert!(app.project().main.devices.is_empty());
    assert!(
        app.status
            .message()
            .unwrap()
            .contains("Control Surface needs a track with clips")
    );
    send(
        &mut app,
        Message::Outputs(crate::messages::OutputMessage::AddOutput),
    );
    let output = app.project().outputs[0].id;
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectColumn(
            ColumnOwner::Track(output),
            None,
        )),
    );
    send(&mut app, Message::ClipShortcut(Shortcut::Paste));
    assert!(app.project().track(output).unwrap().devices.is_empty());
    assert!(
        app.status
            .message()
            .unwrap()
            .contains("Control Surface needs a track with clips")
    );
}

/// The clipboard holds the copied Surfaces' definitions as they were at copy time, so a paste
/// after the source is gone, or after it changed, still builds the Surface that was copied, on a
/// definition of its own.
#[test]
fn copied_surfaces_paste_their_definitions_after_the_source_changes_or_goes() {
    let mut app = app();
    let id = ids(&app)[0];
    let event = |app: &mut App, path: &str| {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(
                ProjectEdit::edit_definition_of(
                    app.project(),
                    id,
                    qtable_engine::edit::DefinitionEdit::AddEvent {
                        path: qtable_engine::model::OscAddress::Relative(path.into()),
                        name: String::new(),
                    },
                )
                .unwrap(),
            ),
        )
    };
    assert!(event(&mut app, "/cue"));
    action(&mut app, Action::Select(id));
    send(&mut app, Message::ClipShortcut(Shortcut::Copy));
    // Edited after the copy, then removed with its definition.
    assert!(event(&mut app, "/later"));
    let source = app.project().device(id).unwrap().1.definition_id().unwrap();
    send(&mut app, Message::ClipShortcut(Shortcut::Delete));
    assert!(app.project().device(id).is_none());
    assert!(app.project().definitions.get(source).is_none());
    let before = ids(&app);
    action(&mut app, Action::Select(before[0]));
    send(&mut app, Message::ClipShortcut(Shortcut::Paste));
    let pasted = *ids(&app)
        .iter()
        .find(|d| !before.contains(d))
        .expect("the paste adds a device");
    assert_ne!(pasted, id);
    let paths: Vec<_> = app
        .project()
        .definition_of(pasted)
        .unwrap()
        .events
        .iter()
        .map(|e| e.path.clone())
        .collect();
    assert_eq!(
        paths,
        [qtable_engine::model::OscAddress::Relative("/cue".into())]
    );
    let definitions: std::collections::HashSet<_> = ids(&app)
        .iter()
        .map(|d| app.project().device(*d).unwrap().1.definition_id())
        .collect();
    assert_eq!(
        definitions.len(),
        3,
        "each Target keeps a definition of its own"
    );
}

#[test]
fn menu_uses_one_overlay_and_closes_when_device_disappears() {
    let mut app = app();
    let id = ids(&app)[0];
    action(&mut app, Action::Menu(id, Point::new(50.0, 70.0)));
    assert_eq!(
        app.menu_target(),
        Some(crate::context_menu::MenuTarget::Device(id))
    );
    let labels: Vec<_> = menu_entries(&app, id)
        .iter()
        .filter_map(|e| match e {
            crate::context_menu::Entry::Command { label, .. } => Some(*label),
            _ => None,
        })
        .collect();
    assert_eq!(
        labels,
        [
            "Rename",
            "Copy",
            "Paste",
            "Duplicate",
            "Delete",
            "Capture to New Clip",
            "Make Unique",
            "Use Definition…",
            "Save Preset"
        ]
    );
    app.engine
        .execute(Command::Edit(ProjectEdit::RemoveDevices {
            devices: vec![id],
        }))
        .unwrap();
    send(&mut app, Message::Tick);
    assert!(app.overlay.is_none());
    assert!(app.selection.devices.is_empty());
}

#[test]
fn delete_notice_uses_the_engine_report_for_dependent_lanes_and_hits() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::CreateClip {
            track,
            slot: 0,
            length: BeatTime(3840),
        }),
    );
    let cue = crate::inspector::event_editor::test_event(&mut app, track, "/cue").unwrap();
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::EditLane {
            track,
            slot: 0,
            edit: qtable_engine::edit::LaneEdit::AddEvent(cue),
        }),
    );
    let id = ids(&app)[0];
    action(&mut app, Action::Select(id));
    send(&mut app, Message::ClipShortcut(Shortcut::Delete));
    assert_eq!(
        app.status.message(),
        Some("Removed Control Surface and 1 lane in 1 clip")
    );
    assert_eq!(app.status.severity(), crate::status::Severity::Notice);
}

#[test]
fn reorder_drag_commits_once_and_cancel_or_click_commits_nothing() {
    let mut app = app();
    let ids = ids(&app);
    let revision = app.project_revision();
    action(&mut app, Action::Begin(ids[0], Point::ORIGIN));
    action(&mut app, Action::Over(Some(ChainGap::End)));
    action(&mut app, Action::Finish);
    assert_eq!(app.project_revision(), revision);
    action(&mut app, Action::Begin(ids[0], Point::ORIGIN));
    send(&mut app, Message::CursorMoved(Point::new(1000.0, 0.0)));
    action(&mut app, Action::Over(Some(ChainGap::End)));
    action(&mut app, Action::Finish);
    assert_eq!(app.project_revision(), revision + 1);
    assert_eq!(self::ids(&app), [ids[1], ids[2], ids[0]]);
    action(&mut app, Action::Begin(ids[1], Point::ORIGIN));
    send(&mut app, Message::CursorMoved(Point::new(30.0, 0.0)));
    action(&mut app, Action::Over(Some(ChainGap::End)));
    send(&mut app, Message::CancelField);
    action(&mut app, Action::Finish);
    assert_eq!(app.project_revision(), revision + 1);
    action(&mut app, Action::Begin(ids[1], Point::ORIGIN));
    send(
        &mut app,
        Message::ToggleRegion(crate::chrome::Region::Detail),
    );
    assert!(app.device_chain.drag.is_none());
    assert_eq!(app.project_revision(), revision + 1);
}

/// A press and the window losing focus can arrive in one batch, so the press arms a drag that
/// no widget saw begin; the blur ends it: `ReleaseKeys` commits the field, and that clears the
/// chain's drag and the face's. (The review's finding that it didn't was not reproduced.)
#[test]
fn losing_window_focus_ends_an_armed_device_drag() {
    let mut app = app();
    let ids = ids(&app);
    let revision = app.project_revision();
    action(&mut app, Action::Begin(ids[0], Point::ORIGIN));
    assert!(app.device_chain.drag.is_some());
    send(&mut app, Message::ReleaseKeys);
    assert!(app.device_chain.drag.is_none());
    send(&mut app, Message::CursorMoved(Point::new(1000.0, 0.0)));
    action(&mut app, Action::Finish);
    assert_eq!(app.project_revision(), revision, "no move follows the blur");
}

#[test]
fn chain_pointer_host_hit_tests_titles_bodies_and_clipped_devices() {
    let app = app();
    let track = &app.project().tracks[0];
    let renderer = crate::grid::test_renderer();
    let mut widget = host::region(
        row(track
            .devices
            .iter()
            .map(|d| frame::device(&app, d, crate::control_focus::View::Track)))
        .spacing(4)
        .height(Length::Fill),
        track,
        &app.project().definitions,
        &app.device_chain,
        Point::new(20.0, 30.0),
        app.theme,
    );
    let mut tree = Tree::new(&widget);
    let node = widget.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, Size::new(1800.0, 200.0)),
    );
    for (point, title) in [
        (Point::new(30.0, 10.0), true),
        (Point::new(600.0, 100.0), false),
    ] {
        let mut messages = vec![];
        widget.as_widget_mut().update(
            &mut tree,
            &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Layout::new(&node),
            mouse::Cursor::Available(point),
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut Shell::new(&mut messages),
            &Rectangle::with_size(Size::new(1800.0, 200.0)),
        );
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, Message::Device(Action::Begin(..))) == title
                    && matches!(m, Message::Device(Action::Begin(..) | Action::Select(_))))
        );
    }
    let mut messages = vec![];
    widget.as_widget_mut().update(
        &mut tree,
        &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        Layout::new(&node),
        mouse::Cursor::Available(Point::new(600.0, 10.0)),
        &renderer,
        &mut iced::advanced::clipboard::Null,
        &mut Shell::new(&mut messages),
        &Rectangle::with_size(Size::new(300.0, 200.0)),
    );
    assert!(messages.is_empty());
    assert_eq!(track.gap_index(ChainGap::End), 3);
}

#[test]
fn a_moved_device_dropped_right_of_the_last_device_goes_to_the_end() {
    let mut app = app();
    let ids = ids(&app);
    let track = app.project().tracks[0].clone();
    action(&mut app, Action::Begin(ids[0], Point::ORIGIN));
    app.device_chain.drag.as_mut().unwrap().moved = true;
    let renderer = crate::grid::test_renderer();
    let mut widget = host::region(
        row(track
            .devices
            .iter()
            .map(|d| frame::device(&app, d, crate::control_focus::View::Track)))
        .spacing(4)
        .height(Length::Fill),
        &track,
        &app.project().definitions,
        &app.device_chain,
        Point::ORIGIN,
        app.theme,
    );
    let mut tree = Tree::new(&widget);
    let node = widget.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, Size::new(5000.0, 200.0)),
    );
    let content_width = Layout::new(&node).bounds().width;
    let overs = |widget: &mut Element<'_, Message>, tree: &mut Tree, event: Event, x: f32| {
        let mut messages = vec![];
        widget.as_widget_mut().update(
            tree,
            &event,
            Layout::new(&node),
            mouse::Cursor::Available(Point::new(x, 50.0)),
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut Shell::new(&mut messages),
            &Rectangle::with_size(Size::new(5000.0, 200.0)),
        );
        messages
            .into_iter()
            .filter_map(|m| match m {
                Message::Device(Action::Over(over)) => Some(over),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let moved = || {
        Event::Mouse(mouse::Event::CursorMoved {
            position: Point::ORIGIN,
        })
    };
    // Right of the content, inside the viewport: the end of the chain.
    assert_eq!(
        overs(&mut widget, &mut tree, moved(), content_width + 300.0),
        [Some(ChainGap::End)]
    );
    // The left half of the second device: before it.
    assert_eq!(
        overs(
            &mut widget,
            &mut tree,
            moved(),
            face::width(&track.devices[0], &app.project().definitions) + detail::CHAIN_GAP + 20.0
        ),
        [Some(ChainGap::Before(ids[1]))]
    );
    // Released there, the pointer right of the content still names the end.
    let release = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
    assert_eq!(
        overs(&mut widget, &mut tree, release, content_width + 300.0),
        [Some(ChainGap::End)]
    );
}

#[test]
fn rename_blur_checks_ignore_stale_replies_and_commit_current_drafts() {
    let mut app = app();
    let id = ids(&app)[0];
    action(&mut app, Action::Select(id));
    send(&mut app, Message::ClipShortcut(Shortcut::Rename));
    action(&mut app, Action::Draft("Receiver".into()));
    let generation = app.project_generation;
    let revision = app.project_revision();
    action(
        &mut app,
        Action::RenameFocusChecked(Renaming::Device(id), "Target".into(), generation, false),
    );
    action(
        &mut app,
        Action::RenameFocusChecked(
            Renaming::Device(id),
            "Receiver".into(),
            generation + 1,
            false,
        ),
    );
    action(
        &mut app,
        Action::RenameFocusChecked(Renaming::Device(id), "Receiver".into(), generation, true),
    );
    assert_eq!(app.project_revision(), revision);
    assert_eq!(app.device_chain.renaming, Some(Renaming::Device(id)));
    action(
        &mut app,
        Action::RenameFocusChecked(Renaming::Device(id), "Receiver".into(), generation, false),
    );
    assert_eq!(app.project_revision(), revision + 1);
    assert_eq!(app.project().device(id).unwrap().1.name, "Receiver");
    assert!(app.device_chain.renaming.is_none());
}

#[test]
fn a_rename_committed_by_losing_focus_is_a_step_apart_from_the_click_that_follows() {
    // No input boundary lies between the blur commit and the next click's
    // edit, so only the commit's own token keeps them two steps.
    let mut app = app();
    let id = ids(&app)[0];
    let track = shown_track(&app).unwrap();
    action(&mut app, Action::Select(id));
    send(&mut app, Message::ClipShortcut(Shortcut::Rename));
    action(&mut app, Action::Draft("Receiver".into()));
    let generation = app.project_generation;
    action(
        &mut app,
        Action::RenameFocusChecked(Renaming::Device(id), "Receiver".into(), generation, false),
    );
    assert_eq!(app.project().device(id).unwrap().1.name, "Receiver");
    send(
        &mut app,
        Message::Mixer(crate::mixer_band::MixerMessage::Activator(track)),
    );
    let active = |app: &App| app.project().track_facts(track).unwrap().mixer.active;
    let toggled = active(&app);
    app.engine.execute(Command::Undo).unwrap();
    assert_ne!(active(&app), toggled, "the toggle is undone");
    assert_eq!(
        app.project().device(id).unwrap().1.name,
        "Receiver",
        "the rename is a step of its own"
    );
}

#[test]
fn device_selection_survives_a_clip_tab_on_the_same_track() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    let id = ids(&app)[0];
    action(&mut app, Action::Select(id));
    send(
        &mut app,
        Message::Grid(crate::grid::Action::Select(track, 0)),
    );
    assert_eq!(app.selection.inspector_tab, Tab::Clip);
    assert_eq!(app.selection.devices, [id]);
    assert!(!shown(&app));
    app.selection.inspector_tab = Tab::Track;
    reconcile(&mut app);
    assert_eq!(app.selection.devices, [id]);
}

#[test]
fn group_header_refuses_targets_and_slots_or_ranges_reject_device_paste() {
    let mut app = app();
    let id = ids(&app)[0];
    action(&mut app, Action::Select(id));
    send(&mut app, Message::ClipShortcut(Shortcut::Copy));
    let first = app.project().tracks[0].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddTrack {
            name: "Member".into(),
        }),
    );
    let second = app.project().tracks[1].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::CreateGroup {
            tracks: vec![first, second],
        }),
    );
    let group = app.project().group_tracks().next().unwrap().id;
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectGroup(group, false)),
    );
    assert!(can_paste_grid(&app));
    send(&mut app, Message::ClipShortcut(Shortcut::Paste));
    assert!(app.project().track(group).unwrap().devices.is_empty());
    assert!(
        app.status
            .message()
            .unwrap()
            .contains("Control Surface needs a track with clips")
    );
    send(
        &mut app,
        Message::Grid(crate::grid::Action::Select(first, 0)),
    );
    assert!(!can_paste_grid(&app));
    let revision = app.project_revision();
    send(&mut app, Message::ClipShortcut(Shortcut::Paste));
    assert_eq!(app.project_revision(), revision);
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(first, false)),
    );
    app.selection.tracks = vec![first, second];
    assert!(!can_paste_grid(&app));
}

/// The chain's row: the empty placeholder with its Browser host, or the scrolled row of devices.
fn chain_row(node: &layout::Node, devices: usize) -> &layout::Node {
    // Padding container -> (empty: row | scroll -> row).
    let chain = &node.children()[0].children()[0];
    if devices == 0 {
        chain
    } else {
        &chain.children()[0]
    }
}

#[test]
fn the_chain_holds_only_its_devices_in_every_count() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    let renderer = crate::grid::test_renderer();
    for count in [3, 0] {
        if count == 0 {
            let devices = ids(&app);
            crate::edit_actions::run_edit(
                &mut app,
                Command::Edit(ProjectEdit::RemoveDevices { devices }),
            );
        }
        let mut widget = view(&app, app.project().track(track).unwrap(), View::Track);
        let mut tree = Tree::new(&widget);
        let node = widget.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(3000.0, 238.0)),
        );
        let row = chain_row(&node, count);
        // One Browser host, and nothing after it: no panel follows the last device.
        assert_eq!(row.children().len(), 1, "{count} devices");
        if count == 3 {
            // Three expanded empty frames and two gaps, with no spacer.
            assert_eq!(
                row.children()[0].bounds().width,
                3.0 * EXPANDED_EMPTY + 2.0 * detail::CHAIN_GAP
            );
        }
    }
}

#[test]
fn device_bodies_are_169_pixels_or_shrink_to_the_available_height() {
    let app = app();
    let track = app.project().track(shown_track(&app).unwrap()).unwrap();
    let renderer = crate::grid::test_renderer();
    for height in [204.0, 226.0, 110.0] {
        let mut widget = view(&app, track, View::Track);
        let mut tree = Tree::new(&widget);
        let node = widget.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(1200.0, height)),
        );
        // Horizontal chain scroll -> Browser host -> reorder host -> device row.
        let mut device_frames = vec![];
        fn frames<'a>(node: &'a layout::Node, found: &mut Vec<&'a layout::Node>) {
            if node.bounds().width == EXPANDED_EMPTY && node.children().len() == 1 {
                let column = &node.children()[0];
                if column.children().len() == 2 && column.children()[0].bounds().height == 20.0 {
                    found.push(column);
                }
            }
            for child in node.children() {
                frames(child, found);
            }
        }
        frames(&node.children()[0].children()[0], &mut device_frames);
        assert_eq!(device_frames.len(), 3);
        for frame in device_frames {
            assert_eq!(
                frame.children()[1].bounds().height,
                (height - 28.0 - crate::style::detail::SCROLLBAR_GUTTER).min(169.0)
            );
        }
    }
}

#[test]
fn devices_sit_chain_gap_apart_on_the_chain_background() {
    let app = app();
    let track = app.project().track(shown_track(&app).unwrap()).unwrap();
    let renderer = crate::grid::test_renderer();
    let mut widget = view(&app, track, View::Track);
    let mut tree = Tree::new(&widget);
    let node = widget.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, Size::new(3000.0, 238.0)),
    );
    fn frames<'a>(node: &'a layout::Node, found: &mut Vec<&'a layout::Node>) {
        if node.bounds().width == EXPANDED_EMPTY && node.children().len() == 1 {
            found.push(node);
            return;
        }
        for child in node.children() {
            frames(child, found);
        }
    }
    let mut found = vec![];
    frames(&node.children()[0].children()[0], &mut found);
    assert_eq!(found.len(), 3);
    for pair in found.windows(2) {
        let (a, b) = (pair[0].bounds(), pair[1].bounds());
        assert_eq!(b.x - (a.x + a.width), detail::CHAIN_GAP);
    }
}

/// Hands `events` to one freshly built chain, as iced hands every event since its last update
/// to the tree it built before them, then applies the chain's messages and the window
/// subscription's message for each event, in that order.
fn chain_batch(app: &mut App, events: &[(Event, Point)]) {
    let track = app.project().tracks[0].clone();
    let renderer = crate::grid::test_renderer();
    let size = Size::new(1800.0, 200.0);
    let mut messages = vec![];
    {
        let mut widget = host::region(
            row(track
                .devices
                .iter()
                .map(|d| frame::device(app, d, crate::control_focus::View::Track)))
            .spacing(4)
            .height(Length::Fill),
            &track,
            &app.project().definitions,
            &app.device_chain,
            Point::ORIGIN,
            app.theme,
        );
        let mut tree = Tree::new(&widget);
        let node = widget.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        for (event, point) in events {
            widget.as_widget_mut().update(
                &mut tree,
                event,
                Layout::new(&node),
                mouse::Cursor::Available(*point),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(size),
            );
        }
    }
    for message in messages {
        send(app, message);
    }
    for (event, _) in events {
        if let Some(message) = crate::window_event(event.clone(), iced::event::Status::Ignored) {
            send(app, message);
        }
    }
}

#[test]
fn a_tap_on_a_device_title_then_moves_with_the_button_up_drag_nothing() {
    // A trackpad's tap often brings its press and release in one batch, to a chain built before
    // the press armed the drag (tour of v4.4.0, 2026-12-19).
    let mut app = app();
    let ids = ids(&app);
    let revision = app.project_revision();
    let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    let release = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
    let title = Point::new(30.0, 10.0);
    chain_batch(
        &mut app,
        &[(press.clone(), title), (release.clone(), title)],
    );
    assert_eq!(app.selection.devices, [ids[0]]);
    assert!(app.device_chain.drag.is_none());
    // The button up, the pointer wanders to the chain's end; a later click there drops nothing.
    let end = Point::new(1700.0, 100.0);
    let moved = Event::Mouse(mouse::Event::CursorMoved { position: end });
    send(&mut app, Message::CursorMoved(end));
    chain_batch(&mut app, &[(moved.clone(), end)]);
    assert!(app.device_chain.drag.is_none());
    chain_batch(&mut app, &[(press.clone(), end)]);
    chain_batch(&mut app, &[(release.clone(), end)]);
    assert_eq!(self::ids(&app), ids);
    assert_eq!(app.project_revision(), revision);
    // A press, move and release still moves the device: 1700 points in lies in the third
    // device's left half, so the first lands before it.
    chain_batch(&mut app, &[(press, title)]);
    send(&mut app, Message::CursorMoved(end));
    chain_batch(&mut app, &[(moved, end)]);
    chain_batch(&mut app, &[(release, end)]);
    assert_eq!(self::ids(&app), [ids[1], ids[0], ids[2]]);
}

/// Sends what the row `label` of the open device menu sends.
fn choose(app: &mut App, label: &str) {
    let Some(crate::context_menu::MenuTarget::Device(id)) = app.menu_target() else {
        panic!("no device's menu is open");
    };
    let message = menu_entries(app, id).into_iter().find_map(|row| match row {
        crate::context_menu::Entry::Command {
            label: own,
            message,
            enabled: true,
            ..
        } if own == label => Some(message),
        _ => None,
    });
    send(app, message.expect("the menu offers it"));
}

#[test]
fn a_devices_menu_renames_the_one_right_clicked_and_takes_all_the_selected_ones_else() {
    let open = |id: DeviceId| Action::Menu(id, Point::new(50.0, 70.0));
    let several = || {
        let mut app = app();
        let ids = ids(&app);
        app.selection.devices = vec![ids[0], ids[1]];
        (app, ids)
    };
    let (mut app, all) = several();
    action(&mut app, open(all[1]));
    choose(&mut app, "Rename");
    assert_eq!(app.device_chain.renaming, Some(Renaming::Device(all[1])));

    let (mut app, all) = several();
    action(&mut app, open(all[1]));
    choose(&mut app, "Delete");
    assert_eq!(ids(&app), [all[2]]);

    let (mut app, all) = several();
    action(&mut app, open(all[1]));
    choose(&mut app, "Duplicate");
    assert_eq!(ids(&app).len(), 5);

    // Copied, and pasted after the device whose menu it is, which is then the one selected.
    let (mut app, all) = several();
    action(&mut app, open(all[1]));
    choose(&mut app, "Copy");
    action(&mut app, open(all[2]));
    choose(&mut app, "Paste");
    let now = ids(&app);
    assert_eq!((now.len(), &now[..3]), (5, &all[..]));
}

/// A copied device is pasted into another set too, where the ids in an LFO's rows name other controls.
#[test]
fn an_lfo_copied_from_another_set_takes_hold_of_nothing_there() {
    use qtable_engine::model::{DeviceKind, ModulationRow};
    let rows = |app: &App| -> Vec<ModulationRow> {
        let (_, lfo) = app.project().modulators().last().unwrap();
        lfo.kind.modulation().to_vec()
    };
    for with_its_surface in [false, true] {
        let (mut app, surface, controls) = lfo_face::tests::surface_with(1);
        let add = ProjectEdit::AddModulator {
            target: controls[0].clone(),
            kind: NewDevice::Lfo,
        };
        app.engine.execute(Command::Edit(add)).unwrap();
        let set = app.project().clone();
        let track = controls[0].parameter.track;
        let lfo = app.project().modulators().next().unwrap().1.id;
        crate::browser::select_device(&mut app, track, lfo);
        if with_its_surface {
            app.selection.devices = vec![surface, lfo];
        }
        send(&mut app, Message::ClipShortcut(Shortcut::Copy));
        // Another set, whose first control goes by the same ids.
        app.engine = Engine::new(set).unwrap();
        app.reset_for_project();
        assert!(app.project().contains_field(&controls[0]));
        send(
            &mut app,
            Message::Grid(crate::grid::Action::SelectTrack(track, false)),
        );
        send(&mut app, Message::ClipShortcut(Shortcut::Paste));
        assert_eq!(app.project().modulators().count(), 2);
        let pasted = rows(&app);
        if with_its_surface {
            // It moves the Surface that came with it.
            let chain = &app.project().track(track).unwrap().devices;
            let surfaces: Vec<_> = (chain.iter())
                .filter(|device| matches!(device.kind, DeviceKind::Surface(_)))
                .collect();
            assert_eq!(surfaces.len(), 2);
            let moved = pasted[0].target.parameter.device;
            assert_eq!(moved, DeviceRef::Chain(surfaces[1].id));
        } else {
            assert_eq!(pasted, []);
        }
    }
}
