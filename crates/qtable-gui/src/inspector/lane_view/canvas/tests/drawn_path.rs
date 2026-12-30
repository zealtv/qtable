//! The ways to get a whole figure into a path: a stroke on the pad in Draw Mode, and Insert Shape's
//! figures. Each goes through the canvas or the menu into the app, as one undo step.
use super::pad::{NONE, chosen, key, near, on, right_press, room, way};
use super::several_numbers::{Hand, moving};
use super::*;
use crate::context_menu::{Entry, MenuTarget, current_entries};
use crate::gesture_clock::test::Clock;
use crate::inspector::event_editor::menu::ContentTarget;
use crate::inspector::event_editor::{self, menu::ContentCommand};
use crate::inspector::lane_kind::tests::{at, ways};
use crate::overlay::Overlay;
use qtable_engine::model::{ColourModel, Figure, Shape, Way};

/// The pad's lane with Draw Mode on.
fn drawing(points: Vec<Breakpoint>) -> Hand {
    let mut hand = Hand::new(points);
    hand.app.clip_view.editor.draw.on = true;
    hand
}

/// Selects these ticks of the lane; a selection of no length is the insert marker.
fn select(hand: &mut Hand, ticks: std::ops::Range<u64>) {
    let lane = lanes::Identity::Envelope(hand.lane().chosen.target.clone());
    let range = BeatTime(ticks.start)..BeatTime(ticks.end);
    let selection = content::Selection::time(hand.key(), range, vec![lane]);
    event_editor::handle(&mut hand.app, Action::Content(selection));
}

/// A stroke through `places`, 250 ms from each to the next, let go on the last.
fn draw(hand: &mut Hand, clock: &Clock, places: &[[f64; 2]]) {
    hand.event(&press(), on(hand, places[0]));
    for place in &places[1..] {
        clock.advance(Duration::from_millis(250));
        let to = on(hand, *place);
        hand.event(&motion(to), to);
    }
    hand.event(&release(), on(hand, places[places.len() - 1]));
}

const CORNERS: [[f64; 2]; 5] = [
    [10.0, 10.0],
    [90.0, 10.0],
    [90.0, 90.0],
    [10.0, 90.0],
    [10.0, 30.0],
];

fn times(points: &[Breakpoint]) -> Vec<u64> {
    points.iter().map(|point| point.time.ticks()).collect()
}

#[test]
fn a_stroke_in_draw_mode_is_laid_over_the_time_selection_as_one_edit() {
    let clock = Clock::new();
    let mut hand = drawing(moving());
    select(&mut hand, 960..1920);
    let after = hand.once(|hand| {
        hand.event(&press(), on(hand, CORNERS[0]));
        for place in &CORNERS[1..] {
            clock.advance(Duration::from_millis(250));
            let to = on(hand, *place);
            hand.event(&motion(to), to);
        }
        assert_eq!(hand.points(), moving(), "until it is let go");
        let shown = hand.lane().shown(&hand.state).to_vec();
        hand.event(&release(), on(hand, CORNERS[4]));
        assert_eq!(
            hand.points(),
            shown,
            "what the canvas showed is what it writes"
        );
    });
    let stands =
        |point: &Breakpoint, time, place| point.time == BeatTime(time) && near(point, place);
    // The lane's own place, then a jump to the stroke: one point a sixteenth, and a jump back.
    assert!(near(&after[1], [60.0, 40.0]));
    for (index, place) in CORNERS.into_iter().enumerate() {
        let time = 960 + 240 * index as u64;
        assert!(
            stands(&after[2 + index], time, place),
            "{:?}",
            after[2 + index]
        );
    }
    assert_eq!(after[0], moving()[0]);
    assert_eq!(after[7..], moving()[3..], "the rest stays");
    // The selection stays, so that another try goes over the same stretch.
    let kept = hand.app.clip_view.editor.content.clone().unwrap();
    assert_eq!(kept.range, BeatTime(960)..BeatTime(1920));
}

