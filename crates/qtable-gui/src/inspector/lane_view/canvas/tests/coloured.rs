//! The lane of a colour: its strip and its rows under a hand, through the canvas into the app, and what
//! the lane sends afterwards.
use super::several_numbers::Hand;
use super::*;
use crate::inspector::event_editor;
use crate::inspector::lane_kind::tests::{glow, glowing, lit, red_orange_blue, ways};
use qtable_engine::model::{ColourModel, PickedColour, Way};

/// The strip goes by the number after the last row's.
const STRIP: usize = 3;
const POINTS: usize = 6;

fn on(points: Vec<Breakpoint>) -> Hand {
    let project = glowing(mixed_project(), (ColourModel::Rgb, 3), points);
    Hand::on_lane(project, glow("r"))
}

fn hand() -> Hand {
    on(red_orange_blue())
}

/// The middle of the strip at `ticks`.
fn strip(hand: &Hand, ticks: u64) -> (f32, f32) {
    let lane = hand.row(STRIP);
    let plot = lane.plot;
    (lane.x(BeatTime(ticks)), plot.top + plot.height / 2.0)
}

/// Red, green and blue as they are sent, at a comb of times that misses the points'.
fn sent(hand: &Hand) -> Vec<f64> {
    let (points, lane) = (hand.points(), hand.lane());
    let reader = lane.chosen.row.lane.reader(&points);
    let times = (30..3840).step_by(60).map(f64::from);
    let colours = times.filter_map(|ticks| reader.colour(&points, ticks));
    colours.flat_map(|colour| colour.rgb()).collect()
}

fn apart(then: &[f64], now: &[f64]) -> f64 {
    assert_eq!(then.len(), now.len());
    let pairs = then.iter().zip(now);
    pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f64::max)
}

#[test]
fn a_stem_on_the_strip_moves_its_point_in_time_alone_and_is_chosen_and_deleted_by_clicks() {
    let mut hand = hand();
    // A sixteenth to the right, and far up over the ruler: the colour stays.
    let (from, to) = (strip(&hand, 1440), strip(&hand, 1680));
    let after = hand.once(|hand| hand.drag(from, (to.0 - from.0, -30.0)));
    let mut expected = red_orange_blue();
    expected[1].time = BeatTime(1680);
    assert_eq!(after, expected);

    let mut hand = self::hand();
    let (at, revision) = (strip(&hand, 2880), hand.app.project_revision());
    hand.click(at);
    assert_eq!(hand.lane().point, Some(4));
    assert_eq!(hand.app.project_revision(), revision, "a click chooses");
    let after = hand.once(|hand| hand.click(at));
    assert_eq!(after.len(), POINTS - 1, "and a second one deletes");
    assert_eq!(after[4], red_orange_blue()[5]);
}

#[test]
fn a_click_on_the_strip_adds_a_point_and_the_colours_stay_as_they_were() {
    // In a fade, in a hold, and in the fade to white.
    for (ticks, segment) in [(720, 0), (1680, 1), (3360, 4)] {
        let mut hand = hand();
        let (before, at) = (sent(&hand), strip(&hand, ticks));
        let after = hand.once(|hand| hand.click(at));
        assert_eq!(after.len(), POINTS + 1, "at {ticks}");
        assert_eq!(after[segment + 1].time, BeatTime(ticks));
        assert_eq!(after[segment + 1].way, Way::Plain);
        let by = apart(&before, &sent(&hand));
        assert!(by < 0.02, "at {ticks}: {by}");
    }
}

#[test]
fn a_dot_dragged_in_a_row_changes_that_number_and_no_fade() {
    for number in 0..STRIP {
        let mut hand = hand();
        let from = hand.on(number, 2880);
        // The hue's row goes by the wheel's degrees; the other two are at their tops.
        let after = hand.once(|hand| hand.drag(from, (0.0, 12.0)));
        let mut expected = red_orange_blue();
        let value = after[4].number(number);
        assert!(value < expected[4].number(number), "{number}: {value}");
        *expected[4].number_mut(number) = value;
        assert_eq!(after, expected, "{number}");
    }
}

