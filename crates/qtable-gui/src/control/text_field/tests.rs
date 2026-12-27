//! The field withholds typed text from Cmd-modified presses and nothing else, checked through
//! real widgets: a click focuses the field, then key presses go to it as the window sends them.
use super::*;
use crate::control::{Control, Controls, LIVE_DARK, Number, Text};
use crate::control_focus::test_registry::{TestHelp, TestKey, TestMessage};
use crate::control_focus::{ControlFocus, ControlId, View};
use iced::keyboard::{Key, Location, Modifiers, key::Named};
use iced::{Point, Size};

fn press(character: &str, modifiers: Modifiers) -> Event {
    let key = Key::Character(character.into());
    Event::Keyboard(keyboard::Event::KeyPressed {
        modified_key: key.clone(),
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        key,
        location: Location::Standard,
        modifiers,
        // What the OS reports for Cmd-S on a Mac: the character, whatever the modifier.
        text: Some(character.into()),
        repeat: false,
    })
}

/// What a press did to a focused field: the messages it published and whether it took the key.
#[derive(Debug, PartialEq)]
struct Outcome {
    edits: usize,
    captured: bool,
}

/// Clicks the field to focus it, then sends `events` one at a time, counting the messages
/// each publishes on top of the click's. `is_edit` picks the field's own edit message.
fn press_in<M: Clone>(
    element: iced::Element<'_, M>,
    is_edit: impl Fn(&M) -> bool,
    modifiers: Modifiers,
    events: &[Event],
) -> Vec<Outcome> {
    press_with(element, is_edit, modifiers, events, true)
}

