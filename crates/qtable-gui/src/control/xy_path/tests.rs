use super::super::theme::{LIVE_DARK, LIVE_LIGHT, Theme};
use super::super::xy_pad;
use super::*;
use qtable_engine::model::{FieldDef, FieldKey, FieldType};

/// The pad the paths stand on.
const PAD: Rectangle = Rectangle {
    x: 0.0,
    y: 0.0,
    width: 240.0,
    height: 240.0,
};

fn numbers() -> Vec<LaneNumber> {
    let field = FieldDef::new(FieldKey("x".into()), FieldType::Float, true);
    let mut spec = field.spec();
    (spec.min, spec.max) = (0.0, 100.0);
    let axis = field.axis();
    vec![LaneNumber { spec, axis }; 2]
}

fn at(time: u64, [x, y]: [f64; 2]) -> Breakpoint {
    Breakpoint::new(BeatTime(time), x).with_rest([y])
}

fn whole(points: &[Breakpoint]) -> Course<'_> {
    Course::new(
        &numbers(),
        points,
        BeatTime(0)..BeatTime(u64::MAX / 4),
        None,
    )
}

fn route(points: &[Breakpoint]) -> Route {
    Route::new(&whole(points), Room::of(PAD))
}

/// Eight points round a circle and back to the first.
pub(crate) fn circle() -> Vec<Breakpoint> {
    // Rounded, so that it ends exactly where it begins.
    let near = |place: f64| (place * 100.0).round() / 100.0;
    let point = |step: u64| {
        let angle = std::f64::consts::TAU * step as f64 / 8.0;
        let on = [angle.cos(), angle.sin()].map(|part| near(50.0 + 30.0 * part));
        at(step * 240, on).smooth()
    };
    (0..=8).map(point).collect()
}

/// Over itself three times, as a path drawn by hand may go.
pub(crate) fn crossing() -> Vec<Breakpoint> {
    let places = [
        [10.0, 20.0],
        [42.0, 85.0],
        [88.0, 62.0],
        [62.0, 22.0],
        [22.0, 50.0],
        [50.0, 69.0],
        [84.0, 26.0],
        [69.0, 90.0],
    ];
    let point = |(step, place): (usize, &[f64; 2])| at(step as u64 * 480, *place).smooth();
    places.iter().enumerate().map(point).collect()
}

pub(crate) fn two_points() -> Vec<Breakpoint> {
    vec![at(0, [15.0, 25.0]), at(1920, [85.0, 70.0])]
}

pub(crate) fn back_and_forth() -> Vec<Breakpoint> {
    vec![
        at(0, [10.0, 30.0]),
        at(960, [90.0, 70.0]),
        at(1920, [10.0, 30.0]),
        at(2400, [60.0, 55.0]),
    ]
}

pub(crate) fn jump_and_hold() -> Vec<Breakpoint> {
    vec![
        at(0, [15.0, 15.0]),
        at(960, [50.0, 80.0]),
        at(960, [80.0, 80.0]),
        at(1920, [80.0, 80.0]),
        at(2880, [60.0, 15.0]).curved(0.6),
        at(3840, [90.0, 40.0]),
    ]
}

fn drawn(points: &[Breakpoint], theme: &Theme, overridden: bool) -> (Size<u32>, Vec<u8>) {
    use iced::advanced::renderer::Headless;
    use iced::advanced::{Renderer as _, graphics::geometry::Renderer as _};
    let mut renderer = crate::grid::test_renderer();
    let mut ground = Frame::new(&renderer, theme.pixels, PAD.size());
    xy_pad::quartered(&mut ground, PAD, theme);
    let kept = Kept::default();
    let on = (PAD.size(), PAD);
    let path = kept.draw(&renderer, theme, on, (&whole(points), overridden));
    let ground = ground.into_geometry();
    renderer.start_layer(PAD);
    renderer.draw_geometry(ground);
    renderer.draw_geometry(path);
    renderer.end_layer();
    let pixels = Size::new(2 * PAD.width as u32, 2 * PAD.height as u32);
    let drawn = renderer.screenshot(pixels, 2.0, theme.detail_view_background);
    (pixels, drawn)
}

#[test]
fn the_line_runs_by_time_and_a_hold_or_a_jump_is_a_step_in_it() {
    let route = route(&jump_and_hold());
    let ends: Vec<_> = route
        .runs
        .iter()
        .map(|run| [run[0], run[run.len() - 1]].map(|step| route.share(step.ticks)))
        .collect();
    assert_eq!(ends, [[0.0, 0.25], [0.25, 1.0]]);
    assert_eq!(route.jumps.len(), 1);
    assert_eq!(route.holds.len(), 1);
    // Between the hold's two points no ink of the ones between is seen.
    let held = &route.runs[1][..2];
    assert_eq!(
        held.iter().map(|step| step.ticks).collect::<Vec<_>>(),
        [960.0, 1920.0]
    );
    assert_eq!(held[0].at, held[1].at);
}

