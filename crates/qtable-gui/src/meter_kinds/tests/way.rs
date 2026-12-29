//! What a meter reads behind Remaps. Each message goes past the devices on its way as the engine passes
//! them (`Remapper::pass`), and the meter is asked about what comes out.
use super::*;
use qtable_engine::model::{
    AutomationEnvelope, Breakpoint, DEVICE_ON, DEVICE_ON_FIELD, Device, Lane, ParameterKey, Path,
    PathVariable, RemapDevice, RemapNumber, RemapOutside, RemapRow, Route, Track, VariableKey,
    VariableValues,
};
use qtable_engine::remap::{Remapper, Stored};
use qtable_engine::sent::OscMessage;

const A: TrackId = TrackId(801);
const B: TrackId = TrackId(802);

fn range(low: f32, high: f32) -> Range {
    Range { low, high }
}

/// Argument `argument`, from 0 to 1, leaving in `output`.
fn row(argument: u8, output: [f64; 2]) -> RemapRow {
    RemapRow {
        output,
        ..RemapRow::new(argument)
    }
}

fn at(row: RemapRow, address: &str) -> RemapRow {
    let address = address.into();
    RemapRow { address, ..row }
}

fn picking(messages: &str, rows: Vec<RemapRow>) -> RemapDevice {
    RemapDevice {
        messages: messages.into(),
        rows,
        ..RemapDevice::default()
    }
}

/// A pad's 0 to 1 to a screen of 1920 by 1080, whose top is 0.
fn pixels(messages: &str) -> RemapDevice {
    picking(messages, vec![row(1, [0.0, 1920.0]), row(2, [1080.0, 0.0])])
}

const SCREEN: Kind = Kind::Pad {
    at: 0,
    ranges: [
        Range {
            low: 0.0,
            high: 1920.0,
        },
        Range {
            low: 0.0,
            high: 1080.0,
        },
    ],
};

/// Puts `remap` last in the chain of `track`.
fn add(project: &mut Project, track: TrackId, remap: RemapDevice) -> DeviceId {
    remap.validate().unwrap();
    let track = project.track_mut(track).unwrap();
    let id = DeviceId(track.id.0 * 1000 + track.devices.len() as u64);
    let device = Device::new(id, DeviceKind::Remap(remap));
    track.devices.push(device);
    id
}

fn last_remap(project: &mut Project, track: TrackId) -> &mut RemapDevice {
    let devices = &mut project.track_mut(track).unwrap().devices;
    let DeviceKind::Remap(remap) = &mut devices.last_mut().unwrap().kind else {
        panic!("a Remap")
    };
    remap
}

/// The pads' set, its pads' track sending to the Output A, and an Output B beside it.
fn pads() -> (Project, TrackId, Source) {
    let mut set = example("xy-colour-span.qtable");
    for (id, name) in [(A, "a"), (B, "b")] {
        let output = Track::new_output(id, name, "127.0.0.1", 9);
        set.outputs.push(output);
    }
    let source = parameter_source(&set, "/pad/place");
    let track = source.track().unwrap();
    set.track_mut(track).unwrap().route = Route::single(A);
    (set, track, source)
}

fn parameter_source(project: &Project, path: &str) -> Source {
    let (track, device, key) = entry(project, path);
    Source::Parameter {
        track,
        device: DeviceRef::Chain(device),
        key,
    }
}

/// What a message of `source` arrives as at `output`.
fn arrives(
    project: &Project,
    source: Source,
    output: TrackId,
    (address, args): (&str, &[OscType]),
) -> Vec<OscMessage> {
    let mut messages = vec![OscMessage {
        addr: address.into(),
        args: args.to_vec(),
    }];
    for device in project.way_out(source.track(), source.device(), output) {
        let DeviceKind::Remap(remap) = &device.kind else {
            continue;
        };
        if device.active {
            let (remapper, mut out) = (Remapper::of(remap).unwrap(), Vec::new());
            for message in messages {
                remapper.pass(message, &mut Stored, &mut out);
            }
            messages = out;
        }
    }
    messages
}

