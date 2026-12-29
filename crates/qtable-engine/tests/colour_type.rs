//! A colour as one value (decided 2026-12-28): OSC's `r`, eight bits a channel, or its hex text, from a
//! control, a clip's lane, a hit, a typed message and a setter; and what a change of type keeps.
use qtable_engine::edit::{self, DefinitionEdit, EditReport, LaneEdit, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::OscType;
use std::time::Duration;

const ONE: TrackId = TrackId(1);
const OUT: TrackId = TrackId(9);
const SHARED: DefinitionId = DefinitionId(1);
const A: DeviceId = DeviceId(1);
const BEAT: u64 = 960;
const ORANGE: Rgba = Rgba([255, 136, 0, 255]);

fn entry(key: &str) -> EntryKey {
    EntryKey(key.into())
}

fn field() -> FieldKey {
    FieldKey("c".into())
}

fn argument() -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(A),
        parameter: ParameterKey("glow".into()),
        field: field(),
    }
}

fn define(edit: DefinitionEdit) -> ProjectEdit {
    ProjectEdit::EditDefinition {
        definition: SHARED,
        edit,
    }
}

fn retype(key: &str, value_type: FieldType) -> ProjectEdit {
    define(DefinitionEdit::SetFieldType {
        entry: entry(key),
        field: field(),
        value_type,
    })
}

fn set_default(value: &str) -> ProjectEdit {
    define(DefinitionEdit::SetFieldDefault {
        entry: entry("glow"),
        field: field(),
        default: OscArgument::String(value.into()),
    })
}

fn give(joint: Option<JointControl>) -> ProjectEdit {
    define(DefinitionEdit::SetFieldJoint {
        entry: entry("glow"),
        field: field(),
        joint,
    })
}

fn apply(p: &mut Project, edit: ProjectEdit) -> EditReport {
    let report = edit::apply(p, edit).unwrap();
    p.validate().unwrap();
    report
}

#[track_caller]
fn refused(p: &Project, edit: ProjectEdit) -> String {
    let mut changed = p.clone();
    let error = edit::apply(&mut changed, edit).unwrap_err().to_string();
    assert_eq!(changed, *p);
    error
}

/// A track with a Surface whose parameter `glow` and event `flash` have one argument, `c`, of type `ty`;
/// its clip has no lanes and one hit on `flash`, on its first beat.
fn set(ty: FieldType, port: u16) -> Project {
    let mut p = Project {
        tempo: Tempo::new(240.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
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
        .push(Track::new_output(OUT, "Room", "127.0.0.1", port));
    let glow = ParameterDef {
        key: entry("glow"),
        name: "Glow".into(),
        path: OscAddress::Relative("/glow".into()),
        description: String::new(),
        fields: vec![FieldDef::new(field(), ty, true)],
        send_mode: SendMode::Continuous,
        source: None,
    };
    let flash = EventDef {
        key: entry("flash"),
        name: "Flash".into(),
        path: OscAddress::Relative("/flash".into()),
        description: String::new(),
        fields: vec![FieldDef::new(field(), ty, false)],
        trigger_encoding: Default::default(),
        source: None,
    };
    p.definitions.add(DefinitionData {
        parameters: vec![glow],
        events: vec![flash],
        ..DefinitionData::new(SHARED, "Room")
    });
    let mut instance = SurfaceDevice::new(SHARED);
    instance.values.seed_all(p.definitions.get(SHARED).unwrap());
    let mut owner = Track::new(ONE, "One", 1);
    owner.route = Route::single(OUT);
    owner.devices.push(Device::new_surface(A, "Room", instance));
    p.tracks.push(owner);
    let mut clip = Clip::new(ClipId(1), "Move", BeatTime(4 * BEAT), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    let hit = EventRef {
        device: A,
        key: entry("flash"),
    };
    clip.events
        .push(hit_on(HitRef::Event(hit), vec![ty.default_argument()]));
    p[ONE].slots[0].clip = Some(clip);
    p.validate().unwrap();
    p
}

fn glow(p: &Project) -> &FieldDef {
    let definition = p.definitions.get(SHARED).unwrap();
    &definition
        .parameter(&ParameterKey("glow".into()))
        .unwrap()
        .fields[0]
}

fn held(p: &Project) -> f64 {
    let surface = p.device(A).unwrap().1.surface_view(&p.definitions).unwrap();
    surface.number(&entry("glow"), glow(p))
}

fn envelopes(p: &Project) -> Vec<&AutomationEnvelope> {
    let lanes = &p.clip(ONE, 0).unwrap().lanes;
    lanes.iter().filter_map(Lane::envelope).collect()
}

/// Red to blue in the first beat by a straight mix, then blue with half its alpha.
fn fade() -> Vec<Breakpoint> {
    let point = |time, numbers: [f64; 4], way| Breakpoint {
        way,
        ..Breakpoint::new(BeatTime(time), numbers[0]).with_rest(&numbers[1..])
    };
    vec![
        point(0, [0.0, 1.0, 1.0, 1.0], Way::Rgb),
        point(BEAT, [240.0, 1.0, 1.0, 1.0], Way::Plain),
        point(2 * BEAT, [240.0, 1.0, 1.0, 1.0], Way::Plain),
        point(2 * BEAT, [240.0, 1.0, 1.0, 0.5], Way::Plain),
    ]
}

fn draw(p: &mut Project, points: Vec<Breakpoint>) {
    let clip = p[ONE].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: argument(),
        points,
        region: None,
    }));
    p.validate().unwrap();
}