#[test]
fn the_ticks_stand_a_grid_step_apart_in_time_and_none_on_a_jump_or_a_hold() {
    let points = jump_and_hold();
    let ticks: Vec<_> = route(&points)
        .ticks
        .iter()
        .map(|(step, _)| step.ticks)
        .collect();
    assert_eq!(ticks[..3], [240.0, 480.0, 720.0]);
    assert!(
        ticks.iter().all(|at| !(960.0..=1920.0).contains(at)),
        "{ticks:?}"
    );
    // A tick stands across the way the path goes.
    let line = [at(0, [0.0, 0.0]), at(960, [100.0, 0.0])];
    assert_eq!(route(&line).ticks[0].1, [1.0, 0.0]);
}

#[test]
fn the_part_that_is_drawn_has_the_whole_of_the_colour() {
    let points = [at(0, [0.0, 50.0]), at(3840, [100.0, 50.0])];
    let course = Course::new(&numbers(), &points, BeatTime(960)..BeatTime(1920), None);
    let route = Route::new(&course, Room::of(PAD));
    let run = &route.runs[0];
    let (first, last) = (run[0], run[run.len() - 1]);
    assert_eq!(
        [first, last].map(|step| route.share(step.ticks)),
        [0.0, 1.0]
    );
    let room = Room::of(PAD);
    assert_eq!(
        [first.at, last.at],
        [room.point([0.25, 0.5]), room.point([0.5, 0.5])]
    );
    assert!(route.dots.is_empty(), "neither point is in it");
}

#[test]
fn a_place_on_the_path_is_at_the_time_it_passes_there_the_later_where_it_passes_twice() {
    let points = back_and_forth();
    let route = route(&points);
    let there = Room::of(PAD).point([0.5, 0.5]);
    let ticks = route.passes(there, 6.0).unwrap();
    // It was there at 480 and 1440 too.
    assert!((ticks - 2304.0).abs() < 8.0, "{ticks}");
    assert_eq!(route.passes(Point::new(20.0, 20.0), 6.0), None);
}

#[test]
fn the_later_part_opens_a_gap_in_the_earlier_and_a_turn_opens_none() {
    // Across, then down over it.
    let points = [
        at(0, [10.0, 60.0]),
        at(960, [90.0, 60.0]),
        at(960, [50.0, 90.0]),
        at(1920, [50.0, 10.0]),
    ];
    let theme = LIVE_DARK;
    let (size, pixels) = drawn(&points, &theme, false);
    let colour = |at: Point| {
        let (x, y) = ((at.x * 2.0) as usize, (at.y * 2.0) as usize);
        let from = (y * size.width as usize + x) * 4;
        [pixels[from], pixels[from + 1], pixels[from + 2]]
    };
    let ground = theme.field_background.into_rgba8();
    let ground = [ground[0], ground[1], ground[2]];
    let middle = Room::of(PAD).point([0.5, 0.6]);
    for side in [-1.0, 1.0] {
        let beside = Point::new(middle.x + side * (LINE / 2.0 + GAP / 2.0 + 0.2), middle.y);
        assert_eq!(colour(beside), ground);
    }
    assert_ne!(colour(middle), ground);
    let middle = Room::of(PAD).point([0.5, 0.5]);
    // Two lines that meet at a corner have ink all the way into it.
    let corner = [
        at(0, [10.0, 50.0]),
        at(960, [50.0, 50.0]),
        at(1920, [50.0, 10.0]),
    ];
    let (_, pixels) = drawn(&corner, &theme, false);
    let before = Point::new(middle.x - 6.0, middle.y);
    let (x, y) = ((before.x * 2.0) as usize, (before.y * 2.0) as usize);
    let from = (y * size.width as usize + x) * 4;
    assert_ne!(pixels[from..from + 3], ground);
}

#[test]
fn a_path_that_stands_is_worked_out_once_and_again_for_whatever_changes_it() {
    let renderer = crate::grid::test_renderer();
    let kept = Kept::default();
    let circle = circle();
    let draw = |points: &[Breakpoint], theme: &Theme, pad: Rectangle, overridden: bool| {
        // As each frame does it: the course is made again from the same points.
        for _ in 0..3 {
            let on = (PAD.size(), pad);
            let _ = kept.draw(&renderer, theme, on, (&whole(points), overridden));
        }
        kept.times.replace(0)
    };
    assert_eq!(draw(&circle, &LIVE_DARK, PAD, false), 1);
    assert_eq!(draw(&circle, &LIVE_DARK, PAD, false), 0);
    assert_eq!(draw(&circle, &LIVE_DARK, PAD, true), 1, "overridden");
    assert_eq!(draw(&circle, &LIVE_LIGHT, PAD, true), 1, "the theme");
    assert_eq!(
        draw(&circle, &LIVE_LIGHT, PAD.shrink(8.0), true),
        1,
        "the pad"
    );
    assert_eq!(
        draw(&circle[1..], &LIVE_LIGHT, PAD.shrink(8.0), true),
        1,
        "a point"
    );
}

