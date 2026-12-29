//! A span, one control over a low and a high (decided 2026-12-28): low never stands above high, whoever
//! sets them, and its two arguments have one type and one range.
use qtable_engine::edit::{
    self, CaptureDestination, DefinitionEdit, EditReport, EnvelopeEdit, LaneContent, LaneEdit,
    LaneKey, PointReplacement, ProjectEdit,
};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;
use qtable_engine::scheduler::AutomationState;
use std::time::{Duration, Instant};

const TRACK: TrackId = TrackId(1);
const SHARED: DefinitionId = DefinitionId(1);
const A: DeviceId = DeviceId(1);
const BEAT: u64 = 960;

fn entry() -> EntryKey {
    EntryKey("window".into())
}

fn key(key: &str) -> FieldKey {
    FieldKey(key.into())
}

fn span(lane: JointLane) -> Option<JointControl> {
    Some(JointControl {
        lane,
        ..JointControl::new(JointKind::Span, 2)
    })
}

fn target(field: &str) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(A),
        parameter: ParameterKey("window".into()),
        field: key(field),
    }
}

fn number(field: &str, value_type: FieldType, range: [f64; 2]) -> FieldDef {
    FieldDef {
        range: Some(range),
        ..FieldDef::new(key(field), value_type, true)
    }
}

fn points(points: &[(u64, &[f64])]) -> Vec<Breakpoint> {
    let point = |&(time, numbers): &(u64, &[f64])| {
        Breakpoint::new(BeatTime(time), numbers[0]).with_rest(&numbers[1..])
    };
    points.iter().map(point).collect()
}

fn lane(field: &str, points: Vec<Breakpoint>) -> Lane {
    Lane::Envelope(AutomationEnvelope {
        target: target(field),
        points,
        region: None,
    })
}

