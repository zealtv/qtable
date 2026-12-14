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
        modifiers: Modifiers::NONE,
        text: text.map(Into::into),
        repeat: false,
    })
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
        drop(shell);
        drop(element);
        drop(editor);
        for message in messages {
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
        lane.arguments,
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
