//! The time reads where the scheduler gives them (decided 2026-12-21): a fired Triggers row reads
//! the transport at the press and the clip playing on its track then, and sends nothing, saying
//! so, where it reads a clip and none plays; `set.tempo` at a clip's hit is the tempo in force at
//! its beat, a scene's change still to come included.
use super::oneshots::Queue;
use super::references::SkippedSend;
use super::*;
use crate::model::*;
use rosc::{OscPacket, OscType};

const TRACK: TrackId = TrackId(1);
const LIST: DeviceId = DeviceId(50);

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// The shared two-scene project, one-beat looping clips on track 1, with a Triggers row `row` on
/// the track and every clip hit sending `lane`.
fn project(row: &str, lane: &str) -> (Project, EventRef) {
    let mut project = tests::project(0.0, true);
    let mut list = TriggersDevice::default();
    let key = list.fresh_key();
    list.entries
        .push(TriggerRow::parse(key.clone(), "", row).unwrap_or_else(|e| panic!("{row}: {e}")));
    project.tracks[0]
        .devices
        .push(Device::new(LIST, DeviceKind::Triggers(list)));
    let lane_key = MessageKey("m".into());
    for clip in project.tracks[0]
        .slots
        .iter_mut()
        .filter_map(|slot| slot.clip.as_mut())
    {
        clip.lanes.push(Lane::Message(
            MessageLane::parse(lane_key.clone(), lane).unwrap_or_else(|e| panic!("{lane}: {e}")),
        ));
        for event in &mut clip.events {
            event.definition = HitRef::Message(lane_key.clone());
        }
    }
    (project, EventRef { device: LIST, key })
}

/// What a press sent: each message's address and arguments.
type Sent = Vec<(String, Vec<OscType>)>;

/// A press of `row` at `at`: what it skipped, and the arguments of what it sent, with the address.
fn press(
    planner: &Planner,
    clock: &InternalClock,
    row: &EventRef,
    at: Instant,
) -> (Vec<Arc<SkippedSend>>, Sent) {
    let mut queue = Queue::default();
    let time = planner.fired_time(clock, TRACK, at);
    let skipped = queue.fire(
        (&planner.project, 0),
        &Default::default(),
        (TRACK, row),
        at,
        time,
    );
    let mut sent = Vec::new();
    while let Some(shot) = queue.pop_due(at + ms(1000), None) {
        let OscPacket::Message(message) = shot.packet else {
            panic!("one message")
        };
        sent.push((message.addr, message.args));
    }
    (skipped, sent)
}

#[test]
fn a_fired_row_reads_the_transport_and_the_clip_playing_on_its_track() {
    let (project, row) = project(
        "/now {clip.phase} {clip.beat} {set.beat} {set.tempo}",
        "/hit",
    );
    let start = Instant::now();
    let mut clock = InternalClock::default();
    let mut planner = Planner::new(project, ms(600)).unwrap();
    planner.launch(TRACK, 0, &mut clock, start).unwrap();
    assert!(clock.is_playing());
    // Two and a half beats in at 120: half way through the one-beat loop's third pass.
    let (skipped, sent) = press(&planner, &clock, &row, start + ms(1250));
    assert!(skipped.is_empty(), "{skipped:?}");
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        sent[0].1,
        [
            OscType::Float(0.5),
            OscType::Float(2.5),
            OscType::Float(2.5),
            OscType::Float(120.0)
        ]
    );
}

#[test]
fn a_fired_row_that_reads_a_clip_with_none_playing_sends_nothing_and_says_so() {
    let start = Instant::now();
    let clock = InternalClock::default();
    for (text, read) in [
        ("/now {set.tempo} {sin(clip.phase)}", "sin(clip.phase)"),
        // An address that reads the clip skips its line too.
        ("/box/{round(clip.beat) % 4}/on", "round(clip.beat) % 4"),
    ] {
        let (project, row) = project(text, "/hit");
        let planner = Planner::new(project, ms(600)).unwrap();
        let (skipped, sent) = press(&planner, &clock, &row, start);
        assert!(sent.is_empty(), "{text}: {sent:?}");
        assert_eq!(skipped.len(), 1, "{text}");
        assert_eq!(
            skipped[0].why,
            ReferenceError::NoClip {
                reference: read.into()
            },
            "{text}"
        );
        assert!(
            skipped[0].text().ends_with(&format!(
                ": {read} reads the clip, and no clip plays on this track"
            )),
            "{}",
            skipped[0].text()
        );
    }
    // The set's reads always have a value, with the transport stopped too.
    let (project, row) = project("/tempo {set.tempo} {set.beat}", "/hit");
    let planner = Planner::new(project, ms(600)).unwrap();
    let (skipped, sent) = press(&planner, &clock, &row, start);
    assert!(skipped.is_empty(), "{skipped:?}");
    assert_eq!(sent[0].1, [OscType::Float(120.0), OscType::Float(0.0)]);
}