/// The line and its marks have to be told from the ground wherever they stand on it.
#[test]
fn the_path_reads_at_its_start_its_middle_and_its_end() {
    let part = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let light = |c: Color| 0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b);
    for (theme, name) in [(LIVE_DARK, "Dark"), (LIVE_LIGHT, "Light")] {
        for overridden in [false, true] {
            let inks = Inks::of(&theme, overridden);
            let ground = light(inks.ground);
            let on_ground = |share: f32| {
                let ink = light(inks.at(share));
                (ink.max(ground) + 0.05) / (ink.min(ground) + 0.05)
            };
            let measured = [0.0, 0.5, 1.0].map(on_ground);
            println!("{name}, overridden {overridden}: {measured:.2?}");
            assert!(measured.iter().all(|by| *by >= 3.0), "{name}: {measured:?}");
            // And the start from the end.
            let ends = [0.0, 1.0].map(|share| light(inks.at(share)) + 0.05);
            let apart = ends[0].max(ends[1]) / ends[0].min(ends[1]);
            println!("  start against end {apart:.2}");
            assert!(apart >= 1.4, "{name}: {apart}");
        }
    }
}

/// `QTABLE_FACE_PICTURES=<folder> cargo test -p qtable-gui --features dev-hooks path_pictures -- --ignored`.
#[test]
#[ignore = "writes pictures into QTABLE_FACE_PICTURES"]
fn path_pictures() {
    let folder = std::env::var("QTABLE_FACE_PICTURES").expect("a folder");
    let paths = [
        ("crossing", crossing()),
        ("back", back_and_forth()),
        ("circle", circle()),
        ("jump", jump_and_hold()),
        ("two", two_points()),
    ];
    for (theme, mode) in [(LIVE_DARK, "dark"), (LIVE_LIGHT, "light")] {
        for overridden in [false, true] {
            // Side by side in one picture.
            let all: Vec<_> = paths
                .iter()
                .map(|(_, path)| drawn(path, &theme, overridden))
                .collect();
            let (width, height) = (all[0].0.width as usize, all[0].0.height);
            let mut file = format!("P6 {} {height} 255\n", width * all.len()).into_bytes();
            for row in 0..height as usize {
                for (_, pixels) in &all {
                    let row = &pixels[row * width * 4..(row + 1) * width * 4];
                    file.extend(
                        row.chunks(4)
                            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]),
                    );
                }
            }
            let state = if overridden {
                "overridden"
            } else {
                "following"
            };
            std::fs::write(format!("{folder}/path-{mode}-{state}.ppm"), file).unwrap();
        }
    }
}

/// What a path of 500 points costs: once when it changes, and in each frame it stands. In release:
/// `cargo test -p qtable-gui --features dev-hooks --release path_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check: see its comment for how to run it"]
fn path_cost() {
    let point = |step: u64| {
        let turn = step as f64 * 0.41;
        let out = 20.0 + 25.0 * (step as f64 * 0.013).sin().abs();
        at(
            step * 60,
            [50.0 + out * turn.cos(), 50.0 + out * turn.sin()],
        )
        .smooth()
    };
    let tangle: Vec<_> = (0..500).map(point).collect();
    let slow = |step: u64| {
        let turn = step as f64 * std::f64::consts::TAU / 500.0;
        at(
            step * 60,
            [50.0 + 40.0 * turn.cos(), 50.0 + 40.0 * (2.0 * turn).sin()],
        )
        .smooth()
    };
    let eight: Vec<_> = (0..500).map(slow).collect();
    let renderer = crate::grid::test_renderer();
    for (name, points) in [("a figure of eight", eight), ("a tangle", tangle)] {
        let median = |mut act: Box<dyn FnMut()>| {
            let mut times: Vec<_> = (0..60)
                .map(|_| {
                    let started = std::time::Instant::now();
                    act();
                    started.elapsed().as_secs_f64() * 1e6
                })
                .collect();
            times.sort_by(f64::total_cmp);
            (times[30], times[57])
        };
        let on = (PAD.size(), PAD);
        let kept = Kept::default();
        let _ = kept.draw(&renderer, &LIVE_DARK, on, (&whole(&points), false));
        let again = median(Box::new(|| {
            let _ = kept.draw(&renderer, &LIVE_DARK, on, (&whole(&points), false));
        }));
        let anew = median(Box::new(|| {
            let _ = Kept::default().draw(&renderer, &LIVE_DARK, on, (&whole(&points), false));
        }));
        println!("{name}: worked out {anew:.0?} us, kept {again:.1?} us (median, p95)");
    }
}
