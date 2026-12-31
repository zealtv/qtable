//! The Triggers face through the real app: the face is built as the chain builds it and kept in a
//! retained widget tree, input events go to its widgets, what they publish goes through `update`,
//! and the window subscription's own message for each event follows, as iced delivers them.
//! Sends are read from a UDP receiver behind the track's output.
use super::mapped::{range_text, readout, sources};
use super::view::row_label;
use super::*;
use crate::control_focus::View;
use crate::control_focus::test_registry::rectangles_in;
use crate::drafts::ControlId;
use crate::info::Subject;
use iced::advanced::{Layout, Shell, layout, widget::Tree};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::{Event, Point, Rectangle, Size, mouse};
use qtable_engine::edit::NewTriggerRow;
use qtable_engine::engine::Engine;
use qtable_engine::model::{ControlRef, MidiMessage, MidiSource, Route, Source, Track};
use qtable_engine::sent::OscType;
use qtable_test_support::TestReceiver;
use std::time::Duration;

const TRACK: TrackId = TrackId(1);
const SIZE: Size = Size::new(
    700.0,
    detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_HEIGHT,
);

/// Track 1, path `/t`, routed to an output `/out` on `port`, with a Triggers device added as the
/// Browser adds one, its Path `/lx` and three rows: `/go 1`, "Blackout" `abs /lx/blackout 1`, and
/// `/bang`. The track is selected, so the chain shows it. Returns the device and its row keys.
pub(super) fn app(port: u16) -> (App, DeviceId, Vec<EntryKey>) {
    let mut project = crate::files::new_project();
    let mut output = Track::new_output(TrackId(2), "Out", "127.0.0.1", port);
    output.path = qtable_engine::model::Path::new("/out").unwrap();
    project.outputs.push(output);
    project.tracks[0].route = Route::single(TrackId(2));
    project.tracks[0].path = qtable_engine::model::Path::new("/t").unwrap();
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(TRACK, false)),
    );
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddDevice {
            track: TRACK,
            kind: qtable_engine::model::NewDevice::Triggers,
            at: None,
        }),
    ));
    let id = app.project().track(TRACK).unwrap().devices[0].id;
    for edit in [
        TriggersEdit::SetPath("/lx".into()),
        TriggersEdit::Add {
            before: None,
            rows: vec![
                NewTriggerRow::message("/go 1"),
                NewTriggerRow {
                    name: "Blackout".into(),
                    text: "abs /lx/blackout 1".into(),
                },
                NewTriggerRow::message("/bang"),
            ],
        },
    ] {
        assert!(run(&mut app, id, edit, None, "test"));
    }
    super::super::reconcile(&mut app);
    // The setup is a step of its own, apart from what a test then does.
    crate::gesture_steps::boundary(&mut app);
    let keys = keys_of(&app_list(&app, id));
    (app, id, keys)
}

fn app_list(app: &App, id: DeviceId) -> TriggersDevice {
    list(app, id).unwrap().1.clone()
}

fn undo(app: &mut App) {
    app.engine.execute(Command::Undo).unwrap();
}

fn keys_of(list: &TriggersDevice) -> Vec<EntryKey> {
    list.entries.iter().map(|r| r.key.clone()).collect()
}

fn texts(app: &App, id: DeviceId) -> Vec<String> {
    app_list(app, id)
        .entries
        .iter()
        .map(TriggerRow::text)
        .collect()
}

pub(super) fn expand(app: &mut App, id: DeviceId, expanded: bool) {
    assert!(crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device: id,
            expanded
        }),
    ));
}

fn key_event(key: Key, text: Option<&str>) -> Event {
    key_event_with(key, text, Modifiers::NONE)
}

fn key_event_with(key: Key, text: Option<&str>, modifiers: Modifiers) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers,
        text: text.map(Into::into),
        repeat: false,
    })
}

fn key_release(key: Key) -> Event {
    key_release_with(key, Modifiers::NONE)
}

fn key_release_with(key: Key, modifiers: Modifiers) -> Event {
    Event::Keyboard(keyboard::Event::KeyReleased {
        key: key.clone(),
        modified_key: key,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers,
    })
}

/// The system clipboard as the face's fields read it.
struct TextClipboard(String);

impl iced::advanced::Clipboard for TextClipboard {
    fn read(&self, _: iced::advanced::clipboard::Kind) -> Option<String> {
        Some(self.0.clone())
    }
    fn write(&mut self, _: iced::advanced::clipboard::Kind, contents: String) {
        self.0 = contents;
    }
}

/// The device as the chain builds it, kept across events like a window's widget tree.
#[derive(Default)]
struct Face {
    tree: Option<Tree>,
    /// What the system clipboard holds.
    clipboard: String,
    /// Whether the window subscription's message for the last event asked for work (a task).
    asked: bool,
}

impl Face {
    fn rects(app: &App, id: DeviceId) -> Vec<(ControlId, Rectangle)> {
        let mut element =
            super::super::frame::device(app, app.project().device(id).unwrap().1, View::Track);
        rectangles_in(&mut element, SIZE)
    }

    fn rect(app: &App, id: DeviceId, control: ControlId) -> Rectangle {
        Self::rects(app, id)
            .into_iter()
            .find(|(found, _)| *found == control)
            .unwrap_or_else(|| panic!("{control:?} is on the face"))
            .1
    }

    fn fire_rect(app: &App, id: DeviceId, index: usize) -> Rectangle {
        Self::rect(
            app,
            id,
            ControlId::field_action(View::Track, key(id, TriggersField::Fire(index)), "fire"),
        )
    }

    /// The middle of a row's text, right of its number.
    fn text_point(app: &App, id: DeviceId, index: usize) -> Point {
        let fire = Self::fire_rect(app, id, index);
        Point::new(fire.x + fire.width + 30.0, fire.center_y())
    }

