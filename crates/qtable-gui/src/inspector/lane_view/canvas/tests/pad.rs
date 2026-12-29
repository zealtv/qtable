//! A hand on the lane's points where they stand on the control at its left: every gesture by press,
//! move and release through the canvas into the app, as one undo step.
use super::several_numbers::{Hand, moving};
use super::*;
use crate::clip_shortcuts::Shortcut;
use crate::context_menu::Entry;
use crate::control::xy_pad::Room;
use crate::inspector::event_editor;
use crate::inspector::event_editor::menu::ContentCommand;
use crate::inspector::lane_kind::tests::{at, circle_and_line, ways};
use qtable_engine::model::Way;

pub(super) fn room(hand: &Hand) -> Room {
    let pad = hand.lane().layout(bounds().size()).picture.unwrap();
    Room::of(pad)
}

/// Where the place `x`, `y` of 0 to 100 is on the pad.
pub(super) fn on(hand: &Hand, [x, y]: [f64; 2]) -> (f32, f32) {
    let at = room(hand).point([x / 100.0, y / 100.0]);
    (at.x, at.y)
}

/// The way on the pad that is `x`, `y` hundredths of the ranges.
pub(super) fn way(hand: &Hand, [x, y]: [f64; 2]) -> (f32, f32) {
    let size = room(hand).size();
    let part = |by: f64, long: f32| (by / 100.0) as f32 * long;
    (part(x, size.width), -part(y, size.height))
}

pub(super) fn near(point: &Breakpoint, [x, y]: [f64; 2]) -> bool {
    (point.number(0) - x).abs() < 0.05 && (point.number(1) - y).abs() < 0.05
}

pub(super) fn chosen(hand: &Hand) -> Vec<usize> {
    hand.lane().lit(None)
}

/// Chooses the points at `places` with Shift.
fn choose(hand: &mut Hand, places: &[[f64; 2]]) {
    hand.click(on(hand, places[0]));
    hand.app.clip_view.editor.shift_down = true;
    for place in &places[1..] {
        hand.click(on(hand, *place));
    }
    hand.app.clip_view.editor.shift_down = false;
}

pub(super) fn key(
    named: Named,
    modifiers: iced::keyboard::Modifiers,
    repeat: bool,
) -> canvas::Event {
    use iced::keyboard::{Event, Location, key};
    let physical_key = key::Physical::Unidentified(key::NativeCode::Unidentified);
    canvas::Event::Keyboard(Event::KeyPressed {
        key: Key::Named(named),
        modified_key: Key::Named(named),
        physical_key,
        location: Location::Standard,
        modifiers,
        text: None,
        repeat,
    })
}

fn key_up(named: Named) -> canvas::Event {
    use iced::keyboard::{Event, Location, key};
    let physical_key = key::Physical::Unidentified(key::NativeCode::Unidentified);
    canvas::Event::Keyboard(Event::KeyReleased {
        key: Key::Named(named),
        modified_key: Key::Named(named),
        physical_key,
        location: Location::Standard,
        modifiers: iced::keyboard::Modifiers::NONE,
    })
}

pub(super) const NONE: iced::keyboard::Modifiers = iced::keyboard::Modifiers::empty();
const SHIFT: iced::keyboard::Modifiers = iced::keyboard::Modifiers::SHIFT;

pub(super) fn right_press() -> canvas::Event {
    canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
}

#[test]
fn a_point_dragged_on_the_pad_changes_its_place_and_no_time() {
    let mut hand = Hand::new(moving());
    let from = on(&hand, [60.0, 40.0]);
    let by = way(&hand, [15.0, 20.0]);
    let after = hand.once(|hand| {
        hand.event(&press(), from);
        assert_eq!(chosen(hand), [1], "the press chooses it");
        let to = (from.0 + by.0, from.1 + by.1);
        hand.event(&motion(to), to);
        // The rows draw what the release will leave.
        let lane = hand.lane();
        assert!(near(&lane.shown(&hand.state)[1], [75.0, 60.0]));
        hand.event(&release(), to);
        assert_eq!(chosen(hand), [1], "and it stays chosen");
    });
    assert!(near(&after[1], [75.0, 60.0]), "{:?}", after[1]);
    let mut expected = moving();
    for number in 0..2 {
        *expected[1].number_mut(number) = after[1].number(number);
    }
    assert_eq!(after, expected);
}