/// Where each message that arrives at `output` goes, and what the meter of `strip` says it carries.
fn read(
    project: &Project,
    (strip, output): (TrackId, TrackId),
    source: Source,
    sent: (&str, &[OscType]),
) -> Vec<(String, Kind)> {
    let kind = match source {
        Source::Parameter { .. } => MessageKind::Parameter,
        Source::Generator { .. } if !sent.0.ends_with("start") => MessageKind::Parameter,
        _ => MessageKind::Event,
    };
    let arrived = arrives(project, source, output, sent).into_iter();
    arrived
        .map(|message| {
            let band = band(&message.addr, kind, source, &message.args);
            (message.addr, Kinds::new(project).of(strip, &band))
        })
        .collect()
}

/// The pad's middle, read by its track's meter.
fn place(set: &Project, source: Source) -> Vec<(String, Kind)> {
    let strip = source.track().unwrap();
    let sent = floats(&[0.5, 0.5]);
    read(set, (strip, A), source, ("/pad/place", &sent))
}

fn only(address: &str, kind: Kind) -> Vec<(String, Kind)> {
    vec![(address.into(), kind)]
}

fn number(range: Option<Range>) -> Kind {
    Kind::Number { at: 0, range }
}

fn bare(count: usize) -> Kind {
    Kind::Numbers {
        count,
        ranges: Ranges::default(),
    }
}

/// A lane for `parameter` of `device` in a clip of its track.
fn automate(project: &mut Project, track: TrackId, device: DeviceId, parameter: &str, field: &str) {
    let track = project.track_mut(track).unwrap();
    let mut clips = track.slots.iter_mut().filter_map(|slot| slot.clip.as_mut());
    let lanes = &mut clips.next().unwrap().lanes;
    lanes.push(Lane::Envelope(AutomationEnvelope {
        target: qtable_engine::model::ArgumentRef {
            device: DeviceRef::Chain(device),
            parameter: ParameterKey(parameter.into()),
            field: FieldKey(field.into()),
        },
        points: Vec::<Breakpoint>::new(),
        region: None,
    }));
}

#[test]
fn a_pad_sent_as_pixels_is_a_pad_in_pixels_wherever_a_bound_is_moved() {
    let (mut set, track, source) = pads();
    let as_sent = Kind::Pad {
        at: 0,
        ranges: [Range::UNIT; 2],
    };
    assert_eq!(place(&set, source), only("/pad/place", as_sent));
    let device = add(&mut set, track, pixels("/pad"));
    assert_eq!(place(&set, source), only("/pad/place", SCREEN));

    // The far edge halfway in, by a knob: the picture's scale is what was typed.
    last_remap(&mut set, track).rows[0].move_number(RemapNumber::OutEnd, 960.0);
    assert_eq!(place(&set, source), only("/pad/place", SCREEN));

    // One it doesn't pick, one switched off, and one that a lane switches.
    last_remap(&mut set, track).messages = "/other".into();
    assert_eq!(place(&set, source), only("/pad/place", as_sent));
    last_remap(&mut set, track).messages = String::new();
    set.track_mut(track)
        .unwrap()
        .devices
        .last_mut()
        .unwrap()
        .active = false;
    assert_eq!(place(&set, source), only("/pad/place", as_sent));
    automate(&mut set, track, device, DEVICE_ON, DEVICE_ON_FIELD);
    assert_eq!(place(&set, source), only("/pad/place", bare(2)));
}

#[test]
fn a_remap_left_of_the_source_changes_nothing_it_sends() {
    let (mut set, track, source) = pads();
    add(&mut set, track, pixels(""));
    set.track_mut(track).unwrap().devices.rotate_right(1);
    let ranges = [Range::UNIT; 2];
    let as_sent = Kind::Pad { at: 0, ranges };
    assert_eq!(place(&set, source), only("/pad/place", as_sent));
}

