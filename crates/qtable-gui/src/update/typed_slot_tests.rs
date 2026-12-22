//! `/` on a selected empty slot: the cell's field, typed through the real text field, and the
//! clip Return makes (design of 2026-12-13, section 6).
use super::update;
use crate::app::App;
use crate::clip_actions::{self, CellField};
use crate::clip_shortcuts::Shortcut;
use crate::grid;
use crate::messages::{EditMessage, Message};
use iced::advanced::widget::{Operation, Tree, operation};
use iced::advanced::{Layout, Shell, layout};
use iced::keyboard::{self, Key, Location, Modifiers, key::Named};
use iced::{Event, Point, Rectangle, Size, mouse};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{BeatTime, HitRef, Lane, OscArgument, Project, TrackId};

/// One track, no devices, a clip in slot 0 and empty slots 1 and 2, the grid focused.
fn app() -> (App, TrackId) {
    let engine = Engine::new(Project::default()).expect("engine starts");
    let mut app = App::new(engine, String::new(), None);
    let _ = update(&mut app, Message::Edit(EditMessage::AddTrack));
    for _ in 0..3 {
        let _ = update(&mut app, Message::Edit(EditMessage::AddScene));
    }
    let track = app.project().tracks[0].id;
    select(&mut app, track, 0);
    let _ = update(&mut app, Message::Edit(EditMessage::CreateSelectedClip));
    app.focus = crate::focus::Focus::Grid;
    // The keys that built this were released: what follows is a step of its own.
    let _ = update(&mut app, Message::ReleaseKeys);
    (app, track)
}

fn select(app: &mut App, track: TrackId, slot: usize) {
    let _ = update(app, Message::Grid(grid::Action::Select(track, slot)));
}

fn slash(app: &mut App) {
    let _ = update(app, Message::ClipShortcut(Shortcut::TypeMessage));
}

fn key(key: Key, text: Option<&str>) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        modified_key: key.clone(),
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        key,
        location: Location::Standard,
        modifiers: shift_for(text),
        text: text.map(Into::into),
        repeat: false,
    })
}

/// Shift, for the characters a US Mac keyboard types with it (braces, brackets and quotes
/// among them), as the window reports them.
fn shift_for(text: Option<&str>) -> Modifiers {
    match text {
        Some(text) if text.chars().all(|c| "{}()\"_:<>?|~!@#$%^&*+".contains(c)) => {
            Modifiers::SHIFT
        }
        _ => Modifiers::NONE,
    }
}

/// Types `text` into the open cell field and presses Return, as the window would: the field
/// is built from the app for every key, the way the runtime rebuilds the view, and focused with
/// its cursor at the end as `/` leaves it. Each message the field publishes goes to `update`.
fn type_and_return(app: &mut App, text: &str) {
    type_keys(app, text, true);
}

/// Types `text` into the open cell field and stops, with no Return.
fn type_only(app: &mut App, text: &str) {
    type_keys(app, text, false);
}

fn type_keys(app: &mut App, text: &str, press_return: bool) {
    let renderer = crate::grid::test_renderer();
    let size = Size::new(200.0, 24.0);
    let viewport = Rectangle::with_size(size);
    let cursor = mouse::Cursor::Available(Point::new(500.0, 500.0));
    let limits = layout::Limits::new(Size::ZERO, size);
    let events: Vec<Event> = text
        .chars()
        .map(|c| key(Key::Character(c.to_string().into()), Some(&c.to_string())))
        .chain(press_return.then(|| key(Key::Named(Named::Enter), None)))
        .collect();
    let mut tree: Option<Tree> = None;
    for event in &events {
        let Some((_, editor)) = clip_actions::rename_editor(app) else {
            return;
        };
        let mut element = editor(size.width);
        let tree = match &mut tree {
            Some(tree) => {
                tree.diff(&element);
                tree
            }
            None => tree.insert(Tree::new(&element)),
        };
        let node = element.as_widget_mut().layout(tree, &renderer, &limits);
        if tree_is_fresh(event, &events) {
            let mut focus = operation::focusable::focus(clip_actions::rename_editor_id());
            let mut end =
                operation::text_input::move_cursor_to_end(clip_actions::rename_editor_id());
            for op in [&mut focus as &mut dyn Operation<()>, &mut end] {
                element
                    .as_widget_mut()
                    .operate(tree, Layout::new(&node), &renderer, op);
            }
        }
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        element.as_widget_mut().update(
            tree,
            event,
            Layout::new(&node),
            cursor,
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut shell,
            &viewport,
        );
        let captured = shell.is_event_captured();
        drop(shell);
        drop(element);
        drop(editor);
        for message in messages {
            let _ = update(app, message);
        }
        // Then the window hears the key, as `crate::window_event` hands it on: the app's own key
        // handling sees every press, told whether the field took it.
        let status = if captured {
            iced::event::Status::Captured
        } else {
            iced::event::Status::Ignored
        };
        if let Some(message) = crate::window_event(event.clone(), status) {
            let _ = update(app, message);
        }
    }
}