/// A track with a Surface whose `window` takes `fields`, holding `values`, and a clip of four beats with
/// `lanes`.
fn set(fields: Vec<FieldDef>, values: [f64; 2], lanes: Vec<Lane>) -> Project {
    let mut p = Project {
        scenes: vec![Scene {
            id: SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        ..Project::default()
    };
    p.outputs
        .push(Track::new_output(TrackId(9), "Room", "127.0.0.1", 9));
    p.definitions.add(DefinitionData {
        parameters: vec![ParameterDef {
            key: entry(),
            name: "Window".into(),
            path: OscAddress::Relative("/window".into()),
            description: String::new(),
            fields,
            send_mode: SendMode::Continuous,
            source: None,
        }],
        ..DefinitionData::new(SHARED, "Room")
    });
    let mut instance = SurfaceDevice::new(SHARED);
    instance.values.seed_all(p.definitions.get(SHARED).unwrap());
    for (field, value) in ["lo", "hi"].into_iter().zip(values) {
        instance.values.set_number(&entry(), &key(field), value);
    }
    let mut track = Track::new(TRACK, "Track", 1);
    track.route = Route::single(TrackId(9));
    (track.devices).push(Device::new_surface(A, "Room", instance));
    let mut clip = Clip::new(ClipId(1), "Move", BeatTime(4 * BEAT), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes = lanes;
    track.slots[0].clip = Some(clip);
    p.tracks.push(track);
    p.validate().unwrap();
    p
}

fn floats(joint: Option<JointControl>) -> Vec<FieldDef> {
    let mut fields = ["lo", "hi"].map(|field| number(field, FieldType::Float, [0.0, 1.0]));
    fields[0].joint = joint;
    fields[1].default = OscArgument::Float(1.0);
    fields.into()
}

fn define(edit: DefinitionEdit) -> ProjectEdit {
    ProjectEdit::EditDefinition {
        definition: SHARED,
        edit,
    }
}

fn choose(joint: Option<JointControl>) -> ProjectEdit {
    define(DefinitionEdit::SetFieldJoint {
        entry: entry(),
        field: key("lo"),
        joint,
    })
}

fn retype(field: &str, value_type: FieldType) -> ProjectEdit {
    define(DefinitionEdit::SetFieldType {
        entry: entry(),
        field: key(field),
        value_type,
    })
}

fn rerange(field: &str, range: Option<[f64; 2]>) -> ProjectEdit {
    define(DefinitionEdit::SetFieldRange {
        entry: entry(),
        field: key(field),
        range,
    })
}

fn redefault(field: &str, default: f32) -> ProjectEdit {
    define(DefinitionEdit::SetFieldDefault {
        entry: entry(),
        field: key(field),
        default: OscArgument::Float(default),
    })
}

fn play(values: &[(&str, f64)]) -> ProjectEdit {
    ProjectEdit::SetParameter {
        target: target("lo").on(TRACK).parameter,
        values: (values.iter())
            .map(|(field, value)| (key(field), *value))
            .collect(),
    }
}

fn apply(p: &mut Project, edit: ProjectEdit) -> EditReport {
    let report = edit::apply(p, edit).unwrap();
    p.validate().unwrap();
    opens(p);
    report
}

fn fields(p: &Project) -> &[FieldDef] {
    &p.definitions.get(SHARED).unwrap().parameters[0].fields
}

fn held(p: &Project) -> [f64; 2] {
    ["lo", "hi"].map(|field| p.field(&target(field).on(TRACK)).unwrap().value)
}

fn defaults(p: &Project) -> [f64; 2] {
    [0, 1].map(|at| fields(p)[at].default_value())
}

fn lanes(p: &Project) -> Vec<&AutomationEnvelope> {
    let clip = p.clip(TRACK, 0).unwrap();
    clip.lanes.iter().filter_map(Lane::envelope).collect()
}

/// Low and high at `ticks` as the clip's lanes have them.
fn heard(p: &Project, ticks: f64) -> [f64; 2] {
    let mut heard = [f64::NAN; 2];
    for envelope in lanes(p) {
        let lane = (p.track(TRACK).unwrap())
            .lane_numbers(&p.definitions, &envelope.target)
            .unwrap();
        let values = LaneReader::new(lane.numbers, &envelope.points)
            .read(&envelope.points, ticks)
            .unwrap();
        for (argument, value) in lane.arguments.iter().zip(values) {
            heard[usize::from(argument.field.0 == "hi")] = value;
        }
    }
    heard
}

#[test]
fn a_span_takes_two_numbers_of_one_type() {
    let offered = |fields: &[FieldDef]| {
        let offered = JointControl::offered(fields, 0);
        offered.iter().any(|joint| joint.kind == JointKind::Span)
    };
    let mut fields = floats(None);
    assert!(offered(&fields));
    // Another range is no bar: the two become one.
    fields[1].range = Some([0.0, 20.0]);
    assert!(offered(&fields));
    fields[1] = number("hi", FieldType::Int, [0.0, 1.0]);
    assert!(!offered(&fields));
    fields[0] = number("lo", FieldType::Int, [0.0, 1.0]);
    assert!(offered(&fields));
    fields[1].control = Control::Toggle;
    assert!(!offered(&fields));
}

/// Ranges, values, defaults and lanes all change, and one undo gives back every one of them.
#[test]
fn choosing_a_span_puts_everything_in_order_and_one_undo_brings_it_all_back() {
    let mut fields = floats(None);
    fields[0].range = Some([0.0, 10.0]);
    fields[1].range = Some([-5.0, 5.0]);
    fields[0].default = OscArgument::Float(4.0);
    fields[1].default = OscArgument::Float(2.0);
    let was = set(
        fields,
        [8.0, 3.0],
        vec![
            lane("lo", points(&[(0, &[10.0]), (3 * BEAT, &[1.0])])),
            lane("hi", points(&[(0, &[-5.0]), (2 * BEAT, &[5.0])])),
        ],
    );
    for joint in [span(JointLane::One), span(JointLane::Each)] {
        let mut engine = Engine::new(was.clone()).unwrap();
        engine.execute(Command::Edit(choose(joint))).unwrap();
        let p = engine.project();
        opens(p);
        for field in &fields_of(p) {
            assert_eq!(field.range, Some([-5.0, 10.0]), "the one that covers both");
        }
        assert_eq!(held(p), [3.0, 8.0]);
        assert_eq!(defaults(p), [2.0, 4.0]);
        engine.execute(Command::Undo).unwrap();
        assert_eq!(engine.project(), &was);
        assert_eq!(lanes(engine.project()), lanes(&was));
    }
}

fn fields_of(p: &Project) -> Vec<FieldDef> {
    fields(p).to_vec()
}

#[test]
fn an_edit_of_range_or_between_float_and_int_reaches_both_ends() {
    for end in ["lo", "hi"] {
        let whole = points(&[(0, &[0.1, 0.9]), (BEAT, &[0.4, 0.6])]);
        let one = floats(span(JointLane::One));
        let mut p = set(one, [0.2, 0.7], vec![lane("lo", whole)]);
        apply(&mut p, rerange(end, Some([0.25, 0.5])));
        assert_eq!(fields(&p)[0].range, fields(&p)[1].range);
        assert!(fields(&p)[0].joint.is_some());
        assert_eq!(held(&p), [0.25, 0.5]);
        assert_eq!(defaults(&p), [0.25, 0.5]);
        assert_eq!(lanes(&p)[0].points[0], points(&[(0, &[0.25, 0.5])])[0]);
        apply(&mut p, rerange(end, Some([0.0, 10.0])));
        apply(&mut p, play(&[("lo", 2.4), ("hi", 2.6)]));
        apply(&mut p, retype(end, FieldType::Int));
        assert!(fields(&p).iter().all(|f| f.value_type == FieldType::Int));
        assert!(fields(&p)[0].joint.is_some());
        assert_eq!(held(&p), [2.0, 3.0]);
        apply(&mut p, retype(end, FieldType::Float));
        assert!(fields(&p).iter().all(|f| f.value_type == FieldType::Float));
        // A type with no range ends it, and leaves the other end alone.
        let report = apply(&mut p, retype(end, FieldType::Bool));
        assert!(report.kept.iter().any(|line| line.contains("Span ended")));
        let other = &fields(&p)[usize::from(end == "lo")];
        assert_eq!(other.value_type, FieldType::Float);
    }
}

#[test]
fn a_default_stops_at_the_other_ends_and_one_past_the_range_moves_it_for_both() {
    let mut p = set(floats(span(JointLane::One)), [0.2, 0.7], vec![]);
    apply(&mut p, redefault("hi", 0.5));
    let report = apply(&mut p, redefault("lo", 0.75));
    assert_eq!(defaults(&p), [0.5, 0.5]);
    assert_eq!(report.default_moved_to.as_deref(), Some("0.50"));
    apply(&mut p, redefault("hi", 4.0));
    assert_eq!(defaults(&p), [0.5, 4.0]);
    assert!(fields(&p).iter().all(|f| f.range == Some([0.0, 4.0])));
    apply(&mut p, redefault("lo", -1.0));
    assert!(fields(&p).iter().all(|f| f.range == Some([-1.0, 4.0])));
}

#[test]
fn an_end_that_is_set_stops_at_the_other_and_two_set_crossed_trade_places() {
    let p = set(floats(span(JointLane::One)), [0.25, 0.75], vec![]);
    let mut engine = Engine::new(p).unwrap();
    for (set, now) in [
        (&[("lo", 0.875)][..], [0.75, 0.75]),
        (&[("lo", 0.5)], [0.5, 0.75]),
        (&[("hi", 0.125)], [0.5, 0.5]),
        (&[("lo", 0.875), ("hi", 0.25)], [0.25, 0.875]),
        (&[("hi", 0.5), ("lo", 0.625)], [0.5, 0.625]),
    ] {
        engine.execute(Command::Edit(play(set))).unwrap();
        assert_eq!(held(engine.project()), now, "{set:?}");
        opens(engine.project());
    }
    let ProjectEdit::SetParameter { target, values } = play(&[("lo", 0.875)]) else {
        unreachable!()
    };
    let batch = ProjectEdit::SetParameters(vec![(target, values)]);
    engine.execute(Command::Edit(batch)).unwrap();
    assert_eq!(held(engine.project()), [0.625, 0.625]);
    // One past the range is refused, not stopped.
    let refused = engine.execute(Command::Edit(play(&[("lo", 1.5)])));
    assert!(refused.unwrap_err().to_string().contains("between"));
}

/// While a clip plays, the end a hand moves stops where the clip has the other now, not where the set
/// stores it, and the clip keeps that one.
#[test]
fn an_end_set_under_a_playing_clip_stops_where_the_clip_has_the_other() {
    let still = points(&[(0, &[0.5]), (4 * BEAT, &[0.5])]);
    let fields = floats(span(JointLane::Each));
    let mut p = set(fields, [0.125, 1.0], vec![lane("hi", still)]);
    p.global_quantisation = GlobalQuantisation::None;
    let mut engine = Engine::new(p).unwrap();
    let launch = Command::LaunchClip {
        track: TRACK,
        slot: 0,
    };
    engine.execute(Command::Play).unwrap();
    engine.execute(launch).unwrap();
    let [low, high] = ["lo", "hi"].map(|end| target(end).on(TRACK));
    let deadline = Instant::now() + Duration::from_secs(5);
    while engine.value_in_force(&high) != Some(0.5) {
        assert!(Instant::now() < deadline, "the clip never drove high");
        std::thread::sleep(Duration::from_millis(5));
    }
    engine
        .execute(Command::Edit(play(&[("lo", 0.875)])))
        .unwrap();
    assert_eq!(engine.value_in_force(&low), Some(0.5));
    assert_eq!(engine.value_in_force(&high), Some(0.5));
    assert_eq!(
        held(engine.project()),
        [0.5, 1.0],
        "high is stored as it was"
    );
    let snapshot = engine.snapshot();
    let state = (snapshot.automation.iter()).find(|value| value.field == high);
    let state = state.map(|value| value.state);
    assert_eq!(state, Some(AutomationState::Following));
}

/// The project alone knows no clip: the end it is told to set stands there, and the other gives way.
#[test]
fn a_stored_end_pushes_the_other_so_that_the_pair_is_never_crossed() {
    let mut p = set(floats(span(JointLane::One)), [0.25, 0.5], vec![]);
    apply(&mut p, play(&[("lo", 0.875)]));
    assert_eq!(held(&p), [0.875, 0.875]);
    apply(&mut p, play(&[("hi", 0.125)]));
    assert_eq!(held(&p), [0.125, 0.125]);
    let mut apart = set(floats(None), [0.25, 0.5], vec![]);
    apply(&mut apart, play(&[("lo", 0.875)]));
    assert_eq!(held(&apart), [0.875, 0.5], "two sliders may cross");
}

#[test]
fn crossing_lanes_trade_places_where_they_cross_and_keep_the_band() {
    for (curve, tolerance) in [(0.0, 1e-3), (0.5, 0.04)] {
        let mut low = points(&[(0, &[0.0]), (4 * BEAT, &[1.0])]);
        low[0].curve = curve;
        let was = set(
            floats(None),
            [0.25, 0.75],
            vec![
                lane("lo", low),
                lane(
                    "hi",
                    points(&[(0, &[1.0]), (3 * BEAT, &[0.25]), (3 * BEAT, &[1.0])]),
                ),
            ],
        );
        let mut p = was.clone();
        let report = apply(&mut p, choose(span(JointLane::One)));
        assert_eq!(report.converted_points, lanes(&p)[0].points.len());
        for ticks in (0..4 * BEAT).step_by(7) {
            let ([a, b], [low, high]) = (heard(&was, ticks as f64), heard(&p, ticks as f64));
            assert!(low <= high, "at {ticks}: {low} above {high}");
            let band = [a.min(b), a.max(b)];
            assert!(
                (low - band[0]).abs() <= tolerance && (high - band[1]).abs() <= tolerance,
                "at {ticks}, curve {curve}: {low} {high}, was {band:?}"
            );
        }
        if curve == 0.0 {
            assert_eq!(lanes(&p)[0].points.len(), 5, "one more, where they cross");
        }
    }
}

#[test]
fn a_lane_stops_at_an_end_that_has_none() {
    let rise = points(&[(0, &[0.0]), (4 * BEAT, &[1.0])]);
    let mut p = set(floats(None), [0.25, 0.75], vec![lane("lo", rise)]);
    let report = apply(&mut p, choose(span(JointLane::One)));
    assert_eq!(report.joined_held, 1);
    for (beat, low) in [(1, 0.25), (2, 0.5), (3, 0.75), (4, 0.75)] {
        let [now, high] = heard(&p, (beat * BEAT) as f64);
        assert!((now - low).abs() < 1e-3, "at {beat}: {now}");
        assert_eq!(high, 0.75);
    }
}

#[test]
fn a_stroke_on_one_end_stops_at_the_other() {
    let whole = points(&[(0, &[0.25, 0.75]), (4 * BEAT, &[0.25, 0.75])]);
    let one = floats(span(JointLane::One));
    let mut p = set(one, [0.25, 0.75], vec![lane("lo", whole)]);
    let row = LaneContent::Row {
        number: 0,
        points: points(&[(BEAT, &[0.25]), (2 * BEAT, &[1.0])]),
    };
    let edit = ProjectEdit::EditLane {
        track: TRACK,
        slot: 0,
        edit: LaneEdit::ReplaceRange {
            range: BeatTime(BEAT)..BeatTime(2 * BEAT + 1),
            lanes: vec![(LaneKey::Envelope(target("lo")), row)],
            carried: Default::default(),
            point_policy: PointReplacement::KeepEdges,
        },
    };
    apply(&mut p, edit);
    assert_eq!(heard(&p, (2 * BEAT) as f64), [0.75, 0.75]);
    for ticks in 0..4 * BEAT {
        assert_eq!(heard(&p, ticks as f64)[1], 0.75);
    }
}

#[test]
fn a_crossed_point_is_refused_and_the_refusal_says_where() {
    let one = floats(span(JointLane::One));
    let mut p = set(one, [0.25, 0.75], vec![lane("lo", vec![])]);
    let edit = ProjectEdit::EditEnvelope {
        track: TRACK,
        slot: 0,
        edit: EnvelopeEdit::SetPoints {
            target: target("lo"),
            points: points(&[(0, &[0.1, 0.9]), (BEAT / 2, &[0.8, 0.2])]),
        },
    };
    let error = edit::apply(&mut p, edit).unwrap_err().0;
    assert_eq!(
        error,
        "Span window (lo hi), its lane's point at beat 0.5: low 0.8 is above high 0.2"
    );
}

#[test]
fn capture_takes_the_window_whole() {
    let one = floats(span(JointLane::One));
    let mut engine = Engine::new(set(one, [0.25, 0.75], vec![])).unwrap();
    let capture = Command::CaptureToClip {
        track: TRACK,
        arguments: vec![target("hi")],
        destination: CaptureDestination::Clip { slot: 0 },
    };
    engine.execute(capture).unwrap();
    let envelopes = lanes(engine.project());
    assert_eq!(envelopes.len(), 1);
    assert_eq!(envelopes[0].points, points(&[(0, &[0.25, 0.75])]));
}

#[test]
fn a_replaced_definition_brings_a_span_with_the_values_in_order() {
    let mut p = set(floats(None), [0.75, 0.25], vec![]);
    let mut with = (**p.definitions.get(SHARED).unwrap()).clone();
    with.parameters[0].fields[0].joint = span(JointLane::One);
    let edit = ProjectEdit::ReplaceDefinition {
        definition: SHARED,
        with,
    };
    apply(&mut p, edit);
    assert_eq!(held(&p), [0.25, 0.75]);
}

/// The set of `v31-spans.ron`, with a controller on the window's Slide.
fn stored() -> Project {
    let whole = points(&[(0, &[0.125, 0.875]), (2 * BEAT, &[0.375, 0.5])]);
    let one = floats(span(JointLane::One));
    let mut p = set(one, [0.25, 0.75], vec![lane("lo", whole)]);
    let source = Source::Midi(MidiSource {
        channel: 1,
        message: MidiMessage::Cc(20),
    });
    let slide = ControlRef::Handle {
        control: target("lo").on(TRACK),
        handle: Handle::Slide,
    };
    (p.mappings).push(RemoteMapping::new(MappingId(1), source, slide, 0.0, 1.0));
    p.validate().unwrap();
    p
}

/// Whether the set would open again once saved: a value out of order is refused there.
fn opens(p: &Project) {
    assert_eq!(&file::parse(&saved(p)).unwrap(), p);
}

fn saved(p: &Project) -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let (process, next) = (std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let path = std::env::temp_dir().join(format!("qtable-span-{process}-{next}.qtable"));
    file::save(&path, p).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    text
}

#[test]
fn a_set_keeps_its_spans_and_one_that_breaks_the_rule_is_refused() {
    let text = include_str!("fixtures/v31-spans.ron");
    let project = file::parse(text).unwrap();
    assert_eq!(project, stored());
    assert_eq!(saved(&project), text);
    let changed = |changes: &[(&str, &str)]| {
        let mut text = text.to_owned();
        for (from, to) in changes {
            assert_eq!(text.matches(from).count(), 1, "{from}");
            text = text.replace(from, to);
        }
        file::parse(&text)
    };
    let low = "(\"lo\"): 0.25,";
    for (changes, says) in [
        (
            &[(low, "(\"lo\"): 0.8,")][..],
            "Span window (lo hi): low 0.8 is above high 0.75",
        ),
        // A value left out reads as its default.
        (
            &[(low, ""), ("Float(0.0)", "Float(0.875)")],
            "Span window (lo hi): low 0.875 is above high 0.75",
        ),
        (
            &[("Float(0.0)", "Float(0.5)"), ("Float(1.0)", "Float(0.25)")],
            "Span lo hi defaults: low 0.5 is above high 0.25",
        ),
        (
            &[("value: 0.375,", "value: 0.625,")],
            "Span window (lo hi), its lane's point at beat 2: low 0.625 is above high 0.5",
        ),
    ] {
        let error = changed(changes).expect_err(says).to_string();
        assert!(error.contains(says), "{says}: {error}");
    }
    assert!(changed(&[(low, "")]).is_ok(), "low is then its default, 0");
    let last = text.rfind("range: (0.0, 1.0),").unwrap();
    let (before, after) = text.split_at(last);
    let wider = format!("{before}{}", after.replacen("1.0", "2.0", 1));
    let error = file::parse(&wider).unwrap_err().to_string();
    let says = "Span lo hi: its arguments share one range, not 0 to 1 and 0 to 2";
    assert!(error.contains(says), "{error}");
}