#[test]
fn with_no_selection_a_stroke_runs_from_the_insert_marker_at_the_pace_of_the_hand() {
    let clock = Clock::new();
    let mut hand = drawing(moving());
    select(&mut hand, 2400..2400);
    // Half a second at 120 is a beat.
    let after = hand.once(|hand| draw(hand, &clock, &CORNERS[..3]));
    assert_eq!(
        times(&after),
        [
            0, 960, 1920, 1920, 2400, 2400, 2640, 2880, 3120, 3360, 3360, 3840
        ]
    );
    let drawn = [(5, CORNERS[0]), (7, CORNERS[1]), (9, CORNERS[2])];
    assert!(
        drawn
            .iter()
            .all(|(index, place)| near(&after[*index], *place))
    );

    // Half the tempo, half the ticks.
    let mut hand = drawing(moving());
    select(&mut hand, 2400..2400);
    let mut lane = hand.lane();
    lane.context.tempo = 60.0;
    let (from, to) = (on(&hand, CORNERS[0]), on(&hand, CORNERS[1]));
    send(&lane, &mut hand.state, &press(), Some(from));
    clock.advance(Duration::from_millis(500));
    let Some(Action::OnPad(action)) = send(&lane, &mut hand.state, &release(), Some(to)) else {
        panic!("a stroke");
    };
    let Action::Draw(Draw::Places { drawn, .. }) = *action else {
        panic!("a stroke");
    };
    assert_eq!(drawn.range, BeatTime(2400)..BeatTime(2881));
}

#[test]
fn a_stroke_on_an_empty_lane_starts_it_where_the_clip_starts() {
    let clock = Clock::new();
    let mut hand = drawing(vec![]);
    hand.app.clip_view.editor.content = None;
    let after = hand.once(|hand| draw(hand, &clock, &CORNERS[..3]));
    assert_eq!(times(&after), [0, 240, 480, 720, 960]);
}

#[test]
fn in_draw_mode_a_press_on_the_pad_moves_nothing_and_a_click_writes_nothing() {
    let _clock = Clock::new();
    let mut hand = Hand::new(moving());
    hand.click(on(&hand, [60.0, 40.0]));
    assert_eq!(chosen(&hand), [1]);
    hand.app.clip_view.editor.draw.on = true;
    let revision = hand.app.project_revision();
    let first = on(&hand, [60.0, 40.0]);
    hand.click(first);
    hand.click(first);
    assert_eq!(hand.app.project_revision(), revision);
    assert_eq!(chosen(&hand), [1], "nor does it choose");
    // Over a chosen point it still draws, from that point's time on.
    let by = way(&hand, [20.0, 20.0]);
    let after = hand.once(|hand| {
        hand.event(&press(), first);
        _clock.advance(Duration::from_millis(125));
        let to = (first.0 + by.0, first.1 + by.1);
        hand.event(&motion(to), to);
        assert!(hand.lane().ringed(&hand.state).is_empty());
        hand.event(&release(), to);
    });
    assert!(near(&after[1], [60.0, 40.0]), "{:?}", after[1]);
    assert_eq!(times(&after)[..5], [0, 960, 960, 1200, 1200]);
    assert!(near(&after[3], [80.0, 60.0]), "{:?}", after[3]);
    // With Draw Mode off again the same press moves the point.
    let mut hand = Hand::new(moving());
    let after = hand.once(|hand| hand.drag(first, by));
    assert_eq!(
        (times(&after), near(&after[1], [80.0, 60.0])),
        (times(&moving()), true)
    );
}

#[test]
fn a_stroke_is_held_to_the_pad_and_escape_drops_it() {
    let clock = Clock::new();
    let mut hand = drawing(moving());
    select(&mut hand, 0..480);
    let outside = [[50.0, 50.0], [180.0, 50.0], [180.0, 160.0]];
    let after = hand.once(|hand| {
        // `on` holds places to the pad: go past it by hand.
        let from = on(hand, outside[0]);
        hand.event(&press(), from);
        for place in &outside[1..] {
            clock.advance(Duration::from_millis(100));
            let by = way(hand, [place[0] - 50.0, place[1] - 50.0]);
            let to = (from.0 + by.0, from.1 + by.1);
            hand.event(&motion(to), to);
        }
        let by = way(hand, [130.0, 110.0]);
        hand.event(&release(), (from.0 + by.0, from.1 + by.1));
    });
    let drawn: Vec<_> = after.iter().filter(|p| p.time <= BeatTime(480)).collect();
    assert!(drawn.iter().any(|p| near(p, [100.0, 100.0])), "{drawn:?}");

    let revision = hand.app.project_revision();
    let (from, to) = (on(&hand, CORNERS[0]), on(&hand, CORNERS[1]));
    for stop in [
        key(Named::Escape, NONE, false),
        canvas::Event::Window(iced::window::Event::Unfocused),
        canvas::Event::Mouse(mouse::Event::CursorLeft),
    ] {
        hand.event(&press(), from);
        clock.advance(Duration::from_millis(300));
        hand.event(&motion(to), to);
        assert!(hand.state.hand.preview().is_some());
        hand.event(&stop, to);
        assert!(hand.state.hand.preview().is_none() && !hand.state.hand.down());
        hand.event(&release(), to);
    }
    assert_eq!(hand.app.project_revision(), revision);
}

