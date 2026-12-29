use super::*;
use crate::control::meter::{BOX_HEIGHT, BOX_WIDTH};

const HIT: Form = Form::Hit { dotted: true };
const BARE_HIT: Form = Form::Hit { dotted: false };

fn the_box() -> Rectangle {
    Rectangle::with_size(Size::new(BOX_WIDTH, BOX_HEIGHT))
}

fn plan_of(forms: &[Form]) -> Plan {
    plan(PLOT_HEIGHT, forms)
}

fn lane(form: Form, sends: &[(f64, Look)]) -> Lane {
    let sends = sends.iter().map(|(at, look)| Send {
        at: *at,
        look: *look,
    });
    Lane {
        form,
        sends: sends.collect(),
        before: None,
    }
}

fn number(at: f32) -> Look {
    Look::Number {
        at,
        tone: Tone::Declared,
    }
}

fn points(numbers: &[f32]) -> Look {
    let mut points = Points::default();
    for (slot, at) in points.at.iter_mut().zip(numbers) {
        *slot = (*at, Tone::Declared);
        points.count += 1;
    }
    Look::Points(points)
}

/// The rectangles of `fill` as (column, row, width, height) in the plot.
fn cells(score: &Score, fill: Fill) -> Vec<[f32; 4]> {
    let plot = plot(the_box());
    let rects = drawn(score, fill).into_iter();
    rects
        .map(|r| [r.x - plot.x, r.y - plot.y, r.width, r.height])
        .collect()
}

fn score(now: f64, lanes: Vec<Lane>) -> Score {
    Score {
        now,
        lanes: lanes.into(),
        word: None,
    }
}

fn drawn(score: &Score, fill: Fill) -> Vec<Rectangle> {
    let pieces = pieces(the_box(), score).into_iter();
    pieces.filter(|p| p.fill == fill).map(|p| p.rect).collect()
}

/// Every place a plan gives out, as (top, height), top to bottom.
fn stacked(plan: &Plan) -> Vec<(i32, i32)> {
    let places = plan.colours.iter().chain(&plan.above);
    let mut places: Vec<_> = places.map(|p| (p.y, p.height)).collect();
    places.extend(plan.scale);
    // The line, with the rails of the other hits under it.
    let rails = (plan.hits.len() as i32 - 1).max(0) * RAIL;
    places.push((plan.line, 1 + rails));
    places.extend(plan.below.iter().map(|p| (p.y, p.height)));
    places.extend(plan.switches.iter().map(|p| (p.y, p.height)));
    places
}

// ---- the plan ----

#[test]
fn the_line_stands_at_one_height_while_both_sides_have_room() {
    for forms in [
        &[][..],
        &[HIT],
        &[Form::Number],
        &[Form::Colour, Form::Number, HIT, Form::Switch],
        &[Form::Number, Form::Number, Form::Number, Form::Number],
    ] {
        assert_eq!(plan_of(forms).line, 37, "{forms:?}");
    }
    // Five numbers at a comfortable 8 need 40: it goes down just far enough, and for eight to the floor.
    assert_eq!(plan_of(&[Form::Number; 5]).line, 40);
    assert_eq!(plan_of(&[Form::Number; 8]).line, 64);
    // Nine can't be comfortable wherever it stands, and at the least they fit above its own height.
    assert_eq!(plan_of(&[Form::Number; 9]).line, 37);
}

#[test]
fn a_few_lanes_are_tall_and_hug_the_line() {
    let plan = plan_of(&[Form::Number, Form::Number]);
    let places: Vec<_> = plan.above.iter().map(|p| (p.lane, p.y, p.height)).collect();
    assert_eq!(
        places,
        [(0, 5, 16), (1, 21, 16)],
        "16 at the most, down to 37"
    );
}

