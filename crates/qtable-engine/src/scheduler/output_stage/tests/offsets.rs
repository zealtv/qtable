//! An offset contributor drives a parameter through the stage's ordinary frames: the test ramp
//! the value seam ships in place of a modulator.
use super::*;
use crate::clock::{InternalClock, TempoClock};
use crate::model::FieldRef;
use crate::model::*;
use crate::scheduler::Planner;
use crate::scheduler::values::ramp::{Segment, ramps};

/// A clock that has been running since `at`.
fn playing(at: Instant) -> InternalClock {
    let mut clock = InternalClock::default();
    clock.play(at);
    clock
}

fn level() -> FieldRef {
    crate::model::ArgumentRef::probe_level(TrackId(1)).on(TrackId(1))
}

/// Level stored at 0.3, with an offset ramping from 0 to +1 over the first 100 ms: 0.3 rising
/// to 1.3, which the parameter flow holds at Level's top, 1.0.
fn ramped() -> (Project, Rig) {
    let mut p = at_50_hz(project(SendMode::Continuous, 0.0));
    set_level(&mut p, 0.3);
    let mut rig = Rig::new(&p);
    rig.stages.set_offsets(ramps([(
        level(),
        Segment {
            start: rig.anchor,
            span: Duration::from_millis(100),
            from: 0.0,
            to: 1.0,
        },
    )]));
    let planner = Planner::new(p.clone(), Duration::ZERO).unwrap();
    rig.stages
        .sync_automation(&planner, &playing(rig.anchor), rig.anchor);
    (p, rig)
}

#[test]
fn a_ramp_offset_drives_a_parameter_through_the_frames_up_to_its_range() {
    let (p, mut rig) = ramped();
    let (mut frames, mut sent) = (Vec::new(), Vec::new());
    while let Some(due) = rig.deadline(&p) {
        let at = due.duration_since(rig.anchor).as_millis() as u64;
        assert!(at <= 200, "frames {frames:?}, sent {sent:?}");
        frames.push(at);
        sent.extend(rig.values(&p, at).into_iter().map(|value| (at, value)));
    }
    // A frame on every tick while the offset moves, and one at its end. The first sends nothing,
    // since 0.3 is the stored value the set opened with; the end reaches the top already sent.
    assert_eq!(frames, [0, 20, 40, 60, 80, 100]);
    let expected = [(20, 0.5), (40, 0.7), (60, 0.9), (80, 1.0)];
    assert_eq!(sent.len(), expected.len(), "{sent:?}");
    for ((at, value), (expected_at, expected)) in sent.iter().zip(expected) {
        assert_eq!(*at, expected_at);
        assert!((value - expected).abs() < 1e-6, "{sent:?}");
    }
}

/// Drain every frame the stage owes up to `until` ms, with the value each sent.
fn drain(rig: &mut Rig, p: &Project, until: u64) -> Vec<(u64, f32)> {
    let mut sent = Vec::new();
    while let Some(due) = rig.deadline(p) {
        let at = due.duration_since(rig.anchor).as_millis() as u64;
        if at > until {
            break;
        }
        sent.extend(rig.values(p, at).into_iter().map(|value| (at, value)));
    }
    sent
}

#[test]
fn a_hand_edit_on_a_modulated_parameter_sends_the_new_value_plus_the_offset() {
    let mut p = at_50_hz(project(SendMode::Continuous, 0.0));
    set_level(&mut p, 0.3);
    let mut rig = Rig::new(&p);
    rig.stages
        .set_offsets(ramps([(level(), Segment::constant(0.25, rig.anchor))]));
    let planner = Planner::new(p.clone(), Duration::ZERO).unwrap();
    rig.stages
        .sync_automation(&planner, &playing(rig.anchor), rig.anchor);
    let first = drain(&mut rig, &p, 40);
    assert_eq!(first.len(), 1, "{first:?}");
    assert!((first[0].1 - 0.55).abs() < 1e-6, "{first:?}");
    // A hand sets 0.6 at 50 ms: the stage sends 0.85, never the bare 0.6.
    set_level(&mut p, 0.6);
    let edited = Arc::new(p.clone());
    rig.stages
        .update_parameters(&edited, &[level()], ms(rig.anchor, 50));
    let after = drain(&mut rig, &p, 200);
    assert_eq!(after.len(), 1, "{after:?}");
    assert!((after[0].1 - 0.85).abs() < 1e-6, "{after:?}");
    assert_eq!(rig.deadline(&p), None);
}

/// Level at 0.3 with a steady +0.25, on a track `delay_ms` late, playing and past its first frames.
fn steadily_moved(delay_ms: f64) -> (Project, Rig, InternalClock) {
    let mut p = at_50_hz(project(SendMode::Continuous, delay_ms));
    set_level(&mut p, 0.3);
    let mut rig = Rig::new(&p);
    let steady = Segment::constant(0.25, rig.anchor);
    rig.stages.set_offsets(ramps([(level(), steady)]));
    let clock = playing(rig.anchor);
    let planner = Planner::new(p.clone(), Duration::ZERO).unwrap();
    rig.stages.sync_automation(&planner, &clock, rig.anchor);
    (p, rig, clock)
}

/// The value each frame sent, its instant left out.
fn sent_by(rig: &mut Rig, p: &Project, until: u64) -> Vec<f32> {
    let sent = drain(rig, p, until).into_iter();
    sent.map(|(_, value)| value).collect()
}

