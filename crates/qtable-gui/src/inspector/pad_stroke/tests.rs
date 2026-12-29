//! A stroke by itself: which points it makes, and how it meets the lane.
use super::*;
use crate::inspector::lane_kind::tests::{at, place, placed as on_place};
use crate::inspector::lane_model::tests::mixed_project;
use qtable_engine::model::{TrackId, Way};

/// The numbers of a pad over two ranges of 0 to 100.
fn pad() -> LaneNumbers {
    let project = on_place(mixed_project(), vec![]);
    let track = project.track(TrackId(1)).unwrap();
    let numbers = track.lane_numbers(&project.definitions, &place("x"));
    numbers.unwrap()
}

/// A stroke through these places, each at so many milliseconds after the press.
fn stroke(laid: Laid, grid: u64, path: &[(u64, [f64; 2])]) -> Stroke {
    let began = Instant::now();
    let there = |[x, y]: [f64; 2]| (Point::new(x as f32 * 100.0, y as f32 * -100.0), [x, y]);
    let mut stroke = Stroke::new(laid, grid, began, there(path[0].1));
    for (after, place) in &path[1..] {
        stroke.push(began + Duration::from_millis(*after), there(*place));
    }
    stroke
}

fn list(points: &[Breakpoint]) -> Vec<(u64, f64, f64)> {
    let tidy = |value: f64| (value * 1e6).round() / 1e6;
    let one = |p: &Breakpoint| (p.time.ticks(), tidy(p.number(0)), tidy(p.number(1)));
    points.iter().map(one).collect()
}

fn over(start: u64, end: u64) -> Laid {
    Laid::Over(BeatTime(start)..BeatTime(end))
}

/// From `start` at 120 beats a minute, in a clip of a bar.
fn from(start: u64) -> Laid {
    Laid::From {
        start: BeatTime(start),
        pace: 1920.0,
        end: BeatTime(3840),
    }
}

/// Half of the way in the first tenth of the time.
const RUSH: [(u64, [f64; 2]); 3] = [(0, [0.0, 0.0]), (100, [0.5, 0.5]), (1000, [1.0, 0.5])];

#[test]
fn over_a_selection_it_fills_the_range_one_point_a_step_at_the_pace_of_the_hand() {
    let drawn = stroke(over(960, 1920), 240, &RUSH).drawn(&pad(), &[]);
    let drawn = drawn.unwrap();
    assert_eq!(drawn.range, BeatTime(960)..BeatTime(1921));
    // A quarter of the range is a quarter of the second it took, past the rush.
    let x = |seconds: f64| 50.0 + 50.0 * (seconds - 0.1) / 0.9;
    let expected = [
        (960, 0.0, 0.0),
        (1200, x(0.25), 50.0),
        (1440, x(0.5), 50.0),
        (1680, x(0.75), 50.0),
        (1920, 100.0, 50.0),
    ];
    for (now, expected) in list(&drawn.points).iter().zip(expected) {
        assert_eq!(now.0, expected.0);
        assert!((now.1 - expected.1).abs() < 1e-5, "{now:?} {expected:?}");
        assert_eq!(now.2, expected.2);
    }
    assert_eq!(drawn.points.len(), 5);
    assert!(drawn.points.iter().all(|point| point.way == Way::Smooth));
}

#[test]
fn from_the_marker_it_takes_the_time_the_hand_took_and_stops_at_the_clips_end() {
    // A second at 120 is two beats.
    let drawn = stroke(from(480), 480, &RUSH).drawn(&pad(), &[]).unwrap();
    let times: Vec<_> = drawn.points.iter().map(|p| p.time.ticks()).collect();
    assert_eq!(times, [480, 960, 1440, 1920, 2400]);
    // A tenth of a second is 192 ticks: a step of 480 is 0.25 s in.
    assert!((drawn.points[1].number(0) - (50.0 + 50.0 * 0.15 / 0.9)).abs() < 1e-5);

    let drawn = stroke(from(2880), 480, &RUSH).drawn(&pad(), &[]).unwrap();
    let last = drawn.points.last().unwrap();
    assert_eq!(last.time, BeatTime(3840));
    // It ends where the hand was then, half a second in, and not where it went after.
    assert!((last.number(0) - (50.0 + 50.0 * 0.4 / 0.9)).abs() < 1e-5);
    assert!(stroke(from(3840), 480, &RUSH).drawn(&pad(), &[]).is_none());
}

#[test]
fn a_range_that_is_no_whole_number_of_steps_ends_on_a_point_and_the_grid_off_draws_sixteenths() {
    let times = |stroke: Stroke| -> Vec<u64> {
        let drawn = stroke.drawn(&pad(), &[]).unwrap();
        drawn.points.iter().map(|p| p.time.ticks()).collect()
    };
    assert_eq!(
        times(stroke(over(100, 700), 240, &RUSH)),
        [100, 340, 580, 700]
    );
    assert_eq!(times(stroke(over(0, 480), 1, &RUSH)), [0, 240, 480]);
}

#[test]
fn a_press_that_never_moves_draws_nothing_and_a_hand_that_waits_holds_its_place() {
    let still = [(0, [0.5, 0.5]), (900, [0.51, 0.5])];
    assert!(
        stroke(over(0, 960), 240, &still)
            .drawn(&pad(), &[])
            .is_none()
    );
    let waits = [
        (0, [0.0, 0.0]),
        (100, [0.4, 0.2]),
        (900, [0.4, 0.2]),
        (1000, [1.0, 1.0]),
    ];
    let drawn = stroke(over(0, 960), 240, &waits)
        .drawn(&pad(), &[])
        .unwrap();
    let held = &list(&drawn.points)[1..4];
    assert!(held.iter().all(|p| (p.1, p.2) == (40.0, 20.0)), "{held:?}");
}