#[test]
fn a_drum_track_s_scale_takes_the_whole_space_above_the_line() {
    assert_eq!(plan_of(&[HIT]).scale, Some((0, 37)));
    assert_eq!(plan_of(&[HIT, BARE_HIT]).scale, Some((0, 37)));
    assert_eq!(plan_of(&[BARE_HIT]).scale, None, "no number, no scale");
    let beside = plan_of(&[Form::Number, HIT]).scale;
    assert_eq!(beside, Some((23, 14)), "14 at the most beside another lane");
}

#[test]
fn order_is_by_kind_and_then_by_the_table() {
    let forms = [
        Form::Switch,
        Form::Other,
        Form::Pad,
        HIT,
        Form::Number,
        Form::Colour,
        Form::Number,
        Form::Span,
        Form::Group,
        Form::Flood,
        Form::Word,
    ];
    let plan = plan_of(&forms);
    let lanes = |places: &[Place]| places.iter().map(|p| p.lane).collect::<Vec<_>>();
    assert_eq!(lanes(&plan.colours), [5]);
    assert_eq!(lanes(&plan.above), [9, 8, 7, 4, 6]);
    assert_eq!(plan.hits, [3]);
    assert_eq!(lanes(&plan.below), [2, 1]);
    assert_eq!(lanes(&plan.switches), [0]);
}

#[test]
fn sixteen_of_a_kind_fit_and_nothing_overlaps_or_leaves_the_plot() {
    // Sixteen addresses, of any two kinds in any proportion, and "other".
    let kinds = [
        Form::Colour,
        Form::Number,
        Form::Group,
        HIT,
        Form::Pad,
        Form::Switch,
    ];
    for a in 0..=16 {
        for (first, second) in (0..6).flat_map(|f| (0..6).map(move |s| (f, s))) {
            let mut forms = vec![kinds[first]; a];
            forms.extend(vec![kinds[second]; 16 - a]);
            forms.push(Form::Other);
            let plan = plan_of(&forms);
            let mut edge = 0;
            for (y, height) in stacked(&plan) {
                assert!(y >= edge && height >= 1, "{forms:?}: {plan:?}");
                edge = y + height;
            }
            assert!(edge <= 65, "{forms:?}: {plan:?}");
            let above = plan.colours.len() + plan.above.len();
            let given = [above, plan.below.len(), plan.hits.len()];
            let given = given.iter().sum::<usize>() + plan.switches.len();
            assert_eq!(given, 17, "every address has a place");
        }
    }
    let sixteen = plan_of(&[Form::Number; 16]);
    assert!(sixteen.above.iter().all(|p| p.height == 4));
    assert_eq!(sixteen.line, 64);
}

#[test]
fn the_hits_dots_go_before_any_lane_is_cut_and_their_ticks_stay() {
    let mut forms = vec![Form::Number; 15];
    forms.push(HIT);
    let plan = plan_of(&forms);
    assert_eq!(plan.scale, None);
    assert_eq!(plan.hits, [15]);
    assert!(plan.above.iter().all(|p| p.height == 4));
}

#[test]
fn a_box_of_another_height_keeps_the_proportions() {
    for height in [40.0, 65.0, 98.0, 130.0] {
        let forms = [Form::Colour, Form::Number, HIT, Form::Switch];
        let plan = plan(height, &forms);
        let share = plan.line as f32 / height;
        assert!((share - 37.0 / 65.0).abs() < 0.03, "{height}: {plan:?}");
        let (y, tall) = *stacked(&plan).last().unwrap();
        assert_eq!((y + tall) as f32, height, "switches stand on the floor");
    }
}

// ---- time ----

#[test]
fn a_message_lands_in_its_column_and_the_columns_move_together() {
    let count = 94;
    let sent = [10.0, 10.013, 10.4, 11.111, 11.7];
    let gaps = |now: f64| -> Vec<i32> {
        let columns = Columns { now, count };
        sent.windows(2)
            .map(|p| columns.x(p[1]) - columns.x(p[0]))
            .collect()
    };
    let first = gaps(11.75);
    for step in 0..60 {
        assert_eq!(gaps(11.75 + f64::from(step) * 0.0071), first);
    }
    let now = Columns { now: 11.7, count };
    assert_eq!(now.x(11.7), 93, "now is the last column");
    assert_eq!(now.x(12.0), 93, "and so is anything later");
    assert_eq!(now.x(9.7), -1, "two seconds back has just left");
}