#[test]
fn set_tempo_carries_a_scene_s_change_from_its_beat() {
    // Scene 1 at 120, scene 2 at 90. Launched half a second in, scene 2 waits for the bar at beat
    // 4; planned before it, the hits from that beat on already carry 90.
    let (mut project, _) = project("/unused", "/t {set.tempo} {set.beat}");
    project.scenes[0].tempo = Some(Tempo::new(120.0).unwrap());
    project.scenes[1].tempo = Some(Tempo::new(90.0).unwrap());
    let start = Instant::now();
    let mut planner = Planner::new(project, ms(600)).unwrap();
    let mut clock = InternalClock::default();
    planner.launch_scene(SceneId(1), &mut clock, start).unwrap();
    assert!(clock.settle(start));
    planner
        .launch_scene(SceneId(2), &mut clock, start + ms(500))
        .unwrap();
    let sent: Vec<(f32, f32)> = planner
        .plan(&clock, start + ms(1900))
        .iter()
        .filter_map(|event| match &event.action {
            PlannedAction::Send {
                packet: Some(OscPacket::Message(message)),
                ..
            } => match message.args[..] {
                [OscType::Float(tempo), OscType::Float(beat)] => Some((beat, tempo)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert!(sent.iter().any(|(beat, _)| *beat < 4.0), "{sent:?}");
    assert!(sent.iter().any(|(beat, _)| *beat >= 4.0), "{sent:?}");
    for (beat, tempo) in sent {
        assert_eq!(tempo, if beat < 4.0 { 120.0 } else { 90.0 }, "beat {beat}");
    }
}

#[test]
fn ms_and_beats_carry_a_scene_s_tempo_change_from_its_beat() {
    // As above: from the bar at beat 4, scene 2's 90 turns a beat into 666.67 ms, not 500.
    let (mut project, _) = project("/unused", "/t {set.beat} {ms(1)} {beats(1000)}");
    project.scenes[0].tempo = Some(Tempo::new(120.0).unwrap());
    project.scenes[1].tempo = Some(Tempo::new(90.0).unwrap());
    let start = Instant::now();
    let mut planner = Planner::new(project, ms(600)).unwrap();
    let mut clock = InternalClock::default();
    planner.launch_scene(SceneId(1), &mut clock, start).unwrap();
    assert!(clock.settle(start));
    planner
        .launch_scene(SceneId(2), &mut clock, start + ms(500))
        .unwrap();
    let sent: Vec<[f32; 3]> = planner
        .plan(&clock, start + ms(1900))
        .iter()
        .filter_map(|event| match &event.action {
            PlannedAction::Send {
                packet: Some(OscPacket::Message(message)),
                ..
            } => match message.args[..] {
                [
                    OscType::Float(beat),
                    OscType::Float(ms),
                    OscType::Float(beats),
                ] => Some([beat, ms, beats]),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert!(sent.iter().any(|[beat, ..]| *beat < 4.0), "{sent:?}");
    assert!(sent.iter().any(|[beat, ..]| *beat >= 4.0), "{sent:?}");
    for [beat, ms, beats] in sent {
        let expected = if beat < 4.0 {
            [500.0, 2.0]
        } else {
            [(60_000.0 / 90.0) as f32, 1.5]
        };
        assert_eq!([ms, beats], expected, "beat {beat}");
    }
}

#[test]
fn a_fired_row_turns_beats_into_ms_at_the_tempo_at_the_press() {
    let (project, row) = project("/delay {ms(0.75)} {sec(4)} {beats(250)}", "/hit");
    let start = Instant::now();
    let mut clock = InternalClock::default();
    let mut planner = Planner::new(project, ms(600)).unwrap();
    // With the transport stopped, at the clock's tempo.
    let (skipped, sent) = press(&planner, &clock, &row, start);
    assert!(skipped.is_empty(), "{skipped:?}");
    assert_eq!(
        sent[0].1,
        [
            OscType::Float(375.0),
            OscType::Float(2.0),
            OscType::Float(0.5)
        ]
    );
    // Playing, after a change by hand to 128.
    planner.launch(TRACK, 0, &mut clock, start).unwrap();
    assert!(planner.set_tempo(&mut clock, Tempo::new(128.0).unwrap(), start + ms(100)));
    let (skipped, sent) = press(&planner, &clock, &row, start + ms(700));
    assert!(skipped.is_empty(), "{skipped:?}");
    assert_eq!(
        sent[0].1,
        [
            OscType::Float(351.5625),
            OscType::Float(1.875),
            OscType::Float((250.0 * 128.0 / 60_000.0) as f32)
        ]
    );
}
