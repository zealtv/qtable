//! The AbletonOSC presets that ship (decided 2026-12-23): one Track number, and in Clip one Scene
//! number, picks where every entry goes, and nothing goes out until a control moves or an event
//! is pressed.
#[path = "support/shipped_preset.rs"]
mod shipped_preset;

use rosc::OscType::{self, Float, Int};
use shipped_preset::{load, plays};

#[test]
fn every_track_entry_goes_to_the_one_track_number() {
    let mut rig = load("AbletonOSC", "Track");
    rig.stays_quiet();
    for (track, level, on) in [(3, 0.25, 1), (12, 0.5, 0)] {
        rig.aim("track", f64::from(track));
        let switch = |key, address| (key, "on", f64::from(on), address, vec![Int(track), Int(on)]);
        plays(
            &mut rig,
            "",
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
    let mut rig = load("AbletonOSC", "Clip");
    rig.stays_quiet();
    for (track, scene) in [(3, 5), (12, 0)] {
        rig.aim("track", f64::from(track));
        rig.aim("scene", f64::from(scene));
        let at = |more: &[OscType]| [&[Int(track), Int(scene)], more].concat();
        plays(
            &mut rig,
            "",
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
    let mut rig = load("AbletonOSC", "Song");
    rig.stays_quiet();
    let press = |key, address| (key, address, vec![]);
    plays(
        &mut rig,
        "",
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
