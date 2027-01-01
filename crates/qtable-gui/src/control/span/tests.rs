use super::*;
use crate::control::hand_events::{
    BLUR, EVENT, LIFT, NONE, NOWHERE, PRESS, SHIFT, key, key_up, modifiers, moved,
};
use crate::control_focus::test_registry::{TestHelp, TestKey};
use crate::control_focus::{ControlId, ControlOwner, View};
use crate::gesture_clock::test::Clock;
use Named::{ArrowDown, ArrowLeft, ArrowUp};
use Said::{Change, Click, Release, Took};
use Set::{High, Low};
use qtable_engine::model::TrackId;

const WELL: Rectangle = Rectangle {
    x: 0.0,
    y: 0.0,
    width: 102.0,
    height: 20.0,
};

/// The well is 100 px inside its frame, so an end at 0.3 stands at 31.
#[test]
fn a_press_takes_an_end_in_reach_and_the_bar_between() {
    let ends = [0.3, 0.7];
    for (x, taken) in [
        (2.0, Grip::Low),
        (31.0, Grip::Low),
        (37.0, Grip::Low),
        (38.0, Grip::Slide),
        (64.0, Grip::Slide),
        (65.0, Grip::High),
        (100.0, Grip::High),
    ] {
        assert_eq!(grip(WELL, ends, x), taken, "at {x}");
    }
    // Under 12 px of bar the reaches meet, and the nearer end takes the press.
    for (x, taken) in [(35.0, Grip::Low), (37.0, Grip::High)] {
        assert_eq!(grip(WELL, [0.3, 0.41], x), taken, "at {x}");
    }
    // Together, from either side, also at the limits.
    for at in [0.0, 0.3, 1.0] {
        let x = 1.0 + 100.0 * at as f32;
        assert_eq!(grip(WELL, [at; 2], x - 0.5), Grip::Low);
        assert_eq!(grip(WELL, [at; 2], x + 0.5), Grip::High);
    }
}

#[test]
fn the_figures_stand_outside_their_ends_and_stop_where_there_is_no_room() {
    let place = |ends| figures(WELL, ends, [24.0; 2], 36.0).map(|figure| figure.area.x.round());
    assert_eq!(place([0.4, 0.6]), [41.0 - 1.0 - 24.0, 61.0 + 1.0]);
    // At the well's edges, on the bar.
    assert_eq!(place([0.0, 1.0]), [1.0, 77.0]);
    assert_eq!(place([0.1, 0.9]), [1.0, 77.0]);
    // A narrow window at a limit has the other figure beside the room of the first.
    assert_eq!(place([0.0, 0.05]), [1.0, 37.0]);
    assert_eq!(place([0.95, 1.0]), [41.0, 77.0]);
}

/// Wherever the ends are, both figures stand on the control and off each other, and a small move of an end
/// moves neither by more.
#[test]
fn both_figures_always_show_and_neither_jumps() {
    for (widths, most) in [([24.0, 24.0], 36.0), ([50.0, 31.0], 50.0)] {
        let place = |low: i32, high: i32| {
            let ends = [low, high].map(|end| f64::from(end) / 200.0);
            figures(WELL, ends, widths, most).map(|figure| figure.area.x)
        };
        for low in 0..=200 {
            for high in low..=200 {
                let [first, second] = place(low, high);
                assert!(first >= 1.0 && first + widths[0] <= second + 0.01);
                assert!(second + widths[1] <= 101.01, "{low} {high}");
                for (to_low, to_high) in [(low + 1, high), (low, high + 1), (low + 1, high + 1)] {
                    if to_low > to_high || to_high > 200 {
                        continue;
                    }
                    let [near, far] = place(to_low, to_high);
                    let moved = (near - first).abs().max((far - second).abs());
                    assert!(moved <= 0.51, "{low} {high}: {moved}");
                }
            }
        }
    }
}