#[test]
fn a_drag_elsewhere_moves_the_chosen_point_from_where_it_is_and_shift_makes_it_fine() {
    let mut hand = Hand::new(moving());
    hand.click(on(&hand, [60.0, 40.0]));
    let empty = on(&hand, [30.0, 10.0]);
    let by = way(&hand, [-20.0, 20.0]);
    let after = hand.once(|hand| hand.drag(empty, by));
    assert!(near(&after[1], [40.0, 60.0]), "{:?}", after[1]);

    let mut hand = Hand::new(moving());
    hand.click(on(&hand, [60.0, 40.0]));
    hand.app.clip_view.editor.shift_down = true;
    let after = hand.once(|hand| hand.drag(empty, by));
    assert!(near(&after[1], [55.0, 45.0]), "{:?}", after[1]);

    // With none chosen there is nothing to move.
    let mut hand = Hand::new(moving());
    let revision = hand.app.project_revision();
    hand.drag(empty, by);
    assert_eq!(hand.app.project_revision(), revision);
}

#[test]
fn a_place_stops_at_the_ends_of_the_ranges_and_turns_round_with_the_hand() {
    let mut hand = Hand::new(moving());
    let from = on(&hand, [60.0, 40.0]);
    let after = hand.once(|hand| {
        hand.event(&press(), from);
        for to in [(from.0 + 900.0, from.1), (from.0 + 900.0 - 30.0, from.1)] {
            hand.event(&motion(to), to);
        }
        hand.event(&release(), (from.0 + 870.0, from.1));
    });
    let back = 100.0 - 100.0 * 30.0 / f64::from(room(&hand).size().width);
    assert!(near(&after[1], [back, 40.0]), "{:?} {back}", after[1]);
}

#[test]
fn clicks_on_points_choose_and_shift_adds_and_a_second_click_deletes_nothing() {
    let mut hand = Hand::new(moving());
    let revision = hand.app.project_revision();
    let first = on(&hand, [60.0, 40.0]);
    for _ in 0..3 {
        hand.click(first);
        assert_eq!(chosen(&hand), [1]);
    }
    choose(&mut hand, &[[60.0, 40.0], [10.0, 50.0]]);
    assert_eq!(chosen(&hand), [1, 3]);
    // Shift takes one out again, and a plain click on one of several leaves it alone.
    choose(&mut hand, &[[60.0, 40.0], [10.0, 50.0], [60.0, 40.0]]);
    assert_eq!(chosen(&hand), [3]);
    choose(&mut hand, &[[60.0, 40.0], [10.0, 50.0]]);
    hand.click(on(&hand, [10.0, 50.0]));
    assert_eq!(chosen(&hand), [3]);
    // A click away from every point leaves what is chosen.
    hand.click(on(&hand, [30.0, 10.0]));
    assert_eq!(chosen(&hand), [3]);
    assert_eq!(hand.app.project_revision(), revision, "none of it edits");
    let after = hand.once(|hand| event_editor::regions::shortcut(&mut hand.app, Shortcut::Delete));
    assert_eq!(after.len(), moving().len() - 1, "Delete takes it");
}

#[test]
fn a_double_click_on_the_path_adds_a_point_at_the_time_it_passes_there() {
    let line = vec![at(0, [10.0, 20.0]), at(1920, [90.0, 60.0]).curved(0.4)];
    let mut hand = Hand::new(line.clone());
    let before = [hand.line(0), hand.line(1)];
    let there = on(&hand, [50.0, 40.0]);
    let after = hand.once(|hand| {
        hand.click(there);
        assert_eq!(hand.points(), line, "one click adds none");
        hand.click(there);
        assert_eq!(chosen(hand), [1]);
    });
    assert_eq!(after.len(), 3);
    // Half way, though a grid step is 240.
    assert!(after[1].time.ticks().abs_diff(960) <= 4, "{:?}", after[1]);
    for (row, before) in before.iter().enumerate() {
        let pairs = before.iter().zip(hand.line(row));
        assert!(pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f64::max) < 0.3);
    }
    // Anywhere else it does nothing.
    let revision = hand.app.project_revision();
    let empty = on(&hand, [20.0, 80.0]);
    hand.click(empty);
    hand.click(empty);
    assert_eq!(hand.app.project_revision(), revision);
}