    fn event(&mut self, app: &mut App, id: DeviceId, event: Event, point: Point) {
        let renderer = crate::grid::test_renderer();
        let (messages, captured) = {
            let mut element = Self::window(app, id);
            let tree = self.tree.get_or_insert_with(|| Tree::new(&element));
            tree.diff(&element);
            let node = element.as_widget_mut().layout(
                tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, SIZE),
            );
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            element.as_widget_mut().update(
                tree,
                &event,
                Layout::new(&node),
                mouse::Cursor::Available(point),
                &renderer,
                &mut TextClipboard(self.clipboard.clone()),
                &mut shell,
                &Rectangle::with_size(SIZE),
            );
            let captured = shell.is_event_captured();
            (messages, captured)
        };
        for message in messages {
            // A line key's task moves the keyboard to a line, as the window runs it.
            let line = match &message {
                Message::Device(ChainAction::Triggers(Action::Lines(draft, _, line))) => {
                    Some((*draft, *line))
                }
                _ => None,
            };
            let task = crate::update::update(app, message);
            // A refused paste asks for no move.
            if let Some((draft, line)) = line.filter(|_| task.units() > 0) {
                let input = crate::block_lines::input_id(draft, line);
                let mut focus =
                    iced::advanced::widget::operation::focusable::focus::<Message>(input.clone());
                self.operate(app, id, &mut focus);
                let mut end = iced::advanced::widget::operation::text_input::move_cursor_to_end::<
                    Message,
                >(input);
                self.operate(app, id, &mut end);
            }
        }
        let status = if captured {
            iced::event::Status::Captured
        } else {
            iced::event::Status::Ignored
        };
        self.asked = crate::window_event(event, status)
            .is_some_and(|message| crate::update::update(app, message).units() > 0);
    }

    /// The face wrapped as the window is, so a mapped key reaches Map Mode as it does in the app.
    fn window(app: &App, id: DeviceId) -> iced::Element<'_, Message> {
        let device =
            super::super::frame::device(app, app.project().device(id).unwrap().1, View::Track);
        crate::view::keyed(app, device)
    }

    /// Runs `operation` over the face as last laid out, keeping the tree, as a task's would.
    fn operate(
        &mut self,
        app: &App,
        id: DeviceId,
        operation: &mut dyn iced::advanced::widget::Operation<Message>,
    ) {
        let renderer = crate::grid::test_renderer();
        let mut element = Self::window(app, id);
        let tree = self.tree.get_or_insert_with(|| Tree::new(&element));
        tree.diff(&element);
        let node =
            element
                .as_widget_mut()
                .layout(tree, &renderer, &layout::Limits::new(Size::ZERO, SIZE));
        element.as_widget_mut().operate(
            tree,
            Layout::new(&node),
            &renderer,
            &mut iced::advanced::widget::operation::black_box(operation),
        );
    }

    fn press(&mut self, app: &mut App, id: DeviceId, at: Point) {
        self.event(
            app,
            id,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            at,
        );
    }

    fn release(&mut self, app: &mut App, id: DeviceId, at: Point) {
        self.event(
            app,
            id,
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            at,
        );
    }

    fn click(&mut self, app: &mut App, id: DeviceId, at: Point) {
        self.press(app, id, at);
        self.release(app, id, at);
    }

    fn move_to(&mut self, app: &mut App, id: DeviceId, at: Point) {
        self.event(
            app,
            id,
            Event::Mouse(mouse::Event::CursorMoved { position: at }),
            at,
        );
    }

    /// A key pressed and released, as a keyboard sends them: the release ends an undo span.
    fn key(&mut self, app: &mut App, id: DeviceId, key: Key, text: Option<&str>) {
        self.event(app, id, key_event(key.clone(), text), Point::ORIGIN);
        self.event(app, id, key_release(key), Point::ORIGIN);
    }

    fn type_text(&mut self, app: &mut App, id: DeviceId, text: &str) {
        for c in text.chars() {
            let c = c.to_string();
            self.key(app, id, Key::Character(c.as_str().into()), Some(&c));
        }
    }

    fn enter(&mut self, app: &mut App, id: DeviceId) {
        self.key(app, id, Key::Named(Named::Enter), None);
    }

    /// Shift-Return as a keyboard sends it.
    fn shift_return(&mut self, app: &mut App, id: DeviceId) {
        let enter = Key::Named(Named::Enter);
        let press = key_event_with(enter.clone(), Some("\r"), Modifiers::SHIFT);
        self.event(app, id, press, Point::ORIGIN);
        self.event(
            app,
            id,
            key_release_with(enter, Modifiers::SHIFT),
            Point::ORIGIN,
        );
    }

    /// Cmd+V as a keyboard sends it, with `clipboard` on the system clipboard: a focused field
    /// pastes it as one line. Where the key asks to read the clipboard whole for `draft`, its
    /// text then arrives as that read's message, through the app's update. Returns whether it
    /// asked.
    fn paste(&mut self, app: &mut App, id: DeviceId, clipboard: &str, draft: DraftKey) -> bool {
        self.clipboard = clipboard.to_owned();
        let command = Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::COMMAND));
        self.event(app, id, command, Point::ORIGIN);
        let v = Key::Character("v".into());
        let press = key_event_with(v.clone(), Some("v"), Modifiers::COMMAND);
        self.event(app, id, press, Point::ORIGIN);
        let asked = self.asked;
        if asked {
            let read = msg(Action::Paste(draft, Some(clipboard.to_owned())));
            let _ = crate::update::update(app, read);
        }
        self.event(
            app,
            id,
            key_release_with(v, Modifiers::COMMAND),
            Point::ORIGIN,
        );
        let none = Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::NONE));
        self.event(app, id, none, Point::ORIGIN);
        asked
    }

    fn backspace(&mut self, app: &mut App, id: DeviceId, times: usize) {
        for _ in 0..times {
            self.key(app, id, Key::Named(Named::Backspace), None);
        }
    }
}

/// The next message the receiver takes, as its address and arguments.
fn sent(receiver: &TestReceiver) -> (String, Vec<OscType>) {
    let (_, message) = receiver
        .wait_for_messages(1, Duration::from_secs(2))
        .unwrap()
        .remove(0);
    (message.addr, message.args)
}

#[test]
fn the_face_is_wider_expanded_than_collapsed() {
    let (mut app, id, _) = app(9000);
    expand(&mut app, id, false);
    let device = app.project().device(id).unwrap().1;
    assert_eq!(width(device), 248.0);
    assert_eq!(
        super::super::width(device, &app.project().definitions),
        248.0
    );
    expand(&mut app, id, true);
    assert_eq!(width(app.project().device(id).unwrap().1), 420.0);
}

#[test]
fn a_row_fires_through_the_paths_and_lights() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut app, id, keys) = app(receiver.addr().port());
    expand(&mut app, id, false);
    let mut face = Face::default();
    let at = Face::fire_rect(&app, id, 0);
    face.click(&mut app, id, at.center());
    assert_eq!(
        sent(&receiver),
        ("/out/t/lx/go".to_owned(), vec![OscType::Int(1)])
    );
    let event = EventRef {
        device: id,
        key: keys[0].clone(),
    };
    assert!(
        app.event_feedback
            .lit(TRACK, &event, std::time::Instant::now())
    );
    // The absolute row ignores every Path.
    let at = Face::fire_rect(&app, id, 1);
    face.click(&mut app, id, at.center());
    assert_eq!(
        sent(&receiver),
        ("/lx/blackout".to_owned(), vec![OscType::Int(1)])
    );
    // Neither press selects its row or picks it up.
    assert_eq!(selected(&app, id), None);
    assert!(app.device_chain.entry_drag.is_none());
}

