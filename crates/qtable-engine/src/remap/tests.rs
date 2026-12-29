use super::*;
use crate::model::{PathValue, VariableValues};
use OscType::{Bool, Float, Int, String as Text};

fn row(argument: u8, input: [f64; 2], output: [f64; 2]) -> RemapRow {
    RemapRow {
        input,
        output,
        ..RemapRow::new(argument)
    }
}

fn device(messages: &str, rows: Vec<RemapRow>) -> RemapDevice {
    RemapDevice {
        messages: messages.into(),
        rows,
        ..RemapDevice::default()
    }
}

fn pass(device: &RemapDevice, address: &str, args: Vec<OscType>) -> Vec<OscType> {
    device.validate().unwrap();
    let mut message = OscMessage {
        addr: address.into(),
        args,
    };
    Remapper::of(device)
        .unwrap()
        .change(&mut message, &mut Stored);
    assert_eq!(message.addr, address);
    message.args
}

/// The example the device was asked for with: a normalised pad to a screen's pixels, counted from the
/// top.
fn pad() -> RemapDevice {
    let mut rows = vec![
        row(1, [0.0, 1.0], [0.0, 1920.0]),
        row(2, [0.0, 1.0], [1080.0, 0.0]),
    ];
    for row in &mut rows {
        row.as_type = RemapType::Int;
    }
    device("/pad/xy", rows)
}

#[test]
fn a_pad_of_0_to_1_leaves_in_pixels() {
    for (sent, leaves) in [
        ([0.0, 0.0], [0, 1080]),
        ([1.0, 1.0], [1920, 0]),
        ([0.5, 0.5], [960, 540]),
        ([0.42, 0.71], [806, 313]),
    ] {
        assert_eq!(
            pass(&pad(), "/pad/xy", sent.map(Float).to_vec()),
            leaves.map(Int),
            "{sent:?}"
        );
    }
}

#[test]
fn what_it_doesnt_pick_passes_untouched() {
    for address in ["/pad", "/pad/z", "/pads/xy"] {
        let args = vec![Float(0.42), Float(0.71)];
        assert_eq!(pass(&pad(), address, args.clone()), args, "{address}");
    }
    let beneath = pass(&pad(), "/pad/xy/fine", vec![Float(1.0), Float(1.0)]);
    assert_eq!(beneath, [Int(1920), Int(0)]);
}

#[test]
fn each_row_takes_its_own_argument_and_leaves_what_is_no_number() {
    let rows = vec![
        row(3, [0.0, 1.0], [0.0, 10.0]),
        row(1, [0.0, 1.0], [0.0, 10.0]),
        row(9, [0.0, 1.0], [0.0, 10.0]),
    ];
    let remap = device("", rows);
    let args = vec![Float(0.5), Float(0.5), Float(0.5)];
    assert_eq!(
        pass(&remap, "/a", args),
        [Float(5.0), Float(0.5), Float(5.0)]
    );
    for other in [Text("0.5".into()), Bool(true), OscType::Nil] {
        let args = vec![other.clone(), Float(0.5), Float(0.5)];
        assert_eq!(pass(&remap, "/a", args), [other, Float(0.5), Float(5.0)]);
    }
    // A message with fewer numbers uses the rows it has.
    assert_eq!(pass(&remap, "/a", vec![Float(0.5)]), [Float(5.0)]);
    assert!(pass(&remap, "/a", Vec::new()).is_empty());
}

#[test]
fn a_number_keeps_its_type_or_takes_the_rows() {
    let with = |as_type, value| {
        let row = RemapRow {
            as_type,
            ..row(1, [0.0, 10.0], [0.0, 25.0])
        };
        pass(&device("", vec![row]), "/a", vec![value]).remove(0)
    };
    // 2.5 a step: a half goes away from 0.
    assert_eq!(with(RemapType::Same, Int(1)), Int(3));
    assert_eq!(with(RemapType::Same, Float(1.0)), Float(2.5));
    assert_eq!(with(RemapType::Int, Float(1.0)), Int(3));
    assert_eq!(with(RemapType::Float, Int(1)), Float(2.5));
    let below = row(1, [0.0, 10.0], [0.0, -25.0]);
    let sent = pass(&device("", vec![below]), "/a", vec![Int(1)]);
    assert_eq!(sent, [Int(-3)]);
}