#[test]
fn drawn_points_are_edited_like_any_others() {
    let clock = Clock::new();
    let mut hand = drawing(moving());
    select(&mut hand, 960..1920);
    draw(&mut hand, &clock, &CORNERS);
    hand.app.clip_view.editor.draw.on = false;
    // As the window does after the release.
    crate::gesture_steps::boundary(&mut hand.app);
    event_editor::reconcile(&mut hand.app);
    // The selection holds all it drew and not the lane's own place before it: a hand on one moves them, up to
    // the ranges' ends.
    let from = on(&hand, CORNERS[1]);
    let by = way(&hand, [-30.0, 5.0]);
    assert_eq!(chosen(&hand), [2, 3, 4, 5, 6]);
    let after = hand.once(|hand| hand.drag(from, by));
    for (point, [x, y]) in after[2..7].iter().zip(CORNERS) {
        assert!(near(point, [x - 10.0, y + 5.0]), "{point:?}");
    }
    // Clicked, it is chosen alone.
    crate::gesture_steps::boundary(&mut hand.app);
    let from = on(&hand, [80.0, 15.0]);
    hand.click(from);
    assert_eq!(chosen(&hand), [3]);
    let after = hand.once(|hand| hand.drag(from, by));
    assert!(near(&after[3], [50.0, 20.0]), "{:?}", after[3]);
    assert_eq!(after[3].time, BeatTime(1200));
}

/// The menu that a right-click opens there.
fn menu(hand: &mut Hand, at: (f32, f32)) -> (ContentTarget, Vec<Entry>) {
    hand.app.close_overlay();
    hand.event(&right_press(), at);
    let Some(Overlay::Context(open)) = &hand.app.overlay else {
        panic!("no menu");
    };
    let MenuTarget::Content(target) = open.target.clone() else {
        panic!("another menu");
    };
    let entries = current_entries(&hand.app, open.target.clone());
    (target, entries)
}

fn run(hand: &mut Hand, target: &ContentTarget, command: ContentCommand) {
    event_editor::handle(
        &mut hand.app,
        Action::ContentCommand(target.clone(), command),
    );
}

/// Lane space in `number`'s row at `ticks`, away from its line.
fn space(hand: &Hand, number: usize, ticks: u64) -> (f32, f32) {
    let (x, y) = hand.on(number, ticks);
    let row = hand.row(number).plot;
    let below = y + 30.0 < row.top + row.height;
    (x, if below { y + 25.0 } else { y - 25.0 })
}

#[test]
fn the_menu_says_what_a_figure_writes_and_which_row_a_shape_does() {
    let mut hand = Hand::new(moving());
    for (row, heading) in [(0, "Insert Shape: X only"), (1, "Insert Shape: Y only")] {
        let there = space(&hand, row, 3000);
        let (_, entries) = menu(&mut hand, there);
        let from = entries.iter().position(|e| matches!(e, Entry::Heading(_)));
        let words: Vec<_> = entries[from.unwrap()..]
            .iter()
            .take(12)
            .map(|entry| match entry {
                Entry::Heading(label) => *label,
                Entry::Command { label, .. } => label,
                _ => "another",
            })
            .collect();
        let figures = ["Insert Shape: X and Y", "Circle", "Line", "Figure of Eight"];
        assert_eq!(words[..4], figures);
        assert_eq!(words[4], heading);
        assert_eq!(words[5..], Shape::ALL.map(Shape::name));
    }
    // A colour takes no figure, and its shapes go to one of three rows.
    use crate::inspector::lane_kind::tests::{glow, glowing, red_orange_blue};
    let colours = glowing(mixed_project(), (ColourModel::Rgb, 3), red_orange_blue());
    let mut hand = Hand::on_lane(colours, glow("r"));
    for (row, heading) in [
        (0, "Insert Shape: Hue only"),
        (1, "Insert Shape: Sat only"),
        (2, "Insert Shape: Bri only"),
    ] {
        let there = space(&hand, row, 3000);
        assert_eq!(headings(&menu(&mut hand, there).1), [heading]);
    }
    // A slider has one number and the menu it had.
    let mut hand = Hand::on_lane(mixed_project(), argument("opacity", "value"));
    let there = space(&hand, 0, 3000);
    let (_, entries) = menu(&mut hand, there);
    assert_eq!(headings(&entries), ["Insert Shape"]);
}

