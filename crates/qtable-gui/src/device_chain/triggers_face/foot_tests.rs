//! The foot of the Triggers face (decided 2026-12-23): closed, what it reads is what a fire sends; open, it is
//! where rows are typed.
use super::pad_tests::{Rig, map_row, note, rig, words};
use super::tests::{add_cue, send_midi};
use super::*;
use crate::control_focus::View;
use crate::device_chain::surface_face::hover;
use crate::drafts::ControlId;
use crate::inspector::message_line;
use iced::keyboard::{Key, key::Named};
use iced::{Point, mouse};
use qtable_engine::engine::Engine;
use qtable_engine::model::*;
use qtable_engine::sent::OscType;
use std::time::Duration;

/// The rig's track with a Surface: an Int `cue`, a Float `opacity` with a dial, and a path variable `box`.
pub(super) fn surface_rig() -> Rig {
    let mut rig = rig(false);
    let app = &mut rig.window.app;
    add_cue(app);
    let mut project = app.project().clone();
    let mut opacity = FieldDef::new(FieldKey("v".into()), FieldType::Float, true);
    opacity.range = Some([0.0, 1.0]);
    opacity.control = Control::Dial;
    opacity.default = OscArgument::Float(0.8);
    let (surface, definition) = project.tracks[0]
        .first_surface_mut_or_insert(&mut project.definitions, || DeviceId(90))
        .into_split();
    definition.parameters.push(ParameterDef {
        key: EntryKey("opacity".into()),
        name: "Opacity".into(),
        path: OscAddress::Relative("/opacity".into()),
        description: String::new(),
        fields: vec![opacity],
        send_mode: SendMode::Continuous,
        source: None,
    });
    let values = VariableValues::range(2, 9);
    let key = VariableKey("box".into());
    surface
        .variables
        .push(PathVariable::new(key, "box", values));
    project.seed_values();
    app.engine = Engine::new(project).unwrap();
    app.snapshot = app.engine.snapshot();
    rig
}

fn retype(rig: &mut Rig, text: &str) {
    let edit = TriggersEdit::Change {
        row: rig.keys[0].clone(),
        text: text.into(),
    };
    let app = &mut rig.window.app;
    assert!(
        run(app, rig.id, edit, None, "test"),
        "{text}: {:?}",
        app.status.message()
    );
    app.snapshot = app.engine.snapshot();
}

/// What the foot says will go: whether it says so, the address, and its values as the wire has them, None for
/// one drawn at the fire.
fn told(rig: &Rig) -> (bool, String, Vec<Option<OscType>>) {
    let (line, boxed) = foot::shown(&rig.window.app, rig.id).expect("a row to tell");
    let address = line.addresses().first().map(|a| a.address.clone());
    let values = (line.arguments.iter()).map(|argument| match &argument.value {
        message_line::Value::Sent(value) => Some(match value.clone() {
            OscArgument::Int(v) => OscType::Int(v),
            OscArgument::Float(v) => OscType::Float(v),
            OscArgument::String(v) => OscType::String(v),
            OscArgument::Bool(v) => OscType::Bool(v),
            OscArgument::Colour(_) => unreachable!("no row here sends one"),
        }),
        _ => None,
    });
    let sends = boxed.sends != crate::control::path_readout::Sends::Never;
    (sends, address.unwrap_or_default(), values.collect())
}

/// The boxes as drawn: what fills each, and its value.
fn boxes(rig: &Rig) -> Vec<String> {
    let (line, _) = foot::shown(&rig.window.app, rig.id).unwrap();
    (line.arguments.iter())
        .map(|a| match &a.variable {
            Some(from) => format!("{from} {}", a.reads()),
            None => a.reads().into_owned(),
        })
        .collect()
}

