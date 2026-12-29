use super::*;
use qtable_engine::model::TrackId;
use qtable_engine::sent::{OscColor, OscType};

const BYTES: Kind = Kind::Colour {
    at: 0,
    model: ColourModel::Rgb,
    ranges: [Range {
        low: 0.0,
        high: 255.0,
    }; 3],
};

fn row(kind: Kind, args: &[OscType]) -> Row {
    let now = Instant::now();
    let band = Band {
        address: "/a".into(),
        kind: MessageKind::Parameter,
        count: 1,
        rate: 0.0,
        last_send: now,
        last_value: None,
        last_args: LastArgs::of(args),
        source: Source::Output(TrackId(1)),
    };
    Row::read(&band, false, None, 0, &|_| kind, now)
}

#[test]
fn the_latest_numbers_are_the_ones_a_mark_would_carry() {
    let colour = OscType::Color(OscColor {
        red: 1,
        green: 2,
        blue: 3,
        alpha: 4,
    });
    let text = |text: &str| OscType::String(text.into());
    for args in [
        vec![OscType::Int(3), OscType::Bool(true), OscType::Float(0.5)],
        vec![colour.clone()],
        vec![OscType::Int(9), colour],
        vec![text("#FF8800"), OscType::Double(0.25)],
        vec![text("go"), OscType::Long(7), OscType::Nil],
        vec![text("#FF8800 and then some words")],
    ] {
        let latest = row(BYTES, &args).latest();
        assert_eq!(latest.as_slice(), Numbers::of(&args).as_slice(), "{args:?}");
    }
}

#[test]
fn a_colour_is_read_the_way_a_surface_sends_it() {
    let floats = |values: [f32; 3]| values.map(OscType::Float).to_vec();
    let hex = row(BYTES, &[OscType::String("#FF0033".into())]);
    assert_eq!(hex.colour(), Some([1.0, 0.0, 0.2]));
    let hsv = Kind::Colour {
        at: 1,
        model: ColourModel::Hsv,
        ranges: [Range {
            low: 0.0,
            high: 1.0,
        }; 3],
    };
    let mut args = vec![OscType::Int(7)];
    args.extend(floats([0.5, 1.0, 1.0]));
    let cyan = row(hsv, &args)
        .colour()
        .expect("a colour after its variable");
    assert!(
        cyan[0] < 0.01 && cyan[1] > 0.99 && cyan[2] > 0.99,
        "{cyan:?}"
    );
    assert_eq!(row(hsv, &floats([0.5; 3])).colour(), None, "too short");
    assert_eq!(row(Kind::Word, &floats([0.5; 3])).colour(), None);
}