/// A hit on the first beat.
fn hit_on(definition: HitRef, arguments: Vec<OscArgument>) -> Event {
    Event {
        position: BeatTime(0),
        definition,
        arguments,
        variables: Default::default(),
        chance: Default::default(),
    }
}

type Sent = (String, Vec<OscType>);

fn sent(receiver: &TestReceiver) -> Vec<Sent> {
    let mut all = Vec::new();
    while let Ok(messages) = receiver.wait_for_messages(1, Duration::from_millis(200)) {
        all.extend(messages.into_iter().map(|(_, m)| (m.addr, m.args)));
    }
    all
}

fn r(Rgba([red, green, blue, alpha]): Rgba) -> OscType {
    OscType::Color(rosc::OscColor {
        red,
        green,
        blue,
        alpha,
    })
}

fn hand(colour: Rgba) -> Command {
    Command::Edit(ProjectEdit::SetParameter {
        target: argument().on(ONE).parameter,
        values: vec![(field(), colour.number())],
    })
}

/// Text that holds a colour, with its alpha said or not.
fn hex(p: &mut Project, alpha: bool) {
    let offered = JointControl::offered(std::slice::from_ref(glow(p)), 0);
    let mut joint = offered[0].clone();
    if let JointKind::Colour(colour) = &mut joint.kind {
        colour.alpha = alpha;
    }
    apply(p, give(Some(joint)));
}

#[test]
fn a_new_colour_has_a_swatch_and_one_black_value() {
    let p = set(FieldType::Colour, 9000);
    let glow = glow(&p);
    assert_eq!(glow.control, Control::Colour);
    assert_eq!(glow.default, OscArgument::Colour(Rgba::BLACK));
    assert_eq!(held(&p), Rgba::BLACK.number());
    let names = |field: &FieldDef| -> Vec<_> {
        let offered = JointControl::offered(std::slice::from_ref(field), 0);
        offered.iter().map(|joint| joint.kind.name()).collect()
    };
    assert_eq!(names(glow), ["Swatch", "Picker"]);
    assert_eq!(glow.joint.as_ref().unwrap().kind.name(), "Swatch");
    assert!(glow.joint.as_ref().unwrap().sends_alpha());
    // Text on a parameter is offered the same two, and a number neither alone.
    let text = set(FieldType::String, 9000);
    let text = text.definitions.get(SHARED).unwrap();
    assert_eq!(names(&text.parameters[0].fields[0]), ["Swatch", "Picker"]);
    assert!(names(&FieldDef::new(field(), FieldType::Float, true)).is_empty());
    // An event's has its value on each hit, and no control over it.
    let flash = &p.definitions.get(SHARED).unwrap().events[0].fields[0];
    assert_eq!((flash.control, &flash.joint), (Control::Colour, &None));
}

