use super::*;
use iced::Pixels;

fn face() -> Face {
    Face::value(Pixels(crate::style::detail::TEXT_SIZE as f32))
}

fn read(laid: &Laid) -> String {
    laid.texts.iter().map(|(text, _)| text.as_str()).collect()
}

/// Where the point of a laid out number stands, or the end of its last digit where it has none.
fn point(laid: &Laid) -> f32 {
    let at = |(text, x): &(String, f32)| text.starts_with('.').then_some(*x);
    laid.texts.iter().find_map(at).unwrap_or(laid.width)
}

#[test]
fn every_number_of_a_range_has_the_same_room_and_its_point_in_one_place() {
    for (range, decimals) in [
        ([0.0, 1.0], 4),
        ([-1.0, 1.0], 4),
        ([-100.0, 5.0], 4),
        ([0.0, 9.99996], 4),
        ([20.0, 20_000.0], 4),
        ([0.0, 127.0], 0),
        ([-24.0, 24.0], 0),
    ] {
        let room = Room::number(range, decimals);
        let write = |value: f64| match decimals {
            0 => value.round().to_string(),
            _ => qtable_engine::model::format_float(value, Some(decimals)),
        };
        let first = room.lay(&write(range[0]), face());
        for step in 0..=997 {
            let value = range[0] + (range[1] - range[0]) * f64::from(step) / 997.0;
            let laid = room.lay(&write(value), face());
            assert_eq!(read(&laid), write(value));
            assert_eq!(laid.width, first.width, "{value} of {range:?}");
            assert!((point(&laid) - point(&first)).abs() < 0.01, "{value}");
        }
    }
}

/// The room is what the range needs and no more: some value of it reaches both ends.
#[test]
fn a_number_has_no_more_room_than_its_range_needs() {
    let widest = |room: Room, text: &str| {
        let laid = room.lay(text, face());
        assert!((laid.width - across(text, face())).abs() < 0.01, "{text}");
    };
    widest(Room::number([0.0, 1.0], 4), "0.4831");
    widest(Room::number([-1.0, 1.0], 4), "-0.4831");
    widest(Room::number([0.0, 127.0], 0), "111");
}

#[test]
fn a_digit_stands_in_the_same_column_whatever_its_neighbours() {
    let room = Room::number([0.0, 1.0], 4);
    let middle = |text: &str| -> Vec<f32> {
        let laid = room.lay(text, face());
        let middle = |(text, x): &(String, f32)| x + width(text, face()) / 2.0;
        laid.texts.iter().map(middle).collect()
    };
    let (ones, eights) = (middle("0.1111"), middle("0.8888"));
    assert_eq!(ones.len(), 6);
    for (one, eight) in ones.iter().zip(&eights) {
        assert!((one - eight).abs() < 0.01, "{ones:?} {eights:?}");
    }
}

/// With no range it has room for a sign and three digits before the point; a longer one gives up decimals.
#[test]
fn a_number_with_no_range_is_written_to_fit() {
    let mut free = FieldDef::new(
        qtable_engine::model::FieldKey("v".into()),
        FieldType::Float,
        false,
    );
    free.range = None;
    let room = Room::of_field(&free);
    let all = room.lay("0.00", face()).width;
    for (text, shown) in [
        ("0.5", "0.5"),
        ("-123.4567", "-123.4567"),
        ("0.48312345", "0.4831"),
        ("0.50001", "0.50"),
        ("1234.5678", "1234.568"),
        ("1234567.8", "1234568"),
        ("1e-7", "0.00"),
    ] {
        let laid = room.lay(text, face());
        assert_eq!(read(&laid), shown);
        assert!((laid.width - all).abs() < 0.01, "{text}");
    }
    free.value_type = FieldType::Int;
    free.default = OscArgument::Int(0);
    let room = Room::of_field(&free);
    assert_eq!(
        room.lay("7", face()).width,
        room.lay("-57120", face()).width
    );
    // A whole number past that is still written whole.
    let long = room.lay("-2147483648", face());
    assert_eq!(read(&long), "-2147483648");
    assert!(long.width > room.lay("7", face()).width);
}

#[test]
fn a_choice_a_switch_a_colour_and_a_variable_have_room_for_their_widest() {
    let same = |room: Room, texts: &[&str]| {
        let widths = texts.iter().map(|text| room.lay(text, face()).width);
        let widths: Vec<f32> = widths.collect();
        assert!(widths.iter().all(|w| *w == widths[0]), "{texts:?}");
        assert_ne!(room, Room::Own);
    };
    let key = qtable_engine::model::FieldKey("v".into());
    let mut field = FieldDef::new(key, FieldType::String, true);
    field.options = ["low", "very high"]
        .map(|name| EnumOption {
            label: name.into(),
            value: OscArgument::String(name.into()),
        })
        .into();
    same(Room::of_field(&field), &["low", "\"very high\""]);
    field.value_type = FieldType::Bool;
    field.control = Control::Toggle;
    same(Room::of_field(&field), &["true", "false"]);
    field.value_type = FieldType::Colour;
    field.control = Control::Colour;
    field.joint = None;
    same(
        Room::of_field(&field),
        &["#111111", "#DDDDDD", "#11111100", "#DDDDDD00"],
    );
    let ranges = VariableValues::parse("0..48, all").unwrap();
    same(Room::of_variable(&ranges, None), &["1", "48", "all"]);
    let count = VariableValues::range(1, 100);
    same(
        Room::of_variable(&count, Some(FieldType::Float)),
        &["1.0", "48.0", "100.0"],
    );
    same(
        Room::of_variable(&count, Some(FieldType::String)),
        &["\"1\"", "\"100\""],
    );
}

/// Cut, the room is what is left, whatever the value; one that stands inside it is whole.
#[test]
fn a_value_is_cut_in_the_room_it_keeps() {
    let room = Room::number([0.0, 1.0], 4);
    let left = room.lay("0.50", face()).width - 8.0;
    let (whole, cut) = (
        room.lay_cut("0.50", left, face()),
        room.lay_cut("0.4831", left, face()),
    );
    assert_eq!((read(&whole).as_str(), whole.width), ("0.50", left));
    assert!(read(&cut).ends_with('…') && read(&cut).starts_with("0.4"));
    assert_eq!(cut.width, left);
    let (last, x) = cut.texts.last().unwrap();
    assert!(x + width(last, face()) <= left + 0.01);
}
