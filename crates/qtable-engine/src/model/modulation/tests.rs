use super::*;

fn target() -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(DeviceId(1)),
            key: ParameterKey("level".into()),
        },
        field: FieldKey("value".into()),
    }
}

fn row(range: DepthRange) -> ModulationRow {
    ModulationRow::new(1, target(), range)
}

fn spec(min: f64, max: f64, kind: ParameterKind) -> ParameterSpec {
    ParameterSpec {
        name: "Level".into(),
        min,
        max,
        default: min,
        kind,
        unit: Unit::None,
    }
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} is not {b}");
}

/// Around the hand's value it goes as far either way; one way, from the value to Depth.
#[test]
fn polarity_says_where_the_swing_starts() {
    let mut row = row(DepthRange::default());
    for (polarity, offsets) in [
        (Polarity::Around, [-0.4, 0.0, 0.4]),
        (Polarity::OneWay, [0.0, 0.2, 0.4]),
    ] {
        row.polarity = polarity;
        for (way, offset) in [0.0, 0.5, 1.0].into_iter().zip(offsets) {
            near(row.offset(0.4, way), offset);
            near(row.offset(-0.4, way), -offset);
        }
    }
}

/// The ends stay where they are; the way between bends as an envelope's segment does.
#[test]
fn curve_bends_the_travel_between_its_ends() {
    let mut row = row(DepthRange::default());
    row.polarity = Polarity::OneWay;
    for (curve, middle) in [
        (0.0, 0.5),
        (0.25, 0.25),
        (-0.25, 0.5f64.sqrt()),
        (0.5, 0.0625),
    ] {
        row.curve = curve;
        near(row.offset(1.0, 0.0), 0.0);
        near(row.offset(1.0, 0.5), middle);
        near(row.offset(1.0, 1.0), 1.0);
    }
}

#[test]
fn a_new_row_goes_a_quarter_of_the_range() {
    let steps = |step| ParameterKind::Quantised { step };
    for (spec, most, first) in [
        (spec(0.0, 1.0, ParameterKind::Continuous), 1.0, 0.25),
        (spec(-10.0, 30.0, ParameterKind::Continuous), 40.0, 10.0),
        (spec(0.0, 127.0, steps(1.0)), 127.0, 32.0),
        // At least one step, and whole ones.
        (spec(0.0, 1.0, steps(1.0)), 1.0, 1.0),
        (spec(0.0, 1.0, steps(0.3)), 0.9, 0.3),
        // A number with no range of its own.
        (
            spec(
                -f64::from(f32::MAX),
                f64::from(f32::MAX),
                ParameterKind::Continuous,
            ),
            1e9,
            1.0,
        ),
    ] {
        let range = DepthRange::of(&spec);
        near(range.most, most);
        near(range.first(), first);
        near(range.hold(range.first()), range.first());
        near(range.hold(most * 3.0), most);
        near(range.hold(-most * 3.0), -most);
        assert!(row(range).depth_info(0).fields[0].spec.check(first).is_ok());
    }
}

#[test]
fn a_depth_is_named_by_its_row_whatever_its_place() {
    let mut row = row(DepthRange::default());
    row.id = 12;
    assert_eq!(row.depth_key().0, "depth-12");
    assert_eq!(row.depth_info(1).name, "Depth 2");
    assert_eq!(ModulationRow::id_of(&row.depth_key()), Some(12));
    for other in ["depth-", "depth-012", "depth-+12", "depth", "12"] {
        assert_eq!(
            ModulationRow::id_of(&ParameterKey(other.into())),
            None,
            "{other}"
        );
    }
}

#[test]
fn rows_that_clash_or_reach_too_far_are_refused() {
    let first = row(DepthRange::default());
    let mut second = first.clone();
    second.target.field = FieldKey("other".into());
    second.id = 2;
    let valid = |rows: &[ModulationRow]| validate_rows(rows).is_ok();
    assert!(valid(&[first.clone(), second.clone()]));
    let with = |change: &dyn Fn(&mut ModulationRow)| {
        let mut second = second.clone();
        change(&mut second);
        valid(&[first.clone(), second])
    };
    assert!(!with(&|row| row.id = 1));
    assert!(!with(&|row| row.id = 0));
    assert!(!with(&|row| row.target = target()));
    assert!(!with(&|row| row.curve = 1.1));
    assert!(!with(&|row| row.curve = f64::NAN));
    assert!(!with(&|row| row.depth = f64::INFINITY));
    assert!(!with(&|row| row.depth = 2e9));
}

/// A field at its default is left out, and the control's range is worked out, never stored.
#[test]
fn a_row_stores_what_was_set() {
    let mut row = row(DepthRange {
        most: 4.0,
        step: 0.0,
    });
    let text = ron::to_string(&row).unwrap();
    for left_out in ["polarity", "curve", "on", "range"] {
        assert!(!text.contains(&format!("{left_out}:")), "{text}");
    }
    (row.polarity, row.curve, row.on) = (Polarity::OneWay, 0.5, false);
    let text = ron::to_string(&row).unwrap();
    assert!(
        text.contains("polarity:OneWay,curve:0.5,on:false"),
        "{text}"
    );
    let read: ModulationRow = ron::from_str(&text).unwrap();
    assert_eq!(
        read,
        ModulationRow {
            range: DepthRange::default(),
            ..row
        }
    );
}
