use super::*;
use crate::control::LIVE_DARK;
use iced::advanced::renderer::Headless;
use iced::advanced::{Layout, layout, widget::Tree};
use iced::keyboard;

const BOX: Size = Size::new(110.0, 84.0);

fn room(x_max: f32, y_max: f32) -> Room {
    Room {
        x_min: 0.0,
        y_min: 0.0,
        x_max,
        y_max,
    }
}

fn scene(room: Room, dots: &[Dot], guide: Option<Guide>, active: bool) -> Scene {
    Scene {
        room,
        dots: dots.into(),
        guide,
        active,
        figures: Default::default(),
        word: "",
        pointed: None,
    }
}

fn guide(x: f64, y: f64, radius: f64) -> Guide {
    Guide {
        x,
        y,
        radius,
        line: Line::Solid,
    }
}

/// The marks of `dots` in the default room.
fn marked(room: Room, dots: &[Dot]) -> Vec<Mark> {
    marks(&room, dots, BOX)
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
    let marks = marked(room(10.0, 8.0), &[dot(5.0, 4.0, 2.0)]);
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
        marked(shifted, &[dot(x, y, 0.0)])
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
    let marks = marked(room(10.0, 8.0), &[dot(1.0, 1.0, 0.0)]);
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
    let marks = marked(
        room(10.0, 8.0),
        &[
            dot(f32::NAN, 1.0, 1.0),
            dot(1.0, f32::INFINITY, 1.0),
            dot(2.0, 2.0, f32::NAN),
            dot(3.0, 3.0, 1.0),
        ],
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
fn the_guide_scales_with_the_room_and_its_node_stands_at_the_rings_right() {
    let at = |guide| placed(&room(10.0, 8.0), &guide, BOX);
    let on = at(guide(5.0, 4.0, 2.0)).unwrap();
    assert_eq!((on.centre, on.radius), (Point::new(55.0, 42.0), 20.0));
    assert_eq!(on.node, Point::new(75.0, 42.0));
    // With no radius the node stands clear of the cross, so the ring can be grown again.
    let small = at(guide(5.0, 4.0, 0.0)).unwrap();
    assert_eq!(small.node, Point::new(55.0 + NODE_CLEAR, 42.0));
    assert_eq!(at(guide(f64::NAN, 4.0, 2.0)), None);
}

#[test]
fn the_node_stands_in_the_display_wherever_the_ring_goes() {
    let inside = Rectangle::with_size(BOX);
    for x in 0..=10 {
        for y in 0..=8 {
            for radius in [0.0, 1.0, 3.0, 6.0, 12.0, 40.0] {
                let on = placed(
                    &room(10.0, 8.0),
                    &guide(f64::from(x), f64::from(y), radius),
                    BOX,
                );
                let node = on.unwrap().node;
                assert!(inside.contains(node), "{x}, {y}, {radius}: {node:?}");
            }
        }
    }
}

#[test]
fn the_outline_comes_first_then_every_disc_then_every_centre() {
    let marks = marked(room(10.0, 8.0), &[dot(1.0, 1.0, 1.0), dot(2.0, 2.0, 1.0)]);
    let kinds: Vec<&str> = marks
        .iter()
        .map(|mark| match mark {
            Mark::Room(_) => "room",
            Mark::Disc { .. } => "disc",
            Mark::Dot(_) => "dot",
        })
        .collect();
    assert_eq!(kinds, ["room", "disc", "disc", "dot", "dot"]);
}

/// Draw `scene` through the canvas widget on the software renderer: the box's pixels, RGBA.
fn pixels(scene: Scene) -> Vec<u8> {
    let mut element = view::<()>(&LIVE_DARK, scene, BOX, None);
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
    let moving = pixels(scene(room, &one, None, true));
    let still = pixels(scene(room, &one, None, false));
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
    let drawn = pixels(scene(room(10.0, 8.0), &[], None, true));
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
fn the_guide_draws_over_the_points() {
    let room = room(10.0, 8.0);
    let on = Some(guide(5.0, 4.0, 2.0));
    // The middle of the cross, in the guide ink, with a point's dot beneath it.
    let drawn = pixels(scene(room, &[dot(5.0, 4.0, 4.0)], on, true));
    assert!(near(rgb(&drawn, 55, 42), LIVE_DARK.display_guide));
}

#[test]
fn a_dashed_ring_has_gaps_and_its_word_and_a_solid_one_has_neither() {
    let room = room(10.0, 8.0);
    // The top of a ring of 30 px, and the band inside it where the word stands.
    let count = |line| {
        let on = Guide {
            line,
            ..guide(5.0, 4.0, 3.0)
        };
        let drawn = pixels(scene(room, &[], Some(on), true));
        let lit = |x: usize, y: usize| rgb(&drawn, x, y)[0] > 60;
        let ring = (46..64).filter(|&x| (11..14).any(|y| lit(x, y))).count();
        let word = (46..64).flat_map(|x| (16..24).map(move |y| (x, y)));
        (ring, word.filter(|&(x, y)| lit(x, y)).count())
    };
    let ((solid, bare), (dashed, word)) = (count(Line::Solid), count(Line::Dashed("start")));
    assert!(dashed < solid, "{dashed} of {solid}");
    assert_eq!(bare, 0);
    assert!(word > 10, "{word}");
}

#[test]
fn a_dashed_rings_word_stands_in_the_display_wherever_the_ring_goes() {
    let inside = Rectangle::with_size(BOX);
    for y in 0..=8 {
        for radius in [0.0, 0.5, 1.5, 3.0, 9.0] {
            let on = placed(&room(10.0, 8.0), &guide(5.0, f64::from(y), radius), BOX).unwrap();
            let word = ring_word("start", &on, BOX).expect("the word shows");
            assert!(word.rect().is_within(&inside), "{y}, {radius}: {word:?}");
        }
    }
}

#[test]
fn the_figures_stand_in_the_rooms_corners_and_the_upper_one_gives_way_to_the_word() {
    let said = |room: Room, first: &str, last: &str, word: &'static str| {
        let scene = Scene {
            figures: [first.into(), last.into()],
            word,
            ..scene(room, &[], None, true)
        };
        figures(&scene, BOX)
    };
    let shown = said(room(10.0, 8.0), "0, 0", "10, 8 m", "Held");
    let texts: Vec<&str> = shown.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(texts, ["0, 0", "10, 8 m"]);
    let inside = room_rect(&room(10.0, 8.0), BOX);
    for words in &shown {
        assert!(words.rect().is_within(&inside), "{words:?}");
    }
    assert!(shown[0].at.x < 15.0 && shown[0].at.y < 12.0);
    assert!(shown[1].rect().x + shown[1].width > 95.0 && shown[1].at.y > 70.0);
    // A low room has them above and below it.
    let low = room(20.0, 4.0);
    let shown = said(low, "0, 0", "20, 4 m", "");
    let rect = room_rect(&low, BOX);
    assert!(shown[0].at.y < rect.y && shown[1].at.y > rect.y + rect.height);
    // Too long to stand beside the word: the word stays. Too long for the display: cut.
    let long = "-123456, -123456 thousands of steps";
    let shown = said(room(10.0, 8.0), long, long, "Faulted");
    assert_eq!(shown.len(), 1);
    assert!(shown[0].text.ends_with('…'));
    assert!(shown[0].rect().is_within(&Rectangle::with_size(BOX)));
}

/// What a canvas does on every redraw of the window: ask the program to draw into its layers.
fn draw(scene: &Scene, theme: Theme, state: &Shown, renderer: &Renderer) -> [u32; 3] {
    let display = Display::<()> {
        scene: scene.clone(),
        theme,
        handles: None,
    };
    let _ = display.draw(
        state,
        renderer,
        &iced::Theme::Dark,
        Rectangle::with_size(BOX),
        mouse::Cursor::Unavailable,
    );
    [&state.room, &state.points, &state.over].map(Cached::rebuilds)
}

#[test]
fn a_layer_is_rebuilt_only_when_what_it_shows_changes() {
    let renderer = crate::grid::test_renderer();
    let state = Shown::default();
    let mut now = scene(
        room(10.0, 8.0),
        &[dot(5.0, 4.0, 1.0), dot(1.0, 1.0, 1.0)],
        None,
        true,
    );
    // Frame after frame of the same picture: the geometry stands, whatever else has changed.
    for _ in 0..5 {
        assert_eq!(draw(&now, LIVE_DARK, &state, &renderer), [1, 1, 1]);
    }
    // Points that move redraw no room, no guide and no text.
    now.dots = [dot(6.0, 4.0, 1.0), dot(1.0, 1.0, 1.0)].into();
    assert_eq!(draw(&now, LIVE_DARK, &state, &renderer), [1, 2, 1]);
    now.guide = Some(guide(1.0, 1.0, 2.0));
    assert_eq!(draw(&now, LIVE_DARK, &state, &renderer), [1, 2, 2]);
    now.guide = Some(guide(2.0, 1.0, 2.0));
    assert_eq!(draw(&now, LIVE_DARK, &state, &renderer), [1, 2, 3]);
    now.active = false;
    assert_eq!(draw(&now, LIVE_DARK, &state, &renderer), [1, 3, 3]);
    // The point under the pointer takes its frame with it; another one that moves doesn't.
    now.pointed = Some((0, "0".into()));
    assert_eq!(draw(&now, LIVE_DARK, &state, &renderer), [1, 3, 4]);
    now.dots = [dot(6.0, 4.0, 1.0), dot(2.0, 1.0, 1.0)].into();
    assert_eq!(draw(&now, LIVE_DARK, &state, &renderer), [1, 4, 4]);
    now.dots = [dot(7.0, 4.0, 1.0), dot(2.0, 1.0, 1.0)].into();
    assert_eq!(draw(&now, LIVE_DARK, &state, &renderer), [1, 5, 5]);
    now.figures = ["0, 0".into(), "10, 8".into()];
    assert_eq!(draw(&now, LIVE_DARK, &state, &renderer), [2, 5, 5]);
    let other = Theme {
        display_background: Color::from_rgb(0.5, 0.5, 0.5),
        ..LIVE_DARK
    };
    assert_eq!(draw(&now, other, &state, &renderer), [3, 6, 6]);
}

// --- the pointer --------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Said {
    Drag(Drag),
    Point(Option<usize>),
}

/// A display under a pointer, its canvas state kept from one event to the next.
struct Under {
    scene: Scene,
    live: bool,
    points: bool,
    about: usize,
    state: Shown,
    at: Option<Point>,
    clock: crate::gesture_clock::test::Clock,
}

impl Under {
    fn new(scene: Scene) -> Self {
        Self {
            scene,
            live: true,
            points: true,
            about: 0,
            state: Shown::default(),
            at: None,
            clock: crate::gesture_clock::test::Clock::new(),
        }
    }

    fn event(&mut self, event: canvas::Event) -> Option<Said> {
        self.clock.advance(std::time::Duration::from_millis(20));
        let display = Display {
            scene: self.scene.clone(),
            theme: LIVE_DARK,
            handles: Some(Handles {
                live: self.live,
                points: self.points,
                about: self.about,
                on_drag: Box::new(Said::Drag),
                on_point: Box::new(Said::Point),
            }),
        };
        let cursor = (self.at).map_or(mouse::Cursor::Unavailable, mouse::Cursor::Available);
        let bounds = Rectangle::with_size(BOX);
        let action = display.update(&mut self.state, &event, bounds, cursor)?;
        action.into_inner().0
    }

    fn move_to(&mut self, x: f32, y: f32) -> Option<Said> {
        let position = Point::new(x, y);
        self.at = Some(position);
        self.event(canvas::Event::Mouse(mouse::Event::CursorMoved { position }))
    }

    fn press(&mut self) -> Option<Said> {
        let press = mouse::Event::ButtonPressed(mouse::Button::Left);
        self.event(canvas::Event::Mouse(press))
    }

    fn release(&mut self) -> Option<Said> {
        let release = mouse::Event::ButtonReleased(mouse::Button::Left);
        self.event(canvas::Event::Mouse(release))
    }
}

fn centre_to(x: Option<f64>, y: Option<f64>) -> Moved {
    Moved::Centre { x, y }
}

fn close(said: Option<Said>, want: Drag) {
    let values = |drag: Drag| match drag {
        Drag::To(Moved::Centre { x, y }) | Drag::Ended(Moved::Centre { x, y }) => vec![x, y],
        Drag::To(Moved::Ring { radius }) | Drag::Ended(Moved::Ring { radius }) => {
            vec![Some(radius)]
        }
        _ => vec![],
    };
    let Some(Said::Drag(got)) = said else {
        panic!("{said:?} is not {want:?}");
    };
    assert_eq!(std::mem::discriminant(&got), std::mem::discriminant(&want));
    let (got_values, want_values) = (values(got), values(want));
    assert_eq!(got_values.len(), want_values.len(), "{got:?}");
    for (a, b) in got_values.into_iter().zip(want_values) {
        let near = match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() < 0.006,
            (a, b) => a == b,
        };
        assert!(near, "{got:?} is not {want:?}");
    }
}