/// Map Mode lights each row's number, learns a note for one row and a key for another, and once
/// it is off the note and the key each fire their row. The Note column reads out both.
#[test]
fn a_mapped_note_and_a_mapped_key_each_fire_their_row() {
    use crate::map_mode::Action as Map;
    let receiver = TestReceiver::bind().unwrap();
    let (mut app, id, keys) = app(receiver.addr().port());
    expand(&mut app, id, false);
    let control = |at: usize| ControlRef::Event {
        track: TRACK,
        event: EventRef {
            device: id,
            key: keys[at].clone(),
        },
    };
    let map = |app: &mut App, action: Map| {
        let _ = crate::update::update(app, Message::Map(action));
    };
    let midi = |app: &mut App, bytes: [u8; 3]| {
        app.remote.ingress.push(
            qtable_remote::Endpoint::Midi {
                id: "test".into(),
                name: "Controller".into(),
            },
            qtable_remote::Input::Midi(bytes.to_vec().into_boxed_slice()),
        );
        let _ = crate::update::update(app, Message::Remote(crate::remote::Action::Wake));
    };
    let mut face = Face::default();
    let mut press_key = |app: &mut App| face.key(app, id, Key::Character("b".into()), Some("b"));

    // MIDI: every number lights in Map Mode; the third row learns note 36 (C1).
    map(&mut app, Map::Toggle);
    let declared: Vec<_> = crate::control::map_layer::collect(|operation| {
        let mut element =
            super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
        let renderer = crate::grid::test_renderer();
        let mut tree = Tree::new(&element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, SIZE),
        );
        element
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, operation);
    })
    .into_iter()
    .map(|(_, control)| control)
    .collect();
    for at in 0..3 {
        assert!(declared.contains(&control(at)), "row {at} lights");
    }
    map(&mut app, Map::Pick(control(2)));
    midi(&mut app, [0x90, 36, 100]);
    map(&mut app, Map::Toggle);
    assert_eq!(app.project().mappings.len(), 1);

    // Keys: the second row learns `b`.
    map(&mut app, Map::ToggleKey);
    map(&mut app, Map::Pick(control(1)));
    press_key(&mut app);
    map(&mut app, Map::ToggleKey);
    assert_eq!(
        app.project().mappings.len(),
        2,
        "{:?}",
        app.status.message()
    );
    let readouts: Vec<_> = keys
        .iter()
        .map(|row| {
            sources(app.project(), TRACK, row, id)
                .first()
                .map(readout)
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(readouts, ["", "Key b", "C1"]);

    // Out of Map Mode the note fires the third row, and the key the second.
    midi(&mut app, [0x90, 36, 100]);
    assert_eq!(sent(&receiver), ("/out/t/lx/bang".to_owned(), vec![]));
    press_key(&mut app);
    assert_eq!(
        sent(&receiver),
        ("/lx/blackout".to_owned(), vec![OscType::Int(1)])
    );
}

#[test]
fn typing_at_the_foot_adds_rows_one_return_each_and_keeps_the_keyboard() {
    let (mut app, id, _) = app(9000);
    let mut face = Face::default();
    let new = ControlId::field(View::Track, key(id, TriggersField::Message));
    let at = Face::rect(&app, id, new).center();
    face.click(&mut app, id, at);
    face.type_text(&mut app, id, "/cue 4");
    face.enter(&mut app, id);
    assert_eq!(
        texts(&app, id),
        ["/go 1", "abs /lx/blackout 1", "/bang", "/cue 4"]
    );
    assert_eq!(selected(&app, id), None, "the new row waits for the next");
    assert!(app.drafts.values.is_empty(), "{:?}", app.drafts.values);
    // The Enter that followed kept the keyboard: nothing is left to keep it for the next one.
    assert!(!app.device_chain.triggers.keep_typing);
    let at = Face::rect(&app, id, new).center();
    face.click(&mut app, id, at);
    face.type_text(&mut app, id, "/cue 5");
    face.enter(&mut app, id);
    assert_eq!(texts(&app, id).len(), 5);
    // Submitting alone leaves the flag for the Enter that follows it, which takes it once.
    crate::gesture_steps::boundary(&mut app);
    let _ = update(
        &mut app,
        Action::Draft(key(id, TriggersField::Message), "/cue 6".into()),
    );
    let _ = update(&mut app, Action::Submit(key(id, TriggersField::Message)));
    assert!(app.device_chain.triggers.keep_typing, "Return added a row");
    assert!(keeps_typing(&mut app));
    assert!(!keeps_typing(&mut app), "once");
    assert_eq!(texts(&app, id).len(), 6);
    // One undo takes one row back.
    undo(&mut app);
    assert_eq!(texts(&app, id).len(), 5);
    undo(&mut app);
    assert_eq!(texts(&app, id).len(), 4);
    // A refused message keeps its text, outlined, and says why in the status bar.
    let _ = update(
        &mut app,
        Action::Draft(key(id, TriggersField::Message), "no slash".into()),
    );
    let _ = update(&mut app, Action::Submit(key(id, TriggersField::Message)));
    assert_eq!(texts(&app, id).len(), 4);
    assert!(!app.device_chain.triggers.keep_typing);
    assert!(
        app.drafts
            .errors
            .contains_key(&key(id, TriggersField::Message))
    );
    assert!(
        app.status
            .message()
            .is_some_and(|m| m.starts_with("Message: ")),
        "{:?}",
        app.status.message()
    );
}

#[test]
fn a_selected_row_types_its_name_and_message_in_place() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut app, id, keys) = app(receiver.addr().port());
    let mut face = Face::default();
    let name = ControlId::field(View::Track, key(id, TriggersField::Name));
    assert!(
        !Face::rects(&app, id).iter().any(|(c, _)| *c == name),
        "no row selected: no Name field"
    );
    let at = Face::text_point(&app, id, 0);
    face.click(&mut app, id, at);
    assert_eq!(selected(&app, id), Some(keys[0].clone()));
    assert_eq!(app.selection.devices, vec![id]);
    // The row's own fields replace its text: retype it, then name it.
    let message = ControlId::field(View::Track, key(id, TriggersField::Message));
    let at = Face::rect(&app, id, message).center();
    face.click(&mut app, id, at);
    face.backspace(&mut app, id, 10);
    face.type_text(&mut app, id, "/go 2");
    face.enter(&mut app, id);
    assert_eq!(texts(&app, id)[0], "/go 2");
    assert!(
        !app.device_chain.triggers.keep_typing,
        "a change keeps no keyboard"
    );
    let at = Face::rect(&app, id, name).center();
    face.click(&mut app, id, at);
    face.type_text(&mut app, id, "Go");
    face.enter(&mut app, id);
    let list = app_list(&app, id);
    assert_eq!(list.entries[0].name, "Go");
    assert_eq!(list.entries[0].key, keys[0], "the key stays");
    // The fire button sends what the row holds now.
    let at = Face::fire_rect(&app, id, 0);
    face.click(&mut app, id, at.center());
    assert_eq!(
        sent(&receiver),
        ("/out/t/lx/go".to_owned(), vec![OscType::Int(2)])
    );
    // A press on the prompt at the foot leaves the row for a new one.
    let path = Face::rect(
        &app,
        id,
        ControlId::field(View::Track, key(id, TriggersField::Path)),
    );
    let below = Point::new(path.x + path.width + 40.0, path.center_y());
    face.click(&mut app, id, below);
    assert_eq!(selected(&app, id), None);
}

#[test]
fn the_device_path_types_at_the_foot_and_refuses_a_brace() {
    let (mut app, id, _) = app(9000);
    let path = key(id, TriggersField::Path);
    let mut face = Face::default();
    let at = Face::rect(&app, id, ControlId::field(View::Track, path)).center();
    face.click(&mut app, id, at);
    face.backspace(&mut app, id, 5);
    face.type_text(&mut app, id, "stage");
    face.enter(&mut app, id);
    assert_eq!(app_list(&app, id).path.as_str(), "/stage");
    let _ = update(&mut app, Action::Draft(path, "/{box}".into()));
    let _ = update(&mut app, Action::Submit(path));
    assert_eq!(app_list(&app, id).path.as_str(), "/stage");
    assert!(app.drafts.errors.contains_key(&path));
    assert!(
        app.status
            .message()
            .is_some_and(|m| m.starts_with("Path: ")),
        "{:?}",
        app.status.message()
    );
    // The Info View lists the addresses the device's Path reaches.
    assert_eq!(
        crate::info::addresses(app.project(), &Subject::DevicePath(TRACK, id)),
        Some(vec!["Out: /out/t/stage".to_owned()])
    );
}

/// Dragging a row's text while expanded moves the row, as one undo step; a press alone selects.
#[test]
fn dragging_a_row_moves_it_in_one_step() {
    let (mut app, id, keys) = app(9000);
    let mut face = Face::default();
    let first = Face::text_point(&app, id, 0);
    let third = Face::text_point(&app, id, 2);
    face.press(&mut app, id, first);
    face.move_to(&mut app, id, Point::new(third.x, third.y + 3.0));
    face.move_to(&mut app, id, Point::new(third.x, third.y + 4.0));
    let drag = app.device_chain.entry_drag.as_ref().unwrap();
    assert!(drag.moved);
    assert_eq!(
        drag.over,
        Some(Landing {
            beside: keys[2].clone(),
            after: true
        })
    );
    face.release(&mut app, id, third);
    assert!(app.device_chain.entry_drag.is_none());
    assert_eq!(
        keys_of(&app_list(&app, id)),
        [keys[1].clone(), keys[2].clone(), keys[0].clone()]
    );
    assert_eq!(selected(&app, id), Some(keys[0].clone()));
    undo(&mut app);
    assert_eq!(keys_of(&app_list(&app, id)), keys);
    // Landing just before or after itself moves nothing.
    let list = app_list(&app, id);
    for (beside, after) in [(0, false), (0, true), (1, false)] {
        let landing = Landing {
            beside: keys[beside].clone(),
            after,
        };
        assert_eq!(destination(&list, &keys[0], &landing), None);
    }
    let landing = Landing {
        beside: keys[2].clone(),
        after: false,
    };
    assert_eq!(
        destination(&list, &keys[0], &landing),
        Some(Some(keys[2].clone()))
    );
}

