//! What the envelope index costs a set in which nothing writes: a rebuild, a hand's move, and a
//! frame's sample and wake for every driven parameter. Printed, not asserted: run it in a
//! release build on a quiet machine, against a build of the revision to compare with.
use super::*;

/// `count` tracks, each playing a looping clip whose envelope drives its Probe's Level.
fn driven(count: u64) -> (Planner, InternalClock, Instant, Vec<FieldRef>) {
    let base = super::super::tests::project(0.0, true);
    let mut project = base.clone();
    project.tracks.clear();
    for id in 1..=count {
        let mut track = super::super::tests::copy_track(&base.tracks[0], TrackId(1000 + id));
        track.set_probe_on(true);
        track.slots[1].clip = None;
        let target = ArgumentRef::probe_level(track.id);
        let clip = track.slots[0].clip.as_mut().unwrap();
        clip.id = ClipId(id);
        clip.events.clear();
        clip.lanes = vec![Lane::Envelope(AutomationEnvelope {
            region: None,
            target,
            points: [(0, 0.0), (960, 1.0)]
                .map(|(time, value)| Breakpoint {
                    time: BeatTime(time),
                    value,
                    curve: 0.0,
                })
                .to_vec(),
        })];
        project.tracks.push(track);
    }
    project.remove_unused_definitions();
    let fields = project
        .tracks
        .iter()
        .map(|track| ArgumentRef::probe_level(track.id).on(track.id))
        .collect();
    let mut planner = Planner::new(project, Duration::ZERO).unwrap();
    let mut clock = InternalClock::default();
    let start = Instant::now();
    clock.play(start);
    for id in 1..=count {
        planner
            .launch_at(TrackId(1000 + id), 0, BeatTime::ZERO)
            .unwrap();
    }
    (planner, clock, start, fields)
}

/// The median, in microseconds, of `rounds` calls of `f`.
fn median(rounds: u32, mut f: impl FnMut(u32)) -> f64 {
    let mut samples: Vec<f64> = (0..rounds)
        .map(|round| {
            let began = Instant::now();
            f(round);
            began.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

#[test]
#[ignore]
fn envelope_index_cost_probe() {
    let (planner, clock, start, fields) = driven(256);
    let mut index = Automation::default();
    index.sync(&planner, &clock, start);
    let at = |round: u32| start + Duration::from_millis(1 + u64::from(round));
    let frame = median(2000, |round| {
        for field in &fields {
            std::hint::black_box(index.sample(&field.parameter, at(round), 0.0));
        }
    });
    let wake = median(2000, |round| {
        for field in &fields {
            std::hint::black_box(index.next_frame(&field.parameter, at(round), 0.0));
        }
    });
    let publish = median(1000, |round| {
        std::hint::black_box(index.values(at(round)));
    });
    let copy = median(2000, |_| {
        std::hint::black_box(index.clone());
    });
    let hand = median(500, |round| {
        index.update_parameters(&planner.project, at(round), &fields[..1]);
    });
    let sync = median(200, |round| index.sync(&planner, &clock, at(1000 + round)));
    println!(
        "envelope_index_cost 256 driven: frame {frame:.2} us, wake {wake:.2} us, publish {publish:.2} us, copy {copy:.3} us, hand {hand:.1} us, sync {sync:.1} us"
    );
}