/// The 10 x 8 room at 10 px a unit, its cross at (55, 42) and its node at (75, 42).
fn guided() -> Scene {
    scene(room(10.0, 8.0), &[], Some(guide(5.0, 4.0, 2.0)), true)
}

#[test]
fn a_drag_of_the_cross_moves_it_with_the_pointer_and_leaves_an_unmoved_axis_out() {
    let mut on = Under::new(guided());
    on.move_to(57.0, 40.0);
    assert_eq!(on.press(), Some(Said::Drag(Drag::Taken)));
    // Relative to the press: a grip off the middle makes no jump.
    close(on.move_to(67.0, 40.0), Drag::To(centre_to(Some(6.0), None)));
    let both = centre_to(Some(6.0), Some(3.0));
    close(on.move_to(67.0, 30.0), Drag::To(both));
    // Back where it was, the axis stays in the hand.
    let back = centre_to(Some(5.0), Some(3.0));
    close(on.move_to(57.0, 30.0), Drag::To(back));
    close(on.release(), Drag::Ended(back));
    assert_eq!(on.release(), None);
}

#[test]
fn a_drag_of_the_node_sets_the_radius_by_its_distance_from_the_cross() {
    let mut on = Under::new(guided());
    on.move_to(75.0, 42.0);
    assert_eq!(on.press(), Some(Said::Drag(Drag::Taken)));
    close(
        on.move_to(85.0, 42.0),
        Drag::To(Moved::Ring { radius: 3.0 }),
    );
    // Anywhere round the cross counts by its distance.
    close(
        on.move_to(55.0, 82.0),
        Drag::To(Moved::Ring { radius: 4.0 }),
    );
    close(on.release(), Drag::Ended(Moved::Ring { radius: 4.0 }));
}