#[test]
fn a_hand_sends_one_r_argument_on_any_change_and_text_as_hex() {
    let receiver = TestReceiver::bind().unwrap();
    let port = receiver.addr().port();
    let shade = Rgba([255, 136, 1, 128]);
    let play = |p: Project| {
        let mut engine = Engine::new(p).unwrap();
        engine.execute(Command::Play).unwrap();
        sent(&receiver);
        // The second is one step of one channel away, and some alpha; the third changes nothing.
        let mut each = Vec::new();
        for colour in [ORANGE, shade, shade] {
            engine.execute(hand(colour)).unwrap();
            each.extend(sent(&receiver));
        }
        let sent = each;
        assert!(sent.iter().all(|(address, _)| address == "/glow"));
        sent.into_iter().map(|(_, a)| a).collect::<Vec<_>>()
    };
    let mut p = set(FieldType::Colour, port);
    assert_eq!(play(p.clone()), [[r(ORANGE)], [r(shade)]]);
    apply(&mut p, retype("glow", FieldType::String));
    let text = |text: &str| [OscType::String(text.into())];
    assert_eq!(play(p), [text("#FF8800FF"), text("#FF880180")]);
    let mut p = set(FieldType::String, port);
    hex(&mut p, false);
    assert_eq!(play(p), [text("#FF8800"), text("#FF8801")]);
}

#[test]
fn a_clips_lane_sends_the_same_all_the_way_through_a_fade() {
    let receiver = TestReceiver::bind().unwrap();
    let play = |ty: FieldType| {
        let mut p = set(FieldType::Colour, receiver.addr().port());
        apply(&mut p, retype("glow", ty));
        draw(&mut p, fade());
        let mut engine = Engine::new(p).unwrap();
        let launch = Command::LaunchClip {
            track: ONE,
            slot: 0,
        };
        engine.execute(launch).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        let mut all = sent(&receiver);
        all.retain(|(address, _)| address == "/glow");
        all.into_iter()
            .map(|(_, mut arguments)| {
                assert_eq!(arguments.len(), 1);
                arguments.remove(0)
            })
            .collect::<Vec<_>>()
    };
    let colours: Vec<Rgba> = play(FieldType::Colour)
        .into_iter()
        .map(|argument| match argument {
            OscType::Color(c) => Rgba([c.red, c.green, c.blue, c.alpha]),
            other => panic!("{other:?}"),
        })
        .collect();
    // A quarter of a second at 240 BPM: frames all through it, not one at each point.
    assert!(colours.len() > 6, "{colours:?}");
    assert_eq!(colours.last(), Some(&Rgba([0, 0, 255, 128])));
    let before = &colours[colours.len() - 2];
    assert_eq!(before, &Rgba([0, 0, 255, 255]), "alpha steps at its point");
    for pair in colours[..colours.len() - 1].windows(2) {
        assert!(pair[0].0[0] >= pair[1].0[0] && pair[0].0[2] <= pair[1].0[2]);
        assert_eq!(
            pair[1].0[1], 0,
            "a straight mix of red and blue has no green"
        );
    }
    for argument in play(FieldType::String) {
        let OscType::String(text) = argument else {
            panic!("{argument:?}")
        };
        assert!(Rgba::parse(&text).is_some() && text.len() == 9, "{text}");
    }
}