/// While a clip moves what the row reads, the line stands still, roomy or short: no box moves, nothing after
/// one does, and the same of the line is there.
#[test]
fn no_part_of_the_foot_moves_while_the_values_it_reads_do() {
    use qtable_engine::scheduler::{AutomationState, AutomationValue};
    let mut rig = surface_rig();
    let at = rig.pad(0).center();
    rig.move_to(at);
    retype(
        &mut rig,
        "/{var.box}/go {surface.opacity} {var.box} {surface.opacity * 0.5} {surface.cue} 9",
    );
    let app = &rig.window.app;
    let track = app.project().tracks[0].clone();
    let (surface, definition) = (app.project().tracks[0].devices.iter())
        .find_map(|d| Some((d.id, d.surface_view(&app.project().definitions)?)))
        .unwrap();
    let field = |key: &str, field: FieldKey| FieldRef {
        parameter: ParameterRef {
            track: track.id,
            device: DeviceRef::Chain(surface),
            key: ParameterKey(key.into()),
        },
        field,
    };
    let opacity = field("opacity", FieldKey("v".into()));
    let place = field(TARGET_PATH, definition.variables()[0].field_key());
    for width in (0..900).step_by(3).map(|w| w as f32) {
        let mut first = None;
        for (value, number) in [(0.5, 2.0), (0.4831, 9.0), (0.1111, 4.0), (1.0, 8.0)] {
            let now = |field: &FieldRef, value| AutomationValue {
                field: field.clone(),
                value,
                state: AutomationState::Following,
                clip: None,
            };
            rig.window.app.snapshot.automation = vec![now(&opacity, value), now(&place, number)];
            let (line, boxed) = foot::shown(&rig.window.app, rig.id).unwrap();
            assert!(
                line.segments()
                    .last()
                    .unwrap()
                    .path
                    .contains(&number.to_string())
            );
            let places = message_line::boxed_places(&line, boxed, width);
            assert!(width < 850.0 || places.boxes.len() == 5);
            assert_eq!(
                places,
                *first.get_or_insert_with(|| places.clone()),
                "{width}"
            );
        }
    }
}

#[test]
fn what_the_foot_tells_is_what_a_click_sends() {
    let mut rig = surface_rig();
    let at = rig.pad(0).center();
    rig.move_to(at);
    for (text, address, shown) in [
        ("/go 1", "/out/t/lx/go", &["1"][..]),
        ("/go 0.25", "/out/t/lx/go", &["0.25"]),
        ("/go hello", "/out/t/lx/go", &["hello"]),
        ("/go \"two words\"", "/out/t/lx/go", &["\"two words\""]),
        ("/go true false", "/out/t/lx/go", &["true", "false"]),
        ("/go 1 0.5 on", "/out/t/lx/go", &["1", "0.5", "on"]),
        ("/go", "/out/t/lx/go", &[]),
        ("abs /lx/blackout 1", "/lx/blackout", &["1"]),
        ("/go {surface.cue}", "/out/t/lx/go", &["cue 0"]),
        (
            "/go {surface.opacity} 9",
            "/out/t/lx/go",
            &["opacity 0.80", "9"],
        ),
        (
            "/go {surface.opacity * 0.5}",
            "/out/t/lx/go",
            &["{surface.opacity * 0.5} 0.40"],
        ),
        ("/go {var.box}", "/out/t/lx/go", &["box 2"]),
        ("/{var.box}/go 1", "/out/t/lx/2/go", &["1"]),
        ("abs /{var.box}/go", "/2/go", &[]),
    ] {
        retype(&mut rig, text);
        let (sends, told_address, values) = told(&rig);
        assert!(sends, "{text}");
        assert_eq!(told_address, address, "{text}");
        assert_eq!(boxes(&rig), shown, "{text}");
        rig.window.click(at);
        let heard = (rig.receiver).wait_for_messages(1, Duration::from_secs(2));
        let heard = heard.unwrap().remove(0).1;
        assert_eq!(heard.addr, told_address, "{text}");
        let heard: Vec<_> = heard.args.into_iter().map(Some).collect();
        assert_eq!(values, heard, "{text}");
    }
}