#[test]
fn a_run_holds_to_the_next_message_and_no_further_than_the_gap() {
    let columns = Columns {
        now: 2.0,
        count: 94,
    };
    let sends = [(0.5, 'a'), (0.6, 'a'), (0.7, 'b'), (1.5, 'c')];
    let runs = runs(columns, NUMBER_GAP, sends.into_iter());
    let x = |at| columns.x(at);
    let run = |from, to, look| Run { from, to, look };
    assert_eq!(
        runs,
        [
            run(x(0.5), x(0.7), 'a'),
            run(x(0.7), x(0.7) + 1, 'b'),
            run(x(1.5), x(1.5) + 1, 'c'),
        ]
    );
}

#[test]
fn the_newest_message_holds_to_the_edge_while_it_is_fresh_and_the_last_in_a_column_wins() {
    let runs_at = |now: f64, sends: &[(f64, char)]| {
        runs(
            Columns { now, count: 94 },
            NUMBER_GAP,
            sends.iter().copied(),
        )
    };
    assert_eq!(runs_at(5.1, &[(5.0, 'a')])[0].to, 94);
    let stale = runs_at(5.2, &[(5.0, 'a')])[0];
    assert_eq!(stale.to, stale.from + 1);
    let both = runs_at(5.0, &[(5.0, 'a'), (5.001, 'b')]);
    assert_eq!(both.iter().map(|r| r.look).collect::<String>(), "b");
}

// ---- the picture ----

#[test]
fn a_number_s_ribbon_is_as_thick_as_it_is_large() {
    let thickness = |at: f32| {
        let lanes = vec![lane(Form::Number, &[(1.0, number(at))])];
        let rects = drawn(&score(1.0, lanes), Fill::Value);
        let top = rects.iter().map(|r| r.y).fold(f32::MAX, f32::min);
        let foot = rects.iter().map(|r| r.y + r.height).fold(0.0, f32::max);
        foot - top
    };
    assert_eq!(
        thickness(0.0),
        1.0,
        "still there at the bottom of its range"
    );
    assert_eq!(thickness(0.5), 8.0);
    assert_eq!(thickness(1.0), 15.0, "the lane but for the gap under it");
}

#[test]
fn an_undeclared_number_is_grey_and_a_negative_one_darker() {
    let with = |tone| {
        let look = Look::Number { at: 0.5, tone };
        score(1.0, vec![lane(Form::Number, &[(1.0, look)])])
    };
    let fills = |tone| -> Vec<Fill> {
        let pieces = pieces(the_box(), &with(tone)).into_iter();
        pieces.map(|p| p.fill).filter(|f| *f != Fill::Ink).collect()
    };
    assert!(fills(Tone::Declared).iter().all(|f| *f == Fill::Value));
    assert!(fills(Tone::Bare).iter().all(|f| *f == Fill::Mid));
    assert!(fills(Tone::Negative).iter().all(|f| *f == Fill::Dim));
}

#[test]
fn a_stray_is_a_stem_with_a_pip_for_each_digit_and_the_ribbon_stops_for_it() {
    let sends = [
        (1.0, number(0.5)),
        (1.1, Look::Stray { digits: 5 }),
        (1.2, number(0.5)),
    ];
    let score = score(1.2, vec![lane(Form::Number, &sends)]);
    let pale = drawn(&score, Fill::Pale);
    let (stem, pips): (Vec<_>, Vec<_>) = pale.into_iter().partition(|r: &Rectangle| r.width == 1.0);
    assert_eq!(stem.len(), 1);
    assert_eq!(stem[0].height, 15.0, "the height of its lane");
    assert_eq!(pips.len(), 5);
}