#[test]
fn a_stroke_on_the_hue_row_goes_as_drawn_and_says_which_fades_it_changed() {
    let mut hand = on(vec![
        lit(0, [300.0, 1.0, 1.0, 1.0], Way::Plain),
        lit(3840, [200.0, 1.0, 1.0, 1.0], Way::Plain),
    ]);
    hand.app.clip_view.editor.draw.on = true;
    let row = hand.row(0);
    let from = (row.x(BeatTime(960)), row.y(40.0));
    let to = (row.x(BeatTime(2400)), row.y(320.0));
    let after = hand.once(|hand| hand.drag(from, (to.0 - from.0, to.1 - from.1)));
    let wheel = |way: &Way| matches!(way, Way::WheelShort | Way::WheelLong);
    assert!(ways(&after).iter().any(wheel), "{after:?}");
    let said = hand.app.status.message().unwrap_or_default().to_string();
    assert!(said.contains("Wheel fade"), "{said}");
    // The drawn hues go up all the way, however far apart two points of them are.
    let row = hand.row(0);
    let drawn = (1000..2400).step_by(50).map(f64::from);
    let drawn: Vec<_> = drawn.filter_map(|ticks| row.line_at(ticks)).collect();
    assert!(drawn.windows(2).all(|p| p[0] <= p[1] + 1e-6), "{drawn:?}");
}

#[test]
fn draw_mode_paints_nothing_on_the_strip() {
    let mut hand = hand();
    hand.app.clip_view.editor.draw.on = true;
    let revision = hand.app.project_revision();
    let from = strip(&hand, 700);
    hand.drag(from, (90.0, 3.0));
    hand.click(from);
    assert_eq!(hand.app.project_revision(), revision);
    assert_eq!(hand.points(), red_orange_blue());
}

#[test]
fn the_strip_and_the_wheels_edge_take_no_room_from_a_sliders_lane() {
    let lane = lane_for(&mixed_project(), &argument("opacity", "value"));
    let layout = lane.layout(bounds().size());
    assert!(layout.strip.is_none());
    assert_eq!(layout.shown().count(), 1);
}

#[test]
fn a_hues_line_leaves_off_where_the_wheel_begins_again_and_a_cut_keeps_its_upright() {
    // Its strokes: how often the line begins anew.
    let strokes = |points: Vec<Breakpoint>, number| {
        let lane = on(points).lane();
        let row = lane.row_lane(bounds().size(), number);
        let path = lane
            .chosen
            .on(number)
            .polyline(row.points(), &row, None, (0.0, 3840.0));
        let events = path.raw().iter().map(|event| format!("{event:?}"));
        events.filter(|event| event.starts_with("Begin")).count()
    };
    let over = |way| {
        vec![
            lit(0, [350.0, 1.0, 1.0, 1.0], way),
            lit(3840, [10.0, 0.5, 1.0, 1.0], Way::Plain),
        ]
    };
    assert_eq!(strokes(over(Way::WheelShort), 0), 2, "over 360");
    assert_eq!(strokes(over(Way::WheelLong), 0), 1, "the other way");
    assert_eq!(strokes(over(Way::WheelShort), 1), 1, "saturation");
    // From 32 to 235 at one time.
    assert_eq!(strokes(red_orange_blue(), 0), 1);
}

#[test]
fn the_readout_and_the_rows_say_degrees_for_a_hue() {
    let lane = hand().lane();
    assert_eq!(lane.chosen.on(0).value_text(235.0), "235°");
    assert_eq!(lane.chosen.on(1).value_text(0.85), "0.85");
}

#[test]
fn the_lane_holds_what_the_surface_does_until_it_has_points() {
    let mut project = glowing(mixed_project(), (ColourModel::Rgb, 3), Vec::new());
    let blue = [0.0, 0.0, 1.0];
    hold(&mut project, blue);
    let mut hand = Hand::on_lane(project, glow("r"));
    assert_eq!(hand.lane().held, PickedColour::from_rgb(blue).numbers());
    // The first point, on the hue's row, is that colour.
    let row = hand.row(0);
    let at = (row.x(BeatTime(960)), row.y(240.0));
    let after = hand.once(|hand| hand.click(at));
    assert_eq!(after, [lit(960, [240.0, 1.0, 1.0, 1.0], Way::Plain)]);
}

#[test]
fn a_points_fields_are_the_colours_numbers_and_the_menus_ways_its_fades() {
    use crate::drafts::ClipField;
    let mut hand = hand();
    let track = TrackId(1);
    let stem = strip(&hand, 2880);
    hand.click(stem);
    for (number, (text, value)) in [("200", 200.0), ("0.5", 0.5), ("0.25", 0.25)]
        .iter()
        .enumerate()
    {
        let after = hand.once(|hand| {
            event_editor::commit_text(&mut hand.app, track, 0, ClipField::PointValue(number), text)
        });
        assert_eq!(after[4].number(number), *value);
        if hand.lane().point.is_none() {
            hand.click(stem);
        }
    }
    for way in [Way::Rgb, Way::WheelShort, Way::WheelLong, Way::Plain] {
        let after = hand.once(|hand| event_editor::choose_way(&mut hand.app, track, 0, way));
        assert_eq!(after[4].way, way);
        if hand.lane().point.is_none() {
            hand.click(stem);
        }
    }
}