#[test]
fn it_meets_the_lane_with_a_jump_at_each_end_and_leaves_the_rest() {
    let line = vec![at(0, [0.0, 0.0]), at(3840, [100.0, 40.0])];
    let drawn = stroke(over(960, 1920), 480, &RUSH).drawn(&pad(), &line);
    let after = list(&drawn.unwrap().on(&pad(), &line));
    let expected = [
        (0, 0.0, 0.0),
        (960, 25.0, 10.0),
        (960, 0.0, 0.0),
        (1440, after[3].1, 50.0),
        (1920, 100.0, 50.0),
        (1920, 50.0, 20.0),
        (3840, 100.0, 40.0),
    ];
    assert_eq!(after, expected);
}

#[test]
fn a_stroke_that_starts_where_the_lane_stands_leaves_the_way_up_to_there() {
    // It arrives at 0, 0 through a smooth point, or at a corner: each goes on as it was.
    for smooth in [false, true] {
        let mut line = vec![
            at(0, [80.0, 0.0]),
            at(480, [40.0, 60.0]).smooth(),
            at(960, [0.0, 0.0]),
            at(1920, [90.0, 90.0]),
        ];
        if smooth {
            line[2] = line[2].clone().smooth();
        }
        let after = stroke(over(960, 1920), 480, &RUSH).drawn(&pad(), &line);
        let after = after.unwrap().on(&pad(), &line);
        assert_eq!(after[..3], line[..3], "one point there, as it was");
        assert_eq!(after[3].time, BeatTime(1440));
    }
}

/// What a long stroke costs at each move, and how many points it leaves.
/// `cargo test -p qtable-gui --release stroke_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check: see its comment for how to run it"]
fn stroke_cost() {
    use crate::control::xy_pad::Room;
    use crate::control::xy_path::{Course, Route};
    let lane = pad();
    let room = Room::of(iced::Rectangle::new(
        Point::ORIGIN,
        iced::Size::new(280.0, 280.0),
    ));
    let began = Instant::now();
    // A hand going round and round, a hundred and twenty samples a second, at 120 beats a minute.
    for bars in [4, 16, 32] {
        let end = BeatTime(bars * 3840);
        let laid = Laid::From {
            start: BeatTime(0),
            pace: 1920.0,
            end,
        };
        let place = |sample: u64| {
            let turn = sample as f64 * 0.05;
            let out = 0.2 + 0.25 * (sample as f64 * 0.0013).sin().abs();
            [0.5 + out * turn.cos(), 0.5 + out * turn.sin()]
        };
        let there = |sample| (room.point(place(sample)), place(sample));
        let mut stroke = Stroke::new(laid, 120, began, there(0));
        for sample in 1..=bars * 240 {
            stroke.push(began + Duration::from_micros(sample * 8333), there(sample));
        }
        let median = |mut act: Box<dyn FnMut() + '_>| {
            let mut times: Vec<_> = (0..30)
                .map(|_| {
                    let started = Instant::now();
                    act();
                    started.elapsed()
                })
                .collect();
            times.sort();
            times[times.len() / 2]
        };
        let after = stroke.drawn(&lane, &[]).unwrap().on(&lane, &[]);
        let write = median(Box::new(|| {
            std::hint::black_box(stroke.drawn(&lane, &[]).unwrap().on(&lane, &[]));
        }));
        let path = median(Box::new(|| {
            let course = Course::new(&lane.numbers, &after, BeatTime(0)..end, Some(120));
            std::hint::black_box(Route::new(&course, room));
        }));
        println!(
            "{bars} bars, {} s, {} samples: {} points; {write:?} to work out, {path:?} for the path",
            bars * 2,
            stroke.path.len(),
            after.len(),
        );
    }
}

/// Round nearly once, and let go at every part of a grid step. The path keeps to the circle the hand drew, by
/// hundredths of the pad: coarse steps swing wider, as smooth points far apart do.
#[test]
fn a_stroke_let_go_anywhere_in_a_step_keeps_to_what_the_hand_drew() {
    let turn = 0.9 * std::f64::consts::TAU;
    for (steps, grid, most) in [(4, 480, 1.6), (8, 240, 0.9), (16, 240, 0.4)] {
        for part in (2..=100).step_by(2) {
            let took = grid as f64 / 1.92 * (f64::from(steps - 1) + f64::from(part) / 100.0);
            let sample = |i: u32| {
                let part = f64::from(i) / 200.0;
                let (sin, cos) = (part * turn).sin_cos();
                ((took * part) as u64, [0.5 + 0.4 * cos, 0.5 + 0.4 * sin])
            };
            let path: Vec<_> = (0..=200).map(sample).collect();
            let lane = pad();
            let points = stroke(from(0), grid, &path).drawn(&lane, &[]).unwrap();
            let points = points.points;
            let (reader, end) = (lane.reader(&points), points.last().unwrap().time.ticks());
            let out = |i: u64| {
                let now = reader.read(&points, (end * i) as f64 / 1000.0).unwrap();
                (now[0] - 50.0).hypot(now[1] - 50.0) - 40.0
            };
            let out = (0..=1000).map(out).fold(0.0, f64::max);
            assert!(out < most, "{steps} steps, the last {part} %: {out}");
        }
    }
}
