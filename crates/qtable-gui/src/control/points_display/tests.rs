use super::*;
use crate::control::LIVE_DARK;
use iced::advanced::renderer::Headless;
use iced::advanced::{Layout, layout, widget::Tree};

const BOX: Size = Size::new(110.0, 84.0);

fn room(x_max: f32, y_max: f32) -> Room {
    Room {
        x_min: 0.0,
        y_min: 0.0,
        x_max,
        y_max,
    }
}

fn scene(room: Room, dots: &[Dot], guides: &[Guide], active: bool) -> Scene {
    Scene {
        room,
        dots: dots.into(),
        guides: guides.to_vec(),
        active,
    }
}

fn dot(x: f32, y: f32, size: f32) -> Dot {
    Dot { x, y, size }
}

fn centre(rect: Rectangle) -> Point {
    Point::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

#[test]
fn the_room_letterboxes_at_one_scale_for_both_axes() {
    let size = |room: Room| {
        let rect = room_rect(&room, BOX);
        (rect.width, rect.height)
    };
    // The room has 106 x 80 px of the 110 x 84 box, 2 px in from each edge. The default 10 x 8
    // room: 10 px a unit.
    assert_eq!(size(room(10.0, 8.0)), (100.0, 80.0));
    assert_eq!(size(room(8.0, 8.0)), (80.0, 80.0));
    // A wide room is limited by the 106 px, a tall one by the 80.
    assert_eq!(size(room(20.0, 4.0)), (106.0, 21.0));
    assert_eq!(size(room(4.0, 8.0)), (40.0, 80.0));
    // It sits in the middle, on whole pixels, and never on the box's edge.
    let rect = room_rect(&room(10.0, 8.0), BOX);
    assert_eq!((rect.x, rect.y), (5.0, 2.0));
    for room in [
        room(10.0, 8.0),
        room(8.0, 8.0),
        room(4.0, 8.0),
        room(20.0, 4.0),
    ] {
        let rect = room_rect(&room, BOX);
        assert!(rect.x >= 2.0 && rect.y >= 2.0, "{rect:?}");
        assert!(
            rect.x + rect.width <= 108.0 && rect.y + rect.height <= 82.0,
            "{rect:?}"
        );
    }
    let rect = room_rect(&room(20.0, 4.0), BOX);
    assert_eq!((rect.x, rect.y), (2.0, 31.0));
}

#[test]
fn a_room_with_no_size_fills_the_display_inside_its_margin() {
    for bad in [
        room(0.0, 8.0),
        room(10.0, 0.0),
        room(f32::NAN, 8.0),
        room(10.0, f32::INFINITY),
        Room {
            x_min: 5.0,
            x_max: 1.0,
            ..room(0.0, 8.0)
        },
    ] {
        assert_eq!(
            room_rect(&bad, BOX),
            Rectangle::new(Point::new(2.0, 2.0), Size::new(106.0, 80.0)),
            "{bad:?}"
        );
    }
}

#[test]
fn a_point_stands_where_its_units_say_in_the_room_and_its_disc_is_as_wide_as_its_size() {
    // The 10 x 8 room is 10 px a unit and starts at (5, 2).
    let marks = marks(
        &scene(room(10.0, 8.0), &[dot(5.0, 4.0, 2.0)], &[], true),
        BOX,
    );
    let disc = marks
        .iter()
        .find_map(|mark| match mark {
            Mark::Disc { centre, radius } => Some((*centre, *radius)),
            _ => None,
        })
        .expect("a disc");
    assert_eq!(disc, (Point::new(55.0, 42.0), 10.0));
    let dot = marks
        .iter()
        .find_map(|mark| match mark {
            Mark::Dot(rect) => Some(*rect),
            _ => None,
        })
        .expect("a dot");
    // 2 px square on whole pixels, as near the disc's centre as that allows.
    assert_eq!(dot.size(), Size::new(2.0, 2.0));
    assert_eq!((dot.x.fract(), dot.y.fract()), (0.0, 0.0));
    assert!((centre(dot).x - disc.0.x).abs() <= 0.5 && (centre(dot).y - disc.0.y).abs() <= 0.5);
}

#[test]
fn the_room_need_not_start_at_zero() {
    let shifted = Room {
        x_min: -5.0,
        y_min: -4.0,
        x_max: 5.0,
        y_max: 4.0,
    };
    // Its minimum is the top left (x right, y down), its middle the middle of the room.
    let at = |x: f32, y: f32| {
        marks(&scene(shifted, &[dot(x, y, 0.0)], &[], true), BOX)
            .into_iter()
            .find_map(|mark| match mark {
                Mark::Dot(rect) => Some(centre(rect)),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(at(-5.0, -4.0), Point::new(5.0, 2.0));
    assert_eq!(at(0.0, 0.0), Point::new(55.0, 42.0));
    assert_eq!(at(5.0, 4.0), Point::new(105.0, 82.0));
}

#[test]
fn a_point_of_size_zero_still_shows_as_its_dot() {
    let marks = marks(
        &scene(room(10.0, 8.0), &[dot(1.0, 1.0, 0.0)], &[], true),
        BOX,
    );
    assert!(!marks.iter().any(|mark| matches!(mark, Mark::Disc { .. })));
    assert_eq!(
        marks
            .iter()
            .filter(|mark| matches!(mark, Mark::Dot(_)))
            .count(),
        1
    );
}

#[test]
fn a_point_that_is_not_a_number_is_left_out_and_the_rest_still_draw() {
    let marks = marks(
        &scene(
            room(10.0, 8.0),
            &[
                dot(f32::NAN, 1.0, 1.0),
                dot(1.0, f32::INFINITY, 1.0),
                dot(2.0, 2.0, f32::NAN),
                dot(3.0, 3.0, 1.0),
            ],
            &[],
            true,
        ),
        BOX,
    );
    let dots = marks
        .iter()
        .filter(|mark| matches!(mark, Mark::Dot(_)))
        .count();
    let discs = marks
        .iter()
        .filter(|mark| matches!(mark, Mark::Disc { .. }))
        .count();
    // Two points have a centre; of those, one has a size to draw a disc with.
    assert_eq!((dots, discs), (2, 1));
}

#[test]
fn guides_scale_with_the_room_and_a_ring_with_no_radius_is_left_out() {
    let marks = marks(
        &scene(
            room(10.0, 8.0),
            &[],
            &[
                Guide::Cross { x: 5.0, y: 4.0 },
                Guide::Ring {
                    x: 5.0,
                    y: 4.0,
                    radius: 2.0,
                },
                Guide::Ring {
                    x: 5.0,
                    y: 4.0,
                    radius: 0.0,
                },
            ],
            true,
        ),
        BOX,
    );
    assert!(marks.contains(&Mark::Cross(Point::new(55.0, 42.0))));
    assert!(marks.contains(&Mark::Ring {
        centre: Point::new(55.0, 42.0),
        radius: 20.0,
    }));
    assert_eq!(
        marks
            .iter()
            .filter(|mark| matches!(mark, Mark::Ring { .. }))
            .count(),
        1
    );
}

#[test]
fn the_outline_comes_first_then_the_guides_then_every_disc_then_every_centre() {
    let marks = marks(
        &scene(
            room(10.0, 8.0),
            &[dot(1.0, 1.0, 1.0), dot(2.0, 2.0, 1.0)],
            &[Guide::Cross { x: 5.0, y: 4.0 }],
            true,
        ),
        BOX,
    );
    let kinds: Vec<&str> = marks
        .iter()
        .map(|mark| match mark {
            Mark::Room(_) => "room",
            Mark::Cross(_) => "cross",
            Mark::Ring { .. } => "ring",
            Mark::Disc { .. } => "disc",
            Mark::Dot(_) => "dot",
        })
        .collect();
    assert_eq!(kinds, ["room", "cross", "disc", "disc", "dot", "dot"]);
}

/// Draw `scene` through the canvas widget on the software renderer: the box's pixels, RGBA.
fn pixels(scene: Scene) -> Vec<u8> {
    let mut element = view::<()>(&LIVE_DARK, scene, BOX);
    let mut renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let node =
        element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, BOX));
    element.as_widget().draw(
        &tree,
        &mut renderer,
        &iced::Theme::Dark,
        &iced::advanced::renderer::Style::default(),
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::with_size(BOX),
    );
    renderer.screenshot(Size::new(110, 84), 1.0, Color::BLACK)
}

fn rgb(pixels: &[u8], x: usize, y: usize) -> [u8; 3] {
    let at = (y * 110 + x) * 4;
    [pixels[at], pixels[at + 1], pixels[at + 2]]
}

fn near(got: [u8; 3], want: Color) -> bool {
    let want = [want.r, want.g, want.b].map(|c| (c * 255.0).round() as i32);
    got.iter()
        .zip(want)
        .all(|(a, b)| (*a as i32 - b).abs() <= 2)
}

#[test]
fn the_points_draw_in_the_value_ink_while_they_move_and_the_inactive_one_otherwise() {
    let room = room(10.0, 8.0);
    let one = [dot(5.0, 4.0, 4.0)];
    let moving = pixels(scene(room, &one, &[], true));
    let still = pixels(scene(room, &one, &[], false));
    // The 2 px dot at the centre (pixels 54 and 55, rows 41 and 42) is the whole ink; the empty display is its own fill.
    assert!(near(rgb(&moving, 55, 42), LIVE_DARK.value_arc));
    assert!(near(rgb(&still, 55, 42), LIVE_DARK.value_arc_inactive));
    assert!(near(rgb(&moving, 100, 10), LIVE_DARK.display_background));
    // The disc round it is 40% of the ink over the fill, so it is neither.
    let disc = rgb(&moving, 67, 42);
    assert!(!near(disc, LIVE_DARK.value_arc));
    assert!(!near(disc, LIVE_DARK.display_background));
    assert!(disc[2] > 24 + 40, "{disc:?}");
}

#[test]
fn the_room_is_outlined_in_its_own_ink_and_the_boxs_edge_stays_clear_of_it() {
    let drawn = pixels(scene(room(10.0, 8.0), &[], &[], true));
    // The 100 x 80 room stands at (5, 2): its left, top and bottom lines are 1 px, in the
    // outline ink, which is lighter than the fill so the line reads.
    assert!(near(rgb(&drawn, 5, 40), LIVE_DARK.display_outline));
    assert!(near(rgb(&drawn, 50, 2), LIVE_DARK.display_outline));
    assert!(near(rgb(&drawn, 50, 81), LIVE_DARK.display_outline));
    assert!(near(rgb(&drawn, 104, 40), LIVE_DARK.display_outline));
    // The box's own first and last rows and columns are the fill.
    for (x, y) in [(50, 0), (50, 83), (0, 40), (109, 40)] {
        assert!(
            near(rgb(&drawn, x, y), LIVE_DARK.display_background),
            "{x},{y}"
        );
    }
    let [a, b] = [LIVE_DARK.display_outline, LIVE_DARK.display_background].map(|c| c.r);
    assert!(a - b > 0.15, "the outline must stand clear of the fill");
}

#[test]
fn the_guides_draw_beneath_the_points() {
    let room = room(10.0, 8.0);
    let guides = [Guide::Cross { x: 5.0, y: 4.0 }];
    let bare = pixels(scene(room, &[], &guides, true));
    // The cross's arm, 2 px from its centre, in the guide ink.
    assert!(near(rgb(&bare, 56, 42), LIVE_DARK.display_guide));
    // A point's dot over it hides it.
    let covered = pixels(scene(room, &[dot(5.0, 4.0, 0.0)], &guides, true));
    assert!(near(rgb(&covered, 55, 42), LIVE_DARK.value_arc));
}

/// What a canvas does on every redraw of the window: ask the program to draw into its cache.
fn draw(display: &Display, state: &Cached<Key>, renderer: &Renderer) {
    let _ = <Display as Program<()>>::draw(
        display,
        state,
        renderer,
        &iced::Theme::Dark,
        Rectangle::with_size(BOX),
        mouse::Cursor::Unavailable,
    );
}

fn display(scene: Scene, theme: Theme) -> Display {
    Display {
        key: (scene, theme),
    }
}

#[test]
fn the_drawing_is_rebuilt_only_when_what_it_shows_changes() {
    let renderer = crate::grid::test_renderer();
    let state = Cached::default();
    let base = scene(room(10.0, 8.0), &[dot(5.0, 4.0, 1.0)], &[], true);
    draw(&display(base.clone(), LIVE_DARK), &state, &renderer);
    assert_eq!(state.rebuilds(), 1);
    // Frame after frame of the same picture: the geometry stands, whatever else has changed.
    for _ in 0..5 {
        draw(&display(base.clone(), LIVE_DARK), &state, &renderer);
    }
    assert_eq!(state.rebuilds(), 1);
    // A point that moved, a guide that moved, the ink and the theme each rebuild it once.
    let moved = scene(room(10.0, 8.0), &[dot(6.0, 4.0, 1.0)], &[], true);
    draw(&display(moved.clone(), LIVE_DARK), &state, &renderer);
    assert_eq!(state.rebuilds(), 2);
    let guided = Scene {
        guides: vec![Guide::Cross { x: 1.0, y: 1.0 }],
        ..moved.clone()
    };
    draw(&display(guided.clone(), LIVE_DARK), &state, &renderer);
    assert_eq!(state.rebuilds(), 3);
    let guided_further = Scene {
        guides: vec![Guide::Cross { x: 2.0, y: 1.0 }],
        ..moved.clone()
    };
    draw(
        &display(guided_further.clone(), LIVE_DARK),
        &state,
        &renderer,
    );
    assert_eq!(state.rebuilds(), 4);
    let still = Scene {
        active: false,
        ..guided_further.clone()
    };
    draw(&display(still.clone(), LIVE_DARK), &state, &renderer);
    assert_eq!(state.rebuilds(), 5);
    let other = Theme {
        display_background: Color::from_rgb(0.5, 0.5, 0.5),
        ..LIVE_DARK
    };
    draw(&display(still, other), &state, &renderer);
    assert_eq!(state.rebuilds(), 6);
}

/// One redraw of 64 points, timed (`cargo test -p qtable-gui --release timed_redraw -- --ignored
/// --nocapture`): it prints its numbers and asserts nothing about speed.
#[test]
#[ignore = "a measurement, not a check"]
fn timed_redraw_of_64_points() {
    let renderer = crate::grid::test_renderer();
    let dots: Vec<Dot> = (0..64)
        .map(|n| {
            let angle = n as f32 * 0.7;
            dot(
                5.0 + 3.0 * angle.cos(),
                4.0 + 3.0 * angle.sin(),
                0.4 + (n % 5) as f32 * 0.3,
            )
        })
        .collect();
    let base = scene(
        room(10.0, 8.0),
        &dots,
        &[
            Guide::Cross { x: 5.0, y: 4.0 },
            Guide::Ring {
                x: 5.0,
                y: 4.0,
                radius: 3.0,
            },
        ],
        true,
    );
    let rounds = 2_000;
    let median = |mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        (times[times.len() / 2], times[times.len() * 99 / 100])
    };
    // The marks alone.
    let times: Vec<f64> = (0..rounds)
        .map(|_| {
            let at = std::time::Instant::now();
            std::hint::black_box(marks(&base, BOX));
            at.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    let (p50, p99) = median(times);
    println!("marks: p50 {p50:.1} us, p99 {p99:.1} us");
    // A rebuild of the geometry: a new key each round, so the cache is dropped every time.
    let state = Cached::default();
    let times: Vec<f64> = (0..rounds)
        .map(|n| {
            let mut scene = base.clone();
            scene.room.x_max = 10.0 + n as f32 * 1e-3;
            let display = display(scene, LIVE_DARK);
            let at = std::time::Instant::now();
            draw(&display, &state, &renderer);
            at.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    let (p50, p99) = median(times);
    println!("rebuild of the geometry: p50 {p50:.1} us, p99 {p99:.1} us");
    // A frame that hits the cache.
    let state = Cached::default();
    let display_hit = display(base.clone(), LIVE_DARK);
    draw(&display_hit, &state, &renderer);
    let times: Vec<f64> = (0..rounds)
        .map(|_| {
            let at = std::time::Instant::now();
            draw(&display_hit, &state, &renderer);
            at.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    let (p50, p99) = median(times);
    println!("cache hit: p50 {p50:.1} us, p99 {p99:.1} us");
    // The software renderer's whole redraw of the widget, with the pixels read back.
    let times: Vec<f64> = (0..200)
        .map(|_| {
            let at = std::time::Instant::now();
            std::hint::black_box(pixels(base.clone()));
            at.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    let (p50, p99) = median(times);
    println!("widget drawn and read back (software renderer): p50 {p50:.1} us, p99 {p99:.1} us");
}