#[test]
fn several_points_move_as_one_figure_that_keeps_its_shape_at_an_edge() {
    let mut hand = Hand::new(moving());
    let places = [[60.0, 40.0], [80.0, 20.0], [10.0, 50.0]];
    choose(&mut hand, &places);
    assert_eq!(chosen(&hand), [1, 2, 3]);
    let inside = on(&hand, [45.0, 30.0]);
    let by = way(&hand, [60.0, 15.0]);
    let after = hand.once(|hand| {
        hand.drag(inside, by);
        assert_eq!(chosen(hand), [1, 2, 3], "they stay chosen");
    });
    // Twenty is all the room there is on the right.
    for (index, [x, y]) in (1..4).zip(places) {
        assert!(
            near(&after[index], [x + 20.0, y + 15.0]),
            "{:?}",
            after[index]
        );
        assert_eq!(after[index].time, moving()[index].time);
    }
    assert_eq!((&after[0], &after[4]), (&moving()[0], &moving()[4]));
}

#[test]
fn a_handle_of_the_box_stretches_the_figure_from_the_side_across() {
    let circle = circle_and_line()[..9].to_vec();
    let mut hand = Hand::new(circle.clone());
    // All but the last, which stands where the first does.
    let places: Vec<_> = circle[1..8]
        .iter()
        .map(|p| [p.number(0), p.number(1)])
        .collect();
    choose(&mut hand, &places);
    let figure = |hand: &Hand| {
        let lane = hand.lane();
        let places = lane.stand(room(hand), &lane.chosen.points, &chosen(hand));
        OneLane::figure(&places).unwrap()
    };
    let (_, handles) = figure(&hand);
    assert_eq!(handles.len(), 8);
    let handle = |hand: &Hand, side| {
        let (_, handles) = figure(hand);
        let (_, at) = handles.iter().find(|(of, _)| *of == side).unwrap();
        (at.x, at.y)
    };
    // The top one, down by half the height: an ellipse on the same foot.
    let (from, by) = (handle(&hand, [0, 1]), way(&hand, [0.0, -30.0]));
    let after = hand.once(|hand| {
        hand.drag(from, by);
        assert_eq!(chosen(hand).len(), 7);
    });
    for (now, was) in after[1..8].iter().zip(&circle[1..8]) {
        let y = 20.0 + (was.number(1) - 20.0) / 2.0;
        assert!(near(now, [was.number(0), y]), "{now:?} {y}");
        assert_eq!((now.time, now.way), (was.time, was.way));
    }
    assert_eq!((&after[0], &after[8]), (&circle[0], &circle[8]));

    // Two points in a level line have nothing to stretch upward.
    let mut hand = Hand::new(moving());
    choose(&mut hand, &[[50.0, 90.0], [90.0, 90.0]]);
    let (_, handles) = figure(&hand);
    let sides: Vec<_> = handles.iter().map(|(side, _)| *side).collect();
    assert_eq!(sides, [[-1, 0], [1, 0]]);
    // The left one past the right leaves a sliver that can be pulled out again.
    let from = handle(&hand, [-1, 0]);
    let after = hand.once(|hand| hand.drag(from, (900.0, 0.0)));
    assert!(near(&after[4], [89.0, 90.0]) && near(&after[5], [90.0, 90.0]));
}

