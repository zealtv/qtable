//! A Command-click always answers in the status bar, and on a control of two numbers it is for the number box under it.
use super::tests::{Rig, command, rig, surface};
use super::*;
use crate::device_chain::lfo_face::tests::define;
use iced::{Point, Rectangle, Size};
use qtable_engine::edit::DefinitionEdit;
use qtable_engine::model::{
    ColourControl, ColourSize, Control, EntryKey, FieldType, Handle, JointKind, OscAddress,
};

/// The rig with a Surface of one of each other kind of control on the track Lights, and an LFO that moves Dimmer.
pub(crate) fn kinds() -> (Rig, DeviceId) {
    let mut rig = rig();
    rig.window.resize(Size::new(3400.0, 900.0));
    let lights = rig.lights;
    let names = ["Strobe", "Mode", "Ink", "Wash", "Zoom"];
    let app = rig.app();
    let device = surface(app, lights, "Kinds", &names);
    let keys: Vec<_> = {
        let (_, held) = app.project().device(device).unwrap();
        let view = held.surface_view(&app.project().definitions).unwrap();
        let entries = view.parameters().iter();
        entries
            .map(|entry| (EntryKey(entry.key.0.clone()), entry.fields[0].key.clone()))
            .collect()
    };
    for (at, value_type) in [(0, FieldType::Bool), (2, FieldType::Colour)] {
        let (entry, field) = keys[at].clone();
        let edit = DefinitionEdit::SetFieldType {
            entry,
            field,
            value_type,
        };
        define(app, device, edit);
    }
    let (entry, field) = keys[1].clone();
    let control = Control::Enum;
    let edit = DefinitionEdit::SetFieldControl {
        entry,
        field,
        control,
    };
    define(app, device, edit);
    let colour = JointKind::Colour(ColourControl::new(ColourSize::Picker));
    for (at, kind) in [(3, colour), (4, JointKind::Span)] {
        let (entry, field) = keys[at].clone();
        define(
            app,
            device,
            DefinitionEdit::MakeFieldJoint { entry, field, kind },
        );
    }
    let path = OscAddress::Relative("/go".into());
    let name = "Go".into();
    define(app, device, DefinitionEdit::AddEvent { path, name });
    let (_, held) = app.project().device(device).unwrap();
    let view = held.surface_view(&app.project().definitions).unwrap();
    let entry = EntryKey(view.events()[0].key.0.clone());
    for value_type in [FieldType::Float, FieldType::String, FieldType::Colour] {
        let entry = entry.clone();
        define(app, device, DefinitionEdit::AddField { entry, value_type });
    }
    rig.name();
    let lfo = rig.lfo(lights, &["Dimmer"]);
    rig.select_device(lfo);
    (rig, lfo)
}

fn says(rig: &Rig) -> Option<&str> {
    rig.window.app.status.message()
}

/// A Command-click at `at`, and what it says.
fn answer(rig: &mut Rig, at: Point) -> String {
    rig.app().status.clear();
    command(rig, true);
    rig.window.rest();
    rig.window.click(at);
    command(rig, false);
    says(rig).unwrap_or_default().to_owned()
}

/// Where the control of the entry called `name` shows, by what it declares.
pub(crate) fn entry(rig: &mut Rig, name: &str) -> Vec<(Rectangle, ControlRef)> {
    let key = name.to_lowercase();
    let mut drives = rig.drives();
    drives.retain(|(_, control)| match control {
        ControlRef::Argument(of) | ControlRef::Handle { control: of, .. } => {
            of.parameter.key.0.contains(&key)
        }
        ControlRef::Event { event, .. } | ControlRef::EventArgument { event, .. } => {
            event.key.0.contains(&key)
        }
        _ => false,
    });
    assert!(!drives.is_empty(), "{name} is out of sight");
    drives
}

#[test]
fn it_says_what_it_did() {
    let (mut rig, lfo) = kinds();
    let haze = rig.shown("Haze").center();
    assert_eq!(answer(&mut rig, haze), "LFO now moves Haze, \u{b1}0.25.");
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 2)));
    let dimmer = rig.shown("Dimmer").center();
    assert_eq!(answer(&mut rig, dimmer), "LFO already moves Dimmer.");
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 1)));
    assert_eq!(rig.moved(), ["Dimmer", "Haze"]);
    // By the modulator's own name.
    let name = "Slow".to_owned();
    let device = lfo;
    rig.edit(ProjectEdit::RenameDevice { device, name });
    assert_eq!(answer(&mut rig, haze), "Slow already moves Haze.");
}