#[test]
fn a_colour_is_a_stripe_of_itself_over_a_rule_and_only_at_the_top() {
    let red = Look::Colour([1.0, 0.0, 0.0]);
    let score = score(
        1.0,
        vec![lane(Form::Colour, &[(0.9, red)]), lane(Form::Number, &[])],
    );
    let stripe = drawn(&score, Fill::Sent([1.0, 0.0, 0.0]));
    let plot = plot(the_box());
    assert_eq!(stripe.len(), 1);
    assert_eq!((stripe[0].y, stripe[0].height), (plot.y, 4.0));
    let rule = drawn(&score, Fill::Dim);
    assert_eq!((rule[0].y, rule[0].height), (plot.y + 4.0, 1.0));
    assert_eq!(
        rule[0].width, plot.width,
        "the whole way, whatever was sent"
    );
}

#[test]
fn a_hit_ticks_on_the_line_and_its_numbers_stand_over_it() {
    let look = points(&[0.0, 1.0]);
    let score = score(1.0, vec![lane(HIT, &[(1.0, look)])]);
    let plot = plot(the_box());
    let line = plot.y + 37.0;
    let marks: Vec<_> = drawn(&score, Fill::Ink)
        .into_iter()
        .filter(|r| r.width == 2.0)
        .map(|r| (r.y - line, r.height))
        .collect();
    let right = drawn(&score, Fill::Ink)
        .iter()
        .map(|r| r.x + r.width)
        .fold(0.0, f32::max);
    assert_eq!(right, plot.x + plot.width);
    assert_eq!(
        marks,
        [(-3.0, 2.0), (-36.0, 2.0), (-1.0, 3.0)],
        "nothing at the line, everything at the top of the scale, and the tick across the line"
    );
}

#[test]
fn other_event_addresses_tick_on_rails_under_the_line() {
    let lanes = vec![lane(BARE_HIT, &[(1.0, points(&[]))]); 3];
    let line = plot(the_box()).y + 37.0;
    let marks: Vec<_> = drawn(&score(1.0, lanes), Fill::Ink)
        .into_iter()
        .filter(|r| r.width == 2.0)
        .map(|r| r.y - line)
        .collect();
    assert_eq!(marks, [-1.0, 2.0, 5.0]);
}

#[test]
fn a_switch_is_a_box_for_as_long_as_it_was_on() {
    let boxes = |was_on: bool, sends: &[(f64, bool)]| -> Vec<(f32, f32)> {
        let sends: Vec<_> = sends
            .iter()
            .map(|(at, on)| (*at, Look::Switch(*on)))
            .collect();
        let mut lane = lane(Form::Switch, &sends);
        lane.before = Some(Look::Switch(was_on));
        let x = plot(the_box()).x;
        let boxes = drawn(&score(2.0, vec![lane]), Fill::Pale).into_iter();
        boxes.map(|r| (r.x - x, r.x + r.width - x)).collect()
    };
    let at = |t: f64| {
        let columns = Columns {
            now: 2.0,
            count: 94,
        };
        columns.x(t) as f32
    };
    assert_eq!(boxes(false, &[]), []);
    assert_eq!(
        boxes(true, &[]),
        [(0.0, 94.0)],
        "on since before the window"
    );
    assert_eq!(boxes(true, &[(1.0, false)]), [(0.0, at(1.0))]);
    assert_eq!(boxes(false, &[(1.0, true)]), [(at(1.0), 94.0)]);
    assert_eq!(
        boxes(false, &[(0.5, true), (0.8, true), (1.0, false)]),
        [(at(0.5), at(1.0))],
        "turned on again while on is one box"
    );
}

#[test]
fn the_line_is_there_when_nothing_else_is() {
    let pieces = pieces(the_box(), &Score::default());
    assert_eq!(pieces.len(), 1);
    assert_eq!(pieces[0].rect.width, 94.0);
    assert_eq!(pieces[0].rect.y, plot(the_box()).y + 37.0);
}

