//! What a list calls the modulators in it.
use super::*;
use crate::app::App;
use crate::device_chain::lfo_face::tests::{another_track, surface_with};
use qtable_engine::edit::{ModulationEdit, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::NewDevice;

/// One called LFO whatever else its track holds, as every new one was before they were numbered, and as one can be
/// named by hand.
fn add_lfo(engine: &mut Engine, track: TrackId, moves: Option<&FieldRef>) -> DeviceId {
    let kind = NewDevice::Lfo;
    let at = None;
    let add = ProjectEdit::AddDevice { track, kind, at };
    engine.execute(Command::Edit(add)).unwrap();
    let device = engine.project().track(track).unwrap().devices.last();
    let device = device.unwrap().id;
    let name = "LFO".to_owned();
    let rename = ProjectEdit::RenameDevice { device, name };
    engine.execute(Command::Edit(rename)).unwrap();
    if let Some(target) = moves {
        let edit = ModulationEdit::AddRow(target.clone());
        let edit = ProjectEdit::EditModulation { device, edit };
        engine.execute(Command::Edit(edit)).unwrap();
    }
    device
}

#[test]
fn two_that_would_read_the_same_say_what_each_moves_first() {
    let (mut app, _, controls) = surface_with(2);
    let near = controls[0].parameter.track;
    let far = another_track(&mut app);
    let moved = control(app.project(), near, &controls[0]).short;
    let engine = &mut app.engine;
    let first = add_lfo(engine, near, Some(&controls[0]));
    let names = |engine: &Engine, listed: &[DeviceId], of: TrackId| {
        let listed: Vec<_> = listed.iter().map(|device| (*device, of)).collect();
        modulators(engine.project(), &listed)
    };
    // Alone it is its device's name, and from another track that track leads.
    assert_eq!(names(engine, &[first], near), ["LFO"]);
    assert_eq!(names(engine, &[first, first], near), ["LFO", "LFO"]);
    assert_eq!(names(engine, &[first], far), ["Track \u{b7} LFO"]);
    let idle = add_lfo(engine, near, None);
    let told = [format!("LFO ({moved})"), "LFO (nothing yet)".into()];
    assert_eq!(names(engine, &[first, idle], near), told);
    // So do two of one track, though one stands beside a control of another and has its track in front.
    let told = [
        format!("LFO ({moved})"),
        "Track \u{b7} LFO (nothing yet)".into(),
    ];
    let listed = [(first, near), (idle, far)];
    assert_eq!(modulators(engine.project(), &listed), told);
    // One on another track is told apart by that already.
    let elsewhere = add_lfo(engine, far, None);
    let told = ["LFO", "Other \u{b7} LFO"];
    assert_eq!(names(engine, &[first, elsewhere], near), told);
    // Each beside a control of its own track, they'd read the same whatever they move.
    let listed = [(idle, near), (elsewhere, far)];
    assert_eq!(
        modulators(engine.project(), &listed),
        [
            "Track \u{b7} LFO (nothing yet)",
            "Other \u{b7} LFO (nothing yet)"
        ]
    );
}

/// Where every modulation of the set shows, one modulator has one name, whichever track its controls are on.
#[test]
fn one_modulator_has_one_name_among_every_modulation() {
    let (mut app, _, controls) = surface_with(2);
    let near = controls[0].parameter.track;
    let far = another_track(&mut app);
    let moved = |app: &App, at: usize| control(app.project(), near, &controls[at]).short;
    let (dimmer, haze) = (moved(&app, 0), moved(&app, 1));
    let engine = &mut app.engine;
    let names = |engine: &Engine, listed: &[DeviceId]| -> Vec<String> {
        let names = in_set(engine.project());
        listed.iter().map(|device| names[device].clone()).collect()
    };
    let first = add_lfo(engine, near, Some(&controls[0]));
    assert_eq!(names(engine, &[first]), ["LFO"]);
    // Alone of its name on each of two tracks: the track tells.
    let elsewhere = add_lfo(engine, far, Some(&controls[1]));
    let told = ["Track \u{b7} LFO", "Other \u{b7} LFO"];
    assert_eq!(names(engine, &[first, elsewhere]), told);
    // Two on one track: what each moves tells, and the other track's still needs no more.
    let second = add_lfo(engine, near, Some(&controls[1]));
    let told = [
        format!("LFO ({dimmer})"),
        format!("LFO ({haze})"),
        "Other \u{b7} LFO".into(),
    ];
    assert_eq!(names(engine, &[first, second, elsewhere]), told);
    // Two on that track too, and what they move first reads as the others' does: both.
    let last = add_lfo(engine, far, Some(&controls[0]));
    let told = [
        format!("Track \u{b7} LFO ({dimmer})"),
        format!("Track \u{b7} LFO ({haze})"),
        format!("Other \u{b7} LFO ({haze})"),
        format!("Other \u{b7} LFO ({dimmer})"),
    ];
    assert_eq!(names(engine, &[first, second, elsewhere, last]), told);
}

/// Two new LFOs on one control: the first keeps its name, and each after it has a number, by track and then by
/// chain, which is its own in every list.
#[test]
fn what_still_reads_the_same_is_numbered() {
    let (mut app, _, controls) = surface_with(2);
    let near = controls[0].parameter.track;
    let far = another_track(&mut app);
    let first_moved = control(app.project(), near, &controls[0]).short;
    let engine = &mut app.engine;
    let elsewhere = add_lfo(engine, far, Some(&controls[0]));
    let twins: Vec<_> = (0..3)
        .map(|_| add_lfo(engine, near, Some(&controls[0])))
        .collect();
    let told = |number: &str| format!("LFO{number} ({first_moved})");
    let names = |engine: &Engine, listed: &[DeviceId], of: TrackId| {
        let listed: Vec<_> = listed.iter().map(|device| (*device, of)).collect();
        modulators(engine.project(), &listed)
    };
    // In whatever order they are listed, and one listed twice has one number.
    let [one, two, three] = twins[..] else {
        panic!()
    };
    assert_eq!(
        names(engine, &[three, one, two, three], near),
        [told(" 3"), told(""), told(" 2"), told(" 3")]
    );
    assert_eq!(names(engine, &[three, two], near), [told(" 3"), told(" 2")]);
    let track = |name: String| format!("Track \u{b7} {name}");
    assert_eq!(
        names(engine, &[one, two], far),
        [track(told("")), track(told(" 2"))]
    );
    let every = in_set(engine.project());
    let every = [one, two, three, elsewhere].map(|device| every[&device].clone());
    let theirs = ["", " 2", " 3"].map(told);
    assert_eq!(every[..3], theirs);
    assert_eq!(every[3], "Other \u{b7} LFO");
    // A number that is another's own name is passed over, and no device is renamed.
    let device = add_lfo(engine, near, Some(&controls[0]));
    let name = "LFO 2".to_owned();
    let rename = ProjectEdit::RenameDevice { device, name };
    engine.execute(Command::Edit(rename)).unwrap();
    assert_eq!(names(engine, &[one, two], near), [told(""), told(" 3")]);
    let chain = &engine.project().track(near).unwrap().devices;
    let called = chain.iter().filter(|device| device.name == "LFO");
    assert_eq!(called.count(), 3);
}