#[test]
fn arrows_step_the_chosen_place_while_the_pad_has_the_keyboard_as_one_edit_a_hold() {
    let mut hand = Hand::new(moving());
    let still = (0.0, 0.0);
    hand.click(on(&hand, [60.0, 40.0]));
    let after = hand.once(|hand| {
        hand.event(&key(Named::ArrowRight, NONE, false), still);
        hand.event(&key(Named::ArrowRight, NONE, true), still);
        hand.event(&key(Named::ArrowDown, SHIFT, false), still);
        assert_eq!(hand.points(), moving(), "until they are let go");
        assert!(near(&hand.lane().shown(&hand.state)[1], [62.0, 39.75]));
        hand.event(&key_up(Named::ArrowRight), still);
        hand.event(&key_up(Named::ArrowDown), still);
        assert_eq!(chosen(hand), [1]);
    });
    assert!(near(&after[1], [62.0, 39.75]), "{:?}", after[1]);

    // A press in the rows gives the arrows back to the insert marker.
    let mut hand = Hand::new(moving());
    hand.click(on(&hand, [60.0, 40.0]));
    assert!(hand.lane().context.pad);
    hand.click(hand.on(0, 2880));
    assert_eq!(chosen(&hand), [4]);
    assert!(!hand.lane().context.pad);
    let lane = hand.lane();
    let pressed = key(Named::ArrowRight, NONE, false);
    assert!(send(&lane, &mut hand.state, &pressed, None).is_none());
    assert!(hand.state.hand.preview().is_none());
}

#[test]
fn escape_and_a_press_that_never_moves_leave_the_path() {
    let mut hand = Hand::new(moving());
    let revision = hand.app.project_revision();
    let from = on(&hand, [60.0, 40.0]);
    let to = (from.0 + 40.0, from.1);
    hand.event(&press(), from);
    hand.event(&motion(to), to);
    hand.event(&key(Named::Escape, NONE, false), to);
    assert_eq!(hand.lane().shown(&hand.state), moving());
    hand.event(&release(), to);
    hand.drag(from, (2.0, 0.0));
    assert_eq!(hand.app.project_revision(), revision);
}

#[test]
fn a_points_menu_makes_every_chosen_point_a_corner_or_smooth() {
    let mut hand = Hand::new(moving());
    choose(&mut hand, &[[60.0, 40.0], [10.0, 50.0]]);
    let right = right_press();
    let point = on(&hand, [10.0, 50.0]);
    hand.event(&right, point);
    let Some(crate::overlay::Overlay::Context(menu)) = &hand.app.overlay else {
        panic!("no menu");
    };
    let crate::context_menu::MenuTarget::Content(target) = menu.target.clone() else {
        panic!("another menu");
    };
    assert_eq!(chosen(&hand), [1, 3], "it keeps what is chosen");
    let entries = crate::context_menu::current_entries(&hand.app, menu.target.clone());
    let checked = |word: &str| {
        entries.iter().find_map(|entry| match entry {
            Entry::Command { label, checked, .. } if *label == word => Some(*checked),
            _ => None,
        })
    };
    // One of each: neither is checked.
    assert_eq!([checked("Corner"), checked("Smooth")], [Some(false); 2]);
    let after = hand.once(|hand| {
        let command = Action::ContentCommand(target.clone(), ContentCommand::Way(Way::Smooth));
        event_editor::handle(&mut hand.app, command);
        assert_eq!(chosen(hand), [1, 3]);
    });
    let mut expected = moving();
    for index in [1, 3] {
        expected[index].way = Way::Smooth;
    }
    assert_eq!(after, expected);
    assert_eq!(
        ways(&after)
            .iter()
            .filter(|way| **way == Way::Smooth)
            .count(),
        2
    );
    // Away from every point a right-click has nothing to say.
    let mut hand = Hand::new(moving());
    let empty = on(&hand, [30.0, 10.0]);
    hand.event(&right, empty);
    assert!(hand.app.overlay.is_none());
}

/// An open path of five points whose ends are far apart, all smooth.
fn open() -> Vec<Breakpoint> {
    let places = [
        [20.0, 30.0],
        [30.0, 70.0],
        [60.0, 80.0],
        [80.0, 40.0],
        [60.0, 10.0],
    ];
    let points = (0u64..).zip(places);
    points.map(|(i, p)| at(i * 960, p).smooth()).collect()
}

/// `from`'s place on the pad, and the way from there to `x`, `y` pixels right of and below `to`'s.
fn toward(hand: &Hand, from: &Breakpoint, to: &Breakpoint, off: (f32, f32)) -> [(f32, f32); 2] {
    let place = |point: &Breakpoint| on(hand, [point.number(0), point.number(1)]);
    let (from, to) = (place(from), place(to));
    [from, (to.0 - from.0 + off.0, to.1 - from.1 + off.1)]
}