#[test]
fn a_group_is_a_dot_for_each_number_held_to_the_next_message() {
    let both = points(&[0.0, 1.0]);
    // Two messages that say the same are still two.
    let lanes = vec![lane(Form::Group, &[(0.8, both), (1.0, both)])];
    let marks = cells(&score(1.0, lanes), Fill::Value);
    let (dots, holds): (Vec<_>, Vec<_>) = marks.into_iter().partition(|m| m[3] == 2.0);
    assert_eq!(dots.len(), 4);
    let mut rows: Vec<_> = dots.iter().map(|d| d[1]).collect();
    rows.dedup();
    assert_eq!(rows[..2], [34.0, 21.0], "the foot of its lane, and the top");
    assert!(
        holds.iter().all(|h| h[3] == 1.0) && holds.len() == 2,
        "{holds:?}"
    );
}

#[test]
fn a_span_is_a_window_between_its_ends_whichever_way_round_they_came() {
    let window = |ends| {
        let score = score(1.0, vec![lane(Form::Span, &[(1.0, Look::Span(ends))])]);
        (cells(&score, Fill::Edge), cells(&score, Fill::Value))
    };
    let (edges, wash) = window([0.0, 1.0]);
    assert_eq!(edges, [[93.0, 21.0, 1.0, 1.0], [93.0, 35.0, 1.0, 1.0]]);
    assert_eq!(wash, [[93.0, 22.0, 1.0, 13.0]]);
    assert_eq!(window([1.0, 0.0]), (edges, wash));
    let (edges, wash) = window([0.5, 0.5]);
    assert_eq!((edges.len(), wash.len()), (1, 0), "no width, one line");
}

#[test]
fn a_flood_is_a_faint_dot_a_cell_however_many_land_in_it() {
    let sends = [
        (1.0, points(&[0.0, 1.0])),
        (1.001, points(&[0.0, 1.0])),
        (1.002, points(&[0.5])),
    ];
    for form in [Form::Flood, Form::Other] {
        let grain = cells(&score(1.002, vec![lane(form, &sends)]), Fill::Ink);
        let grain: Vec<_> = grain.into_iter().filter(|m| m[2] == 1.0).collect();
        assert_eq!(grain.len(), 3, "{form:?}: {grain:?}");
    }
}

#[test]
fn a_pad_is_two_lines_and_its_face_shows_where_it_is() {
    let at = |xy| lane(Form::Pad, &[(1.0, Look::Pad(xy))]);
    // Alone below the line, its lane is 19 high from row 38, and its face 18 across.
    let handle = |xy| cells(&score(1.0, vec![at(xy)]), Fill::Pale)[0];
    assert_eq!(handle([0.0, 0.0]), [77.0, 52.0, 3.0, 3.0]);
    assert_eq!(handle([1.0, 1.0]), [90.0, 39.0, 3.0, 3.0]);
    // The lines stop before the face.
    let early = lane(Form::Pad, &[(0.0, Look::Pad([1.0, 0.0]))]);
    let score_of = |lane: Lane| score(0.5, vec![lane]);
    let x = cells(&score_of(early.clone()), Fill::Value)[0];
    let y = cells(&score_of(early), Fill::Edge)[0];
    assert_eq!((x[1], x[3]), (38.0, 2.0), "X at the top, two thick");
    assert_eq!((y[1], y[3]), (54.0, 1.0), "Y at the foot, one thick");
    let long: Vec<_> = (0..60)
        .map(|n| (f64::from(n) / 30.0, Look::Pad([0.5, 0.5])))
        .collect();
    let long = score(2.0, vec![lane(Form::Pad, &long)]);
    let ends = cells(&long, Fill::Edge)
        .iter()
        .map(|m| m[0] + m[2])
        .fold(0.0, f32::max);
    assert_eq!(ends, 74.0);
}

