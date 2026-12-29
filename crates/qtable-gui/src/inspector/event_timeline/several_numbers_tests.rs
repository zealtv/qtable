//! A control's one lane in Overview: both its lines in one row, each taking the hand where it is
//! nearest, and its values and the picture of its path in the header.
use super::*;
use crate::inspector::lane_kind::tests::{at, place, placed};
use crate::inspector::lane_model::tests::mixed_project;
use iced::widget::canvas::Program;
use qtable_engine::model::{ArgumentRef, Breakpoint, ClipId, Project, TrackId};

fn moving() -> Vec<Breakpoint> {
    vec![
        at(0, [20.0, 80.0]),
        at(1920, [60.0, 40.0]).smooth(),
        at(3840, [10.0, 90.0]),
    ]
}

/// Overview with the lane at the row returned.
fn overview() -> (Timeline, usize) {
    overview_of(placed(mixed_project(), moving()), place("x"))
}

/// Overview of the first clip of `project`, with the lane of `target` at the row returned.
fn overview_of(project: Project, target: ArgumentRef) -> (Timeline, usize) {
    let clip = project.clip(TrackId(1), 0).unwrap().clone();
    let model = LaneModel::build(&project, TrackId(1), &clip);
    let row = model
        .rows
        .iter()
        .position(|row| matches!(&row.kind, RowKind::Envelope(lane) if lane.target == target));
    let timeline = Timeline {
        theme: crate::control::LIVE_DARK,
        playhead: None,
        lane_playheads: vec![],
        context: Context {
            held: model.held(&project, &[]),
            ..Context::default()
        },
        live: model.live(&project, &[]),
        model: model.into(),
        envelope: None,
        point: None,
        clip: clip.into(),
        key: ClipKey {
            track: TrackId(1),
            slot: 0,
            id: ClipId(1),
            epoch: 0,
        },
        lane: None,
        selected: None,
        grid: Grid::Sixteenth,
        signature: TimeSignature::default(),
        part: Part::Lanes,
    };
    (timeline, row.unwrap())
}

fn bounds() -> Rectangle {
    Rectangle::new(Point::ORIGIN, Size::new(558.0, 500.0))
}

fn send(timeline: &Timeline, state: &mut State, event: mouse::Event, at: Point) -> Option<Action> {
    let cursor = mouse::Cursor::Available(at);
    let action = timeline.update(state, &canvas::Event::Mouse(event), bounds(), cursor);
    match action?.into_inner().0 {
        Some(Message::Timeline(action)) => Some(action),
        _ => None,
    }
}

const LEFT: mouse::Button = mouse::Button::Left;

#[test]
fn the_row_is_as_high_as_a_sliders_and_named_for_the_control() {
    let (timeline, row) = overview();
    let shown = &timeline.model.rows[row];
    assert_eq!(
        shown.height,
        crate::inspector::event_timeline_math::ENVELOPE_LANE_HEIGHT
    );
    assert_eq!(shown.name, "Position");
    let rows = timeline.model.rows.iter();
    let own = rows.filter(|r| r.name.starts_with("Position")).count();
    assert_eq!(own, 1);
    let lane = timeline.envelope(row).unwrap();
    assert_eq!(lane.values_text(&[50.0, 82.0]), "50.00 82.00");
}

#[test]
fn each_line_takes_the_hand_where_it_is_and_moves_its_own_number() {
    let (timeline, row) = overview();
    let layout = timeline.layout(bounds());
    for number in 0..2 {
        let lane = timeline.number_lane(row, number, &layout).unwrap();
        let point = &moving()[1];
        let from = Point::new(lane.x(point.time), lane.y(point.number(number)));
        let to = Point::new(from.x, from.y - 6.0);
        let mut state = State::default();
        assert!(
            send(
                &timeline,
                &mut state,
                mouse::Event::ButtonPressed(LEFT),
                from
            )
            .is_none()
        );
        let moved = mouse::Event::CursorMoved { position: to };
        send(&timeline, &mut state, moved, to);
        let release = send(
            &timeline,
            &mut state,
            mouse::Event::ButtonReleased(LEFT),
            to,
        );
        let Some(Action::SetPoints(target, points, Some(1))) = release else {
            panic!("a drag commits the whole points: {release:?}");
        };
        assert_eq!(target.target, place("x"));
        let mut expected = moving();
        let value = points[1].number(number);
        assert!(value > point.number(number) + 10.0);
        *expected[1].number_mut(number) = value;
        assert_eq!(points, expected);
    }
}