/// Two long numbers share the well: decimals go first, by how many digits there are and not by which.
#[test]
fn a_figure_too_long_for_its_half_loses_decimals_and_only_then_its_end() {
    assert_eq!(fitted("0.4831", 40.0), "0.4831");
    let decimals = |text: &str| fitted(text, 45.0).split_once('.').map(|(_, d)| d.len());
    assert!(decimals("18888.8888") < Some(4));
    assert_eq!(decimals("18888.8888"), decimals("11111.1111"));
    assert!(fitted("-123456789", 45.0).ends_with(ELLIPSIS));
    assert_eq!(most(WELL, 80.0), 50.0);
}

#[test]
fn the_thirds_fill_the_control_but_for_the_lines_between() {
    let [low, slide, high] = thirds(Size::new(98.0, 20.0));
    assert_eq!((low.x, low.width), (0.0, 32.0));
    assert_eq!((slide.x, slide.width), (33.0, 32.0));
    assert_eq!((high.x, high.width), (66.0, 32.0));
}

/// A number box over one figure leaves the other where it was: with the ends together at the top, low's
/// stands clear of high's.
#[test]
fn a_figure_under_a_box_keeps_its_room() {
    let span = |drawn| Span {
        ends: [1.0; 2],
        nudge: Nudge::NORMALIZED,
        clip: None,
        figures: ["1.00", "1.00"].map(Into::into),
        drawn,
        room: 36.0,
        moved: [None; 2],
    };
    let places = span([true; 2]).figure_places(WELL);
    assert_eq!(span([true, false]).figure_places(WELL), places);
    let [low, high] = places;
    assert!(low.area.x + low.area.width <= high.area.x);
    let over = high.area.center();
    assert_eq!(span([true; 2]).figure_at(WELL, over), Some(1));
    assert_eq!(span([true, false]).figure_at(WELL, over), None);
}

/// Each character takes the ink of what it stands on, and one over an end that of the well.
#[test]
fn a_figure_over_an_end_is_inked_by_what_is_under_it() {
    let text = || "0.4831".to_owned();
    let whole = width_kept("0.4831", face());
    let over = |bar: [f32; 2]| inked(text(), 10.0, bar);
    assert_eq!(over([0.0, 90.0]), [(text(), 10.0, true)]);
    assert_eq!(over([50.0, 90.0]), [(text(), 10.0, false)]);
    let cut = 10.0 + width_kept("0.4", face()) - 1.0;
    let parts = over([cut, 90.0]);
    let place = 10.0 + width_kept("0.4", face());
    assert_eq!(
        parts,
        [("0.4".into(), 10.0, false), ("831".into(), place, true)]
    );
    let ink = |bar| over(bar).iter().map(|part| part.2).collect::<Vec<_>>();
    assert_eq!(ink([0.0, 10.0 + whole - 1.0]), [true, false]);
}

/// What the span published.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Said {
    Change(Set),
    Release(Set),
    Took(Grip),
    Click(usize),
}

type Say<T> = fn(T) -> Said;
type Host = Hosted<Say<Set>, Say<Set>, Say<Grip>, Say<usize>, TestKey>;

/// A hand on a span from 0.3 to 0.7, whose figures aren't drawn.
struct Player {
    host: Host,
    state: <Host as Program<Said>>::State,
    /// Whether the app draws the span anew after each thing it is told.
    drawn: bool,
    /// Its presses are as far apart as the test makes them, however slow the machine.
    clock: Clock,
}

impl Player {
    fn new() -> Self {
        let kind = Span {
            ends: [0.3, 0.7],
            nudge: Nudge::NORMALIZED,
            clip: None,
            figures: ["0.30", "0.70"].map(Into::into),
            drawn: [false; 2],
            room: 36.0,
            moved: [None; 2],
        };
        let id = ControlId::action(View::Track, "span", ControlOwner::Track(TrackId(1)));
        let host = Hosted {
            control: Control::new(id, TestHelp::SurfaceNumber, kind),
            theme: crate::control::LIVE_DARK,
            focused: true,
            shift: false,
            live: true,
            on_change: Change as Say<Set>,
            on_release: Release as Say<Set>,
            on_grip: Took as Say<Grip>,
            on_figure: Click as Say<usize>,
        };
        Self {
            host,
            state: Default::default(),
            drawn: true,
            clock: Clock::new(),
        }
    }