#[test]
fn two_remaps_in_a_row_are_taken_in_their_order() {
    let (mut set, track, source) = pads();
    add(&mut set, track, pixels("/pad"));
    // From pixels on to a note's velocity, but only across.
    let mut on = row(1, [0.0, 127.0]);
    on.input = [0.0, 1920.0];
    add(&mut set, track, picking("/pad", vec![on]));
    let ranges = [range(0.0, 127.0), range(0.0, 1080.0)];
    let kind = Kind::Pad { at: 0, ranges };
    assert_eq!(place(&set, source), only("/pad/place", kind));

    // Past its In range, a row on Extend goes on past its Out range.
    let mut far = picking("/pad", vec![row(2, [0.0, 2.0]), row(1, [0.0, 1.0])]);
    far.rows[1].input = [0.0, 127.0];
    far.outside = RemapOutside::Extend;
    add(&mut set, track, far);
    let ranges = [Range::UNIT, range(0.0, 2160.0)];
    let kind = Kind::Pad { at: 0, ranges };
    assert_eq!(place(&set, source), only("/pad/place", kind));
}

#[test]
fn a_remap_on_an_output_counts_on_its_strip_and_on_a_track_that_sends_nowhere_else() {
    let (mut set, track, source) = pads();
    add(&mut set, A, pixels("/pad"));
    let sent = floats(&[0.5, 0.5]);
    let on =
        |set: &Project, strip, output| read(set, (strip, output), source, ("/pad/place", &sent));
    let ranges = [Range::UNIT; 2];
    let as_sent = Kind::Pad { at: 0, ranges };
    assert_eq!(on(&set, track, A), only("/pad/place", SCREEN));
    assert_eq!(on(&set, A, A), only("/pad/place", SCREEN));

    // To B as well, which has no Remap: one row of the track's meter holds both, so no one range is
    // right for it. Each Output's own meter still knows.
    set.track_mut(track).unwrap().route = Route::Outputs(vec![A, B]);
    assert_eq!(on(&set, track, A), only("/pad/place", bare(2)));
    assert_eq!(on(&set, track, B), only("/pad/place", bare(2)));
    assert_eq!(on(&set, A, A), only("/pad/place", SCREEN));
    assert_eq!(on(&set, B, B), only("/pad/place", as_sent));
    // B off sends nothing.
    set.track_mut(B).unwrap().mixer.active = false;
    assert_eq!(on(&set, track, A), only("/pad/place", SCREEN));

    // On Main's chain it stands on every way.
    set.track_mut(A).unwrap().devices.clear();
    set.track_mut(B).unwrap().mixer.active = true;
    let main = set.main.id;
    add(&mut set, main, pixels("/pad"));
    assert_eq!(on(&set, track, B), only("/pad/place", SCREEN));
    assert_eq!(on(&set, B, B), only("/pad/place", SCREEN));
}

#[test]
fn send_as_is_followed_to_every_address_its_variable_makes() {
    let (mut set, track, source) = pads();
    let mut remap = pixels("/pad/place");
    remap.send_as = "/screen/{n}".into();
    let values = VariableValues::range(1, 4);
    remap.variable = Some(PathVariable::new(VariableKey("n".into()), "n", values));
    add(&mut set, track, remap);
    assert_eq!(place(&set, source), only("/screen/1", SCREEN));
    // One that a lane reached, though the set stands at 1.
    let sent = band(
        "/screen/3",
        MessageKind::Parameter,
        source,
        &floats(&[960.0, 540.0]),
    );
    assert_eq!(kind_of(&set, &sent), SCREEN);
    // The next one sees the new address, here at one value of the variable alone.
    add(
        &mut set,
        track,
        picking("/screen/3", vec![row(1, [0.0, 1.0])]),
    );
    let ranges = [Range::UNIT, range(0.0, 1080.0)];
    assert_eq!(kind_of(&set, &sent), Kind::Pad { at: 0, ranges });
    assert_eq!(place(&set, source), only("/screen/1", SCREEN));
    // An address nothing in the set makes: no range.
    let sent = Band {
        address: "/screen/9".into(),
        ..sent
    };
    assert_eq!(kind_of(&set, &sent), bare(2));
}