#[test]
fn a_points_menu_offers_the_four_fades_and_checks_its_own() {
    use crate::context_menu::{Entry, MenuTarget, current_entries};
    let mut points = red_orange_blue();
    points[4].way = Way::WheelLong;
    let mut hand = on(points);
    let stem = strip(&hand, 2880);
    hand.click(stem);
    let right = canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right));
    hand.event(&right, stem);
    let Some(crate::overlay::Overlay::Context(menu)) = &hand.app.overlay else {
        panic!("no menu");
    };
    assert!(matches!(menu.target, MenuTarget::Content(_)));
    let entries = current_entries(&hand.app, menu.target.clone());
    let fades = ["Direct", "RGB", "Wheel short", "Wheel long"];
    let found: Vec<_> = (entries.iter())
        .filter_map(|entry| match entry {
            Entry::Command { label, checked, .. } => {
                let fade = fades.iter().find(|fade| *label == **fade)?;
                Some((*fade, *checked))
            }
            _ => None,
        })
        .collect();
    let expected = fades.map(|fade| (fade, fade == "Wheel long"));
    assert_eq!(found, expected);
}

#[test]
fn a_shape_on_an_empty_colours_row_starts_from_the_colour_that_is_held() {
    use crate::inspector::event_editor::shapes::Place;
    use qtable_engine::model::Shape;
    // A red at half brightness: hue 330, which no argument is, nor is its brightness the last one.
    let mut project = glowing(mixed_project(), (ColourModel::Rgb, 3), Vec::new());
    hold(&mut project, [0.5, 0.0, 0.25]);
    let mut hand = Hand::on_lane(project, glow("r"));
    let row = hand.row(2);
    let empty = (row.x(BeatTime(100)), row.plot.top + 4.0);
    hand.drag(empty, (150.0, 0.0));
    assert_eq!(hand.app.clip_view.editor.row, 2);
    let (key, revision) = (hand.key(), hand.app.project_revision());
    let shape = Action::InsertShape(key, revision, Shape::Triangle, Place::Selection);
    let after = hand.once(|hand| event_editor::handle(&mut hand.app, shape));
    assert!(!after.is_empty());
    assert!(
        after
            .iter()
            .all(|point| point.number(0) == 330.0 && point.number(1) == 1.0)
    );
    let ends = [after.first(), after.last()].map(|point| point.unwrap().number(2));
    assert_eq!(ends, [0.5; 2], "in from what is held, and back to it");
}

/// The Surface holds red, green and blue of `values`.
fn hold(project: &mut Project, values: [f64; 3]) {
    let entry = qtable_engine::model::EntryKey("glow".into());
    let mut devices = project.tracks[0].devices.iter_mut();
    let device = devices.find(|d| d.id == DeviceId(1)).unwrap();
    let surface = device.kind.surface_mut().unwrap();
    for (field, value) in ["r", "g", "b"].iter().zip(values) {
        let field = FieldKey((*field).into());
        surface.values.set_number(&entry, &field, value);
    }
}

#[test]
fn simplify_leaves_what_a_colours_lane_sends_as_it_was() {
    let hue = |time, hue| lit(time, [hue, 1.0, 1.0, 1.0], Way::Plain);
    let simplify = |points: Vec<Breakpoint>| {
        let mut hand = on(points);
        let lane = vec![lanes::Identity::Envelope(glow("r"))];
        let all = content::Selection::time(hand.key(), BeatTime(0)..BeatTime(0), lane);
        event_editor::handle(&mut hand.app, Action::Content(all));
        let then = sent(&hand);
        let simplify = Action::Simplify(hand.key(), hand.app.project_revision());
        event_editor::handle(&mut hand.app, simplify);
        let by = apart(&then, &sent(&hand));
        assert!(by < 0.02, "{by}");
        hand
    };
    // Yellow's hue is halfway from red's to green's, and Direct goes past it by a duller way.
    let points = vec![hue(0, 0.0), hue(960, 60.0), hue(1920, 120.0)];
    let hand = simplify(points.clone());
    assert_eq!(hand.points(), points);
    assert_eq!(hand.app.status.message(), Some("Nothing to simplify"));
    // A held colour needs its two ends alone.
    let held = vec![hue(0, 0.0), hue(960, 0.0), hue(1920, 0.0), hue(2880, 90.0)];
    let hand = simplify(held.clone());
    assert_eq!(hand.points(), [&held[..1], &held[2..]].concat());
}