    fn send(&mut self, event: &canvas::Event, cursor: mouse::Cursor) -> Option<Said> {
        self.clock.advance(EVENT);
        let action = self.host.update(&mut self.state, event, WELL, cursor);
        let said = action.and_then(|action| action.into_inner().0);
        // The app shows what it was told, as the face does.
        if self.drawn
            && let Some(Change(set) | Release(set)) = said
        {
            let ends = &mut self.host.control.kind.ends;
            match set {
                Low(low) => ends[0] = low,
                High(high) => ends[1] = high,
                Set::Slide { low, width } => *ends = [low, low + width],
                Set::Home => *ends = [0.0, 1.0],
            }
        }
        said
    }

    fn press(&mut self, x: f32) -> Option<Said> {
        self.send(&PRESS, at(x))
    }

    fn drag(&mut self, x: f32) -> Option<Said> {
        self.send(&moved(at(x)), at(x))
    }

    fn let_go(&mut self) -> Option<Said> {
        self.send(&LIFT, NOWHERE)
    }

    fn key(&mut self, name: Named, repeat: bool) -> Option<Said> {
        self.send(&key(name, NONE, repeat), NOWHERE)
    }

    /// A press on `grip` that is let go of at once.
    fn take(&mut self, grip: Grip) {
        let [low, high] = self.host.control.kind.ends.map(|end| 100.0 * end as f32);
        let x = match grip {
            Grip::Low => low,
            Grip::High => high,
            Grip::Slide => (low + high) / 2.0,
        };
        assert_eq!(self.press(x), Some(Took(grip)));
        assert_eq!(self.let_go(), None);
    }
}

/// `x` hundredths along the well.
fn at(x: f32) -> mouse::Cursor {
    mouse::Cursor::Available(Point::new(1.0 + x, 10.0))
}

/// Both ends from `low`, as far apart as they were.
fn slide(low: f64) -> Set {
    let width = 0.7 - 0.3;
    Set::Slide { low, width }
}

#[test]
fn a_press_says_what_it_took_and_a_drag_moves_that_as_much_as_the_pointer() {
    let mut span = Player::new();
    assert_eq!(span.press(28.0), Some(Took(Grip::Low)));
    assert_eq!(span.drag(38.0), Some(Change(Low(0.4))));
    // It stops at the other end, and turns round there with the pointer.
    assert_eq!(span.drag(90.0), Some(Change(Low(0.7))));
    assert_eq!(span.drag(95.0), None);
    assert_eq!(span.drag(75.0), Some(Change(Low(0.5))));
    assert_eq!(span.let_go(), Some(Release(Low(0.5))));
    assert_eq!(span.drag(10.0), None, "nothing is held any more");

    let mut span = Player::new();
    assert_eq!(span.press(70.0), Some(Took(Grip::High)));
    assert_eq!(span.drag(5.0), Some(Change(High(0.3))));
    assert_eq!(span.let_go(), Some(Release(High(0.3))));

    let mut span = Player::new();
    assert_eq!(span.press(50.0), Some(Took(Grip::Slide)));
    assert_eq!(span.drag(60.0), Some(Change(slide(0.4))));
    let Some(Change(Set::Slide { low, width })) = span.drag(150.0) else {
        panic!("a slide");
    };
    assert!((low + width - 1.0).abs() < 1e-9, "{low} {width}");
    assert_eq!(span.drag(-50.0), Some(Change(slide(0.0))));
    assert_eq!(span.let_go(), Some(Release(slide(0.0))));
}