#[test]
fn a_hits_colour_goes_out_as_r_and_follows_its_type() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(FieldType::Colour, receiver.addr().port());
    p[ONE].slots[0].clip.as_mut().unwrap().events[0].arguments = vec![OscArgument::Colour(ORANGE)];
    let hit = |p: &Project| p.clip(ONE, 0).unwrap().events[0].arguments.clone();
    let mut engine = Engine::new(p.clone()).unwrap();
    let launch = Command::LaunchClip {
        track: ONE,
        slot: 0,
    };
    engine.execute(launch).unwrap();
    let mut all = sent(&receiver);
    all.retain(|(address, _)| address == "/flash");
    assert_eq!(all, [("/flash".into(), vec![r(ORANGE)])]);
    // Its hex is its text, and that text is the colour again. No number says it.
    apply(&mut p, retype("flash", FieldType::String));
    assert_eq!(hit(&p), [OscArgument::String("#FF8800".into())]);
    let report = apply(&mut p, retype("flash", FieldType::Colour));
    assert_eq!(hit(&p), [OscArgument::Colour(ORANGE)]);
    assert_eq!(report.converted_hits, 1);
    apply(&mut p, retype("flash", FieldType::Int));
    assert_eq!(hit(&p), [OscArgument::Int(0)]);
    apply(&mut p, retype("flash", FieldType::Colour));
    assert_eq!(hit(&p), [OscArgument::Colour(Rgba::BLACK)]);
}

#[test]
fn only_what_is_sent_changes_between_a_colour_and_its_text() {
    let mut p = set(FieldType::Colour, 9000);
    draw(&mut p, fade());
    apply(
        &mut p,
        ProjectEdit::SetParameter {
            target: argument().on(ONE).parameter,
            values: vec![(field(), ORANGE.number())],
        },
    );
    let mut joint = glow(&p).joint.clone().unwrap();
    joint.palette = vec![Some(PickedColour::from_rgb([1.0, 0.5, 0.0]))];
    let palette = joint.palette.clone();
    apply(&mut p, give(Some(joint)));
    let was = p.clone();
    let report = apply(&mut p, retype("glow", FieldType::String));
    assert_eq!(report.removed_lanes, 0);
    assert_eq!(glow(&p).control, Control::Colour);
    assert_eq!(glow(&p).default, OscArgument::String("#000000FF".into()));
    assert_eq!(glow(&p).joint.as_ref().unwrap().palette, palette);
    assert_eq!((held(&p), envelopes(&p)), (held(&was), envelopes(&was)));
    apply(&mut p, retype("glow", FieldType::Colour));
    assert_eq!(glow(&p).joint, glow(&was).joint);
    assert_eq!((held(&p), envelopes(&p)), (held(&was), envelopes(&was)));

    // A number is no colour: its lane goes, counted, and the palette waits for the type.
    let report = apply(&mut p, retype("glow", FieldType::Float));
    assert_eq!((report.removed_lanes, envelopes(&p).len()), (1, 0));
    assert_eq!((held(&p), &glow(&p).joint), (0.0, &None));
    draw(&mut p, vec![Breakpoint::new(BeatTime(0), 0.5)]);
    let report = apply(&mut p, retype("glow", FieldType::Colour));
    assert_eq!((report.removed_lanes, envelopes(&p).len()), (1, 0));
    assert_eq!(held(&p), Rgba::BLACK.number());
    assert_eq!(glow(&p).joint.as_ref().unwrap().palette, palette);
}

/// Its options are words, which a colour's lane says nothing of.
#[test]
fn text_that_is_a_colour_no_longer_loses_its_lane_and_its_report_counts_it() {
    let mut p = set(FieldType::String, 9000);
    hex(&mut p, false);
    draw(&mut p, fade());
    let choose = DefinitionEdit::SetFieldControl {
        entry: entry("glow"),
        field: field(),
        control: Control::Enum,
    };
    let report = apply(&mut p, define(choose));
    assert_eq!((report.removed_lanes, envelopes(&p).len()), (1, 0));
    assert_eq!(glow(&p).control, Control::Enum);
}