#[test]
fn a_press_beside_both_lines_chooses_time_in_the_whole_lane() {
    let (timeline, row) = overview();
    let layout = timeline.layout(bounds());
    let lane = timeline.number_lane(row, 0, &layout).unwrap();
    // Half way along, x is near 40 and y near 60; the row's foot is far from both.
    let at = Point::new(lane.x(BeatTime(960)), lane.y(0.0));
    let action = send(
        &timeline,
        &mut State::default(),
        mouse::Event::ButtonPressed(LEFT),
        at,
    );
    let Some(Action::OnRow(_, action)) = action else {
        panic!("the row pressed goes with it: {action:?}");
    };
    let Action::Content(selection) = *action else {
        panic!("a press on empty space chooses time");
    };
    let lane = super::super::event_editor::lanes::Identity::Envelope(place("x"));
    assert_eq!(selection.lanes, [lane]);
}

#[test]
fn the_picture_of_the_path_breaks_at_a_jump() {
    use crate::inspector::lane_kind::tests::circle_and_line;
    let (timeline, row) = overview();
    let row = &timeline.envelope(row).unwrap().row;
    assert_eq!(row.runs(&moving(), BeatTime(3840)).len(), 1);
    let runs = row.runs(&circle_and_line(), BeatTime(3840));
    assert_eq!(runs.len(), 2);
    let end = runs[1].last().unwrap();
    assert!((end[0] - 0.9).abs() < 1e-6 && (end[1] - 0.1).abs() < 1e-6);
}

/// An arrow key takes one number from the clip, and both its lines and its path go grey.
#[test]
fn the_lane_is_overridden_once_any_of_its_numbers_is() {
    use crate::parameter_gesture::AutomationState as Shown;
    use qtable_engine::scheduler::{AutomationState, AutomationValue};
    let project = placed(mixed_project(), moving());
    let (timeline, row) = overview();
    let state = |states: [AutomationState; 2]| {
        let automation: Vec<_> = ["x", "y"]
            .into_iter()
            .zip(states)
            .map(|(field, state)| AutomationValue {
                field: place(field).on(TrackId(1)),
                value: if field == "x" { 30.0 } else { 70.0 },
                state,
                clip: None,
            })
            .collect();
        let live = timeline.model.live(&project, &automation)[row].unwrap();
        assert_eq!(live.value, 30.0, "its own argument's value");
        live.state
    };
    use AutomationState::{Following, Overridden};
    assert_eq!(state([Following, Following]), Shown::Following);
    for states in [[Overridden, Following], [Following, Overridden]] {
        assert_eq!(state(states), Shown::Overridden, "{states:?}");
    }
}

/// A colour's lane at the row returned: one strip, `draw` in Draw Mode.
fn coloured(draw: bool) -> (Timeline, usize) {
    use crate::inspector::lane_kind::tests::{glow, glowing, red_orange_blue};
    let form = (qtable_engine::model::ColourModel::Rgb, 3);
    let project = glowing(mixed_project(), form, red_orange_blue());
    let (mut timeline, row) = overview_of(project, glow("r"));
    timeline.context.draw = draw;
    (timeline, row)
}

/// Presses at `from`, moves to `to` and lets go: what comes of it.
fn drag(timeline: &Timeline, from: Point, to: Point) -> [Option<Action>; 2] {
    let mut state = State::default();
    let press = mouse::Event::ButtonPressed(LEFT);
    let pressed = send(timeline, &mut state, press, from);
    let moved = mouse::Event::CursorMoved { position: to };
    send(timeline, &mut state, moved, to);
    let release = mouse::Event::ButtonReleased(LEFT);
    [pressed, send(timeline, &mut state, release, to)]
}