#[test]
fn a_pad_s_line_joins_the_rows_it_goes_between() {
    let sends = [
        (0.0, Look::Pad([0.0, 0.0])),
        (0.1, Look::Pad([0.0, 1.0])),
        (0.2, Look::Pad([0.0, 0.0])),
    ];
    let lanes = cells(&score(0.2, vec![lane(Form::Pad, &sends)]), Fill::Edge);
    let rises: Vec<_> = lanes.iter().filter(|m| m[3] > 1.0).collect();
    assert!(
        rises.iter().all(|m| m[2] == 1.0 && m[3] == 16.0),
        "{lanes:?}"
    );
}

#[test]
fn a_pad_s_handle_stays_where_it_was_left_and_dims() {
    let mut quiet = lane(Form::Pad, &[]);
    quiet.before = Some(Look::Pad([0.0, 0.0]));
    let score = score(9.0, vec![quiet]);
    assert_eq!(cells(&score, Fill::Pale), [] as [[f32; 4]; 0]);
    assert_eq!(cells(&score, Fill::Mid), [[77.0, 52.0, 3.0, 3.0]]);
}

#[test]
fn a_thin_pad_has_its_lines_and_no_face() {
    let pad = lane(Form::Pad, &[(1.0, Look::Pad([0.5, 0.5]))]);
    let score = score(1.0, vec![pad; 8]);
    assert!(plan_of(&[Form::Pad; 8]).below.iter().all(|p| p.height < 10));
    assert_eq!(cells(&score, Fill::Face), [] as [[f32; 4]; 0]);
    assert!(!cells(&score, Fill::Value).is_empty());
}

#[test]
fn a_word_is_a_flag_on_the_line_and_is_written_clear_of_the_fault_cell() {
    let said = lane(Form::Word, &[(1.0, Look::Said)]);
    let mut score = score(1.5, vec![said]);
    let flag = cells(&score, Fill::Pale);
    assert_eq!(flag.len(), 2);
    assert_eq!(flag[0][1] + flag[0][3], 36.0, "it stands on the line");
    // The longest text the feed keeps, in the widest letters.
    use qtable_engine::meter::{Arg, LastArgs};
    let text = [qtable_engine::sent::OscType::String("m".repeat(40))];
    let Arg::Text(text) = LastArgs::of(&text).shown()[0] else {
        panic!("text")
    };
    score.word = Some(Word { at: 1.0, text });
    let written = |score: &Score, fill| -> Vec<Rectangle> {
        let above = plot(the_box()).y;
        drawn(score, fill)
            .into_iter()
            .filter(|r| r.y < above)
            .collect()
    };
    let cell = fault_cell(the_box());
    let white = written(&score, Fill::Pale);
    assert!(white.len() > 100);
    assert!(white.iter().all(|r| r.y >= 1.0 && r.x + r.width <= cell.x));
    // In a narrow box it stops before the cell, after a whole letter.
    let narrow = Rectangle::with_size(Size::new(40.0, BOX_HEIGHT));
    let cell = fault_cell(narrow);
    let above = plot(narrow).y;
    for piece in pieces(narrow, &score).iter().filter(|p| p.rect.y < above) {
        assert!(piece.rect.x + piece.rect.width <= cell.x, "{piece:?}");
    }
    let left = plot(narrow).x + 1.0;
    let ends = pieces(narrow, &score)
        .into_iter()
        .filter(|p| p.rect.y < above);
    let end = ends
        .map(|p| p.rect.x + p.rect.width - left)
        .fold(0.0, f32::max);
    assert_eq!(end % 4.0, 3.0, "{end}");
    score.now = 3.0;
    assert_eq!(written(&score, Fill::Pale), [], "grey after a second");
    assert!(!written(&score, Fill::Mid).is_empty());
    score.now = 1.0 + WORD_SHOWS;
    assert_eq!(written(&score, Fill::Mid), [], "and gone after a while");
}