#[test]
fn it_says_why_a_control_can_not_be_added() {
    let (mut rig, lfo) = kinds();
    for (name, what) in [
        ("Strobe", "a switch"),
        ("Mode", "a list"),
        ("Ink", pick::WHOLE_COLOUR),
        ("Go", "a button"),
    ] {
        let mut parts = entry(&mut rig, name);
        parts.retain(|(_, of)| !matches!(of, ControlRef::EventArgument { .. }));
        let at = parts[0].0.center();
        let says = format!("An LFO can't move {what}.");
        assert_eq!(answer(&mut rig, at), says, "{name}");
    }
    let colour = entry(&mut rig, "Wash");
    for (place, control) in colour {
        let chip = matches!(
            control,
            ControlRef::Handle {
                handle: Handle::Chip(_),
                ..
            }
        );
        let says = if chip {
            "An LFO can't move a colour's chips."
        } else {
            "Right-click the colour to choose which part of it to modulate."
        };
        assert_eq!(answer(&mut rig, place.center()), says);
    }
    // What an event sends, which no controller sets where it holds no number.
    let values = entry(&mut rig, "Go").into_iter();
    let mut values = values.filter(|(_, of)| matches!(of, ControlRef::EventArgument { .. }));
    let at = values.next().expect("the event's number shows").0.center();
    assert_eq!(answer(&mut rig, at), "An LFO can't move an event's value.");
    let others = crate::control::map_layer::others(|operation| rig.window.operate(operation));
    let whats: Vec<_> = others.iter().map(|other| other.1).collect();
    assert_eq!(whats, [pick::TEXT, pick::WHOLE_COLOUR]);
    for (place, what) in others {
        let says = format!("An LFO can't move {what}.");
        assert_eq!(answer(&mut rig, place.center()), says);
    }
    // One of an LFO's own numbers.
    let own = rig.drives().into_iter().find(|(_, control)| match control {
        ControlRef::Argument(of) => {
            of.parameter.device == qtable_engine::model::DeviceRef::Chain(lfo)
        }
        _ => false,
    });
    let at = own.expect("the LFO shows").0.center();
    assert_eq!(
        answer(&mut rig, at),
        "An LFO can't move a modulator's number."
    );
    assert_eq!(rig.moved(), ["Dimmer"]);
    assert!(
        rig.window.app.device_chain.face.exact.is_none(),
        "no field was entered"
    );
}

#[test]
fn with_no_lfo_in_the_tab_it_says_to_select_one() {
    let (mut rig, _) = kinds();
    let haze = rig.shown("Haze").center();
    rig.click_in_tab("let-go");
    let select = "Select an LFO, then \u{2318}-click a control to add it.";
    assert_eq!(answer(&mut rig, haze), select);
    rig.click_in_tab("hold");
    let held =
        "Hold is on. Switch it off and select an LFO, then \u{2318}-click a control to add it.";
    assert_eq!(answer(&mut rig, haze), held);
    assert_eq!(rig.moved(), ["Dimmer"]);
}

/// The number boxes of the pad or the span over `body`, from the left.
fn boxes(rig: &mut Rig, body: Rectangle) -> Vec<(Rectangle, ControlRef)> {
    let mut boxes = crate::control::map_layer::numbers(|operation| rig.window.operate(operation));
    boxes.retain(|(place, _)| place.intersects(&body));
    boxes.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
    boxes
}