#[test]
fn outside_the_in_range_it_stops_or_goes_straight_on() {
    let mut remap = device("", vec![row(1, [0.0, 1.0], [100.0, 200.0])]);
    remap.rows[0].curve = 0.5;
    let at = |remap: &RemapDevice, value| pass(remap, "/a", vec![Float(value)]).remove(0);
    assert_eq!(at(&remap, -1.0), Float(100.0));
    assert_eq!(at(&remap, 3.0), Float(200.0));
    remap.outside = RemapOutside::Extend;
    assert_eq!(at(&remap, -1.0), Float(0.0));
    assert_eq!(at(&remap, 3.0), Float(400.0));
    // Inside, the curve holds as it did, and it meets the straight line at both ends.
    assert_eq!(at(&remap, 0.5), Float(106.25));
    assert_eq!(at(&remap, 0.0), Float(100.0));
    assert_eq!(at(&remap, 1.0), Float(200.0));
}

#[test]
fn an_in_range_may_run_backwards_or_be_a_single_value() {
    let backwards = device("", vec![row(1, [1.0, 0.0], [0.0, 10.0])]);
    assert_eq!(pass(&backwards, "/a", vec![Float(0.25)]), [Float(7.5)]);
    for outside in RemapOutside::ALL {
        let mut single = device("", vec![row(1, [0.5, 0.5], [3.0, 7.0])]);
        single.outside = outside;
        for (value, leaves) in [(0.4, 3.0), (0.5, 7.0), (0.6, 7.0)] {
            let sent = pass(&single, "/a", vec![Float(value)]);
            assert_eq!(sent, [Float(leaves)], "{outside:?} {value}");
        }
    }
}

#[test]
fn no_number_leaves_that_its_type_cant_hold() {
    let mut remap = device("", vec![row(1, [0.0, 1.0e-9], [-1.0e9, 1.0e9])]);
    remap.outside = RemapOutside::Extend;
    for (value, float, int) in [
        (f32::MAX, f32::MAX, i32::MAX),
        (f32::MIN, f32::MIN, i32::MIN),
    ] {
        remap.rows[0].as_type = RemapType::Float;
        assert_eq!(pass(&remap, "/a", vec![Float(value)]), [Float(float)]);
        remap.rows[0].as_type = RemapType::Int;
        assert_eq!(pass(&remap, "/a", vec![Float(value)]), [Int(int)]);
    }
    // One end of an Out range that is a single value stays that value, however far out.
    remap.rows[0] = row(1, [0.0, 1.0e-9], [5.0, 5.0]);
    assert_eq!(pass(&remap, "/a", vec![Float(f32::MAX)]), [Float(5.0)]);
    let nan = pass(&remap, "/a", vec![Float(f32::NAN)]);
    assert!(matches!(nan[..], [Float(value)] if value.is_nan()));
}

#[test]
fn the_curve_is_the_envelopes() {
    use crate::model::{BeatTime, Breakpoint};
    let point = |beats, value| Breakpoint::new(BeatTime::from_beats(beats).unwrap(), value);
    let from = point(0, 0.0).curved(-0.4);
    let ticks = BeatTime::from_beats(16).unwrap().ticks() as f64;
    let mut row = row(1, [0.0, 1.0], [0.0, 1.0]);
    row.curve = -0.4;
    for step in 0..=16_u8 {
        let way = f64::from(step) / 16.0;
        let sent = row.sends(way, RemapOutside::Clamp, stored(&row));
        let line = from.towards(&point(16, 1.0), way * ticks);
        // A row keeps its curve in more places than a breakpoint does.
        assert!((sent - line).abs() < 1.0e-6, "{way}: {sent} {line}");
    }
}

