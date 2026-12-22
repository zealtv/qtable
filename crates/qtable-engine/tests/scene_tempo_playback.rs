//! Playback across a scene's tempo change, through the real-time scheduler: a delayed track
//! sends every hit from before the change at its own time, and a clip's envelope follows the
//! new tempo when a follow action launched the scene, as its hits do.
use qtable_engine::edit::{self, DefinitionEdit, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::OscType;
use std::time::{Duration, Instant};

const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(2);
const BEAT: u64 = TICKS_PER_BEAT;

/// Scene A at 480 BPM (a beat is 125 ms) and scene B at 240 (250 ms). A's follow action jumps
/// to B after one 4/4 bar, half a second in. Slot 0 on the one track holds an unlooped clip
/// of twelve beats with a hit in the middle of every beat, each carrying its beat's index; B's
/// slot is empty with no stop button, so the clip plays on across the change. The Surface has
/// a Float parameter `/level`, which `level` names.
fn set(port: u16) -> (Project, ArgumentRef) {
    let mut a = Scene::new(SceneId(1), "A");
    a.tempo = Some(Tempo::new(480.0).unwrap());
    a.follow_actions.actions.enabled = true;
    a.follow_actions.actions.action_a = FollowAction::Jump(SceneId(2));
    a.follow_actions.time = BeatTime(4 * BEAT);
    let mut b = Scene::new(SceneId(2), "B");
    b.tempo = Some(Tempo::new(240.0).unwrap());
    let mut p = Project {
        global_quantisation: GlobalQuantisation::None,
        scenes: vec![a, b],
        ..Project::default()
    };
    p.outputs
        .push(Track::new_output(OUT, "Out", "127.0.0.1", port));
    let mut track = Track::new(TRACK, "Track", 2);
    track.route = Route::single(OUT);
    track.slots[1].has_stop_button = false;
    p.tracks.push(track);
    let mut clip = Clip::new(ClipId(1), "Clip", BeatTime(12 * BEAT), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    let hits: Vec<Event> = (0..12)
        .map(|beat| {
            p.hit(
                TRACK,
                BeatTime(beat * BEAT + BEAT / 2),
                OscAddress::Relative("/hit".into()),
                vec![OscArgument::Int(beat as i32)],
            )
            .unwrap()
        })
        .collect();
    let device = hits[0].definition.event().unwrap().device;
    clip.events = hits;
    p[TRACK].slots[0].clip = Some(clip);
    p.validate().unwrap();
    let definition = p.surface_view(device).unwrap().instance.definition;
    edit::apply(
        &mut p,
        ProjectEdit::EditDefinition {
            definition,
            edit: DefinitionEdit::AddParameter {
                path: OscAddress::Relative("/level".into()),
                name: "level".into(),
            },
        },
    )
    .unwrap();
    let view = p.surface_view(device).unwrap();
    let parameter = view
        .parameters()
        .iter()
        .find(|parameter| parameter.key.0 != DEVICE_ON)
        .unwrap();
    let level = ArgumentRef {
        device: DeviceRef::Chain(device),
        parameter: ParameterKey(parameter.key.0.clone()),
        field: parameter.fields[0].key.clone(),
    };
    (p, level)
}

/// The instant hit `beat` is due after the launch: four beats at 125 ms, then 250 ms each.
fn due(beat: u64) -> Duration {
    let half = Duration::from_micros(62_500);
    if beat < 4 {
        Duration::from_millis(125) * beat as u32 + half
    } else {
        Duration::from_millis(500) + Duration::from_millis(250) * (beat - 4) as u32 + half * 2
    }
}

fn launch_a(engine: &mut Engine) {
    engine
        .execute(Command::LaunchScene { scene: SceneId(1) })
        .unwrap();
}

/// What the receiver heard, with arrival times, over the next `span`.
fn heard(receiver: &TestReceiver, span: Duration) -> Vec<(Instant, rosc::OscMessage)> {
    let until = Instant::now() + span;
    let mut all = Vec::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        if let Ok(more) = receiver.wait_for_messages(1, left) {
            all.extend(more);
        }
    }
    all
}

fn hits(messages: &[(Instant, rosc::OscMessage)]) -> Vec<(Instant, i32)> {
    messages
        .iter()
        .filter(|(_, m)| m.addr.ends_with("/hit"))
        .map(|(at, m)| match m.args[..] {
            [OscType::Int(beat)] => (*at, beat),
            ref other => panic!("a hit sent {other:?}"),
        })
        .collect()
}

#[test]
fn a_delayed_track_sends_every_hit_at_its_time_across_a_scene_tempo_change() {
    // B is launched by hand a quarter second in, at 1 Bar, so its change waits for beat 4 as
    // the bar's hits play. Hit 3 is due 62.5 ms before the change. With a 150 ms delay it
    // goes out 87.5 ms after it, when the clock runs from the change on; it must still go, on
    // time, and the hits after the change must not bunch up behind it.
    for delay_ms in [150.0, 0.0, -100.0] {
        let receiver = TestReceiver::bind().unwrap();
        let (mut p, _) = set(receiver.addr().port());
        p[TRACK].delay_ms = delay_ms;
        p.scenes[0].follow_actions.actions.enabled = false;
        p.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Bars(1));
        let mut engine = Engine::new(p).unwrap();
        let launched = Instant::now();
        launch_a(&mut engine);
        std::thread::sleep(Duration::from_millis(250).saturating_sub(launched.elapsed()));
        engine
            .execute(Command::LaunchScene { scene: SceneId(2) })
            .unwrap();
        let heard = hits(&heard(&receiver, Duration::from_millis(2_650)));
        assert_eq!(
            heard.iter().map(|(_, beat)| *beat).collect::<Vec<_>>(),
            (0..12).collect::<Vec<_>>(),
            "delay {delay_ms}: every hit, in order"
        );
        // Times from hit 1's arrival, so the launch's own latency drops out. Hit 0 can't
        // serve: at -100 ms its send falls before the launch, so it goes at once.
        let first = heard[1].0;
        for (at, beat) in &heard[2..] {
            let expected = due(*beat as u64) - due(1);
            let got = at.duration_since(first);
            assert!(
                got.max(expected) - got.min(expected) <= Duration::from_millis(20),
                "delay {delay_ms}: hit {beat} came {got:?} after hit 1, not {expected:?}"
            );
        }
    }
}