#[test]
fn what_a_colour_cannot_have_is_refused_and_changes_nothing() {
    let p = set(FieldType::Colour, 9000);
    let error = refused(&p, give(None));
    assert!(error.contains("has a Swatch or a Picker"), "{error}");
    let (entry, field) = (entry("glow"), field());
    for edit in [
        DefinitionEdit::SetFieldRange {
            entry: entry.clone(),
            field: field.clone(),
            range: Some([0.0, 1.0]),
        },
        DefinitionEdit::SetFieldControl {
            entry,
            field,
            control: Control::Slider,
        },
    ] {
        refused(&p, define(edit));
    }
    let joint = |edit: fn(&mut JointControl)| {
        let mut joint = glow(&p).joint.clone().unwrap();
        edit(&mut joint);
        refused(&p, give(Some(joint)))
    };
    joint(|joint| joint.lane = JointLane::Each);
    joint(|joint| {
        if let JointKind::Colour(colour) = &mut joint.kind {
            colour.model = ColourModel::Hsv;
        }
    });
    joint(|joint| joint.takes = JointReach::Arguments(2));
    // Text that writes no colour is no default for one.
    let mut text = set(FieldType::String, 9000);
    hex(&mut text, false);
    refused(&text, set_default("orange"));
    apply(&mut text, set_default("#ff8800"));
    assert_eq!(glow(&text).default, OscArgument::String("#FF8800".into()));
}

/// `text` as a message's arguments.
fn typed(text: &str) -> Vec<MessageArgument> {
    parse_message(&format!("/x {text}")).unwrap().1
}

#[test]
fn a_typed_message_writes_a_colour_and_quotes_keep_text() {
    use MessageArgument::{Colour, String};
    assert_eq!(typed("#FF8800"), [Colour(ORANGE)]);
    assert_eq!(typed("#ff880080 1"), {
        [Colour(Rgba([255, 136, 0, 128])), MessageArgument::Int(1)]
    });
    // Only six or eight hex digits make one.
    for word in [
        "#",
        "#1",
        "#F80",
        "#FF880",
        "#FF88000",
        "#FF88000000",
        "#GG8800",
        "#cue",
        "FF8800",
        "##FF8800",
        "#+F8800",
    ] {
        assert_eq!(typed(word), [String(word.into())], "{word}");
    }
    assert_eq!(typed("\"#FF8800\""), [String("#FF8800".into())]);
    // Each reads back as what it is.
    assert_eq!(Colour(ORANGE).text(), "#FF8800");
    assert_eq!(String("#FF8800".into()).text(), "\"#FF8800\"");
    assert_eq!(String("#F80".into()).text(), "#F80");
}

#[test]
fn a_message_sends_a_controls_colour_and_a_setter_writes_one() {
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(FieldType::Colour, receiver.addr().port());
    let clip = p[ONE].slots[0].clip.as_mut().unwrap();
    clip.events.clear();
    let text = "surface.glow = #FF8800
/now {surface.glow} #0080FF80";
    let block = MessageBlock::parse(text).unwrap();
    let key = MessageKey("m1".into());
    clip.lanes.push(Lane::Message(MessageLane {
        key: key.clone(),
        block,
    }));
    clip.events.push(hit_on(HitRef::Message(key), Vec::new()));
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    let launch = Command::LaunchClip {
        track: ONE,
        slot: 0,
    };
    engine.execute(launch).unwrap();
    let all = sent(&receiver);
    let now: Vec<_> = all.iter().filter(|(a, _)| a == "/now").collect();
    assert_eq!(now.len(), 1, "{all:?}");
    assert_eq!(now[0].1[..2], [r(ORANGE), r(Rgba([0, 128, 255, 128]))]);
    assert!(all.contains(&("/glow".into(), vec![r(ORANGE)])), "{all:?}");
}

