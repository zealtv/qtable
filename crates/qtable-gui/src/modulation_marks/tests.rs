//! A face with every kind of control that can be moved, as pictures and tests want it, and what its marks say.
use super::*;
use crate::device_chain::lfo_face::tests::define;
use crate::device_chain::typing_tests::{Window, device};
use iced::{Event, Point, Rectangle, Size, Vector};
use qtable_engine::edit::{DefinitionEdit, ModulationEdit, ProjectEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{
    Control, ControlRef, EntryKey, FieldType, JointKind, NewDevice, OscAddress,
};
use qtable_engine::scheduler::ModulatedValues;

mod said;
mod sine;

/// A Surface with every kind of control, moved by one LFO after it.
pub(crate) struct Face {
    pub window: Window,
    pub track: TrackId,
    pub lfo: DeviceId,
    /// Each number by its name, a pad's and a span's as `Beam X`.
    pub controls: Vec<(String, FieldRef)>,
}

/// A name, what plays it, its type, its range, where the hand has its numbers and how far each is moved: not at
/// all where that is 0.
type Kind = (
    &'static str,
    Played,
    FieldType,
    [f64; 2],
    &'static [[f64; 2]],
);

#[derive(Clone, Copy)]
enum Played {
    By(Control),
    Joint(JointKind),
}

const KINDS: &[Kind] = {
    use Control::{Dial, NumberBox, Slider};
    use FieldType::{Float, Int};
    use JointKind::{Span, Xy};
    use Played::{By, Joint};
    const UNIT: [f64; 2] = [0.0, 1.0];
    // As good as none: a parameter always has one.
    const WIDE: [f64; 2] = [-1.0e9, 1.0e9];
    &[
        ("Speed", By(Slider), Float, UNIT, &[[0.4, 0.25]]),
        ("Voices", By(Slider), Int, [0.0, 8.0], &[[3.0, 2.0]]),
        ("Gain", By(Dial), Float, UNIT, &[[0.6, 0.25]]),
        ("Sides", By(Dial), Int, [0.0, 6.0], &[[2.0, 1.0]]),
        ("Rate", By(NumberBox), Float, UNIT, &[[0.55, 0.3]]),
        ("Taps", By(NumberBox), Int, [0.0, 8.0], &[[5.0, 2.0]]),
        ("Offset", By(NumberBox), Float, WIDE, &[[12.5, 4.0]]),
        ("Plain", By(Slider), Float, UNIT, &[[0.5, 0.0]]),
        ("Beam", Joint(Xy), Float, UNIT, &[[0.35, 0.2], [0.6, 0.15]]),
        ("Pan", Joint(Xy), Float, UNIT, &[[0.6, 0.25], [0.4, 0.0]]),
        (
            "Window",
            Joint(Span),
            Float,
            UNIT,
            &[[0.3, 0.1], [0.75, 0.15]],
        ),
        ("Zone", Joint(Span), Float, UNIT, &[[0.2, 0.0], [0.6, 0.2]]),
    ]
};

fn run(app: &mut App, edit: ProjectEdit) {
    app.engine.execute(Command::Edit(edit)).unwrap();
}

fn set(app: &mut App, field: FieldRef, value: f64) {
    let target = field.parameter;
    let values = vec![(field.field, value)];
    run(app, ProjectEdit::SetParameter { target, values });
}

pub(crate) fn every_kind() -> Face {
    let (mut app, surface) = device(NewDevice::Surface);
    let track = app.project().device(surface).unwrap().0.id;
    let mut controls = Vec::new();
    for (name, played, value_type, range, numbers) in KINDS {
        let path = OscAddress::Relative(format!("/{}", name.to_lowercase()));
        let name = (*name).to_owned();
        let add = DefinitionEdit::AddParameter {
            path,
            name: name.clone(),
        };
        define(&mut app, surface, add);
        let fields = |app: &App| {
            let (_, device) = app.project().device(surface).unwrap();
            let view = device.surface_view(&app.project().definitions).unwrap();
            let last = view.parameters().last().unwrap();
            let fields = last.fields.iter().map(|field| field.key.clone());
            (last.key.0.clone(), fields.collect::<Vec<_>>())
        };
        let (key, held) = fields(&app);
        let (entry, field) = (|| EntryKey(key.clone()), || held[0].clone());
        let value_type = *value_type;
        define(
            &mut app,
            surface,
            DefinitionEdit::SetFieldType {
                entry: entry(),
                field: field(),
                value_type,
            },
        );
        let control = match played {
            Played::By(control) => DefinitionEdit::SetFieldControl {
                entry: entry(),
                field: field(),
                control: *control,
            },
            Played::Joint(kind) => DefinitionEdit::MakeFieldJoint {
                entry: entry(),
                field: field(),
                kind: *kind,
            },
        };
        define(&mut app, surface, control);
        let range = DefinitionEdit::SetFieldRange {
            entry: entry(),
            field: field(),
            range: Some(*range),
        };
        if matches!(played, Played::By(_)) {
            define(&mut app, surface, range);
        }
        let ends: &[&str] = match played {
            Played::By(_) => &[""],
            Played::Joint(JointKind::Span) => &[" Low", " High"],
            Played::Joint(_) => &[" X", " Y"],
        };
        let (_, held) = fields(&app);
        assert_eq!(held.len(), numbers.len(), "{name}");
        for (field, end) in held.into_iter().zip(ends) {
            let parameter = ParameterRef {
                track,
                device: DeviceRef::Chain(surface),
                key: ParameterKey(key.clone()),
            };
            controls.push((format!("{name}{end}"), FieldRef { parameter, field }));
        }
    }
    let numbers = || KINDS.iter().flat_map(|(.., numbers)| numbers.iter());
    // A span's High first, or its Low would be held under where that was.
    let hands: Vec<_> = controls.iter().zip(numbers()).collect();
    for ((_, field), [hand, _]) in hands.into_iter().rev() {
        set(&mut app, field.clone(), *hand);
    }
    let kind = NewDevice::Lfo;
    let at = None;
    run(&mut app, ProjectEdit::AddDevice { track, kind, at });
    let lfo = app.project().track(track).unwrap().devices[1].id;
    for ((_, field), [_, depth]) in controls.iter().zip(numbers()) {
        if *depth != 0.0 {
            join(&mut app, (track, lfo), field, *depth);
        }
    }
    for device in [surface, lfo] {
        let expanded = false;
        run(
            &mut app,
            ProjectEdit::SetDeviceExpanded { device, expanded },
        );
    }
    app.snapshot = app.engine.snapshot();
    let mut face = Face {
        window: Window::new(app).sized(Size::new(1440.0, 900.0)),
        track,
        lfo,
        controls,
    };
    face.play(true);
    face
}

/// Has the LFO move `field` by `depth`; gives the row's id.
fn join(app: &mut App, (track, device): (TrackId, DeviceId), field: &FieldRef, depth: f64) -> u32 {
    let edit = ModulationEdit::AddRow(field.clone());
    run(app, ProjectEdit::EditModulation { device, edit });
    let (_, held) = app.project().device(device).unwrap();
    let row = held.kind.modulation().last().unwrap();
    let (id, key) = (row.id, row.depth_key());
    set(app, own(track, device, key), depth);
    id
}

impl Face {
    pub(crate) fn control(&self, name: &str) -> FieldRef {
        let mut controls = self.controls.iter();
        let found = controls.find(|(held, _)| held == name);
        found.unwrap_or_else(|| panic!("no {name}")).1.clone()
    }

    /// Has the engine tell where each moved control stands, six tenths of the way up from the hand, as if it
    /// played on; `playing` false stands still there, the transport stopped.
    pub(crate) fn play(&mut self, playing: bool) {
        let app = &mut self.window.app;
        let mut stands: Vec<(FieldRef, f64)> = Vec::new();
        for (_, device) in app.project().modulators().filter(|(_, held)| held.active) {
            for row in device.kind.modulation().iter().filter(|row| row.on) {
                let field = app.project().field(&row.target).unwrap();
                let whole = |value: f64| match field.spec.kind {
                    ParameterKind::Quantised { step } => (value / step).round() * step,
                    _ => value,
                };
                let moved = field.value + 0.6 * row.depth;
                stands.push((row.target.clone(), whole(moved)));
            }
        }
        app.snapshot.playing = playing;
        app.snapshot.modulated = ModulatedValues {
            fields: stands.iter().map(|(field, _)| field.clone()).collect(),
            values: stands.iter().map(|(_, value)| *value).collect(),
        };
    }

    /// The LFO switched off: the engine tells of nothing it moves.
    pub(crate) fn switch_off(&mut self) {
        let (devices, active) = (vec![self.lfo], false);
        run(
            &mut self.window.app,
            ProjectEdit::SetDevicesActive { devices, active },
        );
        self.play(true);
    }

    fn moves(&self, name: &str) -> Option<Travel> {
        let app = &self.window.app;
        let field = self.control(name);
        let held = app.project().field(&field).unwrap();
        let hand = crate::parameter_gesture::shown_value(app, &field).unwrap();
        moves(app, Some(&field), &held.spec, hand).map(|moves| moves.travel)
    }

    fn sine(&self, name: &str) -> Option<Sine> {
        sine(&self.window.app, [&self.control(name)])
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn the_marks_say_how_far_a_control_goes_and_where_it_stands() {
    let face = every_kind();
    let speed = face.moves("Speed").unwrap();
    assert!(close(speed.hand, 0.4) && close(speed.band[0], 0.15) && close(speed.band[1], 0.65));
    assert!(close(speed.now.unwrap(), 0.55), "{speed:?}");
    let voices = face.moves("Voices").unwrap();
    assert!(close(voices.step, 1.0 / 8.0) && close(voices.band[0], 1.0 / 8.0));
    assert!(close(face.moves("Window High").unwrap().band[1], 0.9));
    assert_eq!(face.moves("Offset"), None, "no range to draw it on");
    assert_eq!(face.sine("Offset"), Some(Sine::Moving));
    assert_eq!((face.moves("Plain"), face.sine("Plain")), (None, None));
    assert_eq!((face.moves("Pan Y"), face.sine("Pan Y")), (None, None));
}

#[test]
fn a_modulator_that_is_off_leaves_only_the_sine_in_the_controls_ink() {
    let mut face = every_kind();
    face.switch_off();
    assert_eq!(face.moves("Speed"), None);
    assert_eq!(face.sine("Speed"), Some(Sine::Off));
    let theme = face.window.app.theme;
    assert_eq!(Sine::Off.ink(&theme), theme.control_foreground);
    // One row off, beside others that are on, does the same to its own control.
    let mut face = every_kind();
    let row = {
        let (_, lfo) = face.window.app.project().device(face.lfo).unwrap();
        lfo.kind.modulation()[0].clone()
    };
    let edit = ModulationEdit::SetRow {
        row: row.id,
        polarity: row.polarity,
        curve: row.curve,
        on: false,
    };
    let device = face.lfo;
    run(
        &mut face.window.app,
        ProjectEdit::EditModulation { device, edit },
    );
    assert_eq!(
        (face.moves("Speed"), face.sine("Speed")),
        (None, Some(Sine::Off))
    );
    assert_eq!(face.sine("Voices"), Some(Sine::Moving));
}

#[test]
fn two_modulators_on_one_control_add_up() {
    let mut face = every_kind();
    let track = face.track;
    let app = &mut face.window.app;
    let kind = NewDevice::Lfo;
    let at = None;
    run(app, ProjectEdit::AddDevice { track, kind, at });
    let second = app.project().track(track).unwrap().devices[2].id;
    let speed = face.controls[0].1.clone();
    // Turned over, it still reaches as far each way.
    join(&mut face.window.app, (track, second), &speed, -0.1);
    let travel = face.moves("Speed").unwrap();
    assert!(close(travel.band[0], 0.05) && close(travel.band[1], 0.75));
    // The other goes off: its share goes, and the sine stays lit.
    let (devices, active) = (vec![second], false);
    let off = ProjectEdit::SetDevicesActive { devices, active };
    run(&mut face.window.app, off);
    assert!(close(face.moves("Speed").unwrap().band[1], 0.65));
    assert_eq!(face.sine("Speed"), Some(Sine::Moving));
}

#[test]
fn the_index_is_kept_while_the_engine_publishes_the_same_fields() {
    let mut face = every_kind();
    let speed = face.control("Speed");
    let first = now(&face.window.app, &speed).unwrap();
    let kept = |face: &Face| {
        let places = face.window.app.modulation_marks.places.borrow();
        places.by_field.keys().next().map(std::ptr::from_ref)
    };
    let before = kept(&face);
    face.window.app.snapshot.modulated.values[0] = first + 0.05;
    assert!(close(now(&face.window.app, &speed).unwrap(), first + 0.05));
    assert_eq!(kept(&face), before, "the values alone are new");
    // Another list, in another order.
    let modulated = &mut face.window.app.snapshot.modulated;
    modulated.fields = modulated.fields.iter().rev().cloned().collect();
    modulated.values.reverse();
    assert!(close(now(&face.window.app, &speed).unwrap(), first + 0.05));
}

impl Face {
    /// Where the control that plays `name` shows: a pad or a span is one, over both its numbers.
    pub(crate) fn place(&mut self, name: &str) -> Rectangle {
        let field = self.control(name);
        shown(&mut self.window, &field)
    }

    pub(crate) fn hold(&mut self, from: Point, by: Vector) {
        hold(&mut self.window, from, by);
    }

    pub(crate) fn release(&mut self) {
        let_go(&mut self.window);
    }

    pub(crate) fn stored(&self, name: &str) -> f64 {
        let app = &self.window.app;
        app.project().field(&self.control(name)).unwrap().value
    }
}

/// Where the control that plays `field` shows.
fn shown(window: &mut Window, field: &FieldRef) -> Rectangle {
    use crate::control::map_layer::collect;
    let regions = collect(|operation| window.operate(operation));
    let plays = |control: &ControlRef| *control == ControlRef::Argument(field.clone());
    let mut regions = regions.into_iter().filter(|(_, control)| plays(control));
    let found = regions.next();
    found
        .unwrap_or_else(|| panic!("{field:?} is out of sight"))
        .0
}

/// Takes hold at `from`, moves by `by`, and keeps hold.
fn hold(window: &mut Window, from: Point, by: Vector) {
    use iced::mouse::{Button, Event as Mouse};
    window.rest();
    window.cursor = from;
    let position = from;
    window.event(Event::Mouse(Mouse::CursorMoved { position }));
    window.event(Event::Mouse(Mouse::ButtonPressed(Button::Left)));
    for part in 1..=4 {
        let position = from + by * (part as f32 / 4.0);
        window.cursor = position;
        window.event(Event::Mouse(Mouse::CursorMoved { position }));
    }
}

fn let_go(window: &mut Window) {
    let release = iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left);
    window.event(Event::Mouse(release));
}

/// A drag moves what the hand set, and the band goes with that. The place the engine tells of is no part of it.
#[test]
fn a_drag_of_a_moved_control_moves_only_the_hands_value() {
    // From the slider's empty side, up a dial and a number, along a span's middle.
    let cases = [
        ("Speed", Vector::new(24.0, 0.0)),
        ("Voices", Vector::new(40.0, 0.0)),
        ("Gain", Vector::new(0.0, -20.0)),
        ("Sides", Vector::new(0.0, -60.0)),
        ("Rate", Vector::new(0.0, -20.0)),
        ("Taps", Vector::new(0.0, -60.0)),
        ("Offset", Vector::new(0.0, -20.0)),
        ("Beam X", Vector::new(20.0, 0.0)),
        ("Window Low", Vector::new(10.0, 0.0)),
    ];
    for (name, by) in cases {
        let mut face = every_kind();
        let (before, travel) = (face.stored(name), face.moves(name));
        let from = face.place(name).center();
        face.hold(from, by);
        let (held, moved) = (face.moves(name), face.stored(name) - before);
        face.release();
        assert!(moved > 0.0, "{name}: {before} to {}", face.stored(name));
        let (Some(before), Some(held)) = (travel, held) else {
            assert_eq!(name, "Offset");
            continue;
        };
        let (went, band) = (held.hand - before.hand, held.band[0] - before.band[0]);
        assert!(close(went, band) && went > 0.0, "{name}: {held:?}");
        assert_eq!(face.moves(name).unwrap().hand, held.hand, "{name}");
    }
}

#[test]
fn a_figure_to_read_is_kept_a_while_but_never_from_another_list() {
    let mut face = every_kind();
    let speed = face.control("Speed");
    let read = |face: &Face| now_to_read(&face.window.app, &speed).unwrap();
    let first = read(&face);
    face.window.app.snapshot.modulated.values[0] = first + 0.05;
    assert!(close(read(&face), first), "too soon to change");
    // The same values in another order: its old place has another control's.
    let modulated = &mut face.window.app.snapshot.modulated;
    modulated.fields = modulated.fields.iter().rev().cloned().collect();
    modulated.values.reverse();
    assert!(close(read(&face), first + 0.05));
}

/// A row stays with a control that is made a switch, and moves nothing: no list, mark or name counts it.
#[test]
fn a_row_on_a_control_that_cant_be_moved_marks_nothing() {
    use crate::messages::Message;
    use qtable_engine::source::{KeyId, Source};
    let mut moved = crate::device_chain::lfo_face::tests::moved(1, 1);
    let tab = crate::sidebar::Action::Show(crate::sidebar::ColumnView::Modulation);
    let _ = crate::update::update(&mut moved.window.app, Message::Sidebar(tab));
    let target = moved.controls[0].clone();
    let DeviceRef::Chain(surface) = target.parameter.device;
    let track = moved.track;
    let marks = |app: &App| {
        let source = Source::Parameter {
            track,
            device: target.parameter.device,
            key: KeyId::of(&target.parameter.key.0),
        };
        let namer = crate::source_name::Namer::for_strip(app.project(), track);
        let named = namer.name(source).starts_with("LFO");
        (sine(app, [&target]), tracks(app).len(), named)
    };
    let app = &mut moved.window.app;
    assert_eq!(marks(app), (Some(Sine::Moving), 1, true));
    let switch = DefinitionEdit::SetFieldType {
        entry: EntryKey(target.parameter.key.0.clone()),
        field: target.field.clone(),
        value_type: FieldType::Bool,
    };
    define(app, surface, switch);
    let (_, lfo) = app.project().device(moved.lfo).unwrap();
    assert_eq!(lfo.kind.modulation().len(), 1, "the row is still there");
    assert_eq!(marks(app), (None, 0, false));
}
