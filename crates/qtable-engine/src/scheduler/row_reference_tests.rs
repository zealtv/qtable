//! A Triggers row that reads a Surface value (`{target.opacity}`): its hit in a clip is planned
//! from the stored value and read again at the hit's beat, as a message lane's is; a fire by
//! hand, note or key reads the value in force at the moment of the press; one that names
//! nothing on the track sends nothing and says so.
use super::oneshots::Queue;
use super::reference_cost_tests::project as layer_project;
use super::references::Refers;
use super::values::Values;
use super::*;
use crate::model::*;
use rosc::{OscPacket, OscType};

const TRACK: TrackId = TrackId(1);
const OUT_2: TrackId = TrackId(202);
const LIST: DeviceId = DeviceId(90);

fn row() -> EventRef {
    EventRef {
        device: LIST,
        key: EntryKey("t1".into()),
    }
}

/// The cost rig's track (a Surface whose `opacity` holds 0.75; with `driven`, the clip's envelope
/// takes it from 0 to 1 over four beats) with a Triggers row `text` on it, hit on each beat, and,
/// with `second`, a second output.
fn project(driven: bool, text: &str, second: bool) -> Project {
    let (mut p, _) = layer_project(driven);
    let mut list = TriggersDevice::default();
    list.entries
        .push(TriggerRow::parse(list.fresh_key(), "", text).unwrap());
    p.tracks[0]
        .devices
        .push(Device::new(LIST, DeviceKind::Triggers(list)));
    let beat = BeatTime::from_beats(1).unwrap().ticks();
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.events.extend((0..4).map(|i| Event {
        position: BeatTime(i * beat),
        definition: row().into(),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    }));
    if second {
        p.outputs
            .push(Track::new_output(OUT_2, "Out 2", "127.0.0.1", 9001));
        p.tracks[0].route = Route::Outputs(vec![TrackId(201), OUT_2]);
    }
    p.validate().unwrap();
    p
}

struct Played {
    planner: Planner,
    values: Values,
    /// The row's sends in the clip's first pass (four beats of half a second), in plan order: the event, the packet it plans, and what it refers to.
    sends: Vec<(DueEvent, TrackId, Option<OscPacket>, Option<Refers>)>,
}