#[test]
fn a_setter_takes_a_colour_and_no_sum() {
    let p = set(FieldType::Colour, 9000);
    let strands = |text: &str| {
        let setter = Setter::parse(text).unwrap();
        let strands = p[ONE].setter_strands(&p.definitions, &setter);
        strands.map(|(_, why)| why.to_string())
    };
    assert_eq!(strands("surface.glow = #FF8800"), None);
    assert_eq!(strands("surface.glow = \"#FF8800\""), None);
    for text in [
        "surface.glow = 5",
        "surface.glow += 1",
        "surface.glow += #000001",
    ] {
        let why = strands(text).unwrap_or_else(|| panic!("{text} writes something"));
        assert!(why.contains("colour"), "{text}: {why}");
    }
    // A word that writes no colour is refused as the line is typed.
    let add = |text: &str| ProjectEdit::EditLane {
        track: ONE,
        slot: 0,
        edit: LaneEdit::AddMessage(text.into()),
    };
    let error = refused(&p, add("surface.glow = orange"));
    assert!(error.contains("takes a colour, as in"), "{error}");
    apply(&mut p.clone(), add("surface.glow = #FF8800"));
    // The line reads back as typed, letters included.
    let setter = Setter::parse("surface.glow = #ff8800").unwrap();
    assert_eq!(setter.value_text(), "#ff8800");
}

/// `set` with a control for a colour on the parameter's one argument, whose value says alpha or doesn't.
fn one_colour(ty: FieldType, alpha: bool) -> Project {
    let mut p = set(ty, 9000);
    let colour = ColourControl {
        alpha,
        ..ColourControl::new(ColourSize::Swatch)
    };
    let joint = JointControl::new(JointKind::Colour(colour), 1);
    apply(&mut p, give(Some(joint)));
    p
}

#[test]
fn a_colour_in_one_argument_put_back_where_it_was_copied_stays_as_it_was() {
    let points = fade();
    for ty in [FieldType::Colour, FieldType::String] {
        let p = one_colour(ty, true);
        let lane = p[ONE].lane_numbers(&p.definitions, &argument()).unwrap();
        let reader = lane.reader(&points);
        // From inside the fade to a place in the hold after it.
        let range = BeatTime(300)..BeatTime(1500);
        let mut copied = reader.range(&points, &range);
        for point in &mut copied {
            point.time = BeatTime(point.time.ticks() + 300);
        }
        reader.seam(&points, &mut copied, range, true);
        assert_eq!(copied, points[1..2], "{ty:?}");
    }
}

/// What Simplify leaves of `points` on `p`'s lane, and the furthest that any channel sent then lies from
/// what it was, in steps of eight bits.
fn simplified(p: &Project, points: &[Breakpoint]) -> (Vec<Breakpoint>, i16) {
    let lane = p[ONE].lane_numbers(&p.definitions, &argument()).unwrap();
    let left = simplify_colour_points(points, BeatTime(0)..BeatTime(u64::MAX), &lane);
    lane.check(&left).unwrap();
    let (was, now) = (lane.reader(points), lane.reader(&left));
    let end = points.last().unwrap().time.ticks();
    let channels = |value: Option<[f64; MAX_LANE_NUMBERS]>| Rgba::of_number(value.unwrap()[0]).0;
    let furthest = (0..=end).map(|ticks| {
        let was = channels(was.sent(points, ticks as f64));
        let now = channels(now.sent(&left, ticks as f64));
        let apart = was.iter().zip(now);
        let apart = apart.map(|(was, now)| (i16::from(*was) - i16::from(now)).abs());
        apart.max().unwrap()
    });
    let furthest = furthest.max().unwrap();
    (left, furthest)
}

