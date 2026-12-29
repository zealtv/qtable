use super::*;
use qtable_engine::model::{
    ArgumentRef, BeatTime, ColourControl, ColourModel, ColourSize, DeviceId, DeviceRef, FieldDef,
    FieldKey, FieldType, JointKind, LaneNumber, ParameterKey,
};

const FIELD: Rectangle = Rectangle {
    x: 0.0,
    y: 0.0,
    width: 360.0,
    height: 100.0,
};
/// Half a line's width in from the edge, where the line still draws whole.
const IN: f32 = LINE / 2.0;

fn lane() -> LaneNumbers {
    let size = ColourSize::Picker;
    let model = ColourModel::Rgb;
    let arguments = ["r", "g", "b"].map(|key| {
        let field = FieldDef::new(FieldKey(key.into()), FieldType::Float, true);
        let argument = ArgumentRef {
            device: DeviceRef::Chain(DeviceId(1)),
            parameter: ParameterKey("glow".into()),
            field: field.key.clone(),
        };
        let (spec, axis) = (field.spec(), field.axis());
        (argument, LaneNumber { spec, axis })
    });
    LaneNumbers::new(
        Some(JointKind::Colour(ColourControl {
            model,
            ..ColourControl::new(size)
        })),
        arguments,
    )
}

fn at(time: u64, hue: f64, saturation: f64, way: Way) -> Breakpoint {
    Breakpoint {
        way,
        ..Breakpoint::new(BeatTime(time), hue).with_rest([saturation, 1.0, 1.0])
    }
}

fn route(points: &[Breakpoint]) -> Route {
    let course = Course {
        lane: lane(),
        points: points.to_vec(),
        over: BeatTime(0)..BeatTime(3840),
    };
    Route::new(&course, FIELD)
}

/// The two ends of a part, the left one first.
fn ends(part: &[Point]) -> [Point; 2] {
    let mut ends = [part[0], part[part.len() - 1]];
    ends.sort_by(|a, b| a.x.total_cmp(&b.x));
    ends
}

#[test]
fn a_fade_is_a_line_that_leaves_off_at_its_points() {
    let route = route(&[
        at(0, 60.0, 0.5, Way::WheelShort),
        at(960, 160.0, 0.5, Way::Plain),
    ]);
    assert_eq!(route.dots.len(), 2);
    assert!(route.dots[0].distance(Point::new(60.0, 50.0)) < 0.5);
    let [part] = &route.parts[..] else {
        panic!("{:?}", route.parts);
    };
    let [from, to] = ends(part);
    // The first point is hollow, and the line leaves off at its edge.
    assert!((from.x - 60.0 - FIRST).abs() < 1.0, "{from:?}");
    assert!((160.0 - to.x - DOT).abs() < 1.0, "{to:?}");
    assert!(part.iter().all(|at| (at.y - 50.0).abs() < 0.1));
}

#[test]
fn it_breaks_where_the_wheel_begins_again() {
    let route = route(&[
        at(0, 330.0, 0.5, Way::WheelShort),
        at(960, 30.0, 0.5, Way::Plain),
    ]);
    assert_eq!(route.parts.len(), 2, "{:?}", route.parts);
    let across = |part: &[Point]| part.windows(2).all(|p| p[0].distance(p[1]) < 20.0);
    assert!(route.parts.iter().all(|part| across(part)));
    let reach = |edge: f32| {
        route
            .parts
            .iter()
            .flatten()
            .any(|at| (at.x - edge).abs() < 2.0)
    };
    assert!(reach(0.0) && reach(FIELD.width), "to both edges");
}

#[test]
fn a_later_part_passes_over_an_earlier_one_with_a_gap() {
    let route = route(&[
        at(0, 60.0, 0.5, Way::WheelShort),
        at(960, 160.0, 0.5, Way::Plain),
        at(960, 110.0, 0.9, Way::WheelShort),
        at(1920, 110.0, 0.1, Way::Plain),
    ]);
    // The level line is cut in two; the upright one, later, is whole.
    let level = |part: &&Vec<Point>| part.iter().all(|at| (at.y - 50.0).abs() < 0.1);
    let levels: Vec<_> = route.parts.iter().filter(level).collect();
    assert_eq!(levels.len(), 2, "{:?}", route.parts);
    assert_eq!(route.parts.len(), 3);
    let mut ends: Vec<_> = levels
        .iter()
        .flat_map(|part| ends(part))
        .map(|at| at.x)
        .collect();
    ends.sort_by(f32::total_cmp);
    assert!(ends[1] < 110.0 - 2.0 && ends[2] > 110.0 + 2.0, "{ends:?}");
}

#[test]
fn a_cut_is_dotted_and_a_colour_that_stays_draws_nothing() {
    let route = route(&[
        at(0, 60.0, 0.5, Way::Plain),
        at(960, 60.0, 0.5, Way::Plain),
        at(960, 200.0, 0.5, Way::Plain),
        at(1920, 200.0, 0.5, Way::Plain),
    ]);
    assert!(route.parts.is_empty(), "{:?}", route.parts);
    assert_eq!(route.cuts.len(), 1);
    let (from, to) = route.cuts[0];
    assert!((from.x - 60.0).abs() < 1.0 && (to.x - 200.0).abs() < 1.0);
}

#[test]
fn a_line_to_white_goes_down_and_not_across_to_the_hue_white_remembers() {
    let route = route(&[
        at(0, 235.0, 0.85, Way::WheelShort),
        at(960, 20.0, 0.0, Way::Plain),
    ]);
    let part = &route.parts[0];
    assert!(part.iter().all(|at| (at.x - 235.0).abs() < 1.5), "{part:?}");
}

#[test]
fn at_an_edge_the_line_and_the_points_are_whole() {
    let route = route(&[
        at(0, 0.0, 1.0, Way::WheelShort),
        at(960, 32.0, 1.0, Way::Plain),
    ]);
    assert_eq!(route.dots[0], Point::new(FIRST, FIRST));
    assert_eq!(route.dots[1].y, DOT);
    assert!(route.parts.iter().flatten().all(|at| at.y >= IN));
}