#[test]
fn a_value_moved_on_the_surface_is_told_as_it_stands() {
    let mut rig = surface_rig();
    let at = rig.pad(0).center();
    rig.move_to(at);
    retype(&mut rig, "/go {surface.cue}");
    // A setter fired by hand moves the control without an edit.
    let set = TriggersEdit::Change {
        row: rig.keys[2].clone(),
        text: "surface.cue += 7".into(),
    };
    assert!(run(&mut rig.window.app, rig.id, set, None, "test"));
    let last = rig.pad(2).center();
    rig.window.click(last);
    let mut waited = 0;
    rig.move_to(at);
    while boxes(&rig) != ["cue 7"] {
        waited += 1;
        assert!(waited < 100, "{:?}", boxes(&rig));
        std::thread::sleep(Duration::from_millis(10));
        rig.move_to(at);
    }
    rig.window.click(at);
    let heard = rig.receiver.wait_for_messages(1, Duration::from_secs(2));
    assert_eq!(heard.unwrap()[0].1.args, [OscType::Int(7)]);
}

#[test]
fn what_only_the_fire_settles_stands_in_braces() {
    let mut rig = surface_rig();
    let at = rig.pad(0).center();
    rig.move_to(at);
    retype(&mut rig, "/{pick(0..3)}/go {rand(0, 9)} 5");
    let (sends, address, values) = told(&rig);
    assert!(sends);
    assert_eq!(address, "/out/t/lx/{pick(0..3)}/go");
    assert_eq!(values, [None, Some(OscType::Int(5))]);
    assert_eq!(boxes(&rig), ["{rand(0, 9)}", "5"]);
    // A setter before the message changes what it reads, so the value now isn't the one that goes.
    retype(&mut rig, "surface.cue += 1\n/cue/go {surface.cue}");
    assert_eq!(boxes(&rig), ["{surface.cue}"]);
    assert!(words(&rig.window.app, rig.id).len() > 3);
    rig.window.click(at);
    let heard = rig.receiver.wait_for_messages(1, Duration::from_secs(2));
    assert_eq!(heard.unwrap()[0].1.args, [OscType::Int(1)], "and not 0");
    // After it, it changes nothing.
    retype(&mut rig, "/cue/go {surface.opacity}\nsurface.opacity = 0.1");
    assert_eq!(boxes(&rig), ["opacity 0.80"]);
    let (line, _) = foot::shown(&rig.window.app, rig.id).unwrap();
    assert_eq!(line.more_lines, 1);
}

/// The word follows the clip: with none playing on the track a press sends nothing.
#[test]
fn a_row_that_reads_the_clip_is_said_to_send_while_one_plays() {
    let mut rig = surface_rig();
    let at = rig.pad(0).center();
    rig.move_to(at);
    let playing = |rig: &mut Rig, playing: bool, slot: Option<usize>| {
        rig.window.app.snapshot.playing = playing;
        rig.window.app.snapshot.tracks[0].playing_slot = slot;
    };
    for text in [
        "/at {clip.phase}",
        "/at 1 {clip.beat * 2}",
        "/{int(clip.beat)}/at",
    ] {
        retype(&mut rig, text);
        assert!(!told(&rig).0, "{text}");
        rig.window.click(at);
        let heard = rig
            .receiver
            .wait_for_messages(1, Duration::from_millis(150));
        assert!(heard.is_err(), "{text}: a press sends nothing");
        playing(&mut rig, true, Some(0));
        assert!(told(&rig).0, "{text}");
        playing(&mut rig, true, None);
        assert!(!told(&rig).0, "{text}: another track's clip");
        playing(&mut rig, false, Some(0));
        assert!(!told(&rig).0, "{text}: stopped");
    }
    // The set's own time needs no clip.
    retype(&mut rig, "/at {set.tempo}");
    assert!(told(&rig).0);
}