/// The list's scroll offset and its viewport's height in `face`'s retained tree, as its
/// scrollable reports them.
fn list_view(face: &mut Face, app: &App, id: DeviceId) -> (f32, f32) {
    struct Offset(iced::widget::Id, Option<(f32, f32)>);
    impl iced::advanced::widget::Operation<Message> for Offset {
        fn traverse(
            &mut self,
            children: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<Message>),
        ) {
            children(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&iced::widget::Id>,
            bounds: Rectangle,
            _: Rectangle,
            translation: iced::Vector,
            _: &mut dyn iced::advanced::widget::operation::Scrollable,
        ) {
            if id == Some(&self.0) {
                self.1 = Some((translation.y, bounds.height));
            }
        }
    }
    let mut offset = Offset(scroll_id(id), None);
    face.operate(app, id, &mut offset);
    offset.1.expect("the list scrolls")
}

/// Arrow keys and a clip's hit scroll the list just enough to show the row they select: the
/// list shows about seven of its rows.
#[test]
fn a_row_selected_by_the_keyboard_or_a_clips_hit_scrolls_into_view() {
    let (mut app, id, _) = app(9000);
    assert!(run(
        &mut app,
        id,
        TriggersEdit::Add {
            before: None,
            rows: (0..17)
                .map(|n| NewTriggerRow::message(format!("/more {n}")))
                .collect(),
        },
        None,
        "test",
    ));
    let keys: Vec<EntryKey> = keys_of(&app_list(&app, id));
    assert_eq!(keys.len(), 20);
    let mut face = Face::default();
    // Row spans are where the face draws its rows.
    let first = Face::fire_rect(&app, id, 0);
    for index in [1, 2, 5] {
        let (top, height) = row_span(&app, id, index);
        let fire = Face::fire_rect(&app, id, index);
        assert_eq!(
            (fire.y - first.y, fire.height),
            (top, height),
            "row {index}"
        );
    }
    let at = Face::text_point(&app, id, 0);
    face.click(&mut app, id, at);
    app.focus = crate::focus::Focus::Detail;
    assert_eq!(list_view(&mut face, &app, id).0, 0.0);
    for _ in 0..12 {
        assert!(super::super::keyboard(&mut app, &Key::Named(Named::ArrowDown), true).is_some());
        if let Some(mut reveal) = revealing(&mut app) {
            face.operate(&app, id, &mut reveal);
        }
    }
    assert_eq!(selected(&app, id), Some(keys[12].clone()));
    // Down moved the list only as far as row 13 needed: its bottom at the viewport's.
    let (top, height) = row_span(&app, id, 12);
    let (offset, room) = list_view(&mut face, &app, id);
    assert!(room < top, "the list shows fewer rows than it holds");
    assert_eq!(offset, top + height - room);
    // A clip's hit of row 1 brings it back to the top.
    show_row(&mut app, id, keys[0].clone());
    let mut reveal = revealing(&mut app).expect("the clip's hit asks for its row");
    face.operate(&app, id, &mut reveal);
    assert_eq!(list_view(&mut face, &app, id).0, 0.0);
    // The same row again asks nothing; the request is taken once.
    show_row(&mut app, id, keys[0].clone());
    assert!(revealing(&mut app).is_none());
    assert!(app.device_chain.triggers.reveal.is_none());
}

#[test]
fn arrows_move_the_selection_and_delete_removes_the_row_with_its_mapping() {
    let (mut app, id, keys) = app(9000);
    let mut face = Face::default();
    let at = Face::text_point(&app, id, 0);
    face.click(&mut app, id, at);
    app.focus = crate::focus::Focus::Detail;
    let arrow = |app: &mut App, named| {
        assert!(super::super::keyboard(app, &Key::Named(named), true).is_some());
    };
    arrow(&mut app, Named::ArrowDown);
    arrow(&mut app, Named::ArrowDown);
    arrow(&mut app, Named::ArrowDown);
    assert_eq!(
        selected(&app, id),
        Some(keys[2].clone()),
        "stops at the end"
    );
    arrow(&mut app, Named::ArrowUp);
    assert_eq!(selected(&app, id), Some(keys[1].clone()));
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::EditMapping(
            qtable_engine::edit::MappingEdit::Add {
                source: Source::Key(qtable_engine::model::KeySource {
                    key: qtable_engine::model::KeyName("b".into()),
                }),
                control: ControlRef::Event {
                    track: TRACK,
                    event: EventRef {
                        device: id,
                        key: keys[1].clone(),
                    },
                },
                min: 0.0,
                max: 1.0,
            }
        )),
    ));
    let _ = super::super::shortcut(&mut app, crate::clip_shortcuts::Shortcut::Delete);
    assert_eq!(
        keys_of(&app_list(&app, id)),
        [keys[0].clone(), keys[2].clone()]
    );
    assert!(app.project().mappings.is_empty());
    assert!(
        app.project().track(TRACK).unwrap().device(id).is_some(),
        "the device stays"
    );
    assert_eq!(selected(&app, id), None);
    undo(&mut app);
    assert_eq!(keys_of(&app_list(&app, id)), keys);
}

#[test]
fn the_info_view_tells_a_row_s_message_addresses_and_what_fires_it() {
    let (mut app, id, keys) = app(9000);
    let row = |at: usize| {
        Subject::Trigger(
            TRACK,
            EventRef {
                device: id,
                key: keys[at].clone(),
            },
        )
    };
    assert_eq!(
        crate::info::trigger_lines(app.project(), &[], &row(0), None),
        [
            "Sends /go 1",
            "Fired by its number and by clip hits; map a note or key in Map Mode"
        ]
    );
    assert_eq!(
        crate::info::addresses(app.project(), &row(0)),
        Some(vec!["Out: /out/t/lx/go".to_owned()])
    );
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::EditMapping(
            qtable_engine::edit::MappingEdit::Add {
                source: Source::Midi(qtable_engine::model::MidiSource {
                    channel: 1,
                    message: MidiMessage::Note(36),
                }),
                control: ControlRef::Event {
                    track: TRACK,
                    event: EventRef {
                        device: id,
                        key: keys[1].clone(),
                    },
                },
                min: 0.0,
                max: 1.0,
            }
        )),
    ));
    assert_eq!(
        crate::info::trigger_lines(app.project(), &[], &row(1), None),
        [
            "Blackout",
            "Sends abs /lx/blackout 1",
            "Also fired by MIDI Ch 1 · Note C1"
        ]
    );
    assert_eq!(
        crate::info::addresses(app.project(), &row(1)),
        Some(vec!["/lx/blackout".to_owned()])
    );
    let _ = update(&mut app, Action::OnStop(id, keys[1].clone(), true));
    let lines = crate::info::trigger_lines(app.project(), &[], &row(1), None);
    assert_eq!(lines.last().unwrap(), "Fires when the track stops playing");
    assert_eq!(
        crate::info::uses(app.project(), &row(1)).as_deref(),
        Some("Used by 0 lanes in 0 clips")
    );
}