#[test]
fn everything_stays_inside_the_plot_whatever_the_box_and_the_moment() {
    let looks = [
        (Form::Colour, Look::Colour([0.2, 0.4, 0.6])),
        (Form::Number, number(1.0)),
        (Form::Number, Look::Stray { digits: u8::MAX }),
        (HIT, points(&[f32::MAX, -1.0, 0.5, 1.0])),
        (Form::Group, points(&[f32::MAX, -1.0, 0.5, 1.0])),
        (Form::Flood, points(&[f32::MAX, -1.0, 0.5, 1.0])),
        (Form::Span, Look::Span([-9.0, 9.0])),
        (Form::Pad, Look::Pad([-9.0, 9.0])),
        (Form::Other, points(&[])),
        (Form::Word, Look::Said),
        (Form::Switch, Look::Switch(true)),
    ];
    let times = [-1e9, -2.5, -0.1, 0.0, 0.5, 1.0, 99.0];
    let lanes = |copies: usize| -> Vec<Lane> {
        let one = looks.iter().map(|(form, look)| {
            let sends: Vec<_> = times.iter().map(|t| (*t, *look)).collect();
            lane(*form, &sends)
        });
        let one: Vec<_> = one.collect();
        one.iter()
            .cycle()
            .take(copies * looks.len())
            .cloned()
            .collect()
    };
    for size in [
        Size::new(BOX_WIDTH, BOX_HEIGHT),
        Size::new(27.0, 72.0),
        Size::new(40.0, 20.0),
        Size::new(3.0, 3.0),
        Size::new(0.0, 0.0),
    ] {
        for copies in 1..=3 {
            let bounds = Rectangle::new(Point::new(7.0, 9.0), size);
            let plot = plot(bounds);
            for piece in pieces(bounds, &score(1.0, lanes(copies))) {
                let r = piece.rect;
                assert!(
                    r.x >= plot.x
                        && r.y >= plot.y
                        && r.x + r.width <= plot.x + plot.width
                        && r.y + r.height <= plot.y + plot.height
                        && r.width >= 1.0
                        && r.height >= 1.0,
                    "{size:?}: {piece:?}"
                );
            }
        }
    }
}

#[test]
fn a_strip_that_sends_nowhere_is_grey_and_keeps_its_colours_under_a_veil() {
    for theme in [&crate::control::LIVE_DARK, &crate::control::LIVE_LIGHT] {
        let inks = Inks::of(theme);
        let sent = Fill::Sent([1.0, 0.0, 0.0]);
        let ink = theme.text_disabled;
        assert_eq!(inks.colour(Fill::Value, ink, true), theme.display_guide);
        assert_eq!(inks.colour(Fill::Value, ink, false), theme.value_arc);
        let (veiled, clear) = (inks.colour(sent, ink, true), inks.colour(sent, ink, false));
        assert_eq!(clear, Color::from_rgb(1.0, 0.0, 0.0));
        assert!(veiled.r < 0.5 && veiled.r > veiled.g + 0.2, "{veiled:?}");
    }
}

/// Each ink has to be told from the well it is drawn on, which stays dark in every theme.
#[test]
fn every_ink_reads_on_the_well_in_every_theme() {
    let light = |c: Color| {
        let part = |v: f32| {
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b)
    };
    for theme in [&crate::control::LIVE_DARK, &crate::control::LIVE_LIGHT] {
        let inks = Inks::of(theme);
        let well = light(theme.meter_background);
        for (fill, least) in [
            (Fill::Ink, 4.5),
            (Fill::Value, 4.5),
            (Fill::Mid, 4.5),
            (Fill::Pale, 4.5),
            (Fill::Dim, 3.0),
        ] {
            let ink = light(inks.colour(fill, theme.orange_vu_meter, false));
            let contrast = (ink + 0.05) / (well + 0.05);
            assert!(contrast >= least, "{fill:?}: {contrast}");
        }
    }
}