#[test]
fn a_dragged_end_takes_the_place_of_the_other_end_and_a_smooth_path_closes() {
    for (end, other) in [(4, 0), (0, 4)] {
        let mut hand = Hand::new(open());
        // Four pixels off each way is within reach, and seven is not.
        let [from, by] = toward(&hand, &open()[end], &open()[other], (4.0, -4.0));
        let after = hand.once(|hand| {
            hand.event(&press(), from);
            let to = (from.0 + by.0, from.1 + by.1);
            hand.event(&motion(to), to);
            assert!(hand.state.hand.closed(), "seen before it is let go");
            hand.event(&release(), to);
            assert!(!hand.state.hand.closed());
        });
        let mut expected = open();
        expected[end] = expected[other].clone();
        expected[end].time = open()[end].time;
        assert_eq!(after, expected, "the very place, and nothing else");
        // It goes through that place without turning.
        let reader = hand.lane().chosen.row.lane.reader(&after);
        let read = |ticks: f64| reader.read(&after, ticks).unwrap();
        let (first, into, out) = (read(0.0), read(3839.0), read(1.0));
        for axis in 0..2 {
            let (arrives, leaves) = (first[axis] - into[axis], out[axis] - first[axis]);
            assert!((arrives - leaves).abs() < 1e-3, "{arrives} {leaves}");
            assert!(arrives.abs() > 5e-3);
        }
    }
}

#[test]
fn a_closed_end_lets_go_when_it_is_pulled_away_and_never_takes_with_command() {
    let mut hand = Hand::new(open());
    let [from, by] = toward(&hand, &open()[4], &open()[0], (0.0, 0.0));
    let to = |x: f32| (from.0 + by.0 + x, from.1 + by.1);
    let mut seen = Vec::new();
    let after = hand.once(|hand| {
        hand.event(&press(), from);
        for x in [20.0, 8.0, 10.0, -8.0, 12.0] {
            hand.event(&motion(to(x)), to(x));
            seen.push(hand.state.hand.closed());
        }
        hand.event(&release(), to(12.0));
    });
    assert_eq!(seen, [false, true, false, true, false]);
    let width = f64::from(room(&hand).size().width);
    let right = 20.0 + 12.0 / width * 100.0;
    assert!(near(&after[4], [right, 30.0]), "{:?}", after[4]);

    let mut hand = Hand::new(open());
    hand.app.clip_view.editor.command_down = true;
    let after = hand.once(|hand| hand.drag(from, (by.0 + 2.0, by.1)));
    let right = 20.0 + 2.0 / width * 100.0;
    assert!(near(&after[4], [right, 30.0]), "{:?}", after[4]);

    // Ends that stand together part again, and a press alone moves neither.
    let mut closed = open();
    closed[4] = closed[0].clone();
    closed[4].time = BeatTime(3840);
    let mut hand = Hand::new(closed.clone());
    let revision = hand.app.project_revision();
    hand.drag(on(&hand, [20.0, 30.0]), (4.0, 0.0));
    assert_eq!(hand.app.project_revision(), revision);
    let after = hand.once(|hand| hand.drag(on(hand, [20.0, 30.0]), (12.0, 0.0)));
    assert!(near(&after[4], [20.0 + 12.0 / width * 100.0, 30.0]));
    assert_eq!(after[..4], closed[..4]);
}

#[test]
fn only_the_two_ends_of_one_path_take_each_others_place() {
    // A point in the middle, brought to an end.
    let mut hand = Hand::new(open());
    let [from, by] = toward(&hand, &open()[2], &open()[0], (3.0, 0.0));
    let after = hand.once(|hand| hand.drag(from, by));
    assert_ne!(after[2].number(0), 20.0);

    // Several points, an end among them.
    let mut hand = Hand::new(open());
    choose(&mut hand, &[[60.0, 10.0], [80.0, 40.0]]);
    let [from, by] = toward(&hand, &open()[4], &open()[0], (3.0, 0.0));
    let after = hand.once(|hand| hand.drag(from, by));
    assert_ne!(after[4].number(0), 20.0);

    // A jump parts the lane into paths. The first of two points has no path to close, and the second's
    // ends are its own three points'.
    let lane = moving()[1..].to_vec();
    let mut hand = Hand::new(lane.clone());
    let [from, by] = toward(&hand, &lane[1], &lane[0], (3.0, 0.0));
    let after = hand.once(|hand| hand.drag(from, by));
    assert_ne!(after[1].number(0), 60.0);
    let mut hand = Hand::new(lane.clone());
    let [from, by] = toward(&hand, &lane[4], &lane[2], (3.0, 0.0));
    let after = hand.once(|hand| hand.drag(from, by));
    assert_eq!((after[4].number(0), after[4].number(1)), (10.0, 50.0));
    // Corners too, and the end keeps the way it is passed by.
    assert_eq!(after[4].way, Way::Plain);
}