#[test]
fn bounds_moved_while_it_plays_are_the_ones_used() {
    let mut message = OscMessage {
        addr: "/pad/xy".into(),
        args: vec![Float(1.0), Float(0.0)],
    };
    struct Moved(Vec<u8>);
    impl Now for Moved {
        fn row(&mut self, row: &RemapRow) -> Option<[f64; 3]> {
            self.0.push(row.argument);
            Some([10.0, 20.0, 0.0])
        }
        fn step(&mut self, _: &PathVariable) -> u32 {
            unreachable!("Send As is empty")
        }
    }
    let mut moved = Moved(Vec::new());
    let remapper = Remapper::of(&pad()).unwrap();
    remapper.change(&mut message, &mut moved);
    assert_eq!(message.args, [Int(20), Int(10)]);
    assert_eq!(moved.0, [1, 2]);
}

/// Where a message to `address` leaves for, past a Remap that picks `messages`.
fn sent_to(
    messages: &str,
    send_as: &str,
    set: impl Fn(&mut PathVariable),
    address: &str,
) -> String {
    let mut device = device(messages, Vec::new());
    device.set_send_as(send_as).unwrap();
    device.variable.iter_mut().for_each(set);
    device.validate().unwrap();
    let mut message = OscMessage {
        addr: address.into(),
        args: vec![Text("kept".into())],
    };
    let remapper = Remapper::of(&device).unwrap();
    remapper.change(&mut message, &mut Stored);
    assert_eq!(message.args, [Text("kept".into())]);
    message.addr
}

#[test]
fn send_as_replaces_what_the_pick_names_and_keeps_what_lies_beneath() {
    for (messages, send_as, came, leaves) in [
        ("/0", "/3", "/0/tilt/gain", "/3/tilt/gain"),
        ("/0", "/3", "/0", "/3"),
        ("/0", "/3", "/01/tilt", "/01/tilt"),
        ("/0", "/3", "/1/0/tilt", "/1/0/tilt"),
        ("/0/tilt", "/a/b/c", "/0/tilt/gain", "/a/b/c/gain"),
        ("/[0-3]", "/all", "/2/gain", "/all/gain"),
        // An empty pick names nothing, so this goes in front.
        ("", "/3", "/tilt/gain", "/3/tilt/gain"),
        // A lone slash takes the picked part away.
        ("/0", "/", "/0/tilt/gain", "/tilt/gain"),
        ("", "/", "/tilt/gain", "/tilt/gain"),
        ("/0", "/", "/0", "/"),
        // Nothing leaves the address alone.
        ("/0", "", "/0/tilt", "/0/tilt"),
        ("/0", "/{t}", "/0/tilt", "/0/tilt"),
        ("/0", "/box{t}/{t}x", "/0/tilt", "/box0/0x/tilt"),
    ] {
        let leaves_as = sent_to(messages, send_as, |_| (), came);
        assert_eq!(leaves_as, leaves, "{messages:?} as {send_as:?}: {came}");
    }
}

#[test]
fn a_variable_in_send_as_is_a_number_or_a_name() {
    let set = |values: &'static str, value: PathValue| {
        move |variable: &mut PathVariable| {
            variable.values = VariableValues::parse(values).unwrap();
            variable.set_current(value.clone());
        }
    };
    let to = |set| sent_to("/0", "/{t}/x", set, "/0/gain");
    assert_eq!(to(set("0..48", PathValue::Int(12))), "/12/x/gain");
    let names = "strings, brass";
    let brass = || PathValue::String("brass".into());
    assert_eq!(to(set(names, brass())), "/brass/x/gain");
    assert_eq!(to(set("0..3, brass", brass())), "/brass/x/gain");
    assert_eq!(to(set("5..2", PathValue::Int(4))), "/4/x/gain");
}

/// What `message` leaves as past `device`.
fn left(device: &RemapDevice, address: &str, args: Vec<OscType>) -> Vec<(String, Vec<OscType>)> {
    device.validate().unwrap();
    let addr = address.into();
    let mut out = Vec::new();
    let remapper = Remapper::of(device).unwrap();
    remapper.pass(OscMessage { addr, args }, &mut Stored, &mut out);
    out.into_iter().map(|sent| (sent.addr, sent.args)).collect()
}