/// `press_in`, with the click that focuses the field only when `focus` is true.
fn press_with<M: Clone>(
    mut element: iced::Element<'_, M>,
    is_edit: impl Fn(&M) -> bool,
    modifiers: Modifiers,
    events: &[Event],
    focus: bool,
) -> Vec<Outcome> {
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let size = Size::new(200.0, 40.0);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, size),
    );
    let viewport = Rectangle::with_size(size);
    let cursor = mouse::Cursor::Available(Point::new(10.0, 10.0));
    let mut send = |tree: &mut Tree, event: &Event| {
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
        (messages, captured)
    };
    if focus {
        send(
            &mut tree,
            &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        );
    }
    // iced's text_input learns the modifiers from their own event.
    send(
        &mut tree,
        &Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)),
    );
    events
        .iter()
        .map(|event| {
            let (messages, captured) = send(&mut tree, event);
            Outcome {
                edits: messages.iter().filter(|m| is_edit(m)).count(),
                captured,
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    Edited(String),
}

fn raw_field<'a>() -> iced::Element<'a, Msg> {
    TextField::new("", "93")
        .on_input(Msg::Edited)
        .width(150)
        .into()
}

fn edited(message: &Msg) -> bool {
    matches!(message, Msg::Edited(_))
}

#[test]
fn a_command_key_never_types_its_character_and_the_window_still_sees_it() {
    for (character, modifiers) in [
        ("s", Modifiers::COMMAND),
        ("S", Modifiers::COMMAND | Modifiers::SHIFT),
        (",", Modifiers::COMMAND),
        ("z", Modifiers::COMMAND),
    ] {
        let outcome = press_in(
            raw_field(),
            edited,
            modifiers,
            &[press(character, modifiers)],
        );
        assert_eq!(
            outcome,
            [Outcome {
                edits: 0,
                captured: false
            }],
            "{modifiers:?} {character}: nothing typed, and the key goes on to the window's shortcuts"
        );
    }
}

#[test]
fn plain_and_shifted_keys_still_type() {
    for (character, modifiers) in [
        ("s", Modifiers::NONE),
        ("S", Modifiers::SHIFT),
        (",", Modifiers::NONE),
        // `0` toggles the selected clips' Activator in the grid only when no field takes it.
        ("0", Modifiers::NONE),
    ] {
        let outcome = press_in(
            raw_field(),
            edited,
            modifiers,
            &[press(character, modifiers)],
        );
        assert_eq!(
            outcome,
            [Outcome {
                edits: 1,
                captured: true
            }],
            "{character}"
        );
    }
}

#[test]
fn alt_with_the_command_modifier_still_types() {
    // Windows reports AltGr as Ctrl+Alt and types characters with it; iced's own Cmd-V
    // check makes the same exception.
    let modifiers = Modifiers::COMMAND | Modifiers::ALT;
    let outcome = press_in(raw_field(), edited, modifiers, &[press("@", modifiers)]);
    assert_eq!(outcome[0].edits, 1);
}

#[test]
fn the_fields_own_command_keys_keep_working() {
    // Cmd-A selects all and takes the key, as iced has it; Cmd-C takes it and types nothing.
    for character in ["a", "c"] {
        let outcome = press_in(
            raw_field(),
            edited,
            Modifiers::COMMAND,
            &[press(character, Modifiers::COMMAND)],
        );
        assert_eq!(
            outcome,
            [Outcome {
                edits: 0,
                captured: true
            }],
            "Cmd-{character}"
        );
    }
    // Cmd-V reaches the input too (the test clipboard is empty, so it types nothing).
    let outcome = press_in(
        raw_field(),
        edited,
        Modifiers::COMMAND,
        &[press("v", Modifiers::COMMAND)],
    );
    assert!(outcome[0].captured, "Cmd-V is the field's");
}

#[test]
fn backspace_and_enter_are_untouched() {
    let named = |key| {
        Event::Keyboard(keyboard::Event::KeyPressed {
            modified_key: Key::Named(key),
            key: Key::Named(key),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: Location::Standard,
            modifiers: Modifiers::NONE,
            text: None,
            repeat: false,
        })
    };
    let outcome = press_in(
        raw_field(),
        edited,
        Modifiers::NONE,
        &[named(Named::Backspace)],
    );
    assert_eq!(outcome[0].edits, 1);
}

/// The Controls' Number and Text fields, built the way the app builds them, hold the same rule.
#[test]
fn the_number_and_text_fields_of_the_control_layer_withhold_command_text() {
    let focus = ControlFocus::<TestKey>::default();
    let controls = Controls::new(LIVE_DARK, &focus);
    let id = ControlId::field(View::Track, TestKey(1));
    let is_edit = |m: &TestMessage| matches!(m, TestMessage::Focused(_));
    let build = move |number: bool| -> iced::Element<'_, TestMessage> {
        if number {
            controls.number(
                Control::new(id, TestHelp::SurfaceNumber, Number::new("")),
                "93",
                move |_| TestMessage::Focused(id),
                TestMessage::Focused(id),
                None,
            )
        } else {
            controls.text(
                Control::new(
                    id,
                    TestHelp::SurfaceText,
                    Text {
                        placeholder: "".into(),
                    },
                ),
                "a",
                move |_| TestMessage::Focused(id),
                TestMessage::Focused(id),
            )
        }
    };
    for (name, number) in [("number", true), ("text", false)] {
        for modifiers in [Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT] {
            let cmd = press_in(build(number), is_edit, modifiers, &[press("s", modifiers)]);
            assert_eq!(cmd[0].edits, 0, "{name}: Cmd-S types nothing");
            assert!(!cmd[0].captured, "{name}: Cmd-S reaches the window");
        }
        let plain = press_in(
            build(number),
            is_edit,
            Modifiers::NONE,
            &[press("s", Modifiers::NONE)],
        );
        assert!(
            plain[0].captured,
            "{name}: a plain s still goes to the field"
        );
    }
}

fn enter_press() -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        modified_key: Key::Named(Named::Enter),
        key: Key::Named(Named::Enter),
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: Location::Standard,
        modifiers: Modifiers::NONE,
        text: None,
        repeat: false,
    })
}