/// What stops everything the device sends: each way, the foot against what a press puts on the wire. The
/// Surface's own foot line asks the same.
#[test]
fn a_device_whose_sends_go_nowhere_is_not_said_to_send() {
    use crate::device_chain::surface_face::message;
    let surface = DeviceId(90);
    type Stop = fn(&mut Project);
    let device: Stop = |p| {
        p.tracks[0]
            .devices
            .iter_mut()
            .for_each(|d| d.active = false)
    };
    let mute: Stop = |p| p.tracks[0].mixer.active = false;
    let solo: Stop = |p| {
        let mut other = Track::new(TrackId(77), "Other", p.scenes.len());
        other.mixer.solo = true;
        p.tracks.push(other);
    };
    let output: Stop = |p| {
        let outputs = p.routed_outputs(p.tracks[0].id).map(|o| o.id);
        for id in outputs.collect::<Vec<_>>() {
            p.track_mut(id).unwrap().mixer.active = false;
        }
    };
    let route: Stop = |p| p.tracks[0].route = Route::default();
    let ways = [
        ("the device off", device),
        ("the track muted", mute),
        ("another track on Solo", solo),
        ("the output muted", output),
        ("no output", route),
    ];
    for (what, stop) in ways {
        let mut rig = surface_rig();
        let at = rig.pad(0).center();
        rig.move_to(at);
        let app = &mut rig.window.app;
        let entry = Touched::Entry(EntryKey("opacity".into()));
        message::touch(app, surface, entry);
        let said = |app: &App| {
            let sends = message::line(app, surface).expect("the entry").1.sends;
            sends != crate::control::path_readout::Sends::Never
        };
        assert!(said(app), "{what}: before");
        assert!(told(&rig).0, "{what}: before");
        let app = &mut rig.window.app;
        let mut project = app.project().clone();
        stop(&mut project);
        app.engine = Engine::new(project).unwrap();
        app.snapshot = app.engine.snapshot();
        assert!(!said(app), "{what}: the Surface");
        assert!(!told(&rig).0, "{what}");
        rig.window.click(at);
        let heard = rig
            .receiver
            .wait_for_messages(1, Duration::from_millis(150));
        assert!(heard.is_err(), "{what}: a press sends nothing");
    }
}

#[test]
fn a_row_that_sends_nothing_is_not_said_to_send() {
    let mut rig = surface_rig();
    let at = rig.pad(0).center();
    rig.move_to(at);
    retype(&mut rig, "surface.cue += 1");
    let (sends, address, _) = told(&rig);
    assert_eq!((sends, address.as_str()), (false, ""));
    assert_eq!(boxes(&rig), ["surface.cue += 1"]);
    // A read whose Surface has gone since.
    retype(&mut rig, "/go {surface.cue}");
    assert!(told(&rig).0);
    let app = &mut rig.window.app;
    let remove = Command::Edit(ProjectEdit::RemoveDevices {
        devices: vec![DeviceId(90)],
    });
    assert!(crate::edit_actions::run_edit(app, remove));
    assert!(!told(&rig).0);
    assert_eq!(boxes(&rig), ["{surface.cue}"]);
    rig.window.click(at);
    let heard = rig
        .receiver
        .wait_for_messages(1, Duration::from_millis(300));
    assert!(heard.is_err(), "{heard:?}");
}

/// The number at the start of the foot, or None while it says `Message`.
fn number(rig: &Rig) -> Option<String> {
    foot::shown(&rig.window.app, rig.id).and_then(|(_, boxed)| boxed.name)
}