#[test]
fn a_click_and_a_move_up_or_down_change_nothing_and_a_double_click_asks_for_the_defaults() {
    let mut span = Player::new();
    span.press(50.0);
    let up = mouse::Cursor::Available(Point::new(51.0, -40.0));
    assert_eq!(span.send(&moved(up), up), None);
    assert_eq!(span.let_go(), None);
    assert_eq!(span.press(50.0), Some(Release(Set::Home)));
    assert_eq!(span.drag(60.0), None);
}

/// Moves that come faster than the span is drawn each go on from the one before, not from what it shows.
#[test]
fn several_moves_between_draws_add_up_and_shift_makes_them_fine() {
    let mut span = Player::new();
    span.drawn = false;
    span.host.shift = true;
    span.press(50.0);
    assert_eq!(span.drag(58.0), Some(Change(slide(0.32))));
    span.send(&modifiers(NONE), NOWHERE);
    assert_eq!(span.drag(68.0), Some(Change(slide(0.42))));
    // Off the control and out of the chain's view the cursor levitates, and the drag goes on.
    let off = mouse::Cursor::Levitating(Point::new(1.0 + 78.0, 300.0));
    assert_eq!(span.send(&moved(off), off), Some(Change(slide(0.52))));
    span.send(&modifiers(SHIFT), NOWHERE);
    assert_eq!(span.drag(74.0), Some(Change(slide(0.51))));
    assert_eq!(span.let_go(), Some(Release(slide(0.51))));
}

#[test]
fn a_held_arrow_steps_what_the_last_press_took_and_is_one_gesture() {
    // Before any press that is low.
    let mut span = Player::new();
    span.drawn = false;
    assert_eq!(span.key(ArrowUp, true), None, "a repeat from elsewhere");
    assert_eq!(span.key(ArrowUp, false), Some(Change(Low(0.31))));
    assert_eq!(span.key(ArrowUp, true), Some(Change(Low(0.32))));
    let fine = span.send(&key(ArrowUp, SHIFT, true), NOWHERE);
    assert_eq!(fine, Some(Change(Low(0.3225))));
    // The other arrow goes on from there, and has the gesture.
    assert_eq!(span.key(ArrowDown, false), Some(Change(Low(0.3125))));
    assert_eq!(span.send(&key_up(ArrowUp), NOWHERE), None);
    let left = Some(Release(Low(0.3125)));
    assert_eq!(span.send(&key_up(ArrowDown), NOWHERE), left);
    assert_eq!(span.key(ArrowLeft, false), None, "no axis across");

    let mut span = Player::new();
    span.take(Grip::High);
    assert_eq!(span.key(ArrowDown, false), Some(Change(High(0.69))));
    span.send(&key_up(ArrowDown), NOWHERE);
    span.take(Grip::Slide);
    let Some(Change(Set::Slide { low, width })) = span.key(ArrowDown, false) else {
        panic!("a slide");
    };
    assert_eq!((low, width), (0.29, 0.69 - 0.3));

    // The width is the one there was as the key went down, whatever the steps of the arguments make of it.
    let mut span = Player::new();
    span.take(Grip::Slide);
    assert_eq!(span.key(ArrowUp, false), Some(Change(slide(0.31))));
    span.host.control.kind.ends = [0.3, 0.72];
    assert_eq!(span.key(ArrowUp, true), Some(Change(slide(0.32))));
    let left = Some(Release(slide(0.32)));
    assert_eq!(span.send(&key_up(ArrowUp), NOWHERE), left);

    // An end stops at the other, and a key that moves nothing still ends its gesture.
    let mut span = Player::new();
    span.host.control.kind.ends = [0.7, 0.7];
    assert_eq!(span.key(ArrowUp, false), None);
    let left = Some(Release(Low(0.7)));
    assert_eq!(span.send(&key_up(ArrowUp), NOWHERE), left);
}