fn headings(entries: &[Entry]) -> Vec<&'static str> {
    let heading = |entry: &Entry| match entry {
        Entry::Heading(label) => Some(*label),
        _ => None,
    };
    entries.iter().filter_map(heading).collect()
}

#[test]
fn a_figure_fills_the_time_selection_with_whole_points_as_one_edit() {
    for figure in Figure::ALL {
        let mut hand = Hand::new(moving());
        select(&mut hand, 2160..3120);
        let there = space(&hand, 0, 2600);
        let (target, _) = menu(&mut hand, there);
        let after = hand.once(|hand| run(hand, &target, ContentCommand::Figure(figure)));
        // The lane outside is as it was, and jumps to the figure and back.
        assert_eq!(after[..4], moving()[..4]);
        assert_eq!(after.last(), moving().last());
        let inside = &after[5..after.len() - 2];
        let (count, first) = match figure {
            Figure::Circle => (9, [50.0, 100.0]),
            Figure::Line => (2, [0.0, 0.0]),
            Figure::Eight => (17, [50.0, 100.0]),
        };
        assert_eq!(inside.len(), count, "{figure:?} {after:?}");
        assert!(near(&inside[0], first), "{figure:?}");
        assert_eq!(inside[0].time, BeatTime(2160));
        assert_eq!(inside[count - 1].time, BeatTime(3120));
        let way = if figure == Figure::Line {
            Way::Plain
        } else {
            Way::Smooth
        };
        assert!(ways(inside).iter().all(|now| *now == way), "{figure:?}");
    }
}

/// As the window does after a release.
fn settle(hand: &mut Hand) {
    crate::gesture_steps::boundary(&mut hand.app);
    event_editor::reconcile(&mut hand.app);
}

fn step(hand: &mut Hand, command: qtable_engine::engine::Command) {
    hand.app.engine.execute(command).unwrap();
    event_editor::reconcile(&mut hand.app);
}

/// Inserts over the time selection, by the menu that a right-click in it opens.
fn insert(hand: &mut Hand, command: ContentCommand) {
    let range = hand.app.clip_view.editor.content.clone().unwrap().range;
    let middle = (range.start.ticks() + range.end.ticks()) / 2 + 30;
    let there = space(hand, 0, middle);
    let (target, _) = menu(hand, there);
    run(hand, &target, command);
    settle(hand);
}

/// Where the handle on `side` of the box stands.
fn handle(hand: &Hand, side: [i8; 2]) -> (f32, f32) {
    let lane = hand.lane();
    let places = lane.stand(room(hand), &lane.chosen.points, &chosen(hand));
    let (_, handles) = OneLane::figure(&places).expect("a box");
    let (_, at) = handles.iter().find(|(of, _)| *of == side).unwrap();
    (at.x, at.y)
}

/// Pulls the top of the box down by three tenths of the pad.
fn pull(hand: &mut Hand) {
    let by = way(hand, [0.0, -30.0]);
    hand.drag(handle(hand, [0, 1]), by);
    settle(hand);
}

/// `points` made seven tenths as high, on the same foot.
fn lower(points: &[Breakpoint]) -> Vec<[f64; 2]> {
    let lowered = points.iter().map(|p| [p.number(0), p.number(1) * 0.7]);
    lowered.collect()
}

fn all_near(points: &[Breakpoint], places: &[[f64; 2]]) {
    assert_eq!(points.len(), places.len());
    for (point, place) in points.iter().zip(places) {
        assert!(near(point, *place), "{point:?} is not at {place:?}");
    }
}

#[test]
fn an_inserted_figure_is_sized_by_its_box_as_one_thing() {
    for figure in Figure::ALL {
        // Over a stretch, over the whole clip, and over one that ends on a jump of the lane's own.
        for range in [2160..3120, 0..3840, 960..1920] {
            let mut hand = Hand::new(moving());
            select(&mut hand, range.clone());
            insert(&mut hand, ContentCommand::Figure(figure));
            let made = hand.points();
            let held = chosen(&hand);
            let (first, last) = (held[0], held[held.len() - 1]);
            let count = match figure {
                Figure::Circle => 9,
                Figure::Line => 2,
                Figure::Eight => 17,
            };
            assert_eq!(held.len(), count, "{figure:?} {range:?} {made:?}");
            assert_eq!(made[first].time, BeatTime(range.start));
            assert_eq!(made[last].time, BeatTime(range.end));
            let after = hand.once(pull);
            all_near(&after[first..=last], &lower(&made[first..=last]));
            assert_eq!(after[..first], made[..first], "the lane before it stays");
            assert_eq!(after[last + 1..], made[last + 1..], "and after it");
            assert_eq!(chosen(&hand), held, "and it can be pulled again");
        }
    }
    // One grid step from a click is a figure too.
    let mut hand = Hand::new(moving());
    let there = space(&hand, 0, 2400);
    let (target, _) = menu(&mut hand, there);
    run(&mut hand, &target, ContentCommand::Figure(Figure::Circle));
    assert_eq!(chosen(&hand).len(), 9);
}