#[test]
fn the_foot_follows_the_pointer_and_then_the_row_last_fired_by_hand() {
    let mut rig = rig(false);
    let pads: Vec<_> = (0..3).map(|at| rig.pad(at)).collect();
    let away = Point::new(pads[0].x + 20.0, pads[0].y - 40.0);
    assert_eq!(number(&rig), None);
    assert_eq!(words(&rig.window.app, rig.id).last().unwrap(), "Message");
    rig.move_to(pads[1].center());
    assert_eq!(number(&rig).as_deref(), Some("2"));
    rig.move_to(away);
    assert_eq!(number(&rig), None, "pointing is no touch");
    rig.window.click(pads[2].center());
    rig.move_to(pads[0].center());
    assert_eq!(number(&rig).as_deref(), Some("1"));
    rig.move_to(away);
    assert_eq!(number(&rig).as_deref(), Some("3"), "the row clicked last");
    // A note fires a row and leaves the foot.
    map_row(&mut rig.window.app, rig.id, 0, note(36));
    let heard = |rig: &Rig| {
        let heard = rig.receiver.wait_for_messages(1, Duration::from_secs(2));
        heard.unwrap().remove(0).1.addr
    };
    assert_eq!(heard(&rig), "/out/t/lx/bang");
    send_midi(&mut rig.window.app, [0x90, 36, 100]);
    assert_eq!(heard(&rig), "/out/t/lx/go");
    assert_eq!(number(&rig).as_deref(), Some("3"));
    // The row goes, and what it said with it.
    remove(&mut rig.window.app, rig.id, rig.keys[2].clone());
    assert_eq!(number(&rig), None);
}

/// In the gap between two rows the foot holds still: neither takes it from the other move after move.
#[test]
fn a_pointer_moving_in_the_gap_between_two_rows_keeps_to_one() {
    let mut rig = rig(false);
    let (first, second) = (rig.pad(0), rig.pad(1));
    let gap = second.y - (first.y + first.height);
    assert_eq!(gap, 2.0);
    for y in [0.0, 0.5, 1.5, 2.0] {
        rig.move_to(first.center());
        let at = Point::new(first.x + 50.0, first.y + first.height + y);
        rig.move_to(at);
        let settled = rig.window.app.device_chain.hovered.clone();
        for x in 0..6 {
            rig.move_to(Point::new(at.x + x as f32, at.y));
            let now = rig.window.app.device_chain.hovered.clone();
            assert_eq!(now, settled, "{y}");
        }
        assert!(hover::shown(&rig.window.app, rig.id).is_some(), "{y}");
    }
}

fn field(rig: &Rig, field: TriggersField) -> iced::Rectangle {
    let field = ControlId::field(View::Track, key(rig.id, field));
    rig.window.bounds(field)
}

#[test]
fn open_the_path_and_the_new_row_field_stand_at_the_foot_however_long_the_list() {
    let mut rig = rig(true);
    let (path, new) = (
        field(&rig, TriggersField::Path),
        field(&rig, TriggersField::Message),
    );
    assert_eq!((path.width, path.height, new.height), (150.0, 20.0, 20.0));
    assert_eq!(path.y, new.y);
    let first = rig.pad(0);
    assert_eq!(
        path.y - first.y,
        detail::TRIGGERS_LIST_HEIGHT + detail::TRIGGERS_FOOT_GAP
    );
    let rows = (3..MAX_ROWS).map(|n| qtable_engine::edit::NewTriggerRow::message(format!("/{n}")));
    let rows = rows.collect();
    let add = TriggersEdit::Add { before: None, rows };
    assert!(run(&mut rig.window.app, rig.id, add, None, "test"));
    assert_eq!(
        field(&rig, TriggersField::Message),
        new,
        "in view with the list at its top"
    );
    // With a row selected it is a prompt; a press there leaves the row and takes the keyboard.
    let row = Point::new(first.x + 150.0, first.center_y());
    rig.window.click(row);
    assert!(selected(&rig.window.app, rig.id).is_some());
    rig.window.click(new.center());
    assert_eq!(selected(&rig.window.app, rig.id), None);
    rig.window.type_text("/typed");
    let draft = key(rig.id, TriggersField::Message);
    assert_eq!(rig.window.app.drafts.values.get(&draft).unwrap(), "/typed");
}

const MAX_ROWS: usize = 60;