#[test]
fn what_one_remap_sends_is_followed_through_the_next() {
    // A variable's address that the next Send As replaces: every value is tried, and only 3 leads there.
    let (mut set, track, source) = pads();
    let mut first = pixels("/pad/place");
    first.send_as = "/unit/{n}".into();
    let values = VariableValues::range(1, 4);
    first.variable = Some(PathVariable::new(VariableKey("n".into()), "n", values));
    add(&mut set, track, first);
    let send_as = "/end".into();
    let next = picking("/unit/3", vec![row(1, [0.0, 1.0])]);
    add(&mut set, track, RemapDevice { send_as, ..next });
    let sent = floats(&[0.5, 540.0]);
    let sent = band("/end", MessageKind::Parameter, source, &sent);
    let ranges = [Range::UNIT, range(0.0, 1080.0)];
    assert_eq!(kind_of(&set, &sent), Kind::Pad { at: 0, ranges });

    // Two numbers apart, each through the same row of the next, on Extend.
    let (mut set, track, source) = pads();
    let mut split = pixels("/pad");
    split.rows[0].address = "/x".into();
    split.rows[1].address = "/y".into();
    add(&mut set, track, split);
    let mut thousands = picking("", vec![row(1, [0.0, 1.0])]);
    thousands.rows[0].input = [0.0, 1000.0];
    thousands.outside = RemapOutside::Extend;
    add(&mut set, track, thousands);
    let both = [("/pad/place/x", 1.92), ("/pad/place/y", 1.08)];
    let both = both.map(|(address, high)| (address.to_owned(), number(Some(range(0.0, high)))));
    assert_eq!(place(&set, source), both);
}

#[test]
fn a_variable_of_many_values_is_read_back_from_the_address() {
    let (mut set, track, source) = pads();
    let mut remap = pixels("/pad/place");
    remap.rows[0].address = "/x".into();
    remap.rows[1].address = "/y".into();
    remap.send_as = "/unit{n}/at".into();
    let variable = |values| Some(PathVariable::new(VariableKey("n".into()), "n", values));
    remap.variable = variable(VariableValues::range(0, 100_000));
    add(&mut set, track, remap);
    let across = number(Some(range(0.0, 1920.0)));
    let x = |set: &Project, address: &str| {
        let sent = floats(&[960.0]);
        kind_of(set, &band(address, MessageKind::Parameter, source, &sent))
    };
    assert_eq!(x(&set, "/unit71234/at/x"), across);
    assert_eq!(x(&set, "/unit100001/at/x"), number(None));
    // Names, one the beginning of another.
    let names = ["low", "lower"];
    last_remap(&mut set, track).variable = variable(VariableValues::names(names));
    assert_eq!(x(&set, "/unitlower/at/x"), across);
    assert_eq!(x(&set, "/unitlow/at/x"), across);
    assert_eq!(x(&set, "/unitlowest/at/x"), number(None));

    // In the Surface's own path, where only the rows' Addresses change what it sends to.
    let mut set = example("path-variable.qtable");
    let (track, device, _) = entry(&set, "/debug/id");
    let mut view = set.surface_view_mut(device).unwrap();
    let mut field = FieldDef::new(FieldKey("v".into()), FieldType::Float, false);
    field.control = Control::Slider;
    view.definition_mut().events[0].fields = vec![field];
    view.instance_mut().variables[0].values = VariableValues::range(0, 100_000);
    let row = at(row(1, [0.0, 1920.0]), "/x");
    add(&mut set, track, picking("", vec![row]));
    let clip = set.track(track).unwrap().slots.iter();
    let clip = clip
        .filter_map(|slot| slot.clip.as_ref())
        .next()
        .unwrap()
        .id;
    let source = Source::hit(track, clip, 0, Some(device));
    let hit = |address: &str| {
        let sent = floats(&[960.0]);
        kind_of(&set, &band(address, MessageKind::Event, source, &sent))
    };
    let dot = |range| Kind::Hit {
        ranges: [range, None, None, None],
    };
    assert_eq!(hit("/71234/debug/id/x"), dot(Some(range(0.0, 1920.0))));
    assert_eq!(hit("/71234/debug/other/x"), dot(None));
}