/// Enter in a focused field publishes its submit message and then `on_enter`, in that order
/// (the app reads how the submit went when `on_enter` arrives); other keys publish neither.
#[test]
fn enter_publishes_the_submit_and_then_the_entered_marker() {
    #[derive(Clone, Debug, PartialEq)]
    enum Sent {
        Submit,
        Entered,
    }
    let field = |submit: bool| -> iced::Element<'static, Sent> {
        let mut field = TextField::new("", "93")
            .on_input(|_| Sent::Submit)
            .on_enter(Sent::Entered);
        if submit {
            field = field.on_submit(Sent::Submit);
        }
        field.width(150).into()
    };
    let sent = |element, event: Event| {
        // `press_in` counts the messages that `is_edit` picks; read them in order instead.
        let order = std::cell::RefCell::new(Vec::new());
        press_in(
            element,
            |m: &Sent| {
                order.borrow_mut().push(m.clone());
                true
            },
            Modifiers::NONE,
            &[event],
        );
        order.into_inner()
    };
    assert_eq!(
        sent(field(true), enter_press()),
        [Sent::Submit, Sent::Entered]
    );
    assert_eq!(
        sent(field(false), enter_press()),
        [],
        "no submit to follow: no marker"
    );
    assert_eq!(
        sent(field(true), press("s", Modifiers::NONE)),
        [Sent::Submit],
        "a typed key edits and nothing more"
    );
}

/// The control layer's fields all send the marker on Enter.
#[test]
fn the_control_layers_fields_send_the_entered_marker() {
    let focus = ControlFocus::<TestKey>::default();
    let controls = Controls::new(LIVE_DARK, &focus);
    let id = ControlId::field(View::Track, TestKey(1));
    let entered = |m: &TestMessage| matches!(m, TestMessage::Tick);
    let number = controls.number(
        Control::new(id, TestHelp::SurfaceNumber, Number::new("")),
        "93",
        move |_| TestMessage::Focused(id),
        TestMessage::Commit,
        None,
    );
    let text = controls.text(
        Control::new(
            id,
            TestHelp::SurfaceText,
            Text {
                placeholder: "".into(),
            },
        ),
        "a",
        move |_| TestMessage::Focused(id),
        TestMessage::Commit,
    );
    for (name, element) in [("number", number), ("text", text)] {
        let outcome = press_in(element, entered, Modifiers::NONE, &[enter_press()]);
        assert_eq!(outcome[0].edits, 1, "{name}: Enter sends the marker once");
    }
}

/// A named key as the window sends it, with `modifiers`; Return carries the text macOS gives it.
fn named_press(key: Named, modifiers: Modifiers) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        modified_key: Key::Named(key),
        key: Key::Named(key),
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: Location::Standard,
        modifiers,
        text: (key == Named::Enter).then(|| "\r".into()),
        repeat: false,
    })
}

#[derive(Clone, Debug, PartialEq)]
enum Line {
    Edited(String),
    Submit,
    Add,
    Up,
    Down,
    Remove,
}

/// A line of a stack holding `value`, answering every line key.
fn line_field<'a>(value: &str) -> iced::Element<'a, Line> {
    TextField::new("", value)
        .on_input(Line::Edited)
        .on_submit(Line::Submit)
        .lines(|_| LineKeys {
            add: Some(Line::Add),
            up: Some(Line::Up),
            down: Some(Line::Down),
            remove: Some(Line::Remove),
            paste: None,
        })
        .width(150)
        .into()
}

/// What one press in a line field publishes, in order, and whether the field took the key.
fn line_press(
    element: iced::Element<'_, Line>,
    event: Event,
    modifiers: Modifiers,
    focus: bool,
) -> (Vec<Line>, bool) {
    let order = std::cell::RefCell::new(Vec::new());
    let outcome = press_with(
        element,
        |m: &Line| {
            order.borrow_mut().push(m.clone());
            true
        },
        modifiers,
        &[event],
        focus,
    );
    (order.into_inner(), outcome[0].captured)
}