/// How far the list is scrolled, and how far it can be.
pub(super) fn scrolled(rig: &mut Rig) -> (f32, f32) {
    struct Offset(iced::widget::Id, Option<(f32, f32)>);
    impl iced::advanced::widget::Operation for Offset {
        fn traverse(
            &mut self,
            children: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation),
        ) {
            children(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&iced::widget::Id>,
            bounds: iced::Rectangle,
            content: iced::Rectangle,
            translation: iced::Vector,
            _: &mut dyn iced::advanced::widget::operation::Scrollable,
        ) {
            if id == Some(&self.0) {
                self.1 = Some((translation.y, content.height - bounds.height));
            }
        }
    }
    let mut offset = Offset(scroll_id(rig.id), None);
    rig.window.operate(&mut offset);
    offset.1.expect("a list")
}

#[test]
fn return_at_the_foot_adds_a_row_shows_it_and_keeps_the_keyboard() {
    let mut rig = rig(true);
    let rows = (0..20).map(|n| qtable_engine::edit::NewTriggerRow::message(format!("/{n}")));
    let rows = rows.collect();
    let add = TriggersEdit::Add { before: None, rows };
    assert!(run(&mut rig.window.app, rig.id, add, None, "test"));
    let new = field(&rig, TriggersField::Message).center();
    rig.window.click(new);
    assert_eq!(scrolled(&mut rig).0, 0.0, "a click there leaves the list");
    rig.window.type_text("/typed 1");
    rig.enter();
    let (at, end) = scrolled(&mut rig);
    assert!(end > 0.0 && at == end, "{at} of {end}");
    // Straight on to the next.
    rig.window.type_text("/{0..2}/id");
    rig.enter();
    let count = |rig: &Rig| list(&rig.window.app, rig.id).unwrap().1.entries.len();
    assert_eq!(count(&rig), 27);
    let (at, end) = scrolled(&mut rig);
    assert_eq!(at, end);
    // A refused one keeps its text, and its place.
    rig.window.type_text("no slash");
    rig.enter();
    assert_eq!(count(&rig), 27);
    let draft = key(rig.id, TriggersField::Message);
    assert!(rig.window.app.drafts.errors.contains_key(&draft));
    assert_eq!(
        rig.window.app.drafts.values.get(&draft).unwrap(),
        "no slash"
    );
    // Escape takes it back.
    rig.window.key(Key::Named(Named::Escape));
    assert_eq!(rig.window.app.drafts.values.get(&draft), None);
    assert_eq!(count(&rig), 27);
}

#[test]
fn an_empty_device_opens_ready_for_its_first_row() {
    let mut rig = rig(false);
    let edit = TriggersEdit::Remove(rig.keys.clone());
    assert!(run(&mut rig.window.app, rig.id, edit, None, "test"));
    let shown = words(&rig.window.app, rig.id);
    assert_eq!(
        shown,
        [
            "0 TRIGGERS",
            "No triggers yet.",
            "Open the device to type some.",
            "Message"
        ]
    );
    let fold = crate::device_chain::surface_face::Action::Fold(rig.id);
    let task = crate::device_chain::surface_face::update(&mut rig.window.app, fold);
    rig.window.task(task);
    let shown = words(&rig.window.app, rig.id);
    assert_eq!(
        shown[2],
        "Type a message below and press Return to add a row."
    );
    rig.window.type_text("/first");
    rig.enter();
    assert_eq!(list(&rig.window.app, rig.id).unwrap().1.entries.len(), 1);
}

/// Opening moves no row, and the wheel over the foot scrolls nothing away.
#[test]
fn the_foot_takes_no_press_of_its_own_while_closed() {
    let mut rig = rig(false);
    let last = rig.pad(2);
    let foot = Point::new(last.x + 60.0, last.y + last.height + 8.0 + 14.0);
    rig.window.click(foot);
    rig.window.click_with(foot, mouse::Button::Right);
    assert_eq!(rig.window.app.menu_target(), None);
    let heard = rig
        .receiver
        .wait_for_messages(1, Duration::from_millis(200));
    assert!(heard.is_err());
}
