use super::*;

/// Three or four arguments over `range`.
fn fields(value_type: FieldType, ranges: &[[f64; 2]]) -> Vec<FieldDef> {
    let field = |(at, range): (usize, &[f64; 2])| {
        let key = FieldKey(format!("f{at}"));
        let mut field = FieldDef::new(key, value_type, true);
        field.range = Some(*range);
        field
    };
    ranges.iter().enumerate().map(field).collect()
}

const RGB: ColourModel = ColourModel::Rgb;
const HSV: ColourModel = ColourModel::Hsv;

#[test]
fn known_colours_have_the_numbers_everyone_gives_them() {
    let floats = fields(FieldType::Float, &[[0.0, 1.0]; 3]);
    let bytes = fields(FieldType::Int, &[[0.0, 255.0]; 3]);
    let percent = fields(FieldType::Float, &[[0.0, 100.0]; 3]);
    let degrees = fields(FieldType::Float, &[[0.0, 360.0], [0.0, 1.0], [0.0, 1.0]]);
    let whole = |values: [f64; 3]| values.map(|v| v / 255.0);
    for (colour, rgb) in [
        ((0.0, 1.0, 1.0), [255.0, 0.0, 0.0]),
        ((32.0, 1.0, 1.0), [255.0, 136.0, 0.0]),
        ((60.0, 1.0, 1.0), [255.0, 255.0, 0.0]),
        ((120.0, 1.0, 1.0), [0.0, 255.0, 0.0]),
        ((180.0, 0.5, 1.0), [127.5, 255.0, 255.0]),
        ((240.0, 1.0, 0.5), [0.0, 0.0, 127.5]),
        ((300.0, 1.0, 1.0), [255.0, 0.0, 255.0]),
        ((360.0, 1.0, 1.0), [255.0, 0.0, 0.0]),
        ((77.0, 0.0, 1.0), [255.0, 255.0, 255.0]),
        ((77.0, 0.3, 0.0), [0.0, 0.0, 0.0]),
    ] {
        let colour = PickedColour::new(colour.0, colour.1, colour.2);
        let close = |numbers: Vec<f64>, expected: [f64; 3]| {
            let near = |(a, b): (&f64, f64)| (a - b).abs() < 1e-9;
            assert!(
                numbers.iter().zip(expected).all(near),
                "{colour:?}: {numbers:?} and not {expected:?}"
            );
        };
        let numbers =
            |model: ColourModel, fields: &[FieldDef]| model.numbers(fields, colour, &[-1.0; 3]);
        close(numbers(RGB, &floats), whole(rgb));
        close(numbers(RGB, &percent), whole(rgb).map(|v| v * 100.0));
        close(numbers(RGB, &bytes), rgb.map(f64::round));
        let own = [colour.hue, colour.saturation, colour.brightness];
        close(numbers(HSV, &degrees), own);
        let turns = [colour.hue / 360.0, colour.saturation, colour.brightness];
        close(numbers(HSV, &floats), turns);
    }
}

#[test]
fn there_and_back_moves_no_number() {
    // Every third of the bytes, the ends included, as RGB and as HSV.
    let bytes = fields(FieldType::Int, &[[0.0, 255.0]; 3]);
    let steps = || (0..=255).step_by(3).map(f64::from);
    for model in [RGB, HSV] {
        for a in steps() {
            for b in steps() {
                for c in steps() {
                    let numbers = [a, b, c];
                    let colour = model.colour(&bytes, &numbers, None);
                    // As if the arguments held others, so that none is kept.
                    assert_eq!(model.numbers(&bytes, colour, &[-9.0; 3]), numbers);
                }
            }
        }
    }
    // What a Float argument keeps is an f32: the very number comes back, not one beside it.
    let ranges = [[0.0, 1.0], [-1.0, 2.5], [0.0, 360.0], [0.0, 1.0]];
    let floats = fields(FieldType::Float, &ranges);
    for model in [RGB, HSV] {
        for seed in 0..5000_u32 {
            let part = |turn: u32| f64::from(seed.wrapping_mul(turn) % 9973) / 9972.0;
            let at = [part(7919), part(104_729), part(1_299_709), part(15_485_863)];
            let numbers: Vec<f64> = (ranges.iter().zip(at))
                .map(|([min, max], part)| f64::from((min + part * (max - min)) as f32))
                .collect();
            let colour = model.colour(&floats, &numbers, None);
            assert_eq!(model.numbers(&floats, colour, &numbers), numbers);
        }
    }
}