/// A row takes expressions as a message lane does: the face shows it as typed, its number and a
/// mapped note each fire it drawing afresh within range, and the Info View tells each expression
/// as it tells a message lane's.
#[test]
fn a_row_with_expressions_fires_within_range_and_reads_as_a_message_lane() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut app, id, keys) = app(receiver.addr().port());
    expand(&mut app, id, false);
    let text = "/{pick(0..3)}/go {rand(0, 9)}";
    assert!(run(
        &mut app,
        id,
        TriggersEdit::Change {
            row: keys[0].clone(),
            text: text.into(),
        },
        None,
        "test"
    ));
    assert_eq!(texts(&app, id)[0], text);
    let event = EventRef {
        device: id,
        key: keys[0].clone(),
    };
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::EditMapping(
            qtable_engine::edit::MappingEdit::Add {
                source: Source::Midi(qtable_engine::model::MidiSource {
                    channel: 1,
                    message: MidiMessage::Note(36),
                }),
                control: ControlRef::Event {
                    track: TRACK,
                    event: event.clone(),
                },
                min: 0.0,
                max: 1.0,
            }
        )),
    ));
    let expressions = [
        "pick(0..3): one of 4 values, chosen at each send",
        "rand(0, 9): an Int from 0 to 9, chosen at each send",
    ];
    assert_eq!(
        crate::info::trigger_lines(
            app.project(),
            &[],
            &Subject::Trigger(TRACK, event.clone()),
            None
        )[..3],
        [
            format!("Sends {text}").as_str(),
            expressions[0],
            expressions[1]
        ]
    );
    // The row's lane in a clip reads the same lines, as a message lane's does.
    let lane = crate::inspector::message_line::Source {
        track: TRACK,
        slot: 0,
        lane: crate::inspector::event_editor::lanes::Identity::Event(event.clone()),
        items: Vec::new(),
    };
    assert_eq!(
        crate::info::expression_lines(app.project(), &[], &lane, None),
        expressions
    );
    let mut face = Face::default();
    let mut heard = Vec::new();
    for _ in 0..6 {
        let at = Face::fire_rect(&app, id, 0);
        face.click(&mut app, id, at.center());
        heard.push(sent(&receiver));
        app.remote.ingress.push(
            qtable_remote::Endpoint::Midi {
                id: "test".into(),
                name: "Controller".into(),
            },
            qtable_remote::Input::Midi(vec![0x90, 36, 100].into_boxed_slice()),
        );
        let _ = crate::update::update(&mut app, Message::Remote(crate::remote::Action::Wake));
        heard.push(sent(&receiver));
    }
    let values: Vec<i32> = heard
        .iter()
        .map(|(address, values)| {
            let part: u32 = address
                .strip_prefix("/out/t/lx/")
                .and_then(|rest| rest.strip_suffix("/go"))
                .and_then(|n| n.parse().ok())
                .unwrap_or_else(|| panic!("{address}"));
            assert!(part <= 3, "{address}");
            let [OscType::Int(value)] = values.as_slice() else {
                panic!("{values:?}");
            };
            assert!((0..=9).contains(value), "{value}");
            *value
        })
        .collect();
    // Drawn afresh at each fire: twelve of ten values don't all agree.
    assert!(values.iter().any(|v| *v != values[0]), "{values:?}");
}

/// A brace group typed in the last row fills a row per value with one Return, as one undo step,
/// and the field stays ready for the next line; a fill that can't make its rows says why.
#[test]
fn a_brace_group_typed_in_the_last_row_fills_rows_in_one_step() {
    let (mut app, id, _) = app(9000);
    let mut face = Face::default();
    let new = key(id, TriggersField::Message);
    let at = Face::rect(&app, id, ControlId::field(View::Track, new)).center();
    face.click(&mut app, id, at);
    // B's release, which ends a held Draw Mode, leaves the typing alone.
    face.type_text(&mut app, id, "/{0..48}/debug/id");
    face.enter(&mut app, id);
    let added = texts(&app, id);
    assert_eq!(added.len(), 3 + 49);
    assert_eq!(
        (added[3].as_str(), added[51].as_str()),
        ("/0/debug/id", "/48/debug/id")
    );
    assert!(app.drafts.values.is_empty());
    undo(&mut app);
    assert_eq!(texts(&app, id).len(), 3, "one undo takes the fill back");

    for (typed, said) in [
        (
            "/{0..999}/x",
            "Message: {0..999} makes 1000 rows; a Triggers device holds at most 128",
        ),
        (
            "/{0..3}/{a, b}",
            "Message: /{0..3}/{a, b} holds more than one brace group; a line fills from one",
        ),
        (
            "/{0..125}/x",
            "Message: a Triggers device holds at most 128 rows; it has 3, and this adds 126",
        ),
    ] {
        let _ = update(&mut app, Action::Draft(new, typed.into()));
        let _ = update(&mut app, Action::Submit(new));
        assert_eq!(texts(&app, id).len(), 3, "{typed}");
        assert_eq!(app.status.message(), Some(said), "{typed}");
        assert_eq!(app.drafts.values.get(&new).map(String::as_str), Some(typed));
        assert!(app.drafts.errors.contains_key(&new), "{typed} is outlined");
    }
}