#[test]
fn a_shape_for_one_row_of_a_path_is_sized_as_one_thing_too() {
    let mut hand = Hand::new(moving());
    select(&mut hand, 2160..3120);
    insert(&mut hand, ContentCommand::Shape(Shape::Sine));
    let (made, held) = (hand.points(), chosen(&hand));
    let (first, last) = (held[0], held[held.len() - 1]);
    assert_eq!(made[last].time, BeatTime(3120));
    let after = hand.once(|hand| {
        let by = way(hand, [-30.0, 0.0]);
        hand.drag(handle(hand, [1, 0]), by);
    });
    assert!(after[last].number(0) < made[last].number(0) - 5.0);
    assert_eq!(after[..first], made[..first]);
    assert_eq!(after[last + 1..], made[last + 1..]);
}

#[test]
fn a_figure_moves_in_the_rows_as_one_thing() {
    let mut hand = Hand::new(moving());
    select(&mut hand, 2160..3120);
    insert(&mut hand, ContentCommand::Figure(Figure::Circle));
    pull(&mut hand);
    let (made, held) = (hand.points(), chosen(&hand));
    assert_eq!(held.len(), 9);
    let (first, last) = (held[0], held[held.len() - 1]);
    assert_eq!(made[last].time, BeatTime(3120));
    // Up in the row of y, where there is room.
    let from = hand.on(1, 2500);
    let after = hand.once(|hand| hand.drag(from, (0.0, -8.0)));
    let up = after[first].number(1) - made[first].number(1);
    assert!(up > 1.0, "{up}");
    let raised = made[first..=last].iter();
    let raised: Vec<_> = raised.map(|p| [p.number(0), p.number(1) + up]).collect();
    all_near(&after[first..=last], &raised);
    assert_eq!(after[..first], made[..first]);
    assert_eq!(after[last + 1..], made[last + 1..]);
    settle(&mut hand);
    // A sixteenth later, all of it.
    let from = hand.on(1, 2500);
    let along = hand.row(1).x(BeatTime(240)) - hand.row(1).x(BeatTime(0));
    let moved = hand.once(|hand| hand.drag(from, (along, 0.0)));
    let now: Vec<_> = chosen(&hand).iter().map(|i| moved[*i].clone()).collect();
    all_near(&now, &raised);
    let later = made[first..=last].iter().map(|p| p.time.ticks() + 240);
    assert_eq!(times(&now), later.collect::<Vec<_>>());
}

#[test]
fn a_right_click_on_any_point_of_a_figure_is_a_click_in_its_selection() {
    let mut hand = Hand::new(moving());
    select(&mut hand, 2160..3120);
    insert(&mut hand, ContentCommand::Figure(Figure::Circle));
    let held = chosen(&hand);
    // Its first and its last stand on one place, the last on top.
    let top = on(&hand, [50.0, 100.0]);
    let (target, _) = menu(&mut hand, top);
    assert_eq!(chosen(&hand), held);
    let after = hand.once(|hand| run(hand, &target, ContentCommand::Way(Way::Plain)));
    assert!(held.iter().all(|index| after[*index].way == Way::Plain));
    hand.app.close_overlay();
    settle(&mut hand);
    // Shift takes one out of it, and leaves the others chosen.
    hand.app.clip_view.editor.shift_down = true;
    hand.click(top);
    assert_eq!(chosen(&hand), held[..held.len() - 1]);
}