/// The first key: `/` has just focused the field with its cursor at the end.
fn tree_is_fresh(event: &Event, events: &[Event]) -> bool {
    std::ptr::eq(event, &events[0])
}

#[test]
fn slash_then_typing_then_return_makes_one_clip_with_one_lane_and_one_hit_in_one_undo_step() {
    let (mut app, track) = app();
    select(&mut app, track, 2);
    slash(&mut app);
    assert_eq!(
        app.clip_actions.renaming,
        Some(grid::Selection { track, slot: 2 })
    );
    assert_eq!(app.clip_actions.field, CellField::Message);
    assert_eq!(
        app.clip_actions.draft, "/",
        "the field opens holding the slash"
    );

    type_and_return(&mut app, "trig/gain 0 1 2000");

    assert_eq!(app.clip_actions.renaming, None, "Return closes the field");
    let clip = app.project().clip(track, 2).expect("Return made a clip");
    assert_eq!(clip.name, "", "the clip has no name");
    assert_eq!(
        clip.label(),
        "/trig/gain 0 1 2000",
        "it reads as its message"
    );
    assert!(!clip.looping, "Loop off: a typed cue sends once");
    assert_eq!(
        clip.length(),
        BeatTime::from_beats(4).unwrap(),
        "one 4/4 bar"
    );
    let [Lane::Message(lane)] = clip.lanes.as_slice() else {
        panic!("one message lane, got {:?}", clip.lanes);
    };
    assert_eq!(
        lane.block.arguments(),
        [
            OscArgument::Int(0),
            OscArgument::Int(1),
            OscArgument::Int(2000)
        ]
    );
    let [hit] = clip.events.as_slice() else {
        panic!("one hit, got {:?}", clip.events);
    };
    assert_eq!(hit.position, BeatTime::ZERO, "at 1.1.1");
    assert!(matches!(&hit.definition, HitRef::Message(key) if key == &lane.key));
    assert_eq!(app.selection.clip, Some(grid::Selection { track, slot: 2 }));

    assert_eq!(app.engine.undo_label(), Some("Create Clip"));
    app.engine.execute(Command::Undo).unwrap();
    app.snapshot = app.engine.snapshot();
    assert!(
        app.project().clip(track, 2).is_none(),
        "one undo step leaves the slot empty"
    );
    assert!(
        app.project().clip(track, 0).is_some(),
        "and nothing else undone"
    );
}

#[test]
fn a_refused_message_keeps_its_text_outlined_and_says_why_only_in_the_status_bar() {
    let (mut app, track) = app();
    select(&mut app, track, 1);
    slash(&mut app);
    type_and_return(&mut app, "trig/gain \"lfo sine 0.2");

    assert!(app.project().clip(track, 1).is_none());
    assert_eq!(
        app.clip_actions.renaming,
        Some(grid::Selection { track, slot: 1 })
    );
    assert_eq!(
        app.clip_actions.draft, "/trig/gain \"lfo sine 0.2",
        "the text stays"
    );
    assert!(app.clip_actions.refused, "with the invalid outline");
    assert_eq!(
        app.status.message(),
        Some("Message: the quote before lfo is never closed")
    );

    // Escape cancels and leaves the slot empty.
    let _ = update(&mut app, Message::CancelField);
    assert_eq!(app.clip_actions.renaming, None);
    assert!(!app.clip_actions.refused);
    assert!(app.project().clip(track, 1).is_none());
}

#[test]
fn clicking_away_from_a_refused_message_keeps_the_field_open_with_its_text() {
    let (mut app, track) = app();
    select(&mut app, track, 1);
    slash(&mut app);
    type_and_return(&mut app, "trig/gain \"lfo sine 0.2");
    assert!(app.clip_actions.refused);

    // A click on another slot commits the draft first, as it keeps a typed name.
    let _ = update(&mut app, Message::Grid(grid::Action::Select(track, 2)));
    assert_eq!(
        app.clip_actions.renaming,
        Some(grid::Selection { track, slot: 1 }),
        "the field stays open on the slot it was typed for"
    );
    assert_eq!(app.clip_actions.draft, "/trig/gain \"lfo sine 0.2");
    assert!(app.clip_actions.refused, "still outlined");
    assert_eq!(
        app.status.message(),
        Some("Message: the quote before lfo is never closed")
    );
    assert!(app.project().clip(track, 1).is_none());
}

