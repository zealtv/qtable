//! A generator's Device On is a parameter like every other device's (decided 2026-12-11), so a
//! clip envelope, a mapping and the hand switch all set it, and its stream's gate reads it as
//! playback has it. Off freezes the points: run time stands still and nothing new is made. On
//! carries on from where they froze. An envelope's off acts at its beat and still sends what a
//! track delay holds (the delayed tail); a hand's off acts when it applies and discards that.
//!
//! The test-only Pulse gives exact streams: it ticks every 40 ms of run time, and each tick
//! carries one draw of its seeded source, so the k-th draw is tick k, due at run time k × 40 ms.
use qtable_engine::edit::{self, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::generator::Random;
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::{OscMessage, OscType};
use std::time::{Duration, Instant};

const OUT: TrackId = TrackId(100);
const BEAT: u64 = TICKS_PER_BEAT;
const MS: fn(u64) -> Duration = Duration::from_millis;
/// How far an arrival may stray from where run time puts it: a debug build's send and receive.
const SLACK: Duration = Duration::from_millis(15);

fn track(i: usize) -> TrackId {
    TrackId(1 + i as u64)
}

fn pulse(i: usize) -> DeviceId {
    DeviceId(10 + i as u64)
}

fn seed(i: usize) -> u64 {
    5 + i as u64
}

/// A set at 256 BPM in 4/4 (a beat is 234.375 ms, a bar 937.5 ms, which no tick of 40 ms lands
/// on) with one Output on `port` and a track per delay, each with its own path `/g<i>`, a Pulse
/// and, in slot 0 of two (a scene each), an empty unlooped clip of `beats`.
fn set(port: u16, delays_ms: &[f64], beats: u64) -> Project {
    let mut p = Project {
        tempo: Tempo::new(256.0).unwrap(),
        global_quantisation: GlobalQuantisation::None,
        scenes: (1..=2)
            .map(|id| Scene {
                id: SceneId(id),
                name: "Scene".into(),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        ..Project::default()
    };
    p.outputs
        .push(Track::new_output(OUT, "Out", "127.0.0.1", port));
    for (i, delay_ms) in delays_ms.iter().enumerate() {
        let mut t = Track::new(track(i), format!("T{i}"), 2);
        t.path = Path::new(format!("/g{i}")).unwrap();
        t.route = Route::single(OUT);
        t.delay_ms = *delay_ms;
        t.devices.push(Device {
            id: pulse(i),
            name: "Pulse".into(),
            active: true,
            expanded: false,
            kind: DeviceKind::Pulse(PulseDevice {
                level: 0.5,
                seed: seed(i),
            }),
        });
        let mut clip = Clip::new(
            ClipId(1 + i as u64),
            "Clip",
            BeatTime(beats * BEAT),
            LIVE_CLIP_PALETTE[0],
        )
        .unwrap();
        clip.looping = false;
        t.slots[0].clip = Some(clip);
        p.tracks.push(t);
    }
    p.validate().unwrap();
    p
}

/// Track `i`'s Pulse's Device On, as a lane names it.
fn device_on(i: usize) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(pulse(i)),
        parameter: ParameterKey(DEVICE_ON.into()),
        field: FieldKey(DEVICE_ON_FIELD.into()),
    }
}

/// A Device On lane on track `i`'s clip, its points at (beat, value); two at one beat make a
/// step.
fn lane(p: &mut Project, i: usize, points: &[(u64, f64)]) {
    let clip = p.tracks[i].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: device_on(i),
        region: None,
        points: points
            .iter()
            .map(|&(beat, value)| Breakpoint {
                time: BeatTime(beat * BEAT),
                value,
                curve: 0.0,
            })
            .collect(),
    }));
    p.validate().unwrap();
}

/// Device On off for bar 2 (beats 4 to 8), on either side.
fn off_for_bar_two(p: &mut Project, i: usize) {
    lane(
        p,
        i,
        &[(0, 1.0), (4, 1.0), (4, 0.0), (8, 0.0), (8, 1.0), (12, 1.0)],
    );
}

/// Set Device On of track `i`'s Pulse by hand (or by mapping: the same edit).
fn switch(i: usize, on: bool) -> Command {
    Command::Edit(ProjectEdit::SetParameter {
        target: ParameterRef {
            track: track(i),
            device: DeviceRef::Chain(pulse(i)),
            key: ParameterKey(DEVICE_ON.into()),
        },
        values: vec![(FieldKey(DEVICE_ON_FIELD.into()), f64::from(u8::from(on)))],
    })
}