#[test]
fn a_span_that_is_not_selected_takes_no_arrow_and_a_drag_takes_none_either() {
    let mut span = Player::new();
    span.host.focused = false;
    assert_eq!(span.key(ArrowUp, false), None);
    span.host.focused = true;
    span.key(ArrowUp, false);
    span.host.focused = false;
    assert_eq!(span.key(ArrowUp, true), Some(Release(Low(0.31))));
    span.host.focused = true;
    span.press(50.0);
    assert_eq!(span.key(ArrowUp, false), None);
    assert_eq!(span.send(&key_up(ArrowUp), NOWHERE), None);
}

#[test]
fn the_window_losing_focus_and_map_mode_coming_on_end_a_drag_and_a_held_arrow_where_they_are() {
    let ends: [fn(&mut Player) -> Option<Said>; 2] = [
        |span| span.send(&BLUR, NOWHERE),
        // Whatever the span hears next, which here is the pointer.
        |span| {
            span.host.live = false;
            let said = span.drag(90.0);
            span.host.live = true;
            said
        },
    ];
    for end in ends {
        let mut span = Player::new();
        span.press(50.0);
        span.drag(60.0);
        assert_eq!(end(&mut span), Some(Release(slide(0.4))));
        assert_eq!(span.drag(65.0), None, "nothing is held any more");
        let mut span = Player::new();
        span.key(ArrowUp, false);
        assert_eq!(end(&mut span), Some(Release(Low(0.31))));
        assert_eq!(span.send(&key_up(ArrowUp), NOWHERE), None);
        // A press that moved nothing ends with nothing said.
        span.press(50.0);
        assert_eq!(end(&mut span), None);
        assert_eq!(span.drag(65.0), None);
    }
    let mut span = Player::new();
    span.host.live = false;
    assert_eq!((span.press(50.0), span.key(ArrowUp, false)), (None, None));
}

#[test]
fn a_click_on_a_figure_asks_for_it_and_a_drag_from_there_plays_what_is_under_it() {
    let mut span = Player::new();
    span.host.control.kind.drawn = [true; 2];
    let figures = span.host.control.kind.figure_places(WELL);
    for (figure, grip) in [(0, Grip::Low), (1, Grip::High)] {
        let x = figures[figure].area.center_x() - 1.0;
        assert_eq!(span.press(x), Some(Took(grip)));
        assert_eq!(span.let_go(), Some(Click(figure)));
    }
    let mut span = Player::new();
    span.host.control.kind.drawn = [true; 2];
    let x = figures[0].area.center_x() - 1.0;
    span.press(x);
    assert_eq!(span.drag(x + 10.0), Some(Change(Low(0.4))));
    // Back where it began, it was a drag all the same.
    assert_eq!(span.drag(x), Some(Change(Low(0.3))));
    assert_eq!(span.let_go(), Some(Release(Low(0.3))));
}

/// A press may take the other end while the key is still down.
#[test]
fn a_held_arrow_keeps_the_end_it_began_on() {
    let mut span = Player::new();
    span.key(ArrowUp, false);
    assert_eq!(span.press(70.0), Some(Took(Grip::High)));
    let left = Some(Release(Low(0.31)));
    assert_eq!(span.send(&key_up(ArrowUp), NOWHERE), left);
    assert_eq!(span.drag(75.0), Some(Change(High(0.75))));
    span.let_go();
    // Still down after the press, it goes on with its own end, and the next one has what the press took.
    let mut span = Player::new();
    span.key(ArrowUp, false);
    span.take(Grip::High);
    assert_eq!(span.key(ArrowUp, true), Some(Change(Low(0.32))));
    let left = Some(Release(Low(0.32)));
    assert_eq!(span.send(&key_up(ArrowUp), NOWHERE), left);
    assert_eq!(span.key(ArrowUp, false), Some(Change(High(0.71))));
}