/// `pad`, with these addresses on its rows.
fn split_pad(addresses: [&str; 2]) -> RemapDevice {
    let mut pad = pad();
    for (row, address) in pad.rows.iter_mut().zip(addresses) {
        row.address = address.into();
    }
    pad
}

#[test]
fn a_number_whose_row_has_an_address_leaves_there_alone() {
    let place = || vec![Float(0.42), Float(0.71)];
    let to = |address: &str, args: Vec<OscType>| (address.to_owned(), args);
    let mut both = split_pad(["/x", "/y"]);
    let parts = [
        to("/pad/xy/x", vec![Int(806)]),
        to("/pad/xy/y", vec![Int(313)]),
    ];
    assert_eq!(left(&both, "/pad/xy", place()), parts);
    // Beneath the address Send As makes, a lone slash's too.
    for (send_as, x) in [("/layer/pos", "/layer/pos/x"), ("/", "/x")] {
        both.set_send_as(send_as).unwrap();
        assert_eq!(left(&both, "/pad/xy", place())[0].0, x);
    }
    // A row without one stays in the message, which goes first.
    let one = split_pad(["/x", ""]);
    let parts = [
        to("/pad/xy", vec![Int(313)]),
        to("/pad/xy/x", vec![Int(806)]),
    ];
    assert_eq!(left(&one, "/pad/xy", place()), parts);
}

#[test]
fn what_is_no_number_of_a_row_stays_in_the_message() {
    let both = split_pad(["/x", "/y"]);
    let to = |address: &str, args: Vec<OscType>| (address.to_owned(), args);
    let text = || Text("on".into());
    // An argument no row takes, text where a row looks for a number, and a message too short for a row.
    let more = left(&both, "/pad/xy", vec![Float(0.0), Float(0.0), text()]);
    let parts = [
        to("/pad/xy", vec![text()]),
        to("/pad/xy/x", vec![Int(0)]),
        to("/pad/xy/y", vec![Int(1080)]),
    ];
    assert_eq!(more, parts);
    let mixed = left(&both, "/pad/xy", vec![text(), Float(1.0)]);
    let parts = [to("/pad/xy", vec![text()]), to("/pad/xy/y", vec![Int(0)])];
    assert_eq!(mixed, parts);
    let short = left(&both, "/pad/xy", vec![Float(1.0)]);
    assert_eq!(short, [to("/pad/xy/x", vec![Int(1920)])]);
    // With no number to send elsewhere the message goes as it is, empty or not picked.
    assert_eq!(left(&both, "/pad/xy", vec![]), [to("/pad/xy", vec![])]);
    let other = vec![Float(0.5), Float(0.5)];
    assert_eq!(left(&both, "/other", other.clone()), [to("/other", other)]);
}

#[test]
fn every_number_passes_an_open_row_as_it_came_and_as_and_address_still_work() {
    let mut open = RemapRow::new(1);
    open.begin(None, Some(5.0));
    assert_eq!(open.output, [0.0, 10.0]);
    let mut remap = device("", vec![open]);
    for outside in RemapOutside::ALL {
        remap.outside = outside;
        for value in [Int(12), Int(-3), Float(0.1), Float(440.0), Float(f32::MAX)] {
            assert_eq!(pass(&remap, "/a", vec![value.clone()]), [value]);
        }
    }
    remap.rows[0].as_type = RemapType::Int;
    remap.rows[0].address = "/x".into();
    let came = OscMessage {
        addr: "/a".into(),
        args: vec![Float(439.6), Text("hz".into())],
    };
    let mut left = Vec::new();
    let remapper = Remapper::of(&remap).unwrap();
    remapper.pass(came, &mut Stored, &mut left);
    let left: Vec<_> = left.into_iter().map(|m| (m.addr, m.args)).collect();
    assert_eq!(
        left,
        [
            ("/a".to_owned(), vec![Text("hz".into())]),
            ("/a/x".to_owned(), vec![Int(440)])
        ]
    );
}