#[test]
fn simplify_measures_each_channel_of_a_colour_in_one_argument() {
    let point = |time, colour: PickedColour, way| Breakpoint {
        way,
        ..Breakpoint::new(BeatTime(time), colour.hue).with_rest(&colour.numbers()[1..])
    };
    let of = |rgb: [f64; 3], alpha| PickedColour {
        alpha,
        ..PickedColour::from_rgb(rgb)
    };
    let cases = [
        (FieldType::Colour, true),
        (FieldType::String, true),
        (FieldType::String, false),
    ];
    for (ty, sends_alpha) in cases {
        let p = one_colour(ty, sends_alpha);
        // A gentle fade in nine points, a hair off its line at each: its two ends say it. Its alpha
        // stands, since a blend counts each end by its alpha.
        let gentle: Vec<_> = (0..9)
            .map(|i| {
                let on = f64::from(i) / 8.0 + if i % 2 == 1 { 0.002 } else { 0.0 };
                let rgb = [0.2 + 0.3 * on, 0.6 - 0.2 * on, 0.3 + 0.1 * on];
                point(i as u64 * 240, of(rgb, 0.8), Way::Rgb)
            })
            .collect();
        let (left, furthest) = simplified(&p, &gentle);
        assert_eq!(left.len(), 2, "{ty:?}");
        assert!(furthest <= 3, "{ty:?}: {furthest}");
        // A turn in any one channel stays, the last as much as the first.
        for channel in 0..4 {
            let turned = |time, by: f64| {
                let mut parts = [0.4, 0.5, 0.6, 0.8];
                parts[channel] += by;
                let [r, g, b, alpha] = parts;
                point(time, of([r, g, b], alpha), Way::Rgb)
            };
            let turn = [turned(0, 0.0), turned(960, 0.1), turned(1920, 0.0)];
            let (left, furthest) = simplified(&p, &turn);
            // Alpha that isn't sent has nothing to say.
            let stays = channel < 3 || sends_alpha;
            assert_eq!(left.len(), if stays { 3 } else { 2 }, "{ty:?} {channel}");
            assert_eq!(furthest, 0, "{ty:?} {channel}");
        }
        // And a turn round the wheel, whose ends and middle hold one colour.
        let red = |time, way| point(time, PickedColour::new(0.0, 1.0, 1.0), way);
        let round = [
            red(0, Way::WheelLong),
            red(960, Way::Plain),
            red(1920, Way::Plain),
            red(2880, Way::Plain),
        ];
        let (left, furthest) = simplified(&p, &round);
        assert_eq!(left, [&round[..2], &round[3..]].concat(), "{ty:?}");
        assert_eq!(furthest, 0, "{ty:?}");
    }
}

/// `glow` over the Floats `c`, `g`, `b` and so on, played by `kind` with one lane of `points`.
fn joined(kind: JointKind, count: usize, points: Vec<Breakpoint>) -> Project {
    let mut p = set(FieldType::Float, 9000);
    let mut with = (**p.definitions.get(SHARED).unwrap()).clone();
    let keys = ["c", "g", "b", "a"].into_iter().take(count);
    let fields = keys.map(|key| FieldDef::new(FieldKey(key.into()), FieldType::Float, true));
    with.parameters[0].fields = fields.collect();
    let mut joint = JointControl::new(kind, count);
    joint.lane = JointLane::One;
    with.parameters[0].fields[0].joint = Some(joint);
    apply(&mut p, replace(with));
    draw(&mut p, points);
    p
}

fn replace(with: DefinitionData) -> ProjectEdit {
    ProjectEdit::ReplaceDefinition {
        definition: SHARED,
        with,
    }
}

fn retype_argument(key: &FieldKey, value_type: FieldType) -> ProjectEdit {
    define(DefinitionEdit::SetFieldType {
        entry: entry("glow"),
        field: key.clone(),
        value_type,
    })
}

/// Each lane's argument and points.
fn lanes(p: &Project) -> Vec<(FieldKey, Vec<Breakpoint>)> {
    let lane = |e: &AutomationEnvelope| (e.target.field.clone(), e.points.clone());
    envelopes(p).into_iter().map(lane).collect()
}