#[test]
fn a_press_without_a_move_changes_nothing_and_anywhere_else_does_nothing() {
    let mut on = Under::new(guided());
    on.move_to(55.0, 42.0);
    on.press();
    assert_eq!(on.release(), None);
    // On the ring's line away from its node, in the open room, and outside the room.
    for (x, y) in [(55.0, 62.0), (20.0, 20.0), (1.0, 1.0)] {
        let mut on = Under::new(guided());
        on.move_to(x, y);
        assert_eq!(on.press(), None, "{x}, {y}");
        assert_eq!(on.move_to(x + 10.0, y), None);
        assert_eq!(on.release(), None);
    }
}

#[test]
fn a_double_click_asks_for_the_default_of_the_handle_it_is_on() {
    for (x, handle) in [(55.0, Handle::Centre), (75.0, Handle::Ring)] {
        let mut on = Under::new(guided());
        on.move_to(x, 42.0);
        on.press();
        on.release();
        assert_eq!(on.press(), Some(Said::Drag(Drag::Reset(handle))));
        assert_eq!(on.move_to(x + 9.0, 42.0), None, "it drags nothing after");
    }
}

#[test]
fn a_handle_that_is_not_live_takes_no_press_and_going_dead_ends_a_drag() {
    let mut on = Under::new(guided());
    on.live = false;
    on.move_to(55.0, 42.0);
    assert_eq!(on.press(), None);
    on.live = true;
    on.press();
    on.live = false;
    assert_eq!(on.move_to(70.0, 42.0), None);
    on.live = true;
    assert_eq!(on.move_to(80.0, 42.0), None, "the drag is over");
}