#[test]
fn a_click_with_a_tremor_asks_for_the_figure_and_past_that_every_step_counts() {
    let figure = || {
        let mut span = Player::new();
        span.host.control.kind.drawn = [true; 2];
        let x = span.host.control.kind.figure_places(WELL)[0]
            .area
            .center_x()
            - 1.0;
        span.press(x);
        (span, x)
    };
    let (mut span, x) = figure();
    assert_eq!(span.drag(x + 1.0), None);
    assert_eq!(span.let_go(), Some(Click(0)));
    assert_eq!(span.host.control.kind.ends, [0.3, 0.7]);
    let (mut span, x) = figure();
    assert_eq!(span.drag(x + 4.0), Some(Change(Low(0.3 + 0.04))));
    assert_eq!(span.drag(x + 3.0), Some(Change(Low(0.3 + 0.03))));
    assert_eq!(span.drag(x + 1.0), Some(Change(Low(0.31))));
    assert_eq!(span.let_go(), Some(Release(Low(0.31))));
    // Away and back is no click.
    let (mut span, x) = figure();
    let up = mouse::Cursor::Available(Point::new(1.0 + x, -40.0));
    assert_eq!(span.send(&moved(up), up), None);
    assert_eq!(span.let_go(), None);
}

/// Letting go of both would say both, so both are said: the key's own end, and at the next event the drag's.
#[test]
fn the_window_losing_focus_ends_a_drag_and_the_arrow_held_through_it() {
    let mut span = Player::new();
    span.key(ArrowUp, false);
    span.press(70.0);
    span.drag(80.0);
    assert_eq!(span.send(&BLUR, NOWHERE), Some(Release(Low(0.31))));
    assert_eq!(span.drag(90.0), Some(Release(High(0.7 + 0.1))));
    assert_eq!(span.drag(95.0), None, "nothing is held any more");
    assert_eq!(span.send(&key_up(ArrowUp), NOWHERE), None);
    assert_eq!(span.press(50.0), Some(Took(Grip::Slide)), "and it plays on");
    // Where the drag has what the key had, it says it all.
    let mut span = Player::new();
    span.key(ArrowUp, false);
    span.press(31.0);
    span.drag(41.0);
    assert_eq!(span.send(&BLUR, NOWHERE), Some(Release(Low(0.31 + 0.1))));
    assert_eq!(span.drag(90.0), None);
    assert_eq!(span.send(&key_up(ArrowUp), NOWHERE), None);
    // Map Mode coming on is no different.
    let mut span = Player::new();
    span.key(ArrowUp, false);
    span.press(70.0);
    span.drag(80.0);
    span.host.live = false;
    assert_eq!(span.drag(90.0), Some(Release(Low(0.31))));
    assert_eq!(span.drag(90.0), Some(Release(High(0.7 + 0.1))));
    assert_eq!(span.drag(95.0), None);
}

/// The slide's arrow has moved both ends and a drag of one says that one alone, so the arrow's own end goes first.
#[test]
fn a_drag_of_one_end_takes_it_from_an_arrow_held_on_the_slide_and_both_are_let_go_of() {
    let redraw = iced::window::Event::RedrawRequested(std::time::Instant::now());
    let redraw = canvas::Event::Window(redraw);
    for hurried in [false, true] {
        let mut span = Player::new();
        span.take(Grip::Slide);
        assert_eq!(span.key(ArrowUp, false), Some(Change(slide(0.31))));
        assert_eq!(span.press(31.0), Some(Took(Grip::Low)));
        assert_eq!(span.drag(31.0), None, "a press that moves nothing");
        assert_eq!(span.drag(36.0), Some(Release(slide(0.31))));
        // The drag's own change is said as the span is drawn anew, or with the end of a drag that is over by then.
        if !hurried {
            let there = at(36.0);
            assert_eq!(span.send(&redraw, there), Some(Change(Low(0.36))));
            assert_eq!(span.send(&redraw, there), None, "once");
        }
        assert_eq!(span.let_go(), Some(Release(Low(0.36))));
        assert_eq!(span.key(ArrowUp, true), None);
        assert_eq!(span.send(&key_up(ArrowUp), NOWHERE), None);
    }
}