#[test]
fn an_argument_that_turns_into_a_colour_takes_only_its_own_part_of_a_controls_lane() {
    let colour = JointKind::Colour(ColourControl::new(ColourSize::Swatch));
    let pair = |time, a: f64, b: f64| Breakpoint::new(BeatTime(time), a).with_rest([b]);
    let line = vec![pair(0, 0.1, 0.4), pair(BEAT, 0.5, 0.9)];
    for (kind, count, points) in [
        (colour, 3, fade()),
        (colour, 4, fade()),
        (JointKind::Xy, 2, line.clone()),
        (JointKind::Span, 2, line),
    ] {
        let base = joined(kind, count, points);
        assert_eq!(envelopes(&base).len(), 1);
        // Taking the control away gives each its own, with nothing lost.
        let mut apart = base.clone();
        let parted = apply(&mut apart, give(None));
        let own = lanes(&apart);
        assert_eq!((own.len(), parted.removed_lanes), (count, 0));
        for (index, (key, _)) in own.iter().enumerate() {
            let what = format!("{kind:?} over {count}, {key:?}");
            let mut left = own.clone();
            left.remove(index);
            let mut engine = Engine::new(base.clone()).unwrap();
            let edit = retype_argument(key, FieldType::Colour);
            let report = engine.execute(Command::Edit(edit)).unwrap();
            let p = engine.project().clone();
            p.validate().unwrap();
            assert_eq!(lanes(&p), left, "{what}");
            let removed = (report.removed_lanes, report.removed_in_clips);
            assert_eq!(removed, (1, 1), "{what}");
            assert_eq!(report.converted_points, parted.converted_points, "{what}");
            engine.execute(Command::Undo).unwrap();
            assert_eq!(*engine.project(), base, "{what}");

            // The other way, the colour's own lane goes and the others stand.
            let mut p = p;
            let target = ArgumentRef {
                field: key.clone(),
                ..argument()
            };
            let clip = p[ONE].slots[0].clip.as_mut().unwrap();
            clip.lanes.push(Lane::Envelope(AutomationEnvelope {
                target,
                points: fade(),
                region: None,
            }));
            p.validate().unwrap();
            let report = apply(&mut p, retype_argument(key, FieldType::Float));
            assert_eq!(lanes(&p), left, "{what}");
            let counts = (report.removed_lanes, report.converted_points);
            assert_eq!(counts, (1, 0), "{what}");
        }
    }
}

/// A definition put in place, as an import's refresh does, may make a colour of one argument one of three.
#[test]
fn a_colour_in_one_argument_that_becomes_one_of_three_joins_the_others_lanes() {
    let colour = JointKind::Colour(ColourControl::new(ColourSize::Swatch));
    let three = joined(colour, 3, fade());
    let mut p = three.clone();
    apply(&mut p, retype_argument(&field(), FieldType::Colour));
    draw(&mut p, fade());
    assert_eq!(envelopes(&p).len(), 3);
    let with = (**three.definitions.get(SHARED).unwrap()).clone();
    let report = apply(&mut p, replace(with));
    assert_eq!(envelopes(&p).len(), 1);
    assert_eq!(envelopes(&p)[0].target, argument());
    assert_eq!(report.removed_lanes, 1);
}

#[test]
fn hex_without_alpha_stays_so_through_a_trip_to_a_colour() {
    let alpha = |p: &Project| glow(p).joint.as_ref().unwrap().sends_alpha();
    let default = |text: &str| OscArgument::String(text.into());
    let mut p = set(FieldType::String, 9000);
    hex(&mut p, false);
    apply(&mut p, set_default("#FF8800"));
    for via in [
        &[FieldType::Colour][..],
        &[FieldType::Colour, FieldType::Float, FieldType::Colour],
    ] {
        for ty in via {
            apply(&mut p, retype("glow", *ty));
        }
        assert!(alpha(&p));
        apply(&mut p, retype("glow", FieldType::String));
        assert!(!alpha(&p), "{via:?}");
        assert!(matches!(&glow(&p).default, OscArgument::String(t) if t.len() == 7));
    }
    apply(&mut p, set_default("#FF8800"));
    // Eight digits chosen since are the choice that stays.
    hex(&mut p, true);
    apply(&mut p, retype("glow", FieldType::Colour));
    apply(&mut p, retype("glow", FieldType::String));
    assert!(alpha(&p));
    assert_eq!(glow(&p).default, default("#FF8800FF"));
}