#[test]
fn a_number_at_an_address_of_its_own_keeps_its_own_range() {
    let (mut set, track, source) = pads();
    let mut split = pixels("/pad");
    split.rows[0].address = "/x".into();
    add(&mut set, track, split);
    let (x, y) = (range(0.0, 1920.0), range(0.0, 1080.0));
    let both = [("/pad/place", y), ("/pad/place/x", x)];
    let both = both.map(|(address, range)| (address.to_owned(), number(Some(range))));
    assert_eq!(place(&set, source), both);

    // Two at one address share one row of the meter: a range only where they share that.
    let remap = last_remap(&mut set, track);
    remap.rows[0] = at(row(1, [0.0, 1920.0]), "/at");
    remap.rows[1] = at(row(2, [1080.0, 0.0]), "/at");
    let twice = |range| vec![("/pad/place/at".to_owned(), number(range)); 2];
    let first = place(&set, source);
    assert_eq!(first, twice(None));
    let remap = last_remap(&mut set, track);
    remap.rows[1].output = [1920.0, 0.0];
    assert_eq!(place(&set, source), twice(Some(x)));
}

#[test]
fn a_point_leaves_its_bounds_for_the_range_a_remap_gives_it() {
    let (mut set, track, _) = pads();
    let bounds = ParticleBounds {
        x_min: -5.0,
        x_max: 5.0,
        y_min: 0.0,
        y_max: 3.0,
    };
    let mut settings = ParticlesSettings {
        bounds,
        ..ParticlesSettings::default()
    };
    let particles = |settings: &ParticlesSettings| {
        let mut definitions = qtable_engine::model::Definitions::default();
        let mut device = NewDevice::Particles.build(DeviceId(900), &mut definitions);
        let DeviceKind::Particles(particles) = &mut device.kind else {
            unreachable!()
        };
        particles.settings = settings.clone();
        device
    };
    set.track_mut(track).unwrap().devices = vec![particles(&settings)];
    let update = Source::generator(track, DeviceId(900), ParticleOutput::Update.key());
    let address = settings.update.address.text().to_owned();
    let one = [
        OscType::Int(7),
        OscType::Float(1.0),
        OscType::Float(2.0),
        OscType::Float(0.5),
        OscType::Int(1),
    ];
    let point = |set: &Project, args: &[OscType]| read(set, (track, A), update, (&address, args));
    let several = |ranges| Kind::Numbers { count: 4, ranges };
    let y = range(0.0, 3.0);

    // X in its bounds to 0..1920; Y untouched; the point's number, which has no range, on Extend.
    let mut across = row(2, [0.0, 1920.0]);
    across.input = [-5.0, 5.0];
    let mut remap = picking("", vec![across.clone(), row(1, [0.0, 10.0])]);
    remap.outside = RemapOutside::Extend;
    add(&mut set, track, remap);
    let screen = range(0.0, 1920.0);
    let moved = several([None, Some(screen), Some(y), None]);
    assert_eq!(point(&set, &one), only(&address, moved));

    // In a frame a row takes what stands at its place, and an address of its own is still found.
    settings.form = ParticleForm::Frame;
    let mut frame = vec![OscType::Int(2)];
    frame.extend(one.iter().chain(&one).cloned());
    across.argument = 3;
    let remap = picking("", vec![at(across, "/x")]);
    set.track_mut(track).unwrap().devices = vec![particles(&settings)];
    add(&mut set, track, remap);
    let rest = several([None, None, Some(y), None]);
    let split = [
        (address.clone(), rest),
        (format!("{address}/x"), number(Some(screen))),
    ];
    assert_eq!(point(&set, &frame), split);
}

#[test]
fn a_control_that_a_remap_takes_apart_is_what_is_left_of_it() {
    let (mut set, _, _) = pads();
    // One end of a span in another range than the other: two numbers. Both, still a span.
    let source = parameter_source(&set, "/span/window");
    let track = source.track().unwrap();
    let sent = floats(&[0.25, 0.75]);
    let output = set.path_destinations(track)[0].id;
    let window = |set: &Project| read(set, (track, output), source, ("/span/window", &sent));
    let [(_, Kind::Span { range: own, .. })] = window(&set)[..] else {
        panic!("a span as sent");
    };
    add(&mut set, track, picking("", vec![row(1, [0.0, 100.0])]));
    let ranges = [Some(range(0.0, 100.0)), Some(own), None, None];
    assert_eq!(
        window(&set),
        only("/span/window", Kind::Numbers { count: 2, ranges })
    );
    set.track_mut(track).unwrap().devices.pop();
    let ends = vec![row(1, [0.0, 100.0]), row(2, [0.0, 100.0])];
    add(&mut set, track, picking("", ends));
    let span = Kind::Span {
        at: 0,
        range: range(0.0, 100.0),
    };
    assert_eq!(window(&set), only("/span/window", span));

    // A colour's three numbers as bytes are the same colour.
    let source = parameter_source(&set, "/colour/lamp");
    let track = source.track().unwrap();
    let bytes = (1..=3).map(|argument| row(argument, [0.0, 255.0]));
    add(&mut set, track, picking("", bytes.collect()));
    let output = set.path_destinations(track)[0].id;
    let sent = floats(&[1.0, 0.5, 0.0]);
    let lamp = read(&set, (track, output), source, ("/colour/lamp", &sent));
    let colour = Kind::Colour {
        at: 0,
        model: ColourModel::Rgb,
        ranges: [Range::BYTE; 3],
    };
    assert_eq!(lamp, only("/colour/lamp", colour));
}