#[test]
fn the_invalid_outline_clears_as_soon_as_the_text_changes() {
    let (mut app, track) = app();
    select(&mut app, track, 1);
    slash(&mut app);
    type_and_return(&mut app, "trig/gain \"lfo");
    assert!(app.clip_actions.refused);

    // Typing through the real field: one more character, no Return.
    type_only(&mut app, "x");
    assert_eq!(app.clip_actions.draft, "/trig/gain \"lfox");
    assert!(
        !app.clip_actions.refused,
        "changed text has not been refused yet"
    );
    assert!(
        app.clip_actions.renaming.is_some(),
        "and the field stays open"
    );
}

#[test]
fn nothing_typed_past_the_slash_leaves_the_slot_empty() {
    let (mut app, track) = app();
    select(&mut app, track, 1);
    slash(&mut app);
    type_and_return(&mut app, "");
    assert_eq!(app.clip_actions.renaming, None);
    assert!(app.project().clip(track, 1).is_none());
    assert_eq!(
        app.status.errors_reported(),
        0,
        "an empty field is no error"
    );
}

#[test]
fn slash_opens_nothing_on_a_clip_or_outside_the_grid() {
    let (mut app, track) = app();
    select(&mut app, track, 0);
    slash(&mut app);
    assert_eq!(
        app.clip_actions.renaming, None,
        "a clip is renamed with ⌘R, not /"
    );

    select(&mut app, track, 1);
    app.focus = crate::focus::Focus::Detail;
    slash(&mut app);
    assert_eq!(
        app.clip_actions.renaming, None,
        "the grid takes / only while focused"
    );
}

#[test]
fn undo_mid_message_drops_it_as_escape_does() {
    let (mut app, track) = app();
    select(&mut app, track, 1);
    slash(&mut app);
    type_and_return(&mut app, "trig \"x");
    assert!(app.clip_actions.refused);
    // ⌘Z runs even in a field, and drops the open draft first, as Escape does.
    let _ = update(
        &mut app,
        Message::KeyPressed {
            key: Key::Character("z".into()),
            modifiers: Modifiers::COMMAND,
            repeat: false,
            ignored: false,
        },
    );
    assert_eq!(app.clip_actions.renaming, None);
    assert_eq!(app.clip_actions.field, CellField::Name);
    assert!(!app.clip_actions.refused);
    assert!(app.project().clip(track, 1).is_none(), "nothing was made");
}

/// The brief asked whether a Key Map mapping on `/` takes the key before the grid sees it. It
/// does: the window's key gate (`control/key_gate.rs`) runs mapped keys before any widget or
/// window subscription, outside a focused field, and captures the event, so the grid's `/`
/// never arrives. A mapped `/` stays the person's mapping, as every other mapped character is.
#[test]
fn a_key_map_mapping_on_slash_takes_the_key_before_the_grid() {
    use qtable_engine::edit::{MappingEdit, ProjectEdit};
    use qtable_engine::model::{ControlRef, KeyName, KeySource, Source};
    let (mut app, track) = app();
    let slash = Key::Character("/".into());
    assert!(!crate::map_mode::keys::captures(
        &app,
        &slash,
        &slash,
        Modifiers::NONE,
        true
    ));
    let scene = app.project().scenes[1].id;
    let added = crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::EditMapping(MappingEdit::Add {
            source: Source::Key(KeySource {
                key: KeyName("/".into()),
            }),
            control: ControlRef::ClipSlot { track, scene },
            min: 0.0,
            max: 1.0,
        })),
    );
    assert!(added);
    assert!(crate::map_mode::keys::captures(
        &app,
        &slash,
        &slash,
        Modifiers::NONE,
        true
    ));
}

/// A refused message is still open on slot 1 after a click elsewhere.
fn refused_message_left_open(app: &mut App, track: TrackId) {
    select(app, track, 1);
    slash(app);
    type_and_return(app, "x \"");
    let _ = update(app, Message::Grid(grid::Action::Select(track, 2)));
    assert_eq!(app.clip_actions.field, CellField::Message);
    assert!(
        app.clip_actions.refused,
        "the refused message is still open"
    );
}

#[test]
fn rename_from_the_context_menu_renames_while_a_refused_message_is_left_open() {
    let (mut app, track) = app();
    refused_message_left_open(&mut app, track);

    app.cursor = Point::new(120.0, 80.0);
    let _ = update(&mut app, Message::Grid(grid::Action::ContextMenu(track, 0)));
    let _ = update(&mut app, Message::Edit(EditMessage::BeginRenameClip));
    assert_eq!(
        app.clip_actions.renaming,
        Some(grid::Selection { track, slot: 0 })
    );
    assert_eq!(app.clip_actions.field, CellField::Name, "a name field");
    assert!(!app.clip_actions.refused, "with no outline");

    app.clip_actions.draft.clear();
    type_and_return(&mut app, "Intro");
    assert_eq!(
        app.project().clip(track, 0).map(|clip| clip.name.as_str()),
        Some("Intro"),
        "Return renames the clip"
    );
    assert_eq!(app.clip_actions.renaming, None);
    assert!(app.project().clip(track, 1).is_none(), "and makes no clip");
}