#[test]
fn a_colours_row_is_one_strip_whose_stems_move_in_time_alone() {
    use crate::inspector::lane_kind::tests::red_orange_blue;
    let (timeline, row) = coloured(false);
    let layout = timeline.layout(bounds());
    let [strip] = &timeline.number_lanes(row, &layout)[..] else {
        panic!("one strip");
    };
    assert!(strip.is_strip());
    let middle = strip.plot.top + strip.plot.height / 2.0;
    let from = Point::new(strip.x(BeatTime(1440)), middle);
    let to = Point::new(strip.x(BeatTime(1680)), middle - 9.0);
    let [_, release] = drag(&timeline, from, to);
    let Some(Action::SetPoints(_, points, _)) = release else {
        panic!("a drag commits the points: {release:?}");
    };
    let mut expected = red_orange_blue();
    expected[1].time = BeatTime(1680);
    assert_eq!(points, expected);
}

#[test]
fn the_room_over_a_colours_strip_chooses_time_and_draw_mode_paints_nothing_on_it() {
    let (timeline, row) = coloured(false);
    let layout = timeline.layout(bounds());
    let strip = timeline.number_lane(row, 0, &layout).unwrap();
    let x = strip.x(BeatTime(720));
    let over = Point::new(x, strip.plot.top - 5.0);
    let [pressed, _] = drag(&timeline, over, over);
    let Some(Action::OnRow(_, action)) = pressed else {
        panic!("the row pressed goes with it: {pressed:?}");
    };
    assert!(matches!(*action, Action::Content(_)));

    let (timeline, _) = coloured(true);
    let on = Point::new(x, strip.plot.top + 5.0);
    let to = Point::new(x + 80.0, strip.plot.top + 9.0);
    let drawn = drag(&timeline, on, to);
    assert!(drawn.iter().all(Option::is_none), "{drawn:?}");
}

/// A span's lane at the row returned.
fn spanned(points: Vec<Breakpoint>) -> (Timeline, usize) {
    use crate::inspector::lane_kind::tests::spanned;
    overview_of(spanned(mixed_project(), points), place("x"))
}

#[test]
fn a_spans_row_takes_an_end_by_its_line_and_both_by_the_band() {
    use crate::inspector::lane_kind::tests::opening;
    let (timeline, row) = spanned(opening());
    let layout = timeline.layout(bounds());
    let lane = timeline.number_lane(row, 0, &layout).unwrap();
    let height = |value: f64| lane.y(0.0) - lane.y(value);
    let x = lane.x(BeatTime(1200));
    let line = |number: usize| {
        let lane = timeline.number_lane(row, number, &layout).unwrap();
        lane.y(lane.line_at(1200.0).unwrap())
    };
    let middle = (line(0) + line(1)) / 2.0;
    // Just outside each line: a press on it adds a point.
    let (under, over) = (line(0) + 3.0, line(1) - 3.0);
    for (from, moved) in [(under, 0..1), (over, 1..2), (middle, 0..2)] {
        let to = Point::new(x, from - height(10.0));
        let [_, release] = drag(&timeline, Point::new(x, from), to);
        let Some(Action::SetPoints(target, points, _)) = release else {
            panic!("a drag commits the points: {release:?}");
        };
        assert_eq!(target.target, place("x"));
        for (index, (point, before)) in points.iter().zip(opening()).enumerate() {
            for number in 0..2 {
                let by = point.number(number) - before.number(number);
                let expected = match (1..3).contains(&index) && moved.contains(&number) {
                    true => 10.0,
                    false => 0.0,
                };
                assert!((by - expected).abs() < 0.5, "{index} {number}: {by}");
            }
        }
    }
}

#[test]
fn a_spans_dot_in_overview_stops_at_the_other_end() {
    use crate::inspector::lane_kind::tests::opening;
    let (timeline, row) = spanned(opening());
    let layout = timeline.layout(bounds());
    let lane = timeline.number_lane(row, 1, &layout).unwrap();
    let from = Point::new(lane.x(BeatTime(960)), lane.y(80.0));
    let to = Point::new(from.x, lane.y(0.0));
    let [_, release] = drag(&timeline, from, to);
    let Some(Action::SetPoints(_, points, _)) = release else {
        panic!("a drag commits the points: {release:?}");
    };
    assert_eq!(points[1], at(960, [30.0, 30.0]));
}