/// Both boxes of a pad stand in its lower half, which is Y to a controller.
#[test]
fn a_pad_and_a_span_are_joined_by_their_number_boxes() {
    for (name, body_says, names) in [
        (
            "Beam",
            "\u{2318}-click the X or the Y number to add it.",
            ["Beam X", "Beam Y"],
        ),
        (
            "Zoom",
            "\u{2318}-click the Low or the High number to add it.",
            ["Zoom low", "Zoom high"],
        ),
    ] {
        let (mut rig, _) = kinds();
        let parts = entry(&mut rig, name);
        let body = parts[1..]
            .iter()
            .fold(parts[0].0, |all, part| all.union(&part.0));
        let held = boxes(&mut rig, body);
        assert_eq!(held.len(), 2, "{name}");
        for (place, _) in &held {
            assert!(place.is_within(&body), "{name}");
        }
        // Between the boxes, and for a pad in both its halves.
        let gap = (held[0].0.x + held[0].0.width + held[1].0.x) / 2.0;
        let mut off = vec![Point::new(gap, held[0].0.center_y())];
        if name == "Beam" {
            off.extend(parts.iter().map(|(half, _)| half.center()));
        }
        for at in off {
            assert_eq!(answer(&mut rig, at), body_says, "{name}");
        }
        assert_eq!(rig.moved(), ["Dimmer"], "{name}");
        for ((place, control), called) in held.into_iter().zip(names) {
            let says = format!("LFO now moves {called}, \u{b1}0.25.");
            assert_eq!(answer(&mut rig, place.center()), says);
            let moved = rig.rows().last().unwrap().target.clone();
            assert_eq!(ControlRef::Argument(moved), control);
        }
    }
}

/// A press without the key, and Map Mode, still go by the halves and thirds.
#[test]
fn a_controller_is_still_given_to_the_halves() {
    let (mut rig, _) = kinds();
    let parts = entry(&mut rig, "Beam");
    let body = parts[0].0.union(&parts[1].0);
    let x = boxes(&mut rig, body)[0].0.center();
    crate::map_mode::update(rig.app(), crate::map_mode::Action::Toggle);
    command(&mut rig, true);
    rig.window.rest();
    rig.window.click(x);
    command(&mut rig, false);
    let taken = rig.window.app.map_mode.selected_control.clone();
    assert_eq!(taken.as_ref(), Some(&parts[1].1), "Y, by the lower half");
}

/// Moves the pointer to `at`, and has the frames there.
fn pointed(rig: &mut Rig, at: Point) -> Vec<(Rectangle, bool)> {
    rig.window.cursor = at;
    let moved = iced::mouse::Event::CursorMoved { position: at };
    rig.window.event(iced::Event::Mouse(moved));
    rig.window.pointed()
}

/// With Command held, the frame under the pointer says before the click what the click would: orchid where it would add
/// the control, grey with a bar where it can't.
#[test]
fn the_frame_under_the_pointer_says_whether_a_command_click_would_add() {
    let (mut rig, lfo) = kinds();
    let haze = rig.shown("Haze");
    assert_eq!(pointed(&mut rig, haze.center()), [], "without the key");
    // The key goes down over a control that the pointer stands on already.
    command(&mut rig, true);
    assert_eq!(rig.window.pointed(), [(haze, true)]);
    for name in ["Strobe", "Mode", "Go"] {
        let (place, _) = entry(&mut rig, name)[0];
        assert_eq!(
            pointed(&mut rig, place.center()),
            [(place, false)],
            "{name}"
        );
    }
    let others = crate::control::map_layer::others(|operation| rig.window.operate(operation));
    for (place, what) in others {
        assert_eq!(
            pointed(&mut rig, place.center()),
            [(place, false)],
            "{what}"
        );
    }
    // A pad is joined by its number boxes, and off them they are what is framed.
    let halves = entry(&mut rig, "Beam");
    let held = boxes(&mut rig, halves[0].0.union(&halves[1].0));
    let both: Vec<_> = held.iter().map(|(place, _)| (*place, true)).collect();
    assert_eq!(pointed(&mut rig, halves[0].0.center()), both);
    for one in both {
        assert_eq!(pointed(&mut rig, one.0.center()), [one]);
    }
    // A track's name has a use of its own for the key.
    let header = rig.drives().into_iter();
    let mut header = header.filter(|(_, of)| matches!(of, ControlRef::TrackSelect(_)));
    let (place, _) = header.next().expect("a track's header declares itself");
    assert_eq!(pointed(&mut rig, place.center()), []);
    assert_eq!(pointed(&mut rig, haze.center()), [(haze, true)]);
    command(&mut rig, false);
    assert_eq!(rig.window.pointed(), [], "the key is up");
    command(&mut rig, true);
    assert_eq!(rig.window.pointed(), [(haze, true)]);
    let unfocused = iced::Event::Window(iced::window::Event::Unfocused);
    rig.window.event(unfocused);
    assert_eq!(rig.window.pointed(), [], "the window lost the keys");
    // With no LFO in the tab nothing is framed, nor with the tab away.
    rig.click_in_tab("let-go");
    command(&mut rig, true);
    assert_eq!(pointed(&mut rig, haze.center()), [], "no LFO");
    command(&mut rig, false);
    rig.select_device(lfo);
    let browser = crate::sidebar::Action::Show(ColumnView::Browser);
    rig.send(Message::Sidebar(browser));
    command(&mut rig, true);
    assert_eq!(pointed(&mut rig, haze.center()), [], "the tab is away");
}

