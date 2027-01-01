//! The rules of an offset, one plain example each; `tests` holds the same sums over random sets.
use super::ramp::{Ramp, Segment, ramps};
use super::sway::Sway;
use super::*;
use crate::clock::TempoClock;
use crate::model::*;
use crate::scheduler::parameter_controls::SendValue;
use std::time::Duration;

const MS: fn(u64) -> Duration = Duration::from_millis;
const DEVICE: DeviceId = DeviceId(1);

/// Track 1 with a Surface: `mixed` holds one argument of each kind, `window` is a span, and the
/// path holds the variable `n`.
struct Rig {
    planner: Planner,
    clock: InternalClock,
    values: Values,
    start: Instant,
}

fn field(key: &str, kind: FieldType, range: Option<[f64; 2]>) -> FieldDef {
    let mut field = FieldDef::new(FieldKey(key.into()), kind, true);
    if range.is_some() {
        field.range = range;
    }
    field
}

fn on(parameter: &str, field: &str) -> FieldRef {
    ArgumentRef {
        device: DeviceRef::Chain(DEVICE),
        parameter: ParameterKey(parameter.into()),
        field: FieldKey(field.into()),
    }
    .on(TrackId(1))
}

impl Rig {
    /// Stopped, never played, and nothing synced.
    fn new() -> Self {
        let mut project = crate::scheduler::tests::project(0.0, true);
        project.tracks[0].set_probe_on(true);
        let track = &mut project.tracks[0];
        let device = track.first_surface_mut_or_insert(&mut project.definitions, || DEVICE);
        assert_eq!(device.id(), DEVICE);
        let definition = device.into_definition();
        let mut bound = field("bound", FieldType::Int, Some([0.0, 9.0]));
        bound.variable = Some("n".into());
        // Switches and options may send numbers too.
        let mut whole = field("whole-switch", FieldType::Int, None);
        whole.control = Control::Toggle;
        let mut choice = field("number-option", FieldType::Float, None);
        choice.control = Control::Enum;
        choice.options = (0..3)
            .map(|n| EnumOption::numbered(FieldType::Float, n).unwrap())
            .collect();
        choice.default = choice.options[0].value.clone();
        let mut low = field("low", FieldType::Float, Some([0.0, 1.0]));
        low.joint = Some(JointControl::new(JointKind::Span, 2));
        let high = field("high", FieldType::Float, Some([0.0, 1.0]));
        let parameter = |key: &str, fields| ParameterDef {
            key: EntryKey(key.into()),
            name: String::new(),
            path: OscAddress::Relative(format!("/{key}")),
            send_mode: SendMode::Continuous,
            fields,
            description: String::new(),
            source: None,
        };
        let mixed = vec![
            field("float", FieldType::Float, Some([0.0, 1.0])),
            field("int", FieldType::Int, Some([0.0, 127.0])),
            field("switch", FieldType::Bool, None),
            field("option", FieldType::String, None),
            whole,
            choice,
            field("colour", FieldType::Colour, None),
            bound,
        ];
        definition.parameters.push(parameter("mixed", mixed));
        definition
            .parameters
            .push(parameter("window", vec![low, high]));
        let add = crate::edit::SurfaceEdit::AddVariable {
            name: "n".into(),
            values: VariableValues::parse("0..9").unwrap(),
        };
        let edit = crate::edit::ProjectEdit::EditSurface {
            device: DEVICE,
            edit: add,
        };
        crate::edit::apply(&mut project, edit).unwrap();
        project.seed_values();
        let mut rig = Self {
            planner: Planner::new(project, Duration::ZERO).unwrap(),
            clock: InternalClock::default(),
            values: Values::default(),
            start: Instant::now(),
        };
        for (parameter, field, value) in [
            ("mixed", "float", 0.5),
            ("mixed", "int", 10.0),
            ("window", "low", 0.4),
            ("window", "high", 0.6),
        ] {
            rig.store(&on(parameter, field), value);
        }
        rig
    }

    /// Playing from `start`, with `offsets` on it.
    fn playing(offsets: impl Into<Arc<[Arc<dyn Offset>]>>) -> Self {
        let mut rig = Self::new();
        rig.values.set_offsets(offsets);
        rig.clock.play(rig.start);
        rig.sync(0);
        rig
    }

    fn store(&mut self, field: &FieldRef, value: f64) {
        let mut project = (*self.planner.project).clone();
        let values = vec![(field.field.clone(), value)];
        project
            .set_parameter_values(&field.parameter, values)
            .unwrap();
        self.planner.project = Arc::new(project);
    }