#[test]
fn a_drag_ends_when_the_guide_stands_for_something_else() {
    let mut on = Under::new(guided());
    on.move_to(55.0, 42.0);
    on.press();
    on.about = 1;
    assert_eq!(on.move_to(70.0, 42.0), None);
    assert_eq!(on.release(), None);
}

#[test]
fn shift_drags_a_quarter_as_fast_and_the_window_losing_focus_ends_the_drag() {
    let mut on = Under::new(guided());
    on.move_to(55.0, 42.0);
    on.press();
    let shift = keyboard::Event::ModifiersChanged(keyboard::Modifiers::SHIFT);
    on.event(canvas::Event::Keyboard(shift));
    let fine = centre_to(Some(5.5), None);
    close(on.move_to(75.0, 42.0), Drag::To(fine));
    let lost = canvas::Event::Window(iced::window::Event::Unfocused);
    close(on.event(lost), Drag::Ended(fine));
    assert_eq!(on.release(), None);
}

#[test]
fn a_handle_is_white_while_it_is_dragged_and_no_other_is() {
    // The left edge of the cross's square, and the middle of the ring's node.
    let inks = |press: Option<f32>| {
        let handles = Handles {
            live: true,
            points: true,
            about: 0,
            on_drag: Box::new(|_| ()),
            on_point: Box::new(|_| ()),
        };
        let mut element = view(&LIVE_DARK, guided(), BOX, Some(handles));
        let mut renderer = crate::grid::test_renderer();
        let mut tree = Tree::new(&element);
        let limits = layout::Limits::new(Size::ZERO, BOX);
        let node = (element.as_widget_mut()).layout(&mut tree, &renderer, &limits);
        let whole = Rectangle::with_size(BOX);
        if let Some(x) = press {
            element.as_widget_mut().update(
                &mut tree,
                &iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Layout::new(&node),
                mouse::Cursor::Available(Point::new(x, 42.0)),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut iced::advanced::Shell::new(&mut vec![]),
                &whole,
            );
        }
        element.as_widget().draw(
            &tree,
            &mut renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &whole,
        );
        let drawn = renderer.screenshot(Size::new(110, 84), 1.0, Color::BLACK);
        let white = |x: usize| rgb(&drawn, x, 42).iter().all(|&c| c > 225);
        [white(55), white(75)]
    };
    assert_eq!(inks(None), [false, false]);
    assert_eq!(inks(Some(55.0)), [true, false]);
    assert_eq!(inks(Some(75.0)), [false, true]);
}