#[test]
fn a_toggle_is_a_switch_while_its_off_is_still_0() {
    let (mut set, track, source) = pads();
    change(&mut set, "/pad/place", |fields| {
        fields.truncate(1);
        fields[0].joint = None;
        fields[0].control = Control::Toggle;
    });
    let read = |set: &Project| read(set, (track, A), source, ("/pad/place", &floats(&[1.0])));
    let switch = only("/pad/place", Kind::Switch { at: 0 });
    let (on, off) = ([0.0, 127.0], [127.0, 0.0]);
    let device = add(&mut set, track, picking("", vec![row(1, on)]));
    assert_eq!(read(&set), switch);
    let key = row(1, on).parameter_key();
    let mut moved = set.clone();
    automate(&mut moved, track, device, &key.0, "out_start");
    let velocity = only("/pad/place", number(Some(range(0.0, 127.0))));
    assert_eq!(read(&moved), velocity);
    set.track_mut(track).unwrap().devices.pop();
    add(&mut set, track, picking("", vec![row(1, off)]));
    assert_eq!(read(&set), velocity);
}

#[test]
fn a_hit_is_followed_from_the_event_that_was_sent() {
    // One Surface under `/{box}`, 0 to 3, whose clip pins the box on each hit.
    let mut set = example("path-variable.qtable");
    let (track, device, _) = entry(&set, "/debug/id");
    let clip = {
        let slots = set.track(track).unwrap().slots.iter();
        let mut clips = slots.filter_map(|slot| slot.clip.as_ref());
        clips.next().unwrap().id
    };
    let mut view = set.surface_view_mut(device).unwrap();
    let events = &mut view.definition_mut().events;
    let mut field = FieldDef::new(FieldKey("v".into()), FieldType::Float, false);
    field.range = Some([0.0, 4.0]);
    field.control = Control::Slider;
    events[0].fields = vec![field.clone()];
    field.range = Some([0.0, 10.0]);
    events.push(EventDef {
        key: EntryKey("other".into()),
        path: OscAddress::Relative("/other".into()),
        fields: vec![field],
        ..events[0].clone()
    });
    let output = set.path_destinations(track)[0].id;
    let source = Source::hit(track, clip, 0, Some(device));
    let hit = |set: &Project, address: &str| {
        read(set, (track, output), source, (address, &floats(&[0.5])))
    };
    let dot = |high| Kind::Hit {
        ranges: [Some(range(0.0, high)), None, None, None],
    };
    // Extend, so that the range shows which event it was.
    let mut remap = picking("/*/debug", vec![row(1, [0.0, 2.0])]);
    remap.outside = RemapOutside::Extend;
    remap.send_as = "/box".into();
    add(&mut set, track, remap);
    assert_eq!(hit(&set, "/2/debug/id"), only("/box/id", dot(8.0)));
    assert_eq!(hit(&set, "/2/other"), only("/2/other", dot(10.0)));

    // More values than are followed: no range, though the hit is still a hit.
    let device = set.track_mut(track).unwrap().devices.first_mut().unwrap();
    let DeviceKind::Surface(surface) = &mut device.kind else {
        unreachable!()
    };
    surface.variables[0].values = VariableValues::range(0, 5000);
    let ranges = Ranges::default();
    assert_eq!(
        hit(&set, "/2/debug/id"),
        only("/box/id", Kind::Hit { ranges })
    );
}