/// Everything the receiver hears over the next `span`, with when.
fn heard(receiver: &TestReceiver, span: Duration) -> Vec<(Instant, OscMessage)> {
    let until = Instant::now() + span;
    let mut all = Vec::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        if let Ok(mut more) = receiver.wait_for_messages(1, left) {
            all.append(&mut more);
        }
    }
    all
}

/// Track `i`'s ticks as heard, each (arrival, its number), known by its draw.
fn ticks(heard: &[(Instant, OscMessage)], i: usize) -> Vec<(Instant, u64)> {
    let mut draws = Random::new(seed(i));
    let tick_of: std::collections::HashMap<u32, u64> = (0..2_000)
        .map(|k| ((draws.next_f64() as f32).to_bits(), k))
        .collect();
    let address = format!("/g{i}/pulse/level");
    heard
        .iter()
        .filter(|(_, m)| m.addr == address)
        .map(|(at, m)| match m.args[..] {
            [OscType::Float(_), OscType::Float(draw)] => (*at, tick_of[&draw.to_bits()]),
            ref other => panic!("Level and a draw, not {other:?}"),
        })
        .collect()
}

fn numbers(ticks: &[(Instant, u64)]) -> Vec<u64> {
    ticks.iter().map(|(_, k)| *k).collect()
}

/// Each silence over 100 ms: (the tick before it, how long it lasted).
fn silences(ticks: &[(Instant, u64)]) -> Vec<(u64, Duration)> {
    ticks
        .windows(2)
        .map(|w| (w[0].1, w[1].0 - w[0].0))
        .filter(|(_, span)| *span > MS(100))
        .collect()
}

fn arrival(ticks: &[(Instant, u64)], k: u64) -> Instant {
    ticks.iter().find(|(_, n)| *n == k).unwrap().0
}

#[test]
fn an_envelope_turns_a_generator_off_for_bar_two_and_bar_three_resumes_where_it_froze() {
    // Bar 2 starts at 937.5 ms: tick 23 (920 ms of run time) is the last before it and tick 24
    // (960 ms) the first after, 22.5 ms into bar 3, so the silence lasts the bar plus a tick:
    // 977.5 ms. Track 1 plays the same through a +150 ms track delay: the ticks stamped before
    // the off beat and still waiting out the delay go all the same.
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port(), &[0.0, 150.0], 12);
    off_for_bar_two(&mut p, 0);
    off_for_bar_two(&mut p, 1);
    let mut engine = Engine::new(p).unwrap();
    engine
        .execute(Command::LaunchScene { scene: SceneId(1) })
        .unwrap();
    let heard = heard(&receiver, MS(2_600));
    drop(engine);
    let (now, delayed) = (ticks(&heard, 0), ticks(&heard, 1));
    for (case, ticks) in [("+0 ms", &now), ("+150 ms", &delayed)] {
        let numbers = numbers(ticks);
        assert!(numbers.len() >= 30, "{case}: {} ticks", numbers.len());
        assert_eq!(
            numbers,
            (0..numbers.len() as u64).collect::<Vec<_>>(),
            "{case}: every tick once, in order: none lost to the off, none skipped for it"
        );
        let silences = silences(ticks);
        assert_eq!(silences.len(), 1, "{case}: one silence: {silences:?}");
        let (before, span) = silences[0];
        assert_eq!(before, 23, "{case}: the last tick before the off beat");
        assert!(
            span.abs_diff(Duration::from_micros(977_500)) < SLACK,
            "{case}: frozen for bar 2: {span:?}"
        );
    }
    let shift = arrival(&delayed, 23) - arrival(&now, 23);
    assert!(
        shift.abs_diff(MS(150)) < SLACK,
        "the delayed tail arrives after the off beat: {shift:?}"
    );
}