    fn at(&self, ms: u64) -> Instant {
        self.start + MS(ms)
    }

    fn sync(&mut self, ms: u64) {
        let at = self.at(ms);
        self.values.sync(&self.planner, &self.clock, at);
    }

    fn stop(&mut self, ms: u64) {
        let at = self.at(ms);
        self.clock.stop(at);
        self.sync(ms);
    }

    /// `field` as a hit or a generator reads it.
    fn read(&self, field: &FieldRef, ms: u64) -> f64 {
        let mut out = Vec::new();
        self.values
            .read(std::slice::from_ref(field), self.at(ms), &mut out);
        out[0].unwrap_or_else(|| panic!("{field:?} reads"))
    }

    /// The first argument `field`'s parameter sends through an output `delay_ms` late.
    fn sent(&self, field: &FieldRef, ms: u64, delay_ms: f64) -> Option<f32> {
        let sent = (self.values).sample(&field.parameter, self.at(ms), delay_ms)?;
        match sent.0[0] {
            SendValue::Float(value) => Some(value),
            _ => panic!("a Float comes first"),
        }
    }
}

/// From 0 to 1 over the first second.
fn rise(start: Instant) -> Segment {
    Segment {
        start,
        span: MS(1000),
        from: 0.0,
        to: 1.0,
    }
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

/// `offset` on each of `fields`, playing.
fn moved(fields: &[(&FieldRef, f64)]) -> Rig {
    let start = Instant::now() - MS(1000);
    let segment = |&(field, by): &(&FieldRef, f64)| (field.clone(), Segment::constant(by, start));
    Rig::playing(ramps(fields.iter().map(segment)))
}

#[test]
fn offsets_of_two_contributors_and_two_rows_add() {
    let float = on("mixed", "float");
    let start = Instant::now() - MS(1000);
    let by = |offset| (float.clone(), Segment::constant(offset, start));
    let one: Arc<dyn Offset> = Arc::new(Ramp::new([by(0.2), by(0.1)]));
    let two: Arc<dyn Offset> = Arc::new(Ramp::new([by(-0.05)]));
    let rig = Rig::playing([one, two]);
    near(rig.read(&float, 10), 0.75);
    near(rig.sent(&float, 10, 0.0).unwrap().into(), 0.75);
    // One that isn't finite adds nothing, and takes nothing from the others.
    let broken: Arc<dyn Offset> = Arc::new(Ramp::new([by(f64::NAN), by(f64::INFINITY)]));
    let good: Arc<dyn Offset> = Arc::new(Ramp::new([by(0.2)]));
    let rig = Rig::playing([broken, good]);
    near(rig.read(&float, 10), 0.7);
}

#[test]
fn an_offset_stops_at_the_ends_of_the_range_for_every_reader() {
    let float = on("mixed", "float");
    for (offset, stands) in [(7.0, 1.0), (-7.0, 0.0)] {
        let rig = moved(&[(&float, offset)]);
        assert_eq!(rig.read(&float, 10), stands);
        assert_eq!(rig.sent(&float, 10, 0.0), Some(stands as f32));
        let mut values = [f64::NAN; FieldDef::MAX_ARGUMENTS];
        let found = (rig.values).in_force(&float.parameter, rig.at(10), &mut values);
        assert!(matches!(found, InForce::Indexed(_)));
        assert_eq!(values[0], stands, "what a following hit reads");
    }
}

/// `x += 1` moves the hand's value by one, not by one plus the wave.
#[test]
fn a_setter_line_starts_from_the_controls_own_value() {
    let float = on("mixed", "float");
    let rig = moved(&[(&float, 0.25)]);
    near(rig.read(&float, 10), 0.75);
    assert_eq!(rig.values.own(&float, rig.at(10)), Some(0.5));
}

#[test]
fn a_stepped_number_stands_on_a_step() {
    let int = on("mixed", "int");
    for (offset, stands) in [(0.4, 10.0), (0.6, 11.0), (-2.7, 7.0)] {
        let rig = moved(&[(&int, offset)]);
        assert_eq!(rig.read(&int, 10), stands);
        let mut values = [f64::NAN; FieldDef::MAX_ARGUMENTS];
        (rig.values).in_force(&int.parameter, rig.at(10), &mut values);
        assert_eq!(values[1], stands);
        assert_eq!(rig.values.modulated(rig.at(10)).get(&int), Some(stands));
        let sent = (rig.values).sample(&int.parameter, rig.at(10), 0.0);
        assert!(matches!(sent.unwrap().0[1], SendValue::Int(value) if f64::from(value) == stands));
    }
}

#[test]
fn the_ends_of_a_span_stay_in_order() {
    let (low, high) = (on("window", "low"), on("window", "high"));
    let ends = |rig: &Rig| {
        let read = [rig.read(&low, 10), rig.read(&high, 10)];
        let shown = rig.values.modulated(rig.at(10));
        for (field, value) in [&low, &high].into_iter().zip(read) {
            assert!(shown.get(field).is_none_or(|shown| shown == value));
        }
        read
    };
    // The end that is moved stops at the one that isn't, whichever it is.
    assert_eq!(ends(&moved(&[(&low, 0.5)])), [0.6, 0.6]);
    assert_eq!(ends(&moved(&[(&high, -0.5)])), [0.4, 0.4]);
    // Both moved past each other trade places: 0.9 and 0.1.
    let [a, b] = ends(&moved(&[(&low, 0.5), (&high, -0.5)]));
    near(a, 0.1);
    near(b, 0.9);
}

#[test]
fn what_is_no_number_refuses_an_offset() {
    let device_on = ArgumentRef {
        device: DeviceRef::Chain(DEVICE),
        parameter: ParameterKey(DEVICE_ON.into()),
        field: FieldKey(DEVICE_ON_FIELD.into()),
    };
    // An argument of text is no parameter's: a String one is a list of options.
    let mut refused: Vec<_> = [
        "switch",
        "whole-switch",
        "option",
        "number-option",
        "colour",
        "bound",
    ]
    .map(|key| on("mixed", key))
    .into();
    refused.extend([on(TARGET_PATH, "n"), device_on.on(TrackId(1))]);
    let start = Instant::now() - MS(1000);
    for field in &refused {
        let project = Rig::new().planner.project;
        let parameter = project.parameter(&field.parameter).unwrap();
        assert!(parameter.fields.iter().any(|f| *f.key == field.field));
        // A moving one, which would ask for frames too.
        let ramp = Segment {
            span: MS(9000),
            to: 3.0,
            ..rise(start)
        };
        let rig = Rig::playing(ramps([(field.clone(), ramp)]));
        let sample = (rig.values).sample(&field.parameter, rig.at(10), 0.0);
        assert!(sample.is_none(), "{field:?} is sampled");
        let next = (rig.values).next_frame(&field.parameter, rig.at(10), 0.0);
        assert_eq!(next, None, "{field:?} asks for frames");
        assert_eq!(rig.values.modulated(rig.at(10)), Default::default());
    }
    // Beside a number that is moved, they stand as they are stored.
    let float = on("mixed", "float");
    let all = refused.iter().chain([&float]);
    let steady = |field: &FieldRef| (field.clone(), Segment::constant(0.3, start));
    let rig = Rig::playing(ramps(all.map(steady)));
    let plain = Rig::playing([]);
    // The one that sends a variable has no value of its own.
    for field in refused.iter().filter(|f| f.field.0 != "bound") {
        assert_eq!(rig.read(field, 10), plain.read(field, 10), "{field:?}");
    }
    near(rig.read(&float, 10), 0.8);
    assert_eq!(*rig.values.modulated(rig.at(10)).fields, [float]);
}

#[test]
fn an_argument_that_is_gone_takes_nothing_with_it() {
    let float = on("mixed", "float");
    let rig = moved(&[
        (&on("mixed", "gone"), 0.1),
        (&on("gone", "float"), 0.1),
        (&float, 0.1),
    ]);
    near(rig.read(&float, 10), 0.6);
    assert_eq!(*rig.values.modulated(rig.at(10)).fields, [float]);
}

#[test]
fn nothing_moves_while_the_transport_is_stopped() {
    let float = on("mixed", "float");
    let mut rig = Rig::new();
    let start = rig.start;
    rig.values
        .set_offsets(ramps([(float.clone(), rise(start))]));
    let still = |rig: &Rig, ms, stands: f64| {
        near(rig.read(&float, ms), stands);
        near(rig.sent(&float, ms, 0.0).unwrap().into(), stands);
        near(
            rig.values.modulated(rig.at(ms)).get(&float).unwrap(),
            stands,
        );
        let next = (rig.values).next_frame(&float.parameter, rig.at(ms), 0.0);
        assert_eq!(next, None, "at {ms} ms");
    };
    // Before it has run, the hand's value stands.
    rig.sync(0);
    for ms in [0, 90, 190] {
        still(&rig, ms, 0.5);
    }
    rig.clock.play(rig.at(100));
    rig.sync(100);
    near(rig.read(&float, 200), 0.7);
    let next = (rig.values).next_frame(&float.parameter, rig.at(200), 0.0);
    assert_eq!(next, Some(rig.at(200)));
    // Stopped, it stays where the stop found it, through an edit, a rewind and a hand.
    rig.stop(300);
    for ms in [300, 350, 900] {
        still(&rig, ms, 0.8);
    }
    rig.sync(400);
    still(&rig, 450, 0.8);
    let at = rig.at(500);
    rig.clock.stop(at);
    rig.sync(500);
    still(&rig, 550, 0.8);
    rig.store(&float, 0.1);
    let (project, at) = (Arc::clone(&rig.planner.project), rig.at(600));
    (rig.values).update_parameters(&project, at, std::slice::from_ref(&float));
    still(&rig, 650, 0.4);
    // It goes on by the instant once it runs again.
    rig.clock.play(rig.at(700));
    rig.sync(700);
    near(rig.read(&float, 800), 0.9);
}

/// The stop falls between two ticks, where the stopped clock can't stand. The last frame before it fell
/// earlier, so each moved control is sent once more, from here.
#[test]
fn a_stop_holds_where_each_stood_at_its_instant() {
    let float = on("mixed", "float");
    let mut rig = Rig::playing(Sway::new(vec![float.clone()], 0.25).alone());
    let stop = rig.start + Duration::from_nanos(300_123_457);
    let mut before = Vec::new();
    let fields = std::slice::from_ref(&float);
    rig.values.read(fields, stop, &mut before);
    rig.clock.stop(stop);
    rig.values.sync(&rig.planner, &rig.clock, stop);
    let mut after = Vec::new();
    rig.values.read(fields, stop + MS(40), &mut after);
    assert_eq!(before, after);
    assert_ne!(before, [Some(0.5)]);
}

#[test]
fn a_late_output_keeps_the_modulation_of_its_own_time() {
    let float = on("mixed", "float");
    let rising = || {
        let mut rig = Rig::new();
        let start = rig.start;
        rig.values
            .set_offsets(ramps([(float.clone(), rise(start))]));
        rig.clock.play(start);
        // The syncs keep a history for the longest delay the set has.
        let mut project = (*rig.planner.project).clone();
        project.tracks[0].delay_ms = 250.0;
        rig.planner.project = Arc::new(project);
        rig.sync(0);
        rig
    };
    let mut rig = rising();
    // At 200 ms the modulator is taken away, and at 300 ms the transport stops.
    rig.values.set_offsets([]);
    rig.sync(200);
    // Said once more, as the hand has it: nothing else would take the control back there.
    assert_eq!(rig.sent(&float, 210, 0.0), Some(0.5));
    near(rig.sent(&float, 210, 100.0).unwrap().into(), 0.5 + 0.11);
    near(rig.sent(&float, 299, 100.0).unwrap().into(), 0.5 + 0.199);
    assert_eq!(rig.sent(&float, 301, 100.0), Some(0.5));
    // The same through a stop: it goes on moving until its own time reaches it.
    let mut rig = rising();
    rig.stop(300);
    let next = |ms| (rig.values).next_frame(&float.parameter, rig.at(ms), 100.0);
    near(rig.sent(&float, 350, 100.0).unwrap().into(), 0.75);
    assert_eq!(next(350), Some(rig.at(350)));
    near(rig.sent(&float, 450, 100.0).unwrap().into(), 0.8);
    assert_eq!(next(450), None);
}

#[test]
fn where_a_moved_control_stands_is_published_apart_from_what_sets_it() {
    let (float, low) = (on("mixed", "float"), on("window", "low"));
    let mut rig = moved(&[(&float, 0.25), (&low, 0.1)]);
    let shown = rig.values.modulated(rig.at(10));
    assert_eq!(shown.values.len(), 2);
    near(shown.get(&float).unwrap(), 0.75);
    near(shown.get(&low).unwrap(), 0.5);
    assert_eq!(shown.get(&on("mixed", "int")), None);
    // Nothing sets either but the hand, so no lane's value is published.
    assert!(rig.values.values(rig.at(10)).is_empty());
    // The hand's value moves it, and the list stays the one list.
    rig.store(&float, 0.1);
    let (project, at) = (Arc::clone(&rig.planner.project), rig.at(20));
    (rig.values).update_parameters(&project, at, std::slice::from_ref(&float));
    rig.sync(30);
    let later = rig.values.modulated(rig.at(40));
    near(later.get(&float).unwrap(), 0.35);
    assert!(Arc::ptr_eq(&later.fields, &shown.fields));
    // Taken away, it is no longer listed.
    rig.values.set_offsets([]);
    rig.sync(50);
    assert_eq!(rig.values.modulated(rig.at(60)), Default::default());
}