#[test]
fn an_undone_figure_leaves_a_time_selection_like_any_other() {
    use qtable_engine::engine::Command;
    let mut hand = Hand::new(moving());
    select(&mut hand, 960..1920);
    assert_eq!(chosen(&hand), [1]);
    insert(&mut hand, ContentCommand::Figure(Figure::Circle));
    let circle = chosen(&hand);
    assert_eq!(circle.len(), 9);
    assert_eq!(hand.points()[circle[8]].time, BeatTime(1920));
    pull(&mut hand);
    step(&mut hand, Command::Undo);
    assert_eq!(
        chosen(&hand),
        circle,
        "the pull undone, it is one thing still"
    );
    step(&mut hand, Command::Undo);
    assert_eq!(hand.points(), moving());
    assert_eq!(chosen(&hand), [1], "as before it");
    step(&mut hand, Command::Redo);
    assert_eq!(chosen(&hand), circle);
    // Another over it, taken back.
    insert(&mut hand, ContentCommand::Figure(Figure::Eight));
    assert_eq!(chosen(&hand).len(), 17);
    step(&mut hand, Command::Undo);
    assert_eq!(chosen(&hand), circle);
    // What is done after it is undone is on a plain time selection.
    step(&mut hand, Command::Undo);
    let from = hand.on(1, 960);
    hand.drag(from, (0.0, -8.0));
    settle(&mut hand);
    assert_eq!(chosen(&hand), [1]);
}

#[test]
fn copy_and_delete_take_a_figures_time_selection_as_any_other() {
    use crate::clip_shortcuts::Shortcut;
    for shortcut in [Shortcut::Copy, Shortcut::Delete] {
        let mut hand = Hand::new(moving());
        select(&mut hand, 2160..3120);
        insert(&mut hand, ContentCommand::Figure(Figure::Circle));
        let made = hand.points();
        let mut plain = Hand::new(made);
        select(&mut plain, 2160..3120);
        assert_ne!(chosen(&plain), chosen(&hand));
        for hand in [&mut hand, &mut plain] {
            event_editor::shortcut(&mut hand.app, shortcut);
        }
        assert_eq!(hand.points(), plain.points());
        let copied = |hand: &Hand| hand.app.clip_view.editor.clipboard.clone();
        assert_eq!(copied(&hand), copied(&plain));
    }
}

/// A slider's lane, a colour's and a span's, each with a line all the way.
fn lanes_without_a_path() -> [Hand; 3] {
    use crate::inspector::lane_kind::tests::{glow, glowing, place, red_orange_blue, spanned};
    let colours = glowing(mixed_project(), (ColourModel::Rgb, 3), red_orange_blue());
    let ends = vec![at(0, [20.0, 60.0]), at(3840, [30.0, 80.0])];
    [
        (mixed_project(), argument("opacity", "value")),
        (colours, glow("r")),
        (spanned(mixed_project(), ends), place("x")),
    ]
    .map(|(project, target)| Hand::on_lane(project, target))
}

/// Both ends of a time selection count as inside there, as in Live (decided 2026-12-30).
#[test]
fn a_shape_on_a_sliders_a_colours_or_a_spans_lane_keeps_its_last_point_chosen() {
    for mut hand in lanes_without_a_path() {
        select(&mut hand, 960..1920);
        insert(&mut hand, ContentCommand::Shape(Shape::Sine));
        let (made, held) = (hand.points(), chosen(&hand));
        let (first, last) = (held[0], held[held.len() - 1]);
        assert_eq!(held, (first..=last).collect::<Vec<_>>());
        // What leads into it and what leaves it stand beside its two ends.
        for (inside, outside) in [(first, first - 1), (last, last + 1)] {
            assert_eq!(made[inside].time, made[outside].time);
        }
        let ends = [made[first].time, made[last].time];
        assert_eq!(ends, [BeatTime(960), BeatTime(1920)]);
        // A right-click on the last point is one in the selection.
        let row = hand.row(0);
        let there = (row.x(BeatTime(1920)), row.y(made[last].number(0)));
        let (target, _) = menu(&mut hand, there);
        assert_eq!(target.clicked, event_editor::menu::Clicked::TimeSelection);
        assert_eq!(chosen(&hand), held);
    }
}

#[test]
fn a_drag_on_a_sliders_a_colours_or_a_spans_lane_moves_the_line_within_and_no_other() {
    for mut hand in lanes_without_a_path() {
        let (start, end) = (1300, 1700);
        select(&mut hand, start..end);
        let row = hand.row(0);
        let was = [start, end].map(|at| row.line_at(at as f64).unwrap());
        let from = hand.on(0, 1500);
        let after = hand.once(|hand| hand.drag(from, (0.0, 6.0)));
        let held = chosen(&hand);
        let (first, last) = (held[0], held[held.len() - 1]);
        let [near, far] =
            [(first, was[0]), (last, was[1])].map(|(at, was)| after[at].number(0) - was);
        assert!(near < 0.0 && (near - far).abs() < 1e-6, "{near} {far}");
        for (outside, was, at) in [(first - 1, was[0], start), (last + 1, was[1], end)] {
            assert_eq!(after[outside].time, BeatTime(at));
            assert!((after[outside].number(0) - was).abs() < 1e-6);
        }
        assert_eq!(after[first].time, BeatTime(start));
        assert_eq!(after[last].time, BeatTime(end));
    }
}