/// A line of a block, focused: Shift-Return adds a line and never submits; Return still
/// submits; Up and Down, which iced's input lets go by, move between lines; Backspace removes
/// the line only when it is empty, and otherwise deletes a character.
#[test]
fn a_line_of_a_stack_answers_its_own_keys_while_it_holds_the_keyboard() {
    let shift = Modifiers::SHIFT;
    let none = Modifiers::NONE;
    let cases = [
        (
            "Shift-Return",
            "/a 1",
            named_press(Named::Enter, shift),
            shift,
            vec![Line::Add],
        ),
        (
            "Return",
            "/a 1",
            named_press(Named::Enter, none),
            none,
            vec![Line::Submit],
        ),
        (
            "Up",
            "/a 1",
            named_press(Named::ArrowUp, none),
            none,
            vec![Line::Up],
        ),
        (
            "Down",
            "/a 1",
            named_press(Named::ArrowDown, none),
            none,
            vec![Line::Down],
        ),
        (
            "Backspace, empty",
            "",
            named_press(Named::Backspace, none),
            none,
            vec![Line::Remove],
        ),
        (
            "Backspace, text",
            "/a 1",
            named_press(Named::Backspace, none),
            none,
            // The click put the caret after the `/`.
            vec![Line::Edited("/ 1".into())],
        ),
    ];
    for (name, value, event, modifiers, expected) in cases {
        let (sent, captured) = line_press(line_field(value), event, modifiers, true);
        assert_eq!(sent, expected, "{name}");
        assert!(captured, "{name}: the field takes the key");
    }
}

/// The other lines of the stack hold no keyboard: they answer nothing, and the keys go on.
#[test]
fn a_line_without_the_keyboard_answers_nothing() {
    for (name, event, modifiers) in [
        (
            "Shift-Return",
            named_press(Named::Enter, Modifiers::SHIFT),
            Modifiers::SHIFT,
        ),
        (
            "Up",
            named_press(Named::ArrowUp, Modifiers::NONE),
            Modifiers::NONE,
        ),
        (
            "Backspace",
            named_press(Named::Backspace, Modifiers::NONE),
            Modifiers::NONE,
        ),
    ] {
        let (sent, captured) = line_press(line_field(""), event, modifiers, false);
        assert_eq!(sent, [], "{name}");
        assert!(!captured, "{name}");
    }
}

/// A field that is no line keeps iced's behaviour: Shift-Return submits as Return does, and Up
/// goes on to the window, which moves a list's selection.
#[test]
fn a_plain_field_keeps_shift_return_and_the_arrows_as_they_were() {
    let field = TextField::new("", "/a 1")
        .on_input(Line::Edited)
        .on_submit(Line::Submit)
        .width(150)
        .into();
    let (sent, _) = line_press(
        field,
        named_press(Named::Enter, Modifiers::SHIFT),
        Modifiers::SHIFT,
        true,
    );
    assert_eq!(sent, [Line::Submit]);
    let field = TextField::new("", "/a 1")
        .on_input(Line::Edited)
        .on_submit(Line::Submit)
        .width(150)
        .into();
    let (sent, captured) = line_press(
        field,
        named_press(Named::ArrowUp, Modifiers::NONE),
        Modifiers::NONE,
        true,
    );
    assert_eq!(sent, []);
    assert!(!captured, "Up reaches the window");
}

/// A key a line has no message for (the first line has none above it) goes on as before.
#[test]
fn a_line_key_with_no_message_goes_on() {
    let field = TextField::new("", "/a 1")
        .on_input(Line::Edited)
        .on_submit(Line::Submit)
        .lines(|_| LineKeys {
            down: Some(Line::Down),
            ..LineKeys::default()
        })
        .width(150)
        .into();
    let (sent, captured) = line_press(
        field,
        named_press(Named::ArrowUp, Modifiers::NONE),
        Modifiers::NONE,
        true,
    );
    assert_eq!(sent, []);
    assert!(!captured);
}
