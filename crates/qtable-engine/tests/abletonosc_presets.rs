//! The AbletonOSC presets that ship (decided 2026-12-23): one Track number, and in Clip one Scene
//! number, picks where every entry goes, and nothing goes out until a control moves or an event
//! is pressed. Each is loaded here with its Output pointed at a UDP socket of the test's own on
//! 127.0.0.1, never at the port Live listens on.
use std::time::Duration;

use qtable_engine::edit::{self, Preset, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::library;
use qtable_engine::model::*;
use qtable_test_support::TestReceiver;
use rosc::OscType::{self, Float, Int};

const QUIET: Duration = Duration::from_millis(200);
const SOON: Duration = Duration::from_secs(3);

struct Rig {
    engine: Engine,
    live: TestReceiver,
    track: TrackId,
    device: DeviceId,
}

/// The preset `name` loaded onto an empty track of an engine at rest.
fn load(name: &str) -> Rig {
    let live = TestReceiver::bind().unwrap();
    let port = live.addr().port();
    assert_ne!(port, 11000, "the port Live listens on");
    let place = format!("library/Presets/Control Surface/AbletonOSC/{name}.qpreset");
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut preset: Preset = library::read(folder.join(place)).unwrap();
    for output in &mut preset.outputs {
        output.output.destination.port = port;
    }
    let mut set = Project::default();
    edit::apply(&mut set, ProjectEdit::AddTrack { name: "T".into() }).unwrap();
    set.main.destination_mut().unwrap().port = port;
    let track = set.tracks[0].id;
    let mut engine = Engine::new(set).unwrap();
    let edit = ProjectEdit::LoadPreset {
        track,
        preset: Box::new(preset),
        at: None,
    };
    engine.execute(Command::Edit(edit)).unwrap();
    for output in &engine.project().outputs {
        let to = &output.output.as_ref().unwrap().destination;
        assert_eq!((to.host.as_str(), to.port), ("127.0.0.1", port));
    }
    let device = engine.project()[track].devices[0].id;
    Rig {
        engine,
        live,
        track,
        device,
    }
}

impl Rig {
    fn silent(&self, after: &str) {
        if let Ok(messages) = self.live.wait_for_messages(1, QUIET) {
            panic!("{after} sent {:?}", messages[0].1);
        }
    }

    fn set(&mut self, key: &str, field: &str, value: f64) {
        let edit = ProjectEdit::SetParameter {
            target: ParameterRef {
                track: self.track,
                device: DeviceRef::Chain(self.device),
                key: ParameterKey(key.into()),
            },
            values: vec![(FieldKey(field.into()), value)],
        };
        self.engine.execute(Command::Edit(edit)).unwrap();
    }

    /// Move the variable `name`, which sends nothing by itself.
    fn aim(&mut self, name: &str, value: f64) {
        let view = self.engine.project().surface_view(self.device).unwrap();
        let key = view.instance.variable_named(name).unwrap().field_key();
        self.set(TARGET_PATH, &key.0, value);
        self.silent(&format!("moving {name}"));
    }

    fn press(&mut self, key: &str) {
        let (track, device) = (self.track, self.device);
        let event = EventRef {
            device,
            key: EntryKey(key.into()),
        };
        let fire = Command::FireEvent { track, event };
        self.engine.execute(fire).unwrap();
    }

    /// The one message that `entry` sent.
    fn hears(&self, entry: &str, address: &str, arguments: &[OscType]) {
        let got = self.live.wait_for_messages(1, SOON);
        let got = got.unwrap_or_else(|error| panic!("{entry}: {error:?}"));
        assert_eq!(got.len(), 1, "{entry}");
        let message = &got[0].1;
        assert_eq!(message.addr, address, "{entry}");
        assert_eq!(message.args, arguments, "{entry}");
        self.silent(&format!("{entry}, after its message,"));
    }

    /// Every entry the preset holds, events first.
    fn entries(&self) -> Vec<String> {
        let view = self.engine.project().surface_view(self.device).unwrap();
        let events = view.events().iter().map(|e| e.key.0.clone());
        let parameters = view.parameters().iter().map(|p| p.key.0.clone());
        events.chain(parameters).collect()
    }

    /// Nothing from the load, from Play, or from Play again.
    fn stays_quiet(&mut self) {
        self.silent("the load");
        self.engine.execute(Command::Play).unwrap();
        self.silent("Play");
        self.engine.execute(Command::Stop).unwrap();
        self.engine.execute(Command::Play).unwrap();
        self.silent("a second Play");
    }
}

/// An event's key, address, and arguments.
type Press = (&'static str, &'static str, Vec<OscType>);
/// A parameter's key, the argument moved and where to, its address, and the arguments it sends.
type Move = (&'static str, &'static str, f64, &'static str, Vec<OscType>);

fn plays(rig: &mut Rig, presses: &[Press], moves: &[Move]) {
    let named: Vec<&str> = (presses.iter().map(|p| p.0))
        .chain(moves.iter().map(|m| m.0))
        .collect();
    assert_eq!(named, rig.entries(), "every entry, and no other");
    for (key, address, arguments) in presses {
        rig.press(key);
        rig.hears(key, address, arguments);
    }
    for (key, field, value, address, arguments) in moves {
        rig.set(key, field, *value);
        rig.hears(key, address, arguments);
    }
}

#[test]
fn every_track_entry_goes_to_the_one_track_number() {
    let mut rig = load("Track");
    rig.stays_quiet();
    for (track, level, on) in [(3, 0.25, 1), (12, 0.5, 0)] {
        rig.aim("track", f64::from(track));
        let switch = |key, address| (key, "on", f64::from(on), address, vec![Int(track), Int(on)]);
        plays(
            &mut rig,
            &[
                ("stop-clips", "/live/track/stop_all_clips", vec![Int(track)]),
                ("select", "/live/view/set/selected_track", vec![Int(track)]),
            ],
            &[
                (
                    "volume",
                    "volume",
                    level,
                    "/live/track/set/volume",
                    vec![Int(track), Float(level as f32)],
                ),
                (
                    "pan",
                    "pan",
                    -level,
                    "/live/track/set/panning",
                    vec![Int(track), Float(-level as f32)],
                ),
                (
                    "send",
                    "amount",
                    level,
                    "/live/track/set/send",
                    vec![Int(track), Int(0), Float(level as f32)],
                ),
                switch("mute", "/live/track/set/mute"),
                switch("solo", "/live/track/set/solo"),
                switch("arm", "/live/track/set/arm"),
            ],
        );
    }
    // Send keeps a Send number of its own.
    rig.set("send", "send", 1.0);
    let sent = [Int(12), Int(1), Float(0.5)];
    rig.hears("the Send number", "/live/track/set/send", &sent);
}

#[test]
fn every_clip_entry_goes_to_the_one_track_and_scene() {
    let mut rig = load("Clip");
    rig.stays_quiet();
    for (track, scene) in [(3, 5), (12, 0)] {
        rig.aim("track", f64::from(track));
        rig.aim("scene", f64::from(scene));
        let at = |more: &[OscType]| [&[Int(track), Int(scene)], more].concat();
        plays(
            &mut rig,
            &[
                ("launch-slot", "/live/clip_slot/fire", at(&[])),
                ("launch", "/live/clip/fire", at(&[])),
                ("stop", "/live/clip/stop", at(&[])),
                ("stop-track", "/live/track/stop_all_clips", vec![Int(track)]),
                ("select", "/live/view/set/selected_clip", at(&[])),
                ("mute", "/live/clip/set/muted", at(&[Int(1)])),
                ("transpose", "/live/clip/set/pitch_coarse", at(&[Int(0)])),
            ],
            &[],
        );
    }
}

#[test]
fn every_song_entry_sends_only_when_it_is_pressed_or_moved() {
    let mut rig = load("Song");
    rig.stays_quiet();
    let press = |key, address| (key, address, vec![]);
    plays(
        &mut rig,
        &[
            press("play", "/live/song/start_playing"),
            press("continue", "/live/song/continue_playing"),
            press("stop", "/live/song/stop_playing"),
            press("stop-all-clips", "/live/song/stop_all_clips"),
            ("launch-scene", "/live/scene/fire", vec![Int(0)]),
            press("launch-selected", "/live/scene/fire_selected"),
            press("tap-tempo", "/live/song/tap_tempo"),
            press("previous-cue", "/live/song/jump_to_prev_cue"),
            press("next-cue", "/live/song/jump_to_next_cue"),
            press("capture-midi", "/live/song/capture_midi"),
            press("session-record", "/live/song/trigger_session_record"),
        ],
        &[
            (
                "tempo",
                "bpm",
                133.5,
                "/live/song/set/tempo",
                vec![Float(133.5)],
            ),
            (
                "metronome",
                "on",
                1.0,
                "/live/song/set/metronome",
                vec![Int(1)],
            ),
            ("loop", "on", 1.0, "/live/song/set/loop", vec![Int(1)]),
            (
                "quantisation",
                "value",
                7.0,
                "/live/song/set/clip_trigger_quantization",
                vec![Int(7)],
            ),
        ],
    );
}
