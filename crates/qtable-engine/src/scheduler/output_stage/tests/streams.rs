//! A generator's stream against an output's Budget (decided 2026-12-03): its ticks'
//! values take tokens all or none and yield to the output's waiting parameter changes, so a stream
//! above the Budget never starves them.
use super::*;
use crate::generator::StreamId;

const STREAM: StreamId = StreamId {
    track: TrackId(1),
    device: crate::model::DeviceId(1),
};

/// A Budget below the stream's rate skips the stream's values; every parameter change
/// still goes on the frame after it was made or the one after that.
#[test]
fn a_budget_below_a_streams_rate_skips_its_values_and_parameter_changes_still_go() {
    // 100 a second at 50 Hz: a bucket of four, two tokens a frame.
    let mut p = with_stage(many(1, SendMode::Continuous), |stage| {
        stage.budget_on = true;
        stage.budget = 100;
    });
    let mut rig = Rig::new(&p);
    rig.update(&p, 0);
    // A stream at 62.5 Hz, four values a tick: 250 a second against a Budget of 100.
    let (mut taken, mut skipped) = (0, 0);
    let mut sends = Vec::new();
    for at in 1..=1000u64 {
        if at % 16 == 0 {
            let mut budget = rig.stages.stream_budget(TrackId(100), STREAM).unwrap();
            if budget.take(4, ms(rig.anchor, at)) {
                taken += 1;
            } else {
                skipped += 1;
            }
        }
        if at % 20 == 0 {
            if !rig.values(&p, at).is_empty() {
                sends.push(at);
            }
            // A new value every frame.
            levels(&mut p, at as f64 / 2000.0);
            rig.update(&p, at + 1);
        }
    }
    assert!(taken > 0, "some stream ticks fit");
    assert!(
        skipped > taken,
        "most were skipped ({taken} taken, {skipped} skipped)"
    );
    // 50 changes, one a frame: each goes within two frames of being made.
    assert!(
        sends.len() >= 24,
        "{} of 50 frames sent a change",
        sends.len()
    );
    let gaps: Vec<_> = sends.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(
        gaps.iter().all(|&gap| gap <= 40),
        "a change waited: {gaps:?}"
    );
}
