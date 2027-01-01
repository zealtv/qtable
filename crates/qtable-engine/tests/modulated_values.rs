//! What a client reads of a moved control: the Snapshot gives where it stands beside what sets it, the
//! set itself never changes, and a stop holds it.
use qtable_engine::edit::{self, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_engine::scheduler::Measured;
use std::time::{Duration, Instant};

#[test]
fn the_snapshot_gives_where_a_moved_control_stands_and_leaves_the_set_alone() {
    let mut project = Project::default();
    project
        .outputs
        .push(Track::new_output(TrackId(1001), "rx", "127.0.0.1", 9));
    let mut track = Track::new(TrackId(1), "level", 0).with_probe();
    track.set_probe_on(true);
    track.route = Route::single(TrackId(1001));
    project.tracks.push(track);
    let level = ArgumentRef::probe_level(TrackId(1)).on(TrackId(1));
    let values = vec![(level.field.clone(), 0.5)];
    let target = level.parameter.clone();
    edit::apply(&mut project, ProjectEdit::SetParameter { target, values }).unwrap();
    let measured = Measured {
        swayed: vec![level.clone()],
        ..Measured::lead(Duration::ZERO)
    };
    let mut engine = Engine::with_measured(project, measured).unwrap();
    let stands = |engine: &Engine| engine.snapshot().modulated.get(&level);
    let until = |engine: &Engine, met: &dyn Fn(Option<f64>) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !met(stands(engine)) {
            assert!(Instant::now() < deadline, "{:?}", stands(engine));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // It rises by up to a quarter over the first second.
    engine.execute(Command::Play).unwrap();
    until(&engine, &|value| value.is_some_and(|value| value > 0.55));
    let snapshot = engine.snapshot();
    assert!(snapshot.automation.is_empty(), "no lane sets it");
    assert_eq!(engine.project().field(&level).unwrap().value, 0.5);
    engine.execute(Command::Stop).unwrap();
    // However long the stop takes to be applied and published, the value then stands still.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut held = None;
    loop {
        let stopped = !engine.snapshot().playing;
        let now = stands(&engine);
        if stopped && now == held {
            break;
        }
        assert!(Instant::now() < deadline, "still moving: {now:?}");
        held = now.filter(|_| stopped);
        std::thread::sleep(Duration::from_millis(100));
    }
    let held = held.expect("a stopped control still stands somewhere");
    assert!((0.25..=0.75).contains(&held) && held != 0.5, "{held}");
}