#[test]
fn a_hand_off_discards_what_a_track_delay_holds_and_on_resumes_where_it_froze() {
    // Switched off by hand at about 500 ms and on at about 1,000 ms. Through +150 ms, the three
    // or four ticks stamped and waiting out the delay are discarded (a click has no beat); with
    // no delay nothing waits, so at most the one tick stamped as the click applied is lost.
    let receiver = TestReceiver::bind().unwrap();
    let p = set(receiver.addr().port(), &[0.0, 150.0], 12);
    let mut engine = Engine::new(p).unwrap();
    let start = Instant::now();
    engine.execute(Command::Play).unwrap();
    std::thread::sleep(MS(500).saturating_sub(start.elapsed()));
    engine.execute(switch(0, false)).unwrap();
    engine.execute(switch(1, false)).unwrap();
    assert!(!engine.project().device(pulse(1)).unwrap().1.active);
    std::thread::sleep(MS(1_000).saturating_sub(start.elapsed()));
    engine.execute(switch(0, true)).unwrap();
    engine.execute(switch(1, true)).unwrap();
    let heard = heard(&receiver, MS(1_400));
    drop(engine);
    // The silence lasts the 500 ms off, and through the delay the discarded ticks' 150 ms too.
    for (i, lost, silent) in [(0, 0..=1, 400..600), (1, 3..=4, 600..750)] {
        let ticks = ticks(&heard, i);
        let numbers = numbers(&ticks);
        let silences = silences(&ticks);
        assert_eq!(silences.len(), 1, "track {i}: one silence: {silences:?}");
        let (before, span) = silences[0];
        assert!(
            silent.contains(&span.as_millis()),
            "track {i}: silent for {span:?}"
        );
        let at = numbers.iter().position(|k| *k == before).unwrap();
        let next = numbers[at + 1];
        assert!(
            lost.contains(&(next - before - 1)),
            "track {i}: ticks {before} then {next}"
        );
        assert_eq!(
            numbers[at + 1..],
            (next..next + (numbers.len() - at - 1) as u64).collect::<Vec<_>>(),
            "track {i}: carries on from where it froze"
        );
        assert_eq!(
            numbers[..=at],
            (0..=before).collect::<Vec<_>>(),
            "track {i}"
        );
    }
}

#[test]
fn the_switch_overrides_an_envelope_holding_a_generator_off() {
    // The lane holds the Pulse off for bar 2 (937.5 to 1,875 ms); a click at 1,300 ms turns it on
    // at once, overriding the envelope (Live's rule for any automated control).
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port(), &[0.0], 12);
    off_for_bar_two(&mut p, 0);
    let mut engine = Engine::new(p).unwrap();
    let start = Instant::now();
    engine
        .execute(Command::LaunchClip {
            track: track(0),
            slot: 0,
        })
        .unwrap();
    std::thread::sleep(MS(1_300).saturating_sub(start.elapsed()));
    engine.poll_events();
    assert!(!engine.device_on(pulse(0)), "the envelope holds it off");
    engine.execute(switch(0, true)).unwrap();
    let heard = heard(&receiver, MS(1_200));
    engine.poll_events();
    assert!(engine.device_on(pulse(0)));
    drop(engine);
    let ticks = ticks(&heard, 0);
    let numbers = numbers(&ticks);
    assert_eq!(numbers, (0..numbers.len() as u64).collect::<Vec<_>>());
    let silences = silences(&ticks);
    assert_eq!(silences.len(), 1, "{silences:?}");
    let (before, span) = silences[0];
    assert_eq!(before, 23);
    assert!(
        span > MS(250) && span < MS(500),
        "on at the click, not at bar 3: {span:?}"
    );
}

#[test]
fn a_generator_its_clip_left_off_stays_frozen_and_relaunching_turns_it_on() {
    // The lane turns the Pulse off at beat 4 (937.5 ms) and the clip ends at beat 6: the envelope
    // holds its last value, as every lane does, so the points stay frozen, not ended. Launching
    // the clip again, where its lane reads on, carries them on from where they froze.
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port(), &[0.0], 6);
    lane(&mut p, 0, &[(0, 1.0), (4, 1.0), (4, 0.0), (6, 0.0)]);
    let mut engine = Engine::new(p).unwrap();
    engine
        .execute(Command::LaunchClip {
            track: track(0),
            slot: 0,
        })
        .unwrap();
    let first = heard(&receiver, MS(2_500));
    engine.poll_events();
    assert!(!engine.device_on(pulse(0)), "left off");
    assert!(engine.project().device(pulse(0)).unwrap().1.active);
    let first = ticks(&first, 0);
    assert_eq!(numbers(&first), (0..=23).collect::<Vec<_>>());
    engine
        .execute(Command::LaunchClip {
            track: track(0),
            slot: 0,
        })
        .unwrap();
    let again = ticks(&heard(&receiver, MS(500)), 0);
    drop(engine);
    let again = numbers(&again);
    assert!(again.len() >= 10, "{again:?}");
    assert_eq!(again, (24..24 + again.len() as u64).collect::<Vec<_>>());
}

#[test]
fn a_generator_off_at_its_launch_beat_sends_nothing_until_its_lane_turns_it_on() {
    // Launched from a stopped transport with its lane off until beat 4 (937.5 ms): no Start, no
    // tick at all, until then; then the points start, tick 0 first.
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port(), &[0.0], 12);
    lane(&mut p, 0, &[(0, 0.0), (4, 0.0), (4, 1.0), (12, 1.0)]);
    let mut engine = Engine::new(p).unwrap();
    let start = Instant::now();
    engine
        .execute(Command::LaunchClip {
            track: track(0),
            slot: 0,
        })
        .unwrap();
    let heard = heard(&receiver, MS(1_500));
    drop(engine);
    assert!(
        heard
            .iter()
            .all(|(at, _)| *at + SLACK > start + Duration::from_micros(937_500)),
        "nothing before beat 4: {:?}",
        heard.first().map(|(at, m)| (*at - start, &m.addr))
    );
    let ticks = ticks(&heard, 0);
    assert_eq!(numbers(&ticks)[..5], [0, 1, 2, 3, 4]);
}