#[test]
fn the_display_says_which_point_the_pointer_is_on_and_only_when_that_changes() {
    let mut scene = scene(
        room(10.0, 8.0),
        &[dot(2.0, 2.0, 2.0), dot(2.5, 2.0, 0.0)],
        Some(guide(8.0, 6.0, 1.0)),
        true,
    );
    // Point 0 at (25, 22), 10 px across its disc; point 1 at (30, 22), with none.
    let mut on = Under::new(scene.clone());
    assert_eq!(on.move_to(18.0, 22.0), Some(Said::Point(Some(0))));
    on.scene.pointed = Some((0, "0".into()));
    assert_eq!(on.move_to(19.0, 22.0), None);
    // Nearer the other's centre.
    assert_eq!(on.move_to(31.0, 22.0), Some(Said::Point(Some(1))));
    on.scene.pointed = Some((1, "1".into()));
    // The point moves away from under a pointer at rest.
    scene.dots = [dot(6.0, 2.0, 2.0), dot(6.5, 2.0, 0.0)].into();
    on.scene.dots = scene.dots;
    let redraw = canvas::Event::Window(iced::window::Event::RedrawRequested(
        std::time::Instant::now(),
    ));
    assert_eq!(on.event(redraw.clone()), Some(Said::Point(None)));
    // While a button is down it says nothing, and a handle over a point is the handle's.
    on.scene.pointed = None;
    on.points = false;
    assert_eq!(on.move_to(66.0, 22.0), None);
    on.points = true;
    assert_eq!(on.event(redraw), Some(Said::Point(Some(0))));
    on.scene.pointed = None;
    on.scene.guide = Some(guide(6.0, 2.0, 1.0));
    assert_eq!(on.move_to(65.0, 22.0), None);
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
    let base = scene(room(10.0, 8.0), &dots, Some(guide(5.0, 4.0, 3.0)), true);
    let rounds = 2_000;
    let median = |mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        (times[times.len() / 2], times[times.len() * 99 / 100])
    };
    // The marks alone.
    let times: Vec<f64> = (0..rounds)
        .map(|_| {
            let at = std::time::Instant::now();
            std::hint::black_box(marks(&base.room, &base.dots, BOX));
            at.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    let (p50, p99) = median(times);
    println!("marks: p50 {p50:.1} us, p99 {p99:.1} us");
    // Points that move: a rebuild of their layer each round.
    let state = Shown::default();
    let times: Vec<f64> = (0..rounds)
        .map(|n| {
            let by = n as f32 * 1e-3;
            let moved = (dots.iter()).map(|dot| Dot {
                x: dot.x + by,
                ..*dot
            });
            let scene = Scene {
                dots: moved.collect(),
                ..base.clone()
            };
            let at = std::time::Instant::now();
            draw(&scene, LIVE_DARK, &state, &renderer);
            at.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    let (p50, p99) = median(times);
    println!("points moved: p50 {p50:.1} us, p99 {p99:.1} us");
    // A frame that hits the cache.
    let state = Shown::default();
    draw(&base, LIVE_DARK, &state, &renderer);
    let times: Vec<f64> = (0..rounds)
        .map(|_| {
            let at = std::time::Instant::now();
            draw(&base, LIVE_DARK, &state, &renderer);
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