#[test]
fn from_a_point_or_the_marker_a_figure_fills_one_grid_step() {
    let mut hand = Hand::new(moving());
    let there = space(&hand, 0, 2400);
    let (target, _) = menu(&mut hand, there);
    let line = ContentCommand::Figure(Figure::Line);
    let after = hand.once(|hand| run(hand, &target, line));
    assert_eq!(times(&after)[4..8], [2400, 2400, 2640, 2640]);
}

#[test]
fn a_figure_on_an_empty_lane_leaves_the_stored_place_around_it() {
    let mut hand = Hand::new(vec![]);
    let held = hand.lane().held.clone();
    select(&mut hand, 960..1920);
    let place = event_editor::shapes::Place::Selection;
    let insert = |hand: &Hand, figure| {
        let revision = hand.app.project_revision();
        Action::InsertFigure(hand.key(), revision, figure, place.clone())
    };
    let circle = insert(&hand, Figure::Circle);
    let after = hand.once(|hand| event_editor::handle(&mut hand.app, circle));
    assert_eq!(after.len(), 11);
    for (end, time) in [(&after[0], 960), (&after[10], 1920)] {
        assert_eq!(end.time, BeatTime(time));
        assert!(end.numbers().eq(held.iter().copied()));
    }
}

#[test]
fn a_second_circle_goes_on_from_the_first_without_a_corner() {
    let mut hand = Hand::new(vec![at(0, [20.0, 20.0]), at(3840, [20.0, 20.0])]);
    for turn in [0..960, 960..1920] {
        select(&mut hand, turn);
        let revision = hand.app.project_revision();
        let place = event_editor::shapes::Place::Selection;
        let circle = Action::InsertFigure(hand.key(), revision, Figure::Circle, place);
        event_editor::handle(&mut hand.app, circle);
    }
    let after = hand.points();
    let there: Vec<_> = after.iter().filter(|p| p.time == BeatTime(960)).collect();
    assert_eq!(there.len(), 1, "{after:?}");
    assert_eq!(there[0].way, Way::Smooth);
    let reader = hand.lane().chosen.row.lane.reader(&after);
    let off = (0..1920).map(|tick| {
        let at = reader.read(&after, f64::from(tick)).unwrap();
        ((at[0] - 50.0).hypot(at[1] - 50.0) - 50.0).abs()
    });
    assert!(off.fold(0.0, f64::max) < 0.5);
}

#[test]
fn a_figure_goes_on_no_other_kind_of_lane() {
    use crate::inspector::lane_kind::tests::{glow, glowing, red_orange_blue};
    let colours = glowing(mixed_project(), (ColourModel::Rgb, 3), red_orange_blue());
    for (project, target) in [
        (mixed_project(), argument("opacity", "value")),
        (colours, glow("r")),
    ] {
        let mut hand = Hand::on_lane(project, target);
        select(&mut hand, 960..1920);
        let revision = hand.app.project_revision();
        let place = event_editor::shapes::Place::Selection;
        let circle = Action::InsertFigure(hand.key(), revision, Figure::Circle, place);
        event_editor::handle(&mut hand.app, circle);
        assert_eq!(hand.app.project_revision(), revision);
    }
}

#[test]
fn the_pencil_is_the_pointer_over_the_pad_in_draw_mode_alone() {
    let mut hand = Hand::new(moving());
    let there = cursor(on(&hand, [30.0, 30.0]));
    for draw in [false, true] {
        hand.app.clip_view.editor.draw.on = draw;
        let now = hand.lane().mouse_interaction(&hand.state, bounds(), there);
        assert_eq!(now == mouse::Interaction::Hidden, draw);
    }
}