#[test]
fn delete_from_the_context_menu_closes_a_refused_message_left_open() {
    let (mut app, track) = app();
    refused_message_left_open(&mut app, track);

    app.cursor = Point::new(120.0, 80.0);
    let _ = update(&mut app, Message::Grid(grid::Action::ContextMenu(track, 0)));
    let _ = update(&mut app, Message::Edit(EditMessage::DeleteSelectedClip));
    assert!(
        app.project().clip(track, 0).is_none(),
        "the clip is deleted"
    );
    assert_eq!(app.clip_actions.renaming, None);
    assert_eq!(
        app.clip_actions.field,
        CellField::Name,
        "the next field opens as a name"
    );
    assert!(!app.clip_actions.refused);
}

/// One clip track routed to an output at `port`, three empty slots, the grid focused.
fn app_sending_to(port: u16) -> (App, TrackId) {
    use qtable_engine::model::{Route, Scene, SceneId, Track};
    let (track, output) = (TrackId(1), TrackId(100));
    let mut cues = Track::new(track, "Cues", 3);
    cues.route = Route::Outputs(vec![output]);
    let project = Project {
        tracks: vec![cues],
        outputs: vec![Track::new_output(output, "A", "127.0.0.1", port)],
        scenes: (1..=3)
            .map(|id| Scene {
                id: SceneId(id),
                name: String::new(),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        ..Project::default()
    };
    let engine = Engine::new(project).expect("engine starts");
    let mut app = App::new(engine, String::new(), None);
    app.focus = crate::focus::Focus::Grid;
    (app, track)
}

/// The box a sent `/<box>/debug/id` names.
fn picked_box(address: &str) -> u32 {
    let picked = address
        .strip_prefix('/')
        .and_then(|rest| rest.strip_suffix("/debug/id"))
        .unwrap_or_else(|| panic!("{address} is not /<box>/debug/id"));
    picked
        .parse()
        .unwrap_or_else(|_| panic!("{address} names no box"))
}

/// The message typed straight into a slot (decided 2026-12-15) takes an expression as the Message
/// field does: `{`, `}`, `(` and `)` reach the real field with Shift, past every key the app
/// handles, and the clip it makes sends to a box picked from the set.
#[test]
fn an_expression_typed_into_an_empty_slot_makes_a_clip_that_sends_to_a_picked_box() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let (mut app, track) = app_sending_to(receiver.addr().port());
    select(&mut app, track, 1);
    slash(&mut app);
    type_and_return(&mut app, "{pick(0..48)}/debug/id 1");
    assert_eq!(
        app.status.errors_reported(),
        0,
        "{:?}",
        app.status.message()
    );
    assert_eq!(app.clip_actions.renaming, None, "Return closes the field");
    let clip = app.project().clip(track, 1).expect("Return made a clip");
    assert_eq!(
        clip.label(),
        "/{pick(0..48)}/debug/id 1",
        "it reads as typed"
    );
    let [Lane::Message(lane)] = clip.lanes.as_slice() else {
        panic!("one message lane, got {:?}", clip.lanes);
    };
    assert_eq!(
        lane.block
            .first_message()
            .unwrap()
            .path
            .expressions()
            .map(|e| e.text())
            .collect::<Vec<_>>(),
        ["pick(0..48)"],
        "the braces hold an expression, not text"
    );
    assert_eq!(lane.block.arguments(), [OscArgument::Int(1)]);

    app.engine
        .execute(Command::LaunchClip { track, slot: 1 })
        .unwrap();
    let packets = receiver
        .wait_for_messages(1, std::time::Duration::from_secs(3))
        .unwrap();
    let (_, message) = &packets[0];
    assert!(picked_box(&message.addr) <= 48, "{}", message.addr);
    assert_eq!(message.args, [qtable_engine::sent::OscType::Int(1)]);
}

/// The first expression tried in a slot, on 2026-12-15: a bare set in braces is Fill's spelling, so the slot refuses
/// it and the status bar offers the same set inside `pick`.
#[test]
fn a_bare_set_typed_into_a_slot_is_refused_with_a_hint_to_pick_from_it() {
    let (mut app, track) = app();
    select(&mut app, track, 1);
    slash(&mut app);
    type_and_return(&mut app, "{0..49}/debug/id");
    assert!(app.project().clip(track, 1).is_none());
    assert!(app.clip_actions.refused, "outlined, with its text kept");
    assert_eq!(app.clip_actions.draft, "/{0..49}/debug/id");
    assert_eq!(
        app.status.message(),
        Some("Message: braces in a message hold an expression: {pick(0..49)}")
    );
}