fn play(project: Project) -> Played {
    let mut planner = Planner::new(project, Duration::from_secs(3)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    let plan = planner.plan(&clock, start);
    let mut values = Values::default();
    values.sync(&planner, &clock, start);
    let sends = plan
        .iter()
        .filter_map(|event| match &event.action {
            PlannedAction::Send {
                output,
                packet,
                refers,
                ..
            } if is_row(packet, refers) && event.at < start + Duration::from_secs(2) => {
                Some((event.clone(), *output, packet.clone(), refers.clone()))
            }
            _ => None,
        })
        .collect();
    Played {
        planner,
        values,
        sends,
    }
}

/// Whether a planned send is the row's (`/fade …`); a dangling one has no packet, only its report.
fn is_row(packet: &Option<OscPacket>, refers: &Option<Refers>) -> bool {
    match (packet, refers) {
        (Some(OscPacket::Message(m)), _) => m.addr.ends_with("/fade"),
        (None, Some(Refers::Dangling(skipped))) => skipped.address.ends_with("/fade"),
        _ => false,
    }
}

fn first_argument(packet: &OscPacket) -> OscType {
    match packet {
        OscPacket::Message(message) => message.args[0].clone(),
        OscPacket::Bundle(_) => panic!("a hit sends a message"),
    }
}

#[test]
fn a_rows_hit_is_planned_from_the_stored_value_and_read_again_at_its_beat() {
    for (driven, expected) in [
        // Stored: the value the Surface holds, on every beat.
        (false, [0.75, 0.75, 0.75, 0.75]),
        // Driven: the envelope's value at each hit's own beat.
        (true, [0.0, 0.25, 0.5, 0.75]),
    ] {
        let played = play(project(driven, "/fade {target.opacity} 2000", false));
        assert_eq!(played.sends.len(), 4, "driven {driven}");
        for ((event, output, packet, refers), expected) in played.sends.iter().zip(expected) {
            let (Some(packet), Some(Refers::Read(reads))) = (packet, refers) else {
                panic!("driven {driven}: a row's hit plans a packet and its reads: {refers:?}");
            };
            // Planned from the stored value; rebuilt at the beat.
            assert_eq!(first_argument(packet), OscType::Float(0.75));
            let rebuilt = played
                .planner
                .referring_packet(&played.values, event, *output, packet, reads)
                .expect("reads a value");
            assert_eq!(
                first_argument(&rebuilt),
                OscType::Float(expected),
                "driven {driven}"
            );
        }
    }
}

#[test]
fn a_second_output_gets_the_same_value() {
    let played = play(project(true, "/fade {target.opacity} 2000", true));
    assert_eq!(played.sends.len(), 8);
    let mut rebuilt: Vec<(TrackId, Instant, OscType)> = played
        .sends
        .iter()
        .map(|(event, output, packet, refers)| {
            let (Some(packet), Some(Refers::Read(reads))) = (packet, refers) else {
                panic!("a row's hit plans a packet and its reads");
            };
            let packet = played
                .planner
                .referring_packet(&played.values, event, *output, packet, reads)
                .expect("reads a value");
            (*output, event.at, first_argument(&packet))
        })
        .collect();
    rebuilt.sort_by_key(|(output, beat, _)| (*beat, output.0));
    for pair in rebuilt.chunks(2) {
        assert_eq!(pair[0].1, pair[1].1, "the same hit");
        assert_ne!(pair[0].0, pair[1].0, "on each output");
        assert_eq!(pair[0].2, pair[1].2, "reading one value");
    }
    let values: Vec<_> = rebuilt
        .iter()
        .step_by(2)
        .map(|(_, _, v)| v.clone())
        .collect();
    assert_eq!(
        values,
        [0.0, 0.25, 0.5, 0.75].map(OscType::Float),
        "each hit's own beat"
    );
}

#[test]
fn a_rows_hit_that_reads_what_its_track_lacks_sends_nothing_and_reports_why() {
    let played = play(project(false, "/fade {surface.gone} 2000", true));
    assert_eq!(played.sends.len(), 8);
    for (_, _, packet, refers) in &played.sends {
        assert!(packet.is_none(), "nothing to send");
        let Some(Refers::Dangling(skipped)) = refers else {
            panic!("a dangling row reports: {refers:?}");
        };
        assert_eq!(
            skipped.text(),
            "Clip 'Layer' skipped /fade: no surface.gone on this track"
        );
    }
}

fn popped(queue: &mut Queue, now: Instant) -> Vec<(TrackId, Vec<OscType>)> {
    let mut sent = Vec::new();
    while let Some(shot) = queue.pop_due(now + Duration::from_secs(1), None) {
        let OscPacket::Message(message) = shot.packet else {
            panic!("one message")
        };
        sent.push((shot.output, message.args));
    }
    sent
}

#[test]
fn a_fire_reads_the_value_in_force_at_the_press_on_every_output() {
    let now = Instant::now();
    // Stored: nothing drives it.
    let mut p = project(false, "/fade {surface.opacity} 2000", true);
    let mut queue = Queue::default();
    assert!(
        queue
            .fire(
                (&p, 0),
                &Values::default(),
                (TRACK, &row()),
                now,
                Default::default()
            )
            .is_empty()
    );
    let args = vec![OscType::Float(0.75), OscType::Int(2000)];
    assert_eq!(
        popped(&mut queue, now),
        [(TrackId(201), args.clone()), (OUT_2, args)],
        "the stored value, to each output"
    );
    // A hand's move: the value stored now.
    let field = FieldKey("f1".into());
    let device = p.tracks[0].devices[0].id;
    crate::edit::apply(
        &mut p,
        crate::edit::ProjectEdit::SetParameter {
            target: ParameterRef {
                track: TRACK,
                device: DeviceRef::Chain(device),
                key: ParameterKey("opacity".into()),
            },
            values: vec![(field, 0.25)],
        },
    )
    .unwrap();
    queue.fire(
        (&p, 0),
        &Values::default(),
        (TRACK, &row()),
        now,
        Default::default(),
    );
    assert_eq!(
        first_args(popped(&mut queue, now)),
        vec![OscType::Float(0.25), OscType::Float(0.25)]
    );
    // An envelope: what it gives at the press, two beats (one second) into the clip.
    let driven = project(true, "/fade {surface.opacity} 2000", false);
    let mut planner = Planner::new(driven.clone(), Duration::from_secs(3)).unwrap();
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    planner.plan(&clock, start);
    let mut values = Values::default();
    values.sync(&planner, &clock, start);
    let press = start + Duration::from_secs(1);
    queue.fire(
        (&driven, 0),
        &values,
        (TRACK, &row()),
        press,
        Default::default(),
    );
    assert_eq!(first_args(popped(&mut queue, press)), [OscType::Float(0.5)]);
}

fn first_args(sent: Vec<(TrackId, Vec<OscType>)>) -> Vec<OscType> {
    sent.into_iter().map(|(_, args)| args[0].clone()).collect()
}

#[test]
fn a_fire_that_reads_what_its_track_lacks_sends_nothing_and_says_so() {
    let now = Instant::now();
    let p = project(false, "/fade {surface.gone} 2000", true);
    let mut queue = Queue::default();
    let skipped = queue.fire(
        (&p, 0),
        &Values::default(),
        (TRACK, &row()),
        now,
        Default::default(),
    );
    assert!(popped(&mut queue, now).is_empty());
    // One report for the press, though two outputs read.
    assert_eq!(skipped.len(), 1);
    assert_eq!(
        skipped[0].text(),
        "Row '/fade {surface.gone} 2000' skipped /fade: no surface.gone on this track"
    );
    // Said again at the next press: a press is the user's own act.
    assert_eq!(
        queue
            .fire(
                (&p, 0),
                &Values::default(),
                (TRACK, &row()),
                now,
                Default::default()
            )
            .len(),
        1
    );
    // A named row says its name; a block says its line.
    let mut p = p;
    let list = p.tracks[0].devices[1].triggers_mut().unwrap();
    list.entries[0] = TriggerRow::parse(
        list.entries[0].key.clone(),
        "Fade",
        "/ok 1\n/fade {surface.gone} 2000",
    )
    .unwrap();
    let skipped = queue.fire(
        (&p, 0),
        &Values::default(),
        (TRACK, &row()),
        now,
        Default::default(),
    );
    assert_eq!(
        skipped[0].text(),
        "Row 'Fade' skipped line 2 /fade: no surface.gone on this track"
    );
    assert_eq!(
        popped(&mut queue, now).len(),
        2,
        "the other line still goes, to each output"
    );
}

/// A fired row whose expression has no value at the press (a division by 0) sends nothing and
/// says so, as one that reads nothing does.
#[test]
fn a_fire_whose_expression_has_no_value_sends_nothing_and_says_so() {
    let now = Instant::now();
    let p = project(false, "/fade {1 / step(0..0)} 2000", true);
    let mut queue = Queue::default();
    let skipped = queue.fire(
        (&p, 0),
        &Values::default(),
        (TRACK, &row()),
        now,
        Default::default(),
    );
    assert!(popped(&mut queue, now).is_empty());
    assert_eq!(
        skipped.len(),
        1,
        "one report for the press, though two outputs"
    );
    assert_eq!(
        skipped[0].text(),
        "Row '/fade {1 / step(0..0)} 2000' skipped /fade: 1 / step(0..0) has no value"
    );
    let p = project(false, "/fade {1 / step(1..1)} 2000", true);
    assert!(
        queue
            .fire(
                (&p, 0),
                &Values::default(),
                (TRACK, &row()),
                now,
                Default::default()
            )
            .is_empty()
    );
    assert_eq!(popped(&mut queue, now).len(), 2);
}