#[test]
fn a_hand_on_one_part_moves_no_number_of_another() {
    let ranges = [[0.0, 1.0]; 4];
    let floats = fields(FieldType::Float, &ranges);
    let numbers = [0.1, 0.7, 0.3, 0.9].map(|v: f32| f64::from(v));
    for model in [RGB, HSV] {
        let colour = model.colour(&floats, &numbers, None);
        let clearer = PickedColour {
            alpha: 0.25,
            ..colour
        };
        let after = model.numbers(&floats, clearer, &numbers);
        assert_eq!(after[..3], numbers[..3], "{model:?}");
        assert_eq!(after[3], 0.25);
    }
    let hsv = HSV;
    let colour = hsv.colour(&floats, &numbers, None);
    let turned = PickedColour {
        hue: 200.0,
        ..colour
    };
    let after = hsv.numbers(&floats, turned, &numbers);
    assert_eq!(after[1..], numbers[1..], "the hue alone");
    // Red's brightness reaches one channel; the other two were at nothing and stay there.
    let red = [1.0, 0.0, 0.0, 1.0];
    let dimmer = PickedColour::new(0.0, 1.0, 0.5);
    let after = RGB.numbers(&floats, dimmer, &red);
    assert_eq!(after, [0.5, 0.0, 0.0, 1.0]);
}

#[test]
fn black_keeps_its_hue_and_white_its_saturation() {
    let bytes = fields(FieldType::Int, &[[0.0, 255.0]; 3]);
    let rgb = RGB;
    let orange = PickedColour::new(32.0, 0.8, 1.0);
    let mut last = orange;
    let mut now = rgb.numbers(&bytes, orange, &[0.0; 3]);
    let before = now.clone();
    let mut go = |change: &dyn Fn(PickedColour) -> PickedColour, now: &mut Vec<f64>| {
        let shown = rgb.colour(&bytes, now, Some(last));
        last = change(shown);
        *now = rgb.numbers(&bytes, last, now);
    };
    // Down through the few colours a byte has near black, to nothing, and back.
    for brightness in [0.5, 0.01, 0.004, 0.0, 0.01, 1.0] {
        go(&|c| PickedColour { brightness, ..c }, &mut now);
        if brightness == 0.0 {
            assert_eq!(now, [0.0; 3]);
        }
    }
    assert_eq!(now, before);
    for saturation in [0.0, 0.8] {
        go(&|c| PickedColour { saturation, ..c }, &mut now);
    }
    assert_eq!(now, before);
}

#[test]
fn only_what_the_numbers_cannot_say_is_kept() {
    let floats = fields(FieldType::Float, &[[0.0, 1.0]; 3]);
    let rgb = RGB;
    let last = PickedColour::new(32.0, 0.8, 1.0);
    let read = |numbers: [f64; 3]| rgb.colour(&floats, &numbers, Some(last));
    // Set to another colour by something else, it is that colour.
    assert_eq!(read([0.0, 0.0, 1.0]), PickedColour::new(240.0, 1.0, 1.0));
    assert_eq!(read([0.5; 3]), PickedColour::new(32.0, 0.0, 0.5));
    assert_eq!(read([0.0; 3]), PickedColour::new(32.0, 0.8, 0.0));
    let new = rgb.colour(&floats, &[0.0; 3], None);
    assert_eq!(new, PickedColour::new(0.0, 0.0, 0.0));
    // HSV arguments say it all.
    let hsv = HSV.colour(&floats, &[0.5, 0.0, 0.0], Some(last));
    assert_eq!(hsv, PickedColour::new(180.0, 0.0, 0.0));
}

#[test]
fn the_right_end_of_the_hues_stays_the_right_end() {
    // Red stands at both ends. The one a hand went to is the one it finds again.
    let floats = fields(FieldType::Float, &[[0.0, 1.0]; 3]);
    let rgb = RGB;
    let end = PickedColour::new(360.0, 1.0, 1.0);
    let numbers = rgb.numbers(&floats, end, &[0.5; 3]);
    assert_eq!(numbers, [1.0, 0.0, 0.0]);
    assert_eq!(rgb.colour(&floats, &numbers, Some(end)).hue, 360.0);
    assert_eq!(rgb.colour(&floats, &numbers, None).hue, 0.0);
}