/// Its strip is untouched, so nothing but the sync can say the hand's value again: once, at the frame
/// after the row goes in each output's own time, however soon other commands follow.
#[test]
fn a_control_whose_row_goes_returns_to_the_hand() {
    for (delay_ms, returns) in [(0.0, 60), (100.0, 160)] {
        for syncs in [&[50][..], &[50, 50], &[50, 55, 58], &[50, 90, 130, 170]] {
            let (p, mut rig, clock) = steadily_moved(delay_ms);
            let planner = Planner::new(p.clone(), Duration::ZERO).unwrap();
            let mut sent = drain(&mut rig, &p, 49);
            rig.stages.set_offsets([]);
            for &at in syncs {
                sent.extend(drain(&mut rig, &p, at - 1));
                let at = ms(rig.anchor, at);
                rig.stages.sync_automation(&planner, &clock, at);
            }
            sent.extend(drain(&mut rig, &p, 2_000));
            let case = format!("{delay_ms} ms, syncs at {syncs:?}: {sent:?}");
            assert_eq!(sent.len(), 2, "{case}");
            assert!((sent[0].1 - 0.55).abs() < 1e-6, "{case}");
            assert_eq!(sent[1], (returns, 0.3), "{case}");
        }
    }
}

/// The sampling ends: a sync well after the row went finds nothing to say and nothing to look at.
#[test]
fn what_was_let_go_is_forgotten() {
    let (p, mut rig, clock) = steadily_moved(0.0);
    let planner = Planner::new(p.clone(), Duration::ZERO).unwrap();
    drain(&mut rig, &p, 49);
    rig.stages.set_offsets([]);
    let looked_at = |rig: &mut Rig, at: u64| {
        let at = ms(rig.anchor, at);
        rig.stages.sync_automation(&planner, &clock, at);
        rig.stages.values().sample(&level().parameter, at, 0.0)
    };
    assert!(looked_at(&mut rig, 50).is_some());
    assert!(looked_at(&mut rig, 1_000).is_some());
    assert!(looked_at(&mut rig, 2_100).is_none());
}

/// The row stays and the argument becomes a switch, which takes none.
#[test]
fn a_control_that_stops_taking_modulation_returns_to_the_hand() {
    for delay_ms in [0.0, 100.0] {
        let mut p = at_50_hz(project(SendMode::Continuous, delay_ms));
        let track = &mut p.tracks[0];
        track.set_probe_on(false);
        let device = track.first_surface_mut_or_insert(&mut p.definitions, || DeviceId(77));
        let id = device.id();
        let mut field = FieldDef::new(FieldKey("value".into()), FieldType::Float, true);
        field.range = Some([0.0, 1.0]);
        field.default = OscArgument::Float(1.0);
        device.into_definition().parameters.push(ParameterDef {
            key: EntryKey("level".into()),
            name: String::new(),
            path: OscAddress::Absolute("/level".into()),
            send_mode: SendMode::Continuous,
            fields: vec![field],
            description: String::new(),
            source: None,
        });
        p.seed_values();
        let target = ArgumentRef {
            device: DeviceRef::Chain(id),
            parameter: ParameterKey("level".into()),
            field: FieldKey("value".into()),
        };
        let target = target.on(TrackId(1));
        assert_eq!(p.field(&target).unwrap().value, 1.0);
        let mut rig = Rig::new(&p);
        let steady = Segment::constant(-0.25, rig.anchor);
        rig.stages.set_offsets(ramps([(target, steady)]));
        let clock = playing(rig.anchor);
        let planner = Planner::new(p.clone(), Duration::ZERO).unwrap();
        rig.stages.sync_automation(&planner, &clock, rig.anchor);
        let mut sent = sent_by(&mut rig, &p, 49);
        let definition = p.definition_of_mut(id).unwrap();
        definition.parameters[0].fields[0].control = crate::model::Control::Toggle;
        let planner = Planner::new(p.clone(), Duration::ZERO).unwrap();
        rig.update(&p, 50);
        let at = ms(rig.anchor, 50);
        rig.stages.sync_automation(&planner, &clock, at);
        sent.extend(sent_by(&mut rig, &p, 400));
        assert_eq!(sent, [0.75, 1.0], "{delay_ms} ms");
    }
}

/// Every output holds the value of the stop's own instant, which its last frame fell short of.
#[test]
fn a_stop_sends_a_moved_control_once_more_and_then_nothing() {
    let (p, mut rig) = ramped();
    let sent = drain(&mut rig, &p, 49);
    assert!((sent.last().unwrap().1 - 0.7).abs() < 1e-6, "{sent:?}");
    let planner = Planner::new(p.clone(), Duration::ZERO).unwrap();
    let mut clock = playing(rig.anchor);
    // The second is the rewind.
    let mut after = Vec::new();
    for at in [50, 90] {
        after.extend(drain(&mut rig, &p, at - 1));
        let at = ms(rig.anchor, at);
        clock.stop(at);
        rig.stages.sync_automation(&planner, &clock, at);
    }
    after.extend(drain(&mut rig, &p, 2_000));
    assert_eq!(after.len(), 1, "{after:?}");
    assert_eq!(after[0].0, 60);
    assert!((after[0].1 - 0.8).abs() < 1e-6, "{after:?}");
}