#[test]
fn the_ends_of_a_path_take_hold_where_their_two_dots_touch() {
    // The lane's first point is drawn hollow, and larger: 5.5 to the outside of its line, and the other 3.5.
    let later = {
        let mut lane = vec![at(0, [90.0, 90.0]), at(480, [90.0, 80.0])];
        let path = open()
            .into_iter()
            .map(|p| at(480 + p.time.ticks() / 2, [p.number(0), p.number(1)]));
        lane.extend(path);
        lane
    };
    // A path after a jump begins with a dot like the others.
    for (lane, [end, other], touch) in [
        (open(), [4, 0], 9.0),
        (open(), [0, 4], 9.0),
        (later, [6, 2], 7.0),
    ] {
        for (off, closes) in [(touch - 0.5, true), (touch + 0.5, false)] {
            let mut hand = Hand::new(lane.clone());
            let [from, by] = toward(&hand, &lane[end], &lane[other], (off, 0.0));
            hand.event(&press(), from);
            let to = (from.0 + by.0, from.1 + by.1);
            hand.event(&motion(to), to);
            assert_eq!(
                hand.state.hand.closed(),
                closes,
                "{end} to {other}, {off} apart"
            );
        }
    }
}

#[test]
fn a_handle_at_the_pads_edge_is_taken_by_the_half_of_it_that_is_off_the_pad() {
    // The figure fills the pad, so its box stands on the edge all round.
    let full = vec![
        at(0, [0.0, 0.0]),
        at(1920, [100.0, 0.0]),
        at(2880, [100.0, 100.0]),
        at(3840, [0.0, 100.0]),
    ];
    let begin = || {
        let mut hand = Hand::new(full.clone());
        choose(
            &mut hand,
            &[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]],
        );
        hand
    };
    let pad = |hand: &Hand| hand.lane().layout(bounds().size()).picture.unwrap();
    let mut tried = 0;
    for side in [[1, 0], [1, 1], [1, -1], [0, 1], [0, -1], [-1, 0]] {
        let mut hand = begin();
        let lane = hand.lane();
        let places = lane.stand(room(&hand), &lane.chosen.points, &chosen(&hand));
        let (_, handles) = OneLane::figure(&places).unwrap();
        let (_, middle) = *handles.iter().find(|(of, _)| *of == side).unwrap();
        // The outermost of the square that is drawn round that middle.
        let from = (
            middle.x + 2.0 * f32::from(side[0]),
            middle.y - 2.0 * f32::from(side[1]),
        );
        if !Rectangle::with_size(bounds().size()).contains(Point::new(from.0, from.1)) {
            // Past the canvas itself nothing can be pressed.
            continue;
        }
        tried += 1;
        assert!(
            !pad(&hand).contains(Point::new(from.0, from.1)),
            "{side:?} is off the pad there"
        );
        let pointer = lane.mouse_interaction(&hand.state, bounds(), cursor(from));
        assert!(
            !matches!(
                pointer,
                mouse::Interaction::None | mouse::Interaction::Crosshair
            ),
            "{pointer:?}"
        );
        let by = (-40.0 * f32::from(side[0]), 40.0 * f32::from(side[1]));
        let after = hand.once(|hand| hand.drag(from, by));
        assert_eq!(chosen(&hand).len(), 4);
        assert_ne!(after, full, "{side:?}");
        // Draw Mode begins no stroke off the pad.
        let mut hand = begin();
        hand.app.clip_view.editor.draw.on = true;
        hand.event(&press(), from);
        assert!(!hand.state.hand.drawing());
    }
    assert!(tried >= 4, "{tried}");
}