#[test]
fn a_message_no_surface_declares_has_the_range_a_clamped_row_gives_it() {
    use qtable_engine::model::{TriggerRow, TriggersDevice};
    let (mut set, track, _) = pads();
    let entries = ["/cue 3 fast", "/cue/{rand(0, 4)} 3"]
        .iter()
        .enumerate()
        .map(|(n, text)| TriggerRow::parse(EntryKey(n.to_string()), "", text).unwrap());
    let mut triggers = TriggersDevice {
        path: Path::new("/show").unwrap(),
        entries: entries.collect(),
    };
    let device = |triggers: &TriggersDevice| {
        Device::new(DeviceId(900), DeviceKind::Triggers(triggers.clone()))
    };
    let clip = set.track(track).unwrap().slots.iter();
    let clip = clip
        .filter_map(|slot| slot.clip.as_ref())
        .next()
        .unwrap()
        .id;
    let source = Source::hit(track, clip, 0, Some(DeviceId(900)));
    let sent = [OscType::Int(3), text("fast")];
    let cue = |set: &Project| read(set, (track, A), source, ("/show/cue", &sent));
    let dot = |range| Kind::Hit {
        ranges: [range, None, None, None],
    };
    set.track_mut(track).unwrap().devices = vec![device(&triggers)];
    let faders = picking("", vec![row(1, [0.0, 100.0])]);
    add(&mut set, track, faders.clone());
    let hundred = Some(range(0.0, 100.0));
    assert_eq!(cue(&set), only("/show/cue", dot(hundred)));
    // Sent elsewhere, it is found by its row, but not while another's address is drawn at each send.
    set.track_mut(track).unwrap().devices.truncate(1);
    let send_as = "/desk".into();
    add(&mut set, track, RemapDevice { send_as, ..faders });
    assert_eq!(cue(&set), only("/desk/show/cue", dot(None)));
    triggers.entries.truncate(1);
    set.track_mut(track).unwrap().devices[0] = device(&triggers);
    assert_eq!(cue(&set), only("/desk/show/cue", dot(hundred)));

    // Two rows at one address are told apart by how much they say.
    let rows = ["/cue 3", "/cue 3 4"].iter().enumerate();
    let rows = rows.map(|(n, text)| TriggerRow::parse(EntryKey(n.to_string()), "", text).unwrap());
    triggers.entries = rows.collect();
    set.track_mut(track).unwrap().devices[0] = device(&triggers);
    let two = [OscType::Int(3), OscType::Int(4)];
    last_remap(&mut set, track).rows.push(row(2, [0.0, 10.0]));
    let ranges = [hundred, Some(range(0.0, 10.0)), None, None];
    let sent = read(&set, (track, A), source, ("/show/cue", &two));
    assert_eq!(sent, only("/desk/show/cue", Kind::Hit { ranges }));
}

#[test]
fn an_open_row_gives_no_range_and_takes_none_away() {
    let open = |argument| {
        let mut row = RemapRow::new(argument);
        row.begin(None, Some(5.0));
        row
    };
    let (mut set, track, source) = pads();
    let bare = place(&set, source);
    let id = add(&mut set, track, picking("", vec![open(1), open(2)]));
    assert_eq!(place(&set, source), bare);
    // A lane on one of its numbers sets that row while it is there: the pad is then no one square.
    automate(&mut set, track, id, "number-1", "out-end");
    assert_ne!(place(&set, source), bare);
    // At an address of its own the number still keeps the range its Surface declares.
    last_remap(&mut set, track).rows = vec![at(open(1), "/x")];
    let (address, kind) = &place(&set, source)[1];
    assert!(address.ends_with("/x"), "{address}");
    assert_eq!(
        *kind,
        number(Some(range(0.0, 10.0))),
        "its lane is still there"
    );
    set.track_mut(track)
        .unwrap()
        .slots
        .iter_mut()
        .for_each(|slot| {
            if let Some(clip) = &mut slot.clip {
                clip.lanes.clear();
            }
        });
    assert_eq!(place(&set, source)[1].1, number(Some(range(0.0, 1.0))));
}
