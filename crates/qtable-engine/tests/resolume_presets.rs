//! The Resolume presets that ship (decided 2026-12-30): a column, a layer or a layer and a clip, counted
//! from 1, picks where the entries go; a press sends the number 1 alone; a value in the control's own unit
//! goes after the letter `a`; and nothing goes out until a control moves or an event is pressed.
#[path = "support/shipped_preset.rs"]
mod shipped_preset;

use rosc::OscType::{self, Float, Int};
use shipped_preset::{load, plays};

/// `"a"`, then the value: how Resolume takes a number in the control's own unit.
fn own(value: f32) -> Vec<OscType> {
    vec![OscType::String("a".into()), Float(value)]
}

#[test]
fn every_composition_entry_sends_what_resolume_takes() {
    let mut rig = load("Resolume", "Composition");
    rig.stays_quiet();
    let press = |key, address| (key, address, vec![Int(1)]);
    plays(
        &mut rig,
        "",
        &[
            press("launch-column", "/composition/columns/1/connect"),
            press("next-column", "/composition/connectnextcolumn"),
            press("previous-column", "/composition/connectprevcolumn"),
            press("disconnect-all", "/composition/disconnectall"),
            press("tap-tempo", "/composition/tempocontroller/tempotap"),
            press("resync", "/composition/tempocontroller/resync"),
        ],
        &[
            (
                "tempo",
                "bpm",
                133.5,
                "/composition/tempocontroller/tempo",
                own(133.5),
            ),
            (
                "master",
                "level",
                0.25,
                "/composition/master",
                vec![Float(0.25)],
            ),
            (
                "opacity",
                "opacity",
                0.25,
                "/composition/video/opacity",
                vec![Float(0.25)],
            ),
            (
                "volume",
                "db",
                -12.0,
                "/composition/audio/volume",
                own(-12.0),
            ),
            ("speed", "speed", 2.0, "/composition/speed", own(2.0)),
            (
                "crossfader",
                "phase",
                0.75,
                "/composition/crossfader/phase",
                vec![Float(0.75)],
            ),
        ],
    );
    rig.aim("column", 12.0);
    rig.press("launch-column");
    rig.hears(
        "launch-column",
        "/composition/columns/12/connect",
        &[Int(1)],
    );
}

#[test]
fn every_layer_entry_goes_to_the_one_layer() {
    let mut rig = load("Resolume", "Layer");
    rig.stays_quiet();
    // Each entry's address follows the variable, so it is made for each layer.
    for (layer, level, on) in [(3, 0.25, 1), (12, 0.5, 0)] {
        rig.aim("layer", f64::from(layer));
        let one = vec![Int(1)];
        let share = vec![Float(level as f32)];
        plays(
            &mut rig,
            &format!("/composition/layers/{layer}"),
            &[
                ("next-clip", "/connectnextclip", one.clone()),
                ("previous-clip", "/connectprevclip", one.clone()),
                ("clear", "/clear", one.clone()),
                ("select", "/select", one),
            ],
            &[
                ("master", "level", level, "/master", share.clone()),
                ("opacity", "opacity", level, "/video/opacity", share.clone()),
                ("volume", "db", -level, "/audio/volume", own(-level as f32)),
                ("speed", "speed", level, "/speed", own(level as f32)),
                (
                    "transition",
                    "duration",
                    level,
                    "/transition/duration",
                    share,
                ),
                ("bypass", "on", f64::from(on), "/bypassed", vec![Int(on)]),
                ("solo", "on", f64::from(on), "/solo", vec![Int(on)]),
            ],
        );
    }
}

#[test]
fn every_clip_entry_goes_to_the_one_layer_and_clip() {
    let mut rig = load("Resolume", "Clip");
    rig.stays_quiet();
    for (layer, clip, by) in [(3, 5, 0.25), (12, 1, 0.5)] {
        rig.aim("layer", f64::from(layer));
        rig.aim("clip", f64::from(clip));
        let share = vec![Float(by as f32)];
        let placed = own(100.0 * by as f32);
        let transform = "/video/effects/transform";
        plays(
            &mut rig,
            &format!("/composition/layers/{layer}/clips/{clip}"),
            &[
                ("launch", "/connect", vec![Int(1)]),
                ("select", "/select", vec![Int(1)]),
            ],
            &[
                ("opacity", "opacity", by, "/video/opacity", share.clone()),
                ("position", "position", by, "/transport/position", share),
                (
                    "speed",
                    "speed",
                    by,
                    "/transport/position/behaviour/speed",
                    own(by as f32),
                ),
                (
                    "position-x",
                    "pixels",
                    100.0 * by,
                    &format!("{transform}/positionx"),
                    placed.clone(),
                ),
                (
                    "position-y",
                    "pixels",
                    100.0 * by,
                    &format!("{transform}/positiony"),
                    placed.clone(),
                ),
                (
                    "scale",
                    "percent",
                    100.0 * by,
                    &format!("{transform}/scale"),
                    placed.clone(),
                ),
                (
                    "rotation",
                    "degrees",
                    100.0 * by,
                    &format!("{transform}/rotationz"),
                    placed,
                ),
            ],
        );
    }
}