/// Braces inside a quoted argument are text: typed in the last row they make one row that keeps
/// them, and a row holding them, retyped, keeps them too.
#[test]
fn a_quoted_brace_stays_in_the_row_typed_and_retyped() {
    let (mut app, id, _) = app(9000);
    let mut face = Face::default();
    let message = key(id, TriggersField::Message);
    let at = Face::rect(&app, id, ControlId::field(View::Track, message)).center();
    face.click(&mut app, id, at);
    face.type_text(&mut app, id, r#"/say "{a, b}""#);
    face.enter(&mut app, id);
    assert_eq!(texts(&app, id)[3..], [r#"/say "{a, b}""#.to_owned()]);
    assert_eq!(app.status.message(), None);
    let at = Face::text_point(&app, id, 3);
    face.click(&mut app, id, at);
    app.device_chain.entry_drag = None;
    let retyped = r#"/say "{a, b}" hello"#;
    let _ = crate::update::update(&mut app, msg(Action::Draft(message, retyped.into())));
    let _ = crate::update::update(&mut app, msg(Action::Submit(message)));
    assert_eq!(texts(&app, id)[3], r#"/say "{a, b}" hello"#);
    assert_eq!(texts(&app, id).len(), 4);
}

/// A lone name stays for the row parser to refuse; a fill of several belongs in the new-row field.
#[test]
fn a_selected_row_refuses_lone_names_and_fills_of_several() {
    let (mut app, id, keys) = app(9000);
    let _ = update(&mut app, Action::Grab(id, keys[0].clone()));
    app.device_chain.entry_drag = None;
    let message = key(id, TriggersField::Message);
    let _ = update(&mut app, Action::Draft(message, "/go {intro}".into()));
    let _ = update(&mut app, Action::Submit(message));
    assert_eq!(texts(&app, id)[0], "/go 1");
    assert_eq!(
        app.status.message(),
        Some("Message: a plain value needs no braces: intro")
    );
    let _ = update(&mut app, Action::Draft(message, "/go {1..3}".into()));
    let _ = update(&mut app, Action::Submit(message));
    assert_eq!(texts(&app, id)[0], "/go 1");
    assert_eq!(texts(&app, id).len(), 3);
    assert_eq!(
        app.status.message(),
        Some("Message: this makes 3 rows; type it in the new-row field to add them")
    );
    assert!(app.drafts.errors.contains_key(&message));
}

/// Gives the track a Surface with one parameter, `cue`, an Int from 0 to 99.
pub(super) fn add_cue(app: &mut App) {
    use qtable_engine::model::*;
    let mut project = app.project().clone();
    let mut field = FieldDef::new(FieldKey("n".into()), FieldType::Int, true);
    field.range = Some([0.0, 99.0]);
    project.tracks[0]
        .first_surface_mut_or_insert(&mut project.definitions, || DeviceId(90))
        .into_definition()
        .parameters
        .push(ParameterDef {
            key: EntryKey("cue".into()),
            name: "Cue".into(),
            path: OscAddress::Relative("/cue".into()),
            description: String::new(),
            fields: vec![field],
            send_mode: SendMode::Continuous,
            source: None,
        });
    project.seed_values();
    app.engine = Engine::new(project).unwrap();
    app.snapshot = app.engine.snapshot();
}

/// A setter typed in the last row makes a row that shows it; a refused one keeps its text, says why
/// and makes none.
#[test]
fn a_setter_typed_in_the_last_row_makes_a_row_that_shows_it() {
    let (mut app, id, _) = app(9000);
    add_cue(&mut app);
    let mut face = Face::default();
    let new = key(id, TriggersField::Message);
    let at = Face::rect(&app, id, ControlId::field(View::Track, new)).center();
    face.click(&mut app, id, at);
    face.type_text(&mut app, id, "surface.cu += 1");
    face.enter(&mut app, id);
    assert_eq!(texts(&app, id).len(), 3);
    assert_eq!(
        app.status.message(),
        Some("Message: no parameter 'cu' on this track's Surface: cue")
    );
    assert!(app.drafts.errors.contains_key(&new));
    let _ = update(&mut app, Action::Draft(new, String::new()));
    face.type_text(&mut app, id, "surface.cue += 1");
    face.enter(&mut app, id);
    assert_eq!(
        texts(&app, id)[3],
        "surface.cue += 1",
        "{:?}",
        app.status.message()
    );
    let list = app_list(&app, id);
    assert_eq!(row_label(&list.entries[3]), "surface.cue += 1");
}

/// The Info View tells a row of a setter by what it does, and lists no address for it.
#[test]
fn the_info_view_tells_a_row_of_a_setter() {
    let (mut app, id, keys) = app(9000);
    add_cue(&mut app);
    let change = |app: &mut App, text: &str| {
        let row = keys[0].clone();
        let text = text.into();
        assert!(run(
            app,
            id,
            TriggersEdit::Change { row, text },
            None,
            "test"
        ));
    };
    let row = Subject::Trigger(
        TRACK,
        EventRef {
            device: id,
            key: keys[0].clone(),
        },
    );
    let told = |app: &App, line| crate::info::trigger_lines(app.project(), &[], &row, line);
    let fired = "Fired by its number and by clip hits; map a note or key in Map Mode";
    let track = app.project()[TRACK].name.clone();
    let setter = format!("surface.cue += 1: adds 1 to Cue on {track} at each hit; now 0");
    change(&mut app, "surface.cue += 1");
    assert_eq!(told(&app, None), [setter.as_str(), fired]);
    assert_eq!(crate::info::addresses(app.project(), &row), None);
    change(&mut app, "surface.cue += 1\n/cue/go {surface.cue}");
    let read = format!("surface.cue: Cue on {track}, an Int, read at each send; now 0");
    let summary = "2 lines: 1 message, 1 setter. Each hit runs them top to bottom.";
    assert_eq!(
        told(&app, None),
        [summary, setter.as_str(), read.as_str(), fired]
    );
    // Under one line's field, that line and no other.
    assert_eq!(
        told(&app, Some(0)),
        [
            summary,
            "Line 1 of 2: surface.cue += 1",
            setter.as_str(),
            fired
        ]
    );
    assert_eq!(
        told(&app, Some(1)),
        [
            summary,
            "Line 2 of 2: /cue/go {surface.cue}",
            read.as_str(),
            fired
        ]
    );
}

/// A reference typed or pasted into a row (what Copy Reference puts on the clipboard) is checked
/// against the Surface on the row's own track, as a message lane's is: here the track has none,
/// so it is refused with the resolver's reason, in the last row and in a selected one, and makes
/// no row sending its text.
#[test]
fn a_reference_typed_or_pasted_into_a_row_is_checked_against_its_track() {
    let refusal = "Message: this track has no Surface";
    let (mut app, id, keys) = app(9000);
    let mut face = Face::default();
    let new = key(id, TriggersField::Message);
    let at = Face::rect(&app, id, ControlId::field(View::Track, new)).center();
    face.click(&mut app, id, at);
    face.type_text(&mut app, id, "/fade {target.opacity}");
    face.enter(&mut app, id);
    assert_eq!(texts(&app, id).len(), 3);
    assert_eq!(app.status.message(), Some(refusal));
    assert!(app.drafts.errors.contains_key(&new));
    let _ = update(&mut app, Action::Draft(new, String::new()));
    assert!(face.paste(&mut app, id, "/a 1\n/fade {target.opacity}", new));
    assert_eq!(texts(&app, id).len(), 3, "the paste adds nothing");
    assert_eq!(app.status.message(), Some(refusal));

    let _ = update(&mut app, Action::Grab(id, keys[0].clone()));
    app.device_chain.entry_drag = None;
    let message = key(id, TriggersField::Message);
    let _ = update(
        &mut app,
        Action::Draft(message, "/go {target.opacity}".into()),
    );
    let _ = update(&mut app, Action::Submit(message));
    assert_eq!(texts(&app, id)[0], "/go 1");
    assert_eq!(app.status.message(), Some(refusal));
    assert!(app.drafts.errors.contains_key(&message));
}

/// Cmd+V in a Triggers message field reads the clipboard whole. Several lines make a row each,
/// braces filling, as one undo step, and the field gets back what it held before the paste; one
/// line is the field's own paste. The field's own paste of the joined line comes first and isn't
/// committed as a row of its own.
#[test]
fn a_paste_of_several_lines_adds_a_row_for_each_in_one_step() {
    let (mut app, id, keys) = app(9000);
    let mut face = Face::default();
    let new = key(id, TriggersField::Message);
    let at = Face::rect(&app, id, ControlId::field(View::Track, new)).center();
    face.click(&mut app, id, at);
    assert!(face.paste(&mut app, id, "/a 1\n/b 2\n/c 3", new));
    assert_eq!(
        texts(&app, id)[3..],
        ["/a 1", "/b 2", "/c 3"].map(String::from),
        "no joined row first"
    );
    assert_eq!(app.drafts.values.get(&new), None);
    undo(&mut app);
    assert_eq!(texts(&app, id).len(), 3, "one undo takes the paste back");

    // After what the field held; the joined line can't make rows, and says nothing. (The rows
    // moved the field, so the harness, which drops the refocus task, clicks it again.)
    let at = Face::rect(&app, id, ControlId::field(View::Track, new)).center();
    face.click(&mut app, id, at);
    face.type_text(&mut app, id, "/held");
    assert!(face.paste(&mut app, id, "/{1..2}/x\r\n\n/{a, b}/y\n", new));
    assert_eq!(
        texts(&app, id)[3..],
        ["/1/x", "/2/x", "/a/y", "/b/y"].map(String::from)
    );
    assert_eq!(
        app.drafts.values.get(&new).map(String::as_str),
        Some("/held")
    );
    assert!(!app.drafts.errors.contains_key(&new));
    assert!(
        !app.status
            .message()
            .is_some_and(|m| m.starts_with("Message: ")),
        "{:?}",
        app.status.message()
    );
    undo(&mut app);
    assert_eq!(texts(&app, id).len(), 3, "one undo takes the paste back");

    // One line stays the field's.
    let at = Face::rect(&app, id, ControlId::field(View::Track, new)).center();
    face.click(&mut app, id, at);
    face.backspace(&mut app, id, "/held".len());
    assert!(face.paste(&mut app, id, "/one 1", new));
    assert_eq!(texts(&app, id).len(), 3);
    assert_eq!(
        app.drafts.values.get(&new).map(String::as_str),
        Some("/one 1")
    );
    face.backspace(&mut app, id, "/one 1".len());

    // Over the cap, the paste says why and adds nothing.
    let many = vec!["/x"; 126].join("\n");
    assert!(face.paste(&mut app, id, &many, new));
    assert_eq!(texts(&app, id).len(), 3);
    assert_eq!(
        app.status.message(),
        Some("Message: a Triggers device holds at most 128 rows; it has 3, and this adds 126")
    );
    // In a selected row the lines are the row's own (decided 2026-12-22): they wait in its stack,
    // and Return retypes the row as one step.
    let at = Face::text_point(&app, id, 2);
    face.click(&mut app, id, at);
    app.device_chain.entry_drag = None;
    assert_eq!(selected(&app, id), Some(keys[2].clone()));
    let at = Face::rect(&app, id, ControlId::field(View::Track, new)).center();
    face.click(&mut app, id, at);
    face.key(&mut app, id, Key::Named(Named::End), None);
    assert!(!face.paste(&mut app, id, " 1\n-- then\n/b 2", new));
    assert_eq!(
        app.drafts.values.get(&new).map(String::as_str),
        Some("/bang 1\n-- then\n/b 2")
    );
    assert_eq!(texts(&app, id)[2], "/bang", "nothing commits before Return");
    let many = vec!["/x"; 16].join("\n");
    assert!(!face.paste(&mut app, id, &format!("\n{many}"), new));
    assert_eq!(
        app.status.message(),
        Some("Message: a block takes at most 16 lines; this paste makes 19")
    );
    face.enter(&mut app, id);
    assert_eq!(texts(&app, id).len(), 3);
    assert_eq!(texts(&app, id)[2], "/bang 1\n-- then\n/b 2");
    undo(&mut app);
    assert_eq!(texts(&app, id)[2], "/bang", "one undo takes the paste back");
    // A name takes a paste as text.
    let name = key(id, TriggersField::Name);
    let at = Face::rect(&app, id, ControlId::field(View::Track, name)).center();
    face.click(&mut app, id, at);
    assert!(!face.paste(&mut app, id, "/a\n/b", name));
}

/// Cmd+V reads the clipboard for a message field only while the field holds the keyboard. Return
/// and Escape leave its outline on screen; a paste after them, with the keyboard elsewhere, adds
/// no rows and says nothing.
#[test]
fn a_paste_after_the_field_let_go_of_the_keyboard_adds_no_rows() {
    let (mut app, id, _) = app(9000);
    let mut face = Face::default();
    let new = key(id, TriggersField::Message);
    let at = Face::rect(&app, id, ControlId::field(View::Track, new)).center();
    face.click(&mut app, id, at);
    face.type_text(&mut app, id, "/cue 4");
    face.enter(&mut app, id);
    face.key(&mut app, id, Key::Named(Named::Escape), None);
    assert_eq!(texts(&app, id).len(), 4);
    assert!(
        app.control_focus
            .current()
            .is_some_and(|c| c.field_key() == Some(new)),
        "the outline stays"
    );
    assert!(!face.paste(&mut app, id, "/a 1\n/b 2", new));
    assert_eq!(texts(&app, id).len(), 4);
    assert_eq!(app.status.message(), None);
}

pub(super) fn send_midi(app: &mut App, bytes: [u8; 3]) {
    app.remote.ingress.push(
        qtable_remote::Endpoint::Midi {
            id: "test".into(),
            name: "Controller".into(),
        },
        qtable_remote::Input::Midi(bytes.to_vec().into_boxed_slice()),
    );
    let _ = crate::update::update(app, Message::Remote(crate::remote::Action::Wake));
}

/// What Map Mode would light on the face now.
fn declared(app: &App, id: DeviceId) -> Vec<ControlRef> {
    crate::control::map_layer::collect(|operation| {
        let mut element =
            super::super::frame::device(app, app.project().device(id).unwrap().1, View::Track);
        let renderer = crate::grid::test_renderer();
        let mut tree = Tree::new(&element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, SIZE),
        );
        element
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, operation);
    })
    .into_iter()
    .map(|(_, control)| control)
    .collect()
}

/// In MIDI Map Mode the title strip stands for the list: click it, press the pad for the first
/// row, and the notes above it fire the rows below, in list order as it stands, after a move or
/// an added row. The strip, each row, the mapping list and the Info View read the notes.
#[test]
fn a_note_range_learned_on_the_heading_fires_rows_by_position() {
    use crate::map_mode::Action as Map;
    let receiver = TestReceiver::bind().unwrap();
    let (mut app, id, keys) = app(receiver.addr().port());
    expand(&mut app, id, false);
    let range = ControlRef::EventList {
        track: TRACK,
        device: id,
    };
    let map = |app: &mut App, action: Map| {
        let _ = crate::update::update(app, Message::Map(action));
    };

    map(&mut app, Map::ToggleKey);
    assert!(!declared(&app, id).contains(&range), "keys have no range");
    map(&mut app, Map::ToggleKey);
    map(&mut app, Map::Toggle);
    assert!(declared(&app, id).contains(&range));
    map(&mut app, Map::Pick(range.clone()));
    send_midi(&mut app, [0xb0, 20, 64]);
    assert!(
        app.project().mappings.is_empty(),
        "a CC teaches the range nothing"
    );
    assert_eq!(
        app.map_mode.selected_control,
        Some(range.clone()),
        "still waiting"
    );
    send_midi(&mut app, [0x90, 36, 100]);
    map(&mut app, Map::Toggle);
    let mapping = app.project().mappings[0].clone();
    assert_eq!(mapping.control, range);

    assert_eq!(
        range_text(app.project(), TRACK, id).as_deref(),
        Some("Notes C1–D1")
    );
    let readouts = |app: &App| -> Vec<String> {
        keys_of(&app_list(app, id))
            .iter()
            .map(|row| {
                sources(app.project(), TRACK, row, id)
                    .first()
                    .map(readout)
                    .unwrap_or_default()
            })
            .collect()
    };
    assert_eq!(readouts(&app), ["C1", "C#1", "D1"]);
    assert_eq!(
        crate::map_mode::labels::mapping_cell(app.project(), &mapping),
        "C1–D1"
    );
    assert_eq!(
        crate::map_mode::labels::mapping_line(app.project(), &mapping),
        "MIDI Ch 1 · Notes C1–D1"
    );
    let second = Subject::Trigger(
        TRACK,
        EventRef {
            device: id,
            key: keys[1].clone(),
        },
    );
    assert_eq!(
        crate::info::trigger_lines(app.project(), &[], &second, None)[2],
        "Also fired by MIDI Ch 1 · Note C#1"
    );

    // Out of Map Mode the pads fire the rows; one past the last fires nothing.
    send_midi(&mut app, [0x90, 37, 100]);
    assert_eq!(
        sent(&receiver),
        ("/lx/blackout".to_owned(), vec![OscType::Int(1)])
    );
    send_midi(&mut app, [0x90, 39, 100]);
    send_midi(&mut app, [0x90, 38, 100]);
    assert_eq!(sent(&receiver), ("/out/t/lx/bang".to_owned(), vec![]));

    // A move and an added row: the pads follow the list.
    assert!(run(
        &mut app,
        id,
        TriggersEdit::Move {
            row: keys[2].clone(),
            before: Some(keys[0].clone()),
        },
        None,
        "test",
    ));
    assert!(run(
        &mut app,
        id,
        TriggersEdit::Add {
            before: None,
            rows: vec![NewTriggerRow::message("/four")],
        },
        None,
        "test",
    ));
    assert_eq!(
        range_text(app.project(), TRACK, id).as_deref(),
        Some("Notes C1–D#1")
    );
    assert_eq!(readouts(&app), ["C1", "C#1", "D1", "D#1"]);
    send_midi(&mut app, [0x90, 36, 100]);
    assert_eq!(sent(&receiver), ("/out/t/lx/bang".to_owned(), vec![]));
    send_midi(&mut app, [0x90, 39, 100]);
    assert_eq!(sent(&receiver), ("/out/t/lx/four".to_owned(), vec![]));
}

/// A row's own mapping reads first in its Note column; the range's note still fires it.
#[test]
fn a_rows_own_mapping_reads_before_its_place_in_the_range() {
    let (mut app, id, keys) = app(9000);
    for (source, control) in [
        (
            Source::Midi(MidiSource {
                channel: 1,
                message: MidiMessage::Note(36),
            }),
            ControlRef::EventList {
                track: TRACK,
                device: id,
            },
        ),
        (
            Source::Key(qtable_engine::model::KeySource {
                key: qtable_engine::model::KeyName("b".into()),
            }),
            ControlRef::Event {
                track: TRACK,
                event: EventRef {
                    device: id,
                    key: keys[1].clone(),
                },
            },
        ),
    ] {
        assert!(crate::edit_actions::run_edit(
            &mut app,
            Command::Edit(ProjectEdit::EditMapping(
                qtable_engine::edit::MappingEdit::Add {
                    source,
                    control,
                    min: 0.0,
                    max: 1.0,
                }
            )),
        ));
    }
    let shown: Vec<_> = sources(app.project(), TRACK, &keys[1], id)
        .iter()
        .map(readout)
        .collect();
    assert_eq!(shown, ["Key b", "C#1"]);
}

/// A selected row types a block in place: Shift-Return adds a line, the row grows a line for
/// each, Return retypes the row whole as one step, and a press of its number sends every
/// message line in order. Away from the field the row reads its first line and a count.
#[test]
fn a_selected_row_types_a_block_with_shift_return_and_fires_every_line() {
    let receiver = TestReceiver::bind().unwrap();
    let (mut app, id, keys) = app(receiver.addr().port());
    let mut face = Face::default();
    let at = Face::text_point(&app, id, 0);
    face.click(&mut app, id, at);
    assert_eq!(selected(&app, id), Some(keys[0].clone()));
    let next_row = Face::fire_rect(&app, id, 1).y;
    let message = ControlId::field(View::Track, key(id, TriggersField::Message));
    let at = Face::rect(&app, id, message).center();
    face.click(&mut app, id, at);
    face.key(&mut app, id, Key::Named(Named::End), None);
    face.shift_return(&mut app, id);
    face.type_text(&mut app, id, "/go 2");
    face.shift_return(&mut app, id);
    face.type_text(&mut app, id, "-- both");
    assert_eq!(
        texts(&app, id)[0],
        "/go 1",
        "nothing commits while the block is typed"
    );
    assert_eq!(
        app.drafts
            .values
            .get(&key(id, TriggersField::Message))
            .map(String::as_str),
        Some("/go 1\n/go 2\n-- both")
    );
    let grown = Face::fire_rect(&app, id, 1).y - next_row;
    assert_eq!(
        grown,
        2.0 * (detail::TRIGGERS_ROW_HEIGHT + detail::BLOCK_LINE_GAP),
        "the row grows a line for each further line"
    );
    face.enter(&mut app, id);
    assert_eq!(texts(&app, id)[0], "/go 1\n/go 2\n-- both");
    assert_eq!(app_list(&app, id).entries[0].key, keys[0], "the key stays");
    assert!(app.drafts.values.is_empty(), "{:?}", app.status.message());

    let at = Face::fire_rect(&app, id, 0);
    face.click(&mut app, id, at.center());
    let fired: Vec<_> = receiver
        .wait_for_messages(2, Duration::from_secs(2))
        .unwrap()
        .into_iter()
        .map(|(_, m)| (m.addr, m.args))
        .collect();
    assert_eq!(
        fired,
        [
            ("/out/t/lx/go".to_owned(), vec![OscType::Int(1)]),
            ("/out/t/lx/go".to_owned(), vec![OscType::Int(2)]),
        ]
    );

    // Away from the field the row reads its first line and a count.
    let row = &app_list(&app, id).entries[0];
    assert_eq!(row_label(row), "/go 1  +2");
    undo(&mut app);
    assert_eq!(texts(&app, id)[0], "/go 1", "one step takes the block back");
}

/// A block of a row retyped with a fill group is refused in E.6's words, its line outlined, and
/// a block keeps its comments and lines when retyped unchanged.
#[test]
fn a_fill_in_a_rows_block_is_refused_and_an_unchanged_block_settles() {
    let (mut app, id, keys) = app(9000);
    assert!(run(
        &mut app,
        id,
        TriggersEdit::Change {
            row: keys[0].clone(),
            text: "/go 1\n-- note".into(),
        },
        None,
        "test",
    ));
    let mut face = Face::default();
    let at = Face::text_point(&app, id, 0);
    face.click(&mut app, id, at);
    let draft = key(id, TriggersField::Message);
    // Unchanged, with a blank line added: nothing to retype.
    let _ = update(&mut app, Action::Draft(draft, "/go 1\n\n-- note".into()));
    let _ = update(&mut app, Action::Submit(draft));
    assert!(app.drafts.errors.is_empty());
    assert!(!app.drafts.values.contains_key(&draft));
    let _ = update(
        &mut app,
        Action::Draft(draft, "/go 1\n/fan {1..3}\n-- note".into()),
    );
    let _ = update(&mut app, Action::Submit(draft));
    let error = app.drafts.errors.get(&draft).expect("refused").clone();
    assert_eq!(
        error,
        "Message: Line 2: a fill makes rows; type it in the new-row field"
    );
    assert_eq!(texts(&app, id)[0], "/go 1\n-- note");
    assert!(crate::block_lines::refuses(Some(&error), 1));
    assert!(!crate::block_lines::refuses(Some(&error), 0));
}

/// The Info View tells a row's block by its lines, and under one line's field, that line.
#[test]
fn the_info_view_tells_a_rows_block_and_the_line_under_the_pointer() {
    let (mut app, id, keys) = app(9000);
    assert!(run(
        &mut app,
        id,
        TriggersEdit::Change {
            row: keys[0].clone(),
            text: "-- cue\n/go 1\n/go 2".into(),
        },
        None,
        "test",
    ));
    let row = Subject::Trigger(
        TRACK,
        EventRef {
            device: id,
            key: keys[0].clone(),
        },
    );
    assert_eq!(
        crate::info::trigger_lines(app.project(), &[], &row, None)[0],
        "3 lines: 2 messages, 1 comment. Each hit runs them top to bottom."
    );
    assert_eq!(
        crate::info::trigger_lines(app.project(), &[], &row, Some(2))[..2],
        [
            "3 lines: 2 messages, 1 comment. Each hit runs them top to bottom.".to_owned(),
            "Line 3 of 3: /go 2".to_owned(),
        ]
    );
}

/// A row's stack refuses a quote left open at a line's end, and gives a line nobody touched back
/// as it is stored, a String's newline included, alone or in a block.
#[test]
fn a_rows_untouched_line_keeps_its_newline_and_an_open_quote_is_refused_on_its_line() {
    let (mut app, id, keys) = app(9000);
    assert!(run(
        &mut app,
        id,
        TriggersEdit::Change {
            row: keys[0].clone(),
            text: "/say \"one\ntwo\"\n/go 1".into(),
        },
        None,
        "test",
    ));
    let _ = update(&mut app, Action::Grab(id, keys[0].clone()));
    app.device_chain.entry_drag = None;
    let draft = key(id, TriggersField::Message);
    let submit = |app: &mut App, text: &str| {
        let _ = update(app, Action::Draft(draft, text.into()));
        let _ = update(app, Action::Submit(draft));
    };
    submit(&mut app, "/say \"one␊two\"\n/go \"hello\nworld\" 3");
    let error = "Message: Line 2: the quote before hello is never closed";
    assert_eq!(app.status.message(), Some(error));
    assert_eq!(
        app.drafts.errors.get(&draft).map(String::as_str),
        Some(error)
    );
    assert_eq!(texts(&app, id)[0], "/say \"one\ntwo\"\n/go 1");
    submit(&mut app, "/say \"one␊two\"\n/go 2");
    assert_eq!(texts(&app, id)[0], "/say \"one\ntwo\"\n/go 2");
    // The other line removed: the one left is still the stored line, and fills nothing.
    submit(&mut app, "/say \"one␊two\"");
    assert_eq!(
        texts(&app, id)[0],
        "/say \"one\ntwo\"",
        "{:?}",
        app.status.message()
    );
    assert_eq!(texts(&app, id).len(), 3);
}

/// One hit of a row whose address holds an expression reads as typed: what it draws, or reads of
/// its clip, is known only as it sends.
#[test]
fn a_rows_hit_reads_its_address_with_its_expression_as_typed() {
    let (mut app, id, keys) = app(9000);
    assert!(run(
        &mut app,
        id,
        TriggersEdit::Change {
            row: keys[0].clone(),
            text: "/{pick(0..3)}/go".into(),
        },
        None,
        "test",
    ));
    let mut project = app.project().clone();
    let mut clip = qtable_engine::model::Clip::new(
        qtable_engine::model::ClipId(1),
        "Cues",
        qtable_engine::model::BeatTime(960),
        qtable_engine::model::LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    clip.events.push(qtable_engine::model::Event {
        position: qtable_engine::model::BeatTime(0),
        definition: EventRef {
            device: id,
            key: keys[0].clone(),
        }
        .into(),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    });
    project.track_mut(TRACK).unwrap().slots[0].clip = Some(clip);
    let hit = Subject::Hit {
        track: TRACK,
        slot: 0,
        hits: vec![0],
        variable: qtable_engine::model::VariableKey(String::new()),
    };
    assert_eq!(
        crate::info::addresses(&project, &hit),
        Some(vec!["Out: /out/t/lx/{pick(0..3)}/go".to_owned()])
    );
}