#[test]
fn an_envelope_follows_a_follow_launched_scenes_tempo() {
    // The level steps from 0.2 to 0.9 on beat 8, which falls at 1,500 ms once B's tempo takes
    // over at beat 4. Sampled at A's tempo it would step at 1,000 ms, between hits 5 and 6.
    let receiver = TestReceiver::bind().unwrap();
    let (mut p, level) = set(receiver.addr().port());
    let clip = p[TRACK].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: level,
        region: None,
        points: [(0, 0.2), (8 * BEAT, 0.2), (8 * BEAT, 0.9)]
            .into_iter()
            .map(|(time, value)| Breakpoint {
                time: BeatTime(time),
                value,
                curve: 0.0,
            })
            .collect(),
    }));
    p.validate().unwrap();
    let mut engine = Engine::new(p).unwrap();
    launch_a(&mut engine);
    let messages = heard(&receiver, Duration::from_millis(2_900));
    let step = messages
        .iter()
        .position(|(_, m)| m.addr.ends_with("/level") && m.args == [OscType::Float(0.9)])
        .expect("the level steps to 0.9");
    assert_eq!(
        hits(&messages[..step])
            .iter()
            .map(|(_, beat)| *beat)
            .collect::<Vec<_>>(),
        (0..8).collect::<Vec<_>>(),
        "the step goes on beat 8 at B's tempo, between hits 7 and 8"
    );
}
