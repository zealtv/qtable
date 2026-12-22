//! Playback of a line that reads a Surface value inside a larger expression, or in its address: it
//! is built again at the hit's own beat, with the draw it was planned with.
use super::oneshots::Queue;
use super::reference_cost_tests::project as layer_project;
use super::references::{Refers, Unread, Worked, sent_messages};
use super::values::Values;
use super::*;
use crate::model::*;
use rosc::{OscMessage, OscPacket, OscType};

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);
const OUT_2: TrackId = TrackId(202);
const LIST: DeviceId = DeviceId(90);

fn row() -> EventRef {
    EventRef {
        device: LIST,
        key: EntryKey("t1".into()),
    }
}

/// The cost rig's track (a Surface whose `opacity` holds 0.75; with `driven`, the clip's envelope
/// takes it from 0 to 1 over four beats), its clip hitting only a Triggers row `text`, on each
/// beat. The row's list sits under the device Path `/deck`.
fn project(driven: bool, text: &str) -> Project {
    let (mut p, _) = layer_project(driven);
    let mut list = TriggersDevice {
        path: Path::new("/deck").unwrap(),
        ..TriggersDevice::default()
    };
    list.entries
        .push(TriggerRow::parse(list.fresh_key(), "", text).unwrap());
    p.tracks[0]
        .devices
        .push(Device::new(LIST, DeviceKind::Triggers(list)));
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.events
        .retain(|event| matches!(event.definition, HitRef::Message(_)));
    for event in &mut clip.events {
        event.definition = row().into();
    }
    p.validate().unwrap();
    p
}

fn with_second_output(mut p: Project) -> Project {
    p.outputs
        .push(Track::new_output(OUT_2, "Out 2", "127.0.0.1", 9001));
    p.tracks[0].route = Route::Outputs(vec![OUT, OUT_2]);
    p.validate().unwrap();
    p
}

fn set_opacity(p: &mut Project, value: f64) {
    let device = p.tracks[0].devices[0].id;
    let target = ParameterRef {
        track: TRACK,
        device: DeviceRef::Chain(device),
        key: ParameterKey("opacity".into()),
    };
    crate::edit::apply(
        p,
        crate::edit::ProjectEdit::SetParameter {
            target,
            values: vec![(FieldKey("f1".into()), value)],
        },
    )
    .unwrap();
}

struct Send {
    event: DueEvent,
    output: TrackId,
    packet: Option<OscPacket>,
    refers: Option<Refers>,
}

struct Played {
    planner: Planner,
    clock: InternalClock,
    values: Values,
    start: Instant,
}

