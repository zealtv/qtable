//! An offset contributor drives a parameter through the stage's ordinary frames: the test ramp
//! the value seam ships in place of a modulator.
use super::*;
use crate::clock::InternalClock;
use crate::model::FieldRef;
use crate::scheduler::Planner;
use crate::scheduler::values::ramp::{Ramp, Segment};

fn level() -> FieldRef {
    crate::model::ArgumentRef::probe_level(TrackId(1)).on(TrackId(1))
}

/// Level stored at 0.3, with an offset ramping from 0 to +1 over the first 100 ms: 0.3 rising
/// to 1.3, which the parameter flow holds at Level's top, 1.0.
fn ramped() -> (Project, Rig) {
    let mut p = at_50_hz(project(SendMode::Continuous, 0.0));
    set_level(&mut p, 0.3);
    let mut rig = Rig::new(&p);
    rig.stages.set_offsets(Arc::new(Ramp::new([(
        level(),
        Segment {
            start: rig.anchor,
            span: Duration::from_millis(100),
            from: 0.0,
            to: 1.0,
        },
    )])));
    let planner = Planner::new(p.clone(), Duration::ZERO).unwrap();
    rig.stages
        .sync_automation(&planner, &InternalClock::default(), rig.anchor);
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
    rig.stages.set_offsets(Arc::new(Ramp::new([(
        level(),
        Segment::constant(0.25, rig.anchor),
    )])));
    let planner = Planner::new(p.clone(), Duration::ZERO).unwrap();
    rig.stages
        .sync_automation(&planner, &InternalClock::default(), rig.anchor);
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