/// A line of a point parts what a controller takes of a pad, a span and a colour: a Command-click on it isn't the
/// control's either.
#[test]
fn a_command_click_on_the_line_between_two_parts_plays_nothing() {
    let between = |parts: &[(Rectangle, ControlRef)]| -> Vec<Point> {
        let mut lines = Vec::new();
        for (one, _) in parts {
            for (other, _) in parts {
                let down = other.y - (one.y + one.height);
                let along = other.x - (one.x + one.width);
                if (0.5..1.5).contains(&down) && one.x == other.x {
                    lines.push(Point::new(one.x + 8.0, one.y + one.height + down / 2.0));
                }
                if (0.5..1.5).contains(&along) && one.y == other.y {
                    lines.push(Point::new(one.x + one.width + along / 2.0, one.y + 4.0));
                }
            }
        }
        lines
    };
    for (name, says_of) in [
        ("Beam", "\u{2318}-click the X or the Y number to add it."),
        (
            "Zoom",
            "\u{2318}-click the Low or the High number to add it.",
        ),
        (
            "Wash",
            "Right-click the colour to choose which part of it to modulate.",
        ),
    ] {
        let (mut rig, _) = kinds();
        let parts = entry(&mut rig, name);
        let lines = between(&parts);
        assert!(!lines.is_empty(), "{name}: {parts:?}");
        for at in lines {
            let revision = rig.app().project_revision();
            assert_eq!(answer(&mut rig, at), says_of, "{name} at {at:?}");
            assert_eq!(rig.app().project_revision(), revision, "{name} at {at:?}");
        }
    }
}

/// The click is one away from a field that is typed in: what was typed is entered, and the keys are the list's.
#[test]
fn a_command_click_takes_the_keys_from_a_field() {
    for (name, adds) in [("Haze", true), ("Strobe", false)] {
        let (mut rig, _) = kinds();
        rig.click_in_tab("filter");
        rig.window.type_text("z");
        assert_eq!(rig.app().sidebar.modulation.filter, "z");
        let at = entry(&mut rig, name)[0].0.center();
        assert!(types(&mut rig), "the field has the keys");
        answer(&mut rig, at);
        assert!(!types(&mut rig), "{name}: no field has them");
        assert_eq!(rig.moved().len(), 1 + usize::from(adds), "{name}");
        rig.window.type_text("q");
        assert_eq!(rig.app().sidebar.modulation.filter, "z", "{name}");
        if adds {
            rig.key(iced::keyboard::key::Named::Delete);
            assert_eq!(rig.moved(), ["Dimmer"], "Delete is the new row's");
        }
    }
}

/// Whether a text field has the keys.
fn types(rig: &mut Rig) -> bool {
    use iced::advanced::widget::{Id, Operation, operation::Focusable};
    struct Any(bool);
    impl Operation for Any {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
            self.0 |= state.is_focused();
        }
    }
    let mut any = Any(false);
    rig.window.operate(&mut any);
    any.0
}

/// The frame goes with the LFO, also while the key stays down.
#[test]
fn the_frame_goes_when_the_tab_lets_go_of_its_lfo() {
    let (mut rig, _) = kinds();
    let haze = rig.shown("Haze").center();
    command(&mut rig, true);
    assert_eq!(pointed(&mut rig, haze).len(), 1);
    rig.send(msg(Action::LetGo));
    let now = iced::window::Event::RedrawRequested(iced::time::Instant::now());
    rig.window.event(iced::Event::Window(now));
    assert_eq!(rig.window.pointed(), []);
}