#[test]
fn a_range_of_a_colours_lane_pasted_where_it_was_copied_changes_nothing() {
    use crate::clip_shortcuts::Shortcut;
    use event_editor::regions::shortcut;
    for way in [Way::Plain, Way::Rgb, Way::WheelShort, Way::WheelLong] {
        let points = vec![
            lit(0, [10.0, 1.0, 0.9, 1.0], way),
            lit(1920, [130.0, 0.7, 1.0, 1.0], way),
            lit(3840, [300.0, 1.0, 0.4, 1.0], Way::Plain),
        ];
        let mut hand = on(points.clone());
        for range in [480..960, 480..2880] {
            let lane = vec![lanes::Identity::Envelope(glow("r"))];
            let range = BeatTime(range.start)..BeatTime(range.end);
            let range = content::Selection::time(hand.key(), range, lane);
            event_editor::handle(&mut hand.app, Action::Content(range));
            shortcut(&mut hand.app, Shortcut::Copy);
            shortcut(&mut hand.app, Shortcut::Paste);
            assert_eq!(hand.points(), points, "{way:?}");
        }
    }
}

#[test]
fn a_stroke_in_the_hues_row_changes_only_the_fades_it_passes_over() {
    let point = |time, hue, way| lit(time, [hue, 1.0, 1.0, 1.0], way);
    let fades = vec![
        point(0, 0.0, Way::Rgb),
        point(1920, 120.0, Way::Plain),
        point(2880, 240.0, Way::Rgb),
        point(3840, 40.0, Way::Plain),
    ];
    // Into the last cell before a point, and out of the first one after it.
    for (from, to, kept) in [(1000, 1900, 1..4), (1930, 2860, 2..4)] {
        let mut hand = on(fades.clone());
        hand.app.clip_view.editor.draw.on = true;
        let row = hand.row(0);
        let from = (row.x(BeatTime(from)), row.y(300.0));
        let by = row.x(BeatTime(to)) - from.0;
        let after = hand.once(|hand| hand.drag(from, (by, 0.0)));
        assert_eq!(after[after.len() - kept.len()..], fades[kept], "{after:?}");
        let said = hand.app.status.message().unwrap_or_default().to_string();
        assert_eq!(said, "1 fade became a Wheel fade");
    }
    let mut hand = on(fades.clone());
    hand.app.clip_view.editor.draw.on = true;
    let row = hand.row(0);
    let from = (row.x(BeatTime(1930)), row.y(300.0));
    let by = row.x(BeatTime(2860)) - from.0;
    let after = hand.once(|hand| hand.drag(from, (by, 0.0)));
    assert_eq!(after[0], fades[0], "nor the fade before it");
}

/// How a lane goes through a point is a picked point's: a time selection's menu has no fades, on its points
/// or beside them.
#[test]
fn a_time_selections_menu_offers_no_fades() {
    use crate::context_menu::{Entry, MenuTarget, current_entries};
    let mut hand = hand();
    let lane = vec![lanes::Identity::Envelope(glow("r"))];
    let range = BeatTime(1440)..BeatTime(2880);
    let range = content::Selection::time(hand.key(), range, lane);
    event_editor::handle(&mut hand.app, Action::Content(range));
    let right = canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right));
    for time in [1440, 2400, 2880] {
        let at = strip(&hand, time);
        hand.event(&right, at);
        let Some(crate::overlay::Overlay::Context(menu)) = &hand.app.overlay else {
            panic!("no menu");
        };
        let MenuTarget::Content(target) = &menu.target else {
            panic!("another menu");
        };
        let clicked = event_editor::menu::Clicked::TimeSelection;
        assert_eq!(target.clicked, clicked, "{time}");
        let entries = current_entries(&hand.app, menu.target.clone());
        let fades = ["Direct", "RGB", "Wheel short", "Wheel long"];
        assert!(
            !entries.iter().any(
                |entry| matches!(entry, Entry::Command { label, .. } if fades.contains(label))
            )
        );
        hand.app.close_overlay();
    }
}