fn play(project: Project) -> Played {
    let mut planner = Planner::new(project, Duration::from_secs(3)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let mut values = Values::default();
    values.sync(&planner, &clock, start);
    Played {
        planner,
        clock,
        values,
        start,
    }
}

impl Played {
    /// The row's sends in the clip's first pass (four beats of half a second), planned afresh.
    fn sends(&self) -> Vec<Send> {
        let pass = self.start + Duration::from_secs(2);
        self.planner
            .plan(&self.clock, self.start)
            .into_iter()
            .filter(|event| event.at < pass)
            .filter_map(|event| match event.action.clone() {
                PlannedAction::Send {
                    output,
                    packet,
                    refers,
                    ..
                } => Some(Send {
                    event,
                    output,
                    packet,
                    refers,
                }),
                _ => None,
            })
            .collect()
    }

    fn worked(&self, send: &Send, worked: &Worked) -> Result<OscMessage, Unread> {
        self.planner
            .worked_packet((&self.values, None), &send.event, send.output, worked)
            .map(message)
    }

    /// What each of the row's one-line sends gives at its own beat.
    fn at_their_beats(&self) -> Vec<Result<OscMessage, Unread>> {
        let sends = self.sends();
        sends
            .iter()
            .map(|send| match &send.refers {
                Some(Refers::Worked(worked)) => self.worked(send, worked),
                other => panic!("the line is worked out at its beat: {other:?}"),
            })
            .collect()
    }
}

fn message(packet: OscPacket) -> OscMessage {
    match packet {
        OscPacket::Message(message) => message,
        OscPacket::Bundle(_) => panic!("a line sends a message"),
    }
}

fn floats(sent: &[Result<OscMessage, Unread>]) -> Vec<f32> {
    sent.iter()
        .map(|sent| match sent.as_ref().expect("sends").args[0] {
            OscType::Float(value) => value,
            ref other => panic!("a Float: {other:?}"),
        })
        .collect()
}

#[test]
fn a_line_is_worked_out_from_the_value_at_each_hits_own_beat() {
    for (driven, expected) in [
        (false, [0.375, 0.375, 0.375, 0.375]),
        (true, [0.0, 0.125, 0.25, 0.375]),
    ] {
        let played = play(project(driven, "/fade {surface.opacity * 0.5} 2000"));
        for send in played.sends() {
            // Planned from the stored value.
            let planned = message(send.packet.unwrap());
            assert_eq!(planned.args, [OscType::Float(0.375), OscType::Int(2000)]);
        }
        let sent = played.at_their_beats();
        assert_eq!(floats(&sent), expected, "driven {driven}");
        for sent in sent {
            let sent = sent.unwrap();
            assert_eq!(sent.addr, "/deck/fade");
            assert_eq!(sent.args[1], OscType::Int(2000), "the rest as typed");
        }
    }
}

/// A read in an address moves the send, under the row's device Path, and a whole-argument read
/// on the same line follows the same beat.
#[test]
fn an_address_is_worked_out_at_its_beat_under_the_device_path() {
    let text = "/at/{clamp(round(surface.opacity * 100), 0, 100)} {surface.opacity}";
    let sent: Vec<(String, Vec<OscType>)> = play(project(true, text))
        .at_their_beats()
        .into_iter()
        .map(|sent| sent.unwrap())
        .map(|sent| (sent.addr, sent.args))
        .collect();
    assert_eq!(
        sent,
        [(0, 0.0), (25, 0.25), (50, 0.5), (75, 0.75)]
            .map(|(at, value)| (format!("/deck/at/{at}"), vec![OscType::Float(value)]))
    );
}

/// The choice is the draw's, not the value's: it falls as the same call's does elsewhere on the
/// beat, on every output, and in a look-ahead planned again.
#[test]
fn a_draw_holding_a_read_falls_as_the_same_calls_elsewhere_on_the_beat() {
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..8 {
        let text = "/fade {pick(0, surface.opacity; a)} {pick(0, 1; a)}";
        let mut p = with_second_output(project(false, text));
        p.random_seed = seed;
        let played = play(p);
        let sent = played.at_their_beats();
        assert_eq!(sent.len(), 8, "four beats, two outputs");
        assert_eq!(sent, played.at_their_beats(), "planned again");
        for pair in sent.chunks(2) {
            assert_eq!(pair[0], pair[1], "one value for both outputs");
            let args = &pair[0].as_ref().unwrap().args;
            match args[1] {
                // A set of an Int and a Float sends Floats throughout.
                OscType::Int(0) => assert_eq!(args[0], OscType::Float(0.0)),
                OscType::Int(1) => assert_eq!(args[0], OscType::Float(0.75)),
                ref other => panic!("{other:?}"),
            }
            seen.insert(format!("{:?}", args[1]));
        }
    }
    assert_eq!(seen.len(), 2, "both choices came up: {seen:?}");
}

#[test]
fn one_line_of_a_block_is_worked_out_and_the_others_go_as_planned() {
    let played = play(project(
        true,
        "/plain 1\n/fade {surface.opacity * 0.5}\n/whole {surface.opacity}",
    ));
    let sends = played.sends();
    let Some(OscPacket::Bundle(lines)) = &sends[2].packet else {
        panic!("a block plans its lines together");
    };
    assert_eq!(lines.content.len(), 3);
    let Some(Refers::Block(refers)) = &sends[2].refers else {
        panic!("and what each reads");
    };
    let [None, Some(Refers::Worked(worked)), Some(Refers::Read(_))] = &refers[..] else {
        panic!("only the line with more than a read is worked out: {refers:?}");
    };
    let sent = played.worked(&sends[2], worked).unwrap();
    assert_eq!(sent.addr, "/deck/fade");
    assert_eq!(sent.args, [OscType::Float(0.25)]);
}

/// With 0 stored the line has no value when it is planned; the envelope gives it one from the
/// second beat, so only the first is skipped.
#[test]
fn a_line_with_no_value_when_planned_goes_where_its_beat_gives_one() {
    let mut p = project(true, "/fade {1 / surface.opacity}");
    set_opacity(&mut p, 0.0);
    let played = play(p);
    let sent = played.at_their_beats();
    assert!(sent[0].is_err(), "0 at the first beat: {:?}", sent[0]);
    assert_eq!(floats(&sent[1..]), [4.0, 2.0, 1.0 / 0.75]);
}

#[test]
fn a_line_with_no_value_at_its_beat_is_reported_once_per_launch_with_the_expression() {
    let mut p = project(
        false,
        "/ok 1\n/fade {surface.opacity} {1 / surface.opacity}",
    );
    set_opacity(&mut p, 0.0);
    let mut played = play(p);
    let send = played.sends().remove(0);
    let Some(Refers::Block(refers)) = &send.refers else {
        panic!("a block: {:?}", send.refers);
    };
    let Some(Refers::Worked(worked)) = &refers[1] else {
        panic!("worked out at its beat: {refers:?}");
    };
    let unread = played.worked(&send, worked).unwrap_err();
    let report = played
        .planner
        .unread_report(&played.clock, &send.event, unread)
        .unwrap();
    assert_eq!(
        report.text(),
        "Clip 'Layer' skipped line 2 /deck/fade: 1 / surface.opacity has no value"
    );
    let line = usize::from(unread.line) + 1;
    assert!(played.planner.note_skip(&send.event, line));
    let next = played.sends().remove(1);
    assert!(
        !played.planner.note_skip(&next.event, line),
        "told once in a launch"
    );
}

/// A line its track can't send counts as nothing among what a late hit drops; one that is worked
/// out at its beat counts, whether or not it had a value when planned.
#[test]
fn late_drops_count_a_worked_line_and_leave_out_one_the_track_cannot_send() {
    for (text, opacity, expected) in [
        ("/a 1\n/b {surface.opacity * 2}", 0.5, 2),
        ("/a 1\n/b {1 / surface.opacity}", 0.0, 2),
        ("/a 1\n/b {surface.gone * 2}", 0.5, 1),
        ("/b {1 / surface.opacity}", 0.0, 1),
        ("/b {surface.gone * 2}", 0.5, 0),
    ] {
        let mut p = project(false, text);
        set_opacity(&mut p, opacity);
        let send = play(p).sends().remove(0);
        let counted = send
            .packet
            .as_ref()
            .map_or(0, |packet| sent_messages(packet, send.refers.as_ref()));
        assert_eq!(counted, expected, "{text}");
    }
}

fn fire(p: &Project) -> (Vec<(TrackId, OscMessage)>, Vec<String>) {
    let now = Instant::now();
    let mut queue = Queue::default();
    let skipped = queue
        .fire(
            (p, 0),
            &Values::default(),
            (TRACK, &row()),
            now,
            Default::default(),
        )
        .iter()
        .map(|skipped| skipped.text())
        .collect();
    let mut sent = Vec::new();
    while let Some(shot) = queue.pop_due(now + Duration::from_secs(1), None) {
        sent.push((shot.output, message(shot.packet)));
    }
    (sent, skipped)
}

#[test]
fn a_press_works_the_line_out_from_the_value_then_on_every_output() {
    let text = "/at/{clamp(round(surface.opacity * 100), 0, 100)} {surface.opacity * 2}";
    let mut p = with_second_output(project(false, text));
    for value in [0.75, 0.25] {
        set_opacity(&mut p, value);
        let (sent, skipped) = fire(&p);
        assert!(skipped.is_empty(), "{skipped:?}");
        let expected = OscMessage {
            addr: format!("/deck/at/{}", value * 100.0),
            args: vec![OscType::Float(value as f32 * 2.0)],
        };
        assert_eq!(sent, [(OUT, expected.clone()), (OUT_2, expected)]);
    }
}

#[test]
fn a_press_with_no_value_or_nothing_to_read_says_why_once() {
    for (text, why) in [
        (
            "/fade {1 / surface.opacity}",
            "1 / surface.opacity has no value",
        ),
        ("/fade {surface.gone * 2}", "no surface.gone on this track"),
    ] {
        let mut p = with_second_output(project(false, text));
        set_opacity(&mut p, 0.0);
        let (sent, skipped) = fire(&p);
        assert!(sent.is_empty(), "{sent:?}");
        assert_eq!(skipped, [format!("Row '{text}' skipped /deck/fade: {why}")]);
    }
}

/// A parameter made text after the row was typed: the press says what the row can't do with it.
#[test]
fn a_press_whose_track_cannot_work_with_the_value_says_why() {
    let mut p = project(false, "/fade {surface.opacity * 2}");
    let definition = p.tracks[0].devices[0].definition_id().unwrap();
    crate::edit::apply(
        &mut p,
        crate::edit::ProjectEdit::EditDefinition {
            definition,
            edit: crate::edit::DefinitionEdit::SetFieldType {
                entry: EntryKey("opacity".into()),
                field: FieldKey("f1".into()),
                value_type: FieldType::String,
            },
        },
    )
    .unwrap();
    let (sent, skipped) = fire(&p);
    assert!(sent.is_empty(), "{sent:?}");
    assert_eq!(
        skipped,
        [
            "Row '/fade {surface.opacity * 2}' skipped /deck/fade: text can't take part in \
          arithmetic: surface.opacity"
        ]
    );
}

/// The rig's envelope on `box` runs from 0 to 3 over four beats, so its hits read 0, 0.75, 1.5
/// and 2.25, each to the nearest box.
const BOXES: [i32; 4] = [0, 1, 2, 2];

#[test]
fn a_path_variable_is_read_at_each_hits_own_beat_in_the_address_and_an_argument() {
    let text = "/at/{path.box} {path.box} {path.box * 10}";
    for (driven, boxes) in [(false, [0; 4]), (true, BOXES)] {
        let mut p = with_second_output(project(driven, text));
        // The later output still sends what its own beat reads.
        p.outputs[1].delay_ms = 700.0;
        p.validate().unwrap();
        let played = play(p);
        for output in [OUT, OUT_2] {
            let pass = played.start + Duration::from_millis(2700);
            let sends = played.planner.plan(&played.clock, played.start);
            let sent: Vec<OscMessage> = sends
                .into_iter()
                .filter(|event| event.at < pass)
                .filter_map(|event| match event.action.clone() {
                    PlannedAction::Send {
                        output: to,
                        refers: Some(Refers::Worked(worked)),
                        ..
                    } if to == output => Some(
                        played
                            .planner
                            .worked_packet((&played.values, None), &event, to, &worked)
                            .map(message)
                            .unwrap(),
                    ),
                    _ => None,
                })
                .take(4)
                .collect();
            let expected = boxes.map(|at| OscMessage {
                addr: format!("/deck/at/{at}"),
                args: vec![OscType::Int(at), OscType::Int(at * 10)],
            });
            assert_eq!(sent, expected, "driven {driven}, output {output:?}");
        }
    }
}

#[test]
fn a_path_variable_alone_in_an_argument_is_filled_in_at_its_beat() {
    let played = play(project(true, "/at {path.box} 7"));
    let sent: Vec<Vec<OscType>> = played
        .sends()
        .iter()
        .map(|send| {
            let Some(Refers::Read(reads)) = &send.refers else {
                panic!("a read that is a whole argument: {:?}", send.refers);
            };
            let packet = played.planner.referring_packet(
                &played.values,
                &send.event,
                send.output,
                send.packet.as_ref().unwrap(),
                reads,
            );
            message(packet.unwrap()).args
        })
        .collect();
    let expected = BOXES.map(|at| vec![OscType::Int(at), OscType::Int(7)]);
    assert_eq!(sent, expected);
}

/// The envelope steps from 0 to 3 on the third beat, where a hit falls: the step applies first.
#[test]
fn an_envelopes_step_on_the_hits_tick_moves_its_address() {
    let mut p = project(true, "/at/{path.box}");
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    let envelope = clip
        .lanes
        .iter_mut()
        .find_map(|lane| match lane {
            Lane::Envelope(envelope) if envelope.target.parameter.0 == TARGET_PATH => {
                Some(envelope)
            }
            _ => None,
        })
        .unwrap();
    let point = |beat: u64, value: f64| Breakpoint {
        time: BeatTime(beat * TICKS_PER_BEAT),
        value,
        curve: 0.0,
    };
    envelope.points = vec![point(0, 0.0), point(2, 0.0), point(2, 3.0), point(4, 3.0)];
    p.validate().unwrap();
    let sent: Vec<String> = play(p)
        .at_their_beats()
        .into_iter()
        .map(|sent| sent.unwrap().addr)
        .collect();
    assert_eq!(sent, [0, 0, 3, 3].map(|at| format!("/deck/at/{at}")));
}

/// Only the read follows: what an address draws beside it is what the plan drew.
#[test]
fn an_address_holding_a_draw_and_a_path_variable_keeps_its_draw() {
    let played = play(project(
        true,
        "/{pick(0..48; a)}/{path.box} {pick(0..48; a)}",
    ));
    let mut drawn = std::collections::BTreeSet::new();
    for (sent, at) in played.at_their_beats().into_iter().zip(BOXES) {
        let sent = sent.unwrap();
        let OscType::Int(draw) = sent.args[0] else {
            panic!("a whole number: {sent:?}");
        };
        assert_eq!(sent.addr, format!("/deck/{draw}/{at}"));
        drawn.insert(draw);
    }
    assert!(drawn.len() > 1, "each beat draws: {drawn:?}");
}

/// Another hit's pin is that hit's own: a message reads the control.
#[test]
fn a_message_reads_the_control_and_not_what_another_hit_pins() {
    let mut p = project(false, "/at/{path.box}");
    let device = p.tracks[0].devices[0].id;
    let key = p.surface_view(device).unwrap().variables()[0].key.clone();
    let mut pinned = p
        .hit(
            TRACK,
            BeatTime::ZERO,
            OscAddress::Relative("/debug/id".into()),
            vec![],
        )
        .unwrap();
    pinned.variables.insert(key, PathValue::Int(3));
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.events.insert(0, pinned);
    p.validate().unwrap();
    let played = play(p);
    let sent: Vec<String> = played
        .sends()
        .iter()
        .filter_map(|send| match &send.refers {
            Some(Refers::Worked(worked)) => Some(played.worked(send, worked).unwrap().addr),
            _ => None,
        })
        .collect();
    assert_eq!(sent, ["/deck/at/0"; 4]);
}

#[test]
fn a_press_reads_the_path_variable_at_the_moment_of_the_press() {
    let played = play(project(true, "/at/{path.box} {path.box}"));
    for (after, at) in [(0, 0), (500, 1), (1000, 2)] {
        let now = played.start + Duration::from_millis(after);
        let mut queue = Queue::default();
        let skipped = queue.fire(
            (&played.planner.project, 0),
            &played.values,
            (TRACK, &row()),
            now,
            Default::default(),
        );
        assert!(skipped.is_empty(), "{skipped:?}");
        let shot = queue.pop_due(now + Duration::from_secs(1), None).unwrap();
        let expected = OscMessage {
            addr: format!("/deck/at/{at}"),
            args: vec![OscType::Int(at)],
        };
        assert_eq!(message(shot.packet), expected, "{after} ms in");
    }
}

/// The line that reads the variable sends nothing and says so, its address as typed; the lines
/// beside it still go, from a clip and from a press.
#[test]
fn a_line_whose_path_variable_is_gone_says_so_and_the_others_send() {
    let mut p = project(true, "/ok 1\n/{path.box}/debug/id 2");
    let device = p.tracks[0].devices[0].id;
    let key = p.surface_view(device).unwrap().variables()[0].key.clone();
    crate::edit::apply(
        &mut p,
        crate::edit::ProjectEdit::EditSurface {
            device,
            edit: crate::edit::SurfaceEdit::RemoveVariable(key),
        },
    )
    .unwrap();
    let why = "skipped line 2 /deck/{path.box}/debug/id: no path.box on this track";
    let (sent, skipped) = fire(&p);
    let sent: Vec<String> = sent.into_iter().map(|(_, sent)| sent.addr).collect();
    assert_eq!(sent, ["/deck/ok"]);
    // An unnamed row goes by its first line.
    assert_eq!(skipped, [format!("Row '/ok 1' {why}")]);
    for send in play(p).sends() {
        let Some(Refers::Block(refers)) = &send.refers else {
            panic!("a block: {:?}", send.refers);
        };
        let [None, Some(Refers::Dangling(report))] = &refers[..] else {
            panic!("only the second line is skipped: {refers:?}");
        };
        assert_eq!(report.text(), format!("Clip 'Layer' {why}"));
        assert_eq!(
            sent_messages(send.packet.as_ref().unwrap(), send.refers.as_ref()),
            1
        );
    }
}

/// Its values changed to a mix after the row was typed: an argument can't take it, and says why.
#[test]
fn a_press_that_reads_a_mix_in_an_argument_says_why() {
    let mut p = project(false, "/x {path.box}");
    let device = p.tracks[0].devices[0].id;
    let variable = p.surface_view(device).unwrap().variables()[0].key.clone();
    crate::edit::apply(
        &mut p,
        crate::edit::ProjectEdit::EditSurface {
            device,
            edit: crate::edit::SurfaceEdit::SetVariableValues {
                variable,
                values: VariableValues::parse("0..3, main").unwrap(),
            },
        },
    )
    .unwrap();
    let (sent, skipped) = fire(&p);
    assert!(sent.is_empty(), "{sent:?}");
    let why = "path.box has numbers and names among its values, so it reads only in an address";
    assert_eq!(
        skipped,
        [format!("Row '/x {{path.box}}' skipped /deck/x: {why}")]
    );
    let sends = play(p).sends();
    assert!(
        sends
            .iter()
            .all(|send| matches!(&send.refers, Some(Refers::Dangling(_)))),
        "a clip's hit is skipped too"
    );
}

/// Two Surfaces share the key: each read takes the one it names, the driven one at the hit's own
/// beat, alone and in a larger expression, and a press reads the same way.
#[test]
fn a_named_surface_is_read_at_each_hits_own_beat() {
    let two = |text: &str| {
        let mut p = project(true, "/fade 1");
        p.tracks[0].devices[0].name = "Driven".into();
        let mut held = p.tracks[0].devices[0].clone();
        held.id = DeviceId(91);
        held.name = "Held".into();
        p.tracks[0].devices.push(held);
        let list = p.tracks[0].device_mut(LIST).unwrap();
        let list = list.triggers_mut().unwrap();
        list.entries[0].block = TriggerRow::parse(row().key, "", text).unwrap().block;
        p.validate().unwrap();
        p
    };
    let text = r#"/fade {surface("Driven").opacity} {surface("Held").opacity * 2}"#;
    let sent: Vec<Vec<OscType>> = play(two(text))
        .at_their_beats()
        .into_iter()
        .map(|sent| sent.unwrap().args)
        .collect();
    let expected = [0.0, 0.25, 0.5, 0.75].map(|at| vec![OscType::Float(at), OscType::Float(1.5)]);
    assert_eq!(sent, expected);
    let (fired, skipped) = fire(&two(text));
    assert!(skipped.is_empty(), "{skipped:?}");
    assert_eq!(fired[0].1.args[1], OscType::Float(1.5));
    let (fired, skipped) = fire(&two(r#"/fade {surface("Gone").opacity}"#));
    assert!(fired.is_empty(), "{fired:?}");
    assert_eq!(
        skipped,
        [
            r#"Row '/fade {surface("Gone").opacity}' skipped /deck/fade: no Surface 'Gone' on this track"#
        ]
    );
}