#[test]
fn a_stroke_longer_than_the_clip_has_left_keeps_its_pace_and_says_its_end_was_left_out() {
    let said = |hand: &Hand| hand.app.status.message().unwrap_or_default().to_string();
    let clock = Clock::new();
    let mut hand = drawing(moving());
    // A quarter of a second is left, and the hand takes a whole one.
    select(&mut hand, 3360..3360);
    let after = hand.once(|hand| {
        hand.event(&press(), on(hand, CORNERS[0]));
        for (index, place) in CORNERS.into_iter().enumerate().skip(1) {
            clock.advance(Duration::from_millis(250));
            let to = on(hand, place);
            hand.event(&motion(to), to);
            let (stroke, _) = hand.state.hand.stroke().unwrap();
            assert_eq!(stroke.cut(), index > 1);
            // What the clip has room for, and from there what it hasn't.
            let [kept, rest] = stroke.trail();
            assert_eq!(rest.len(), if index > 1 { index } else { 0 });
            assert!(rest.first().is_none_or(|first| kept.last() == Some(first)));
        }
        assert!(!said(hand).contains("Select time"));
        hand.event(&release(), on(hand, CORNERS[4]));
    });
    let drawn: Vec<_> = after.iter().filter(|p| p.time > BeatTime(3360)).collect();
    assert_eq!(drawn.last().unwrap().time, BeatTime(3840));
    assert!(
        drawn
            .iter()
            .any(|p| p.time == BeatTime(3840) && near(p, CORNERS[1])),
        "{drawn:?}"
    );
    let words = said(&hand);
    assert!(
        words.contains("left out") && words.contains("Select time"),
        "{words}"
    );

    // Over a selection all of it fits, and one the clip has room for says nothing.
    for range in [2880..3840, 960..960] {
        let mut hand = drawing(moving());
        select(&mut hand, range);
        draw(&mut hand, &clock, &CORNERS);
        assert!(!said(&hand).contains("Select time"));
    }
    // From the clip's own end there is room for none of it.
    let mut hand = drawing(moving());
    select(&mut hand, 3840..3840);
    let revision = hand.app.project_revision();
    draw(&mut hand, &clock, &CORNERS);
    assert_eq!(hand.app.project_revision(), revision);
    assert!(said(&hand).contains("The clip ends where"));
    // A click there is no stroke.
    let mut hand = drawing(moving());
    select(&mut hand, 3840..3840);
    hand.click(on(&hand, CORNERS[0]));
    assert!(!said(&hand).contains("Select time"));
}

/// How far `after` goes from `before` outside `range`, in parts of the range of 0 to 100.
fn strays(hand: &Hand, [before, after]: [&[Breakpoint]; 2], range: std::ops::Range<u64>) -> f64 {
    let lane = &hand.lane().chosen.row.lane;
    let readers = [before, after].map(|points| (lane.reader(points), points));
    let outside = (0..3840_u64).filter(|tick| !(range.start..=range.end).contains(tick));
    let off = outside.map(|tick| {
        let [was, now] = readers
            .each_ref()
            .map(|(r, points)| r.read(points, tick as f64).unwrap());
        (was[0] - now[0]).hypot(was[1] - now[1]) / 100.0
    });
    off.fold(0.0, f64::max)
}

#[test]
fn a_figure_or_a_stroke_leaves_a_smooth_stretch_beside_it_bent() {
    // One bow over the clip, cut twice: each part that is left has no other point to bend by.
    let bow = vec![
        at(0, [10.0, 50.0]).smooth(),
        at(1920, [50.0, 90.0]).smooth(),
        at(3840, [90.0, 50.0]).smooth(),
    ];
    for range in [960..2880, 720..2400, 1680..3360] {
        let mut hand = Hand::new(bow.clone());
        select(&mut hand, range.clone());
        insert(&mut hand, ContentCommand::Figure(Figure::Circle));
        let after = hand.points();
        let off = strays(&hand, [&bow, &after], range.clone());
        assert!(off < 0.02, "{range:?}: {off}");
        assert_eq!(chosen(&hand).len(), 9, "the circle is one thing still");

        let clock = Clock::new();
        let mut hand = drawing(bow.clone());
        select(&mut hand, range.clone());
        let after = hand.once(|hand| {
            hand.event(&press(), on(hand, CORNERS[0]));
            clock.advance(Duration::from_millis(500));
            let to = on(hand, CORNERS[2]);
            hand.event(&motion(to), to);
            let shown = hand.lane().shown(&hand.state).to_vec();
            hand.event(&release(), to);
            assert_eq!(
                hand.points(),
                shown,
                "what the canvas showed is what it writes"
            );
        });
        let off = strays(&hand, [&bow, &after], range.clone());
        assert!(off < 0.02, "{range:?}: {off}");
    }
}