#[test]
fn a_follow_action_launching_a_clip_whose_lane_is_off_turns_the_generator_off_at_its_beat() {
    // Slot 0 holds a bar with no lane, whose follow action launches slot 1 at its end, 937.5 ms;
    // slot 1's lane holds the Pulse off for its first two beats, to 1,406.25 ms. The launch is
    // the music's, so it acts at its beat and keeps what a +150 ms track delay holds: tick 23 is
    // the last before it, and tick 24 (960 ms of run time) comes 22.5 ms after the lane turns it
    // on, 508.75 ms after tick 23.
    let receiver = TestReceiver::bind().unwrap();
    let mut p = set(receiver.addr().port(), &[0.0, 150.0], 4);
    p.follow_actions_enabled = true;
    for (i, track) in p.tracks.iter_mut().enumerate() {
        let mut second = Clip::new(
            ClipId(10 + i as u64),
            "Off, then on",
            BeatTime(8 * BEAT),
            LIVE_CLIP_PALETTE[0],
        )
        .unwrap();
        second.looping = false;
        track.slots[1].clip = Some(second);
        let first = track.slots[0].clip.as_mut().unwrap();
        first.follow_actions.actions.enabled = true;
        first.follow_actions.actions.action_a = FollowAction::Next;
        let clip = track.slots[1].clip.as_mut().unwrap();
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            target: device_on(i),
            region: None,
            points: [(0, 0.0), (2, 0.0), (2, 1.0), (8, 1.0)]
                .map(|(beat, value)| Breakpoint {
                    time: BeatTime(beat * BEAT),
                    value,
                    curve: 0.0,
                })
                .to_vec(),
        }));
    }
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    engine
        .execute(Command::LaunchScene { scene: SceneId(1) })
        .unwrap();
    let heard = heard(&receiver, MS(2_000));
    drop(engine);
    let (now, delayed) = (ticks(&heard, 0), ticks(&heard, 1));
    for (case, ticks) in [("+0 ms", &now), ("+150 ms", &delayed)] {
        let numbers = numbers(ticks);
        assert!(numbers.len() >= 35, "{case}: {} ticks", numbers.len());
        assert_eq!(
            numbers,
            (0..numbers.len() as u64).collect::<Vec<_>>(),
            "{case}: every tick once, in order"
        );
        let silences = silences(ticks);
        assert_eq!(silences.len(), 1, "{case}: one silence: {silences:?}");
        let (before, span) = silences[0];
        assert_eq!(before, 23, "{case}");
        assert!(
            span.abs_diff(Duration::from_micros(508_750)) < SLACK,
            "{case}: off from the launch beat: {span:?}"
        );
    }
    let shift = arrival(&delayed, 23) - arrival(&now, 23);
    assert!(
        shift.abs_diff(MS(150)) < SLACK,
        "the delayed tail: {shift:?}"
    );
}

#[test]
fn a_generators_device_on_lane_stays_on_its_own_track_and_goes_on_another() {
    // The switch belongs to the device, a generator's as a Surface's: pasted over itself the lane
    // stays; moved to a track without its device, it goes, counted.
    let mut p = set(9000, &[0.0, 0.0], 12);
    off_for_bar_two(&mut p, 0);
    let lanes = |p: &Project, i: usize| {
        p.tracks[i].slots[0].clip.as_ref().map_or(0, |clip| {
            clip.lanes.iter().filter_map(Lane::envelope).count()
        })
    };
    let clip = p.tracks[0].slots[0].clip.clone().unwrap();
    let carried = edit::Carried::from_clip(&p.definitions, &p.tracks[0], &clip);
    let report = edit::apply(
        &mut p,
        ProjectEdit::PasteClip {
            track: track(0),
            slot: 0,
            clip: Box::new(clip),
            carried,
        },
    )
    .unwrap();
    assert_eq!(report.removed_lanes, 0);
    assert_eq!(lanes(&p, 0), 1);
    p.tracks[1].slots[0].clip = None;
    let report = edit::apply(
        &mut p,
        ProjectEdit::MoveClip {
            from: (track(0), 0),
            to: (track(1), 0),
        },
    )
    .unwrap();
    assert_eq!(report.removed_lanes, 1);
    assert_eq!(lanes(&p, 1), 0);
}
