//! A Remap in a chain: what leaves is what came with its numbers changed, from every producer, whole and in
//! order, and what a lane moves is read at the message's beat.
use super::*;
use rosc::OscType;

const REMAP: DeviceId = DeviceId(80);

fn remap(messages: &str, outside: RemapOutside, rows: Vec<RemapRow>) -> RemapDevice {
    RemapDevice {
        messages: messages.into(),
        outside,
        rows,
        ..RemapDevice::default()
    }
}

fn device(remap: RemapDevice) -> Device {
    Device::new(REMAP, DeviceKind::Remap(remap))
}

/// The row for `argument`, from 0 to 1.
fn row(argument: u8, output: [f64; 2], as_type: RemapType) -> RemapRow {
    let mut row = RemapRow {
        as_type,
        ..RemapRow::new(argument)
    };
    row.type_output(output);
    row
}

fn sent(datagrams: &[Datagram]) -> Vec<OscMessage> {
    fn unpack(packet: OscPacket, into: &mut Vec<OscMessage>) {
        match packet {
            OscPacket::Message(message) => into.push(message),
            OscPacket::Bundle(bundle) => bundle.content.into_iter().for_each(|p| unpack(p, into)),
        }
    }
    let mut messages = Vec::new();
    for sent in datagrams {
        let (_, packet) = rosc::decoder::decode_udp(&sent.bytes).unwrap();
        unpack(packet, &mut messages);
    }
    messages
}

/// A clip whose hits each send `/pad/xy` with two Floats.
fn pad(delay_ms: f64, hits: &[(u64, [f32; 2])]) -> Track {
    let positions: Vec<u64> = hits.iter().map(|(at, _)| *at).collect();
    let mut track = clip_track(1, A, delay_ms, 960, &positions);
    edit_built(1, |definition| {
        let event = &mut definition.events[0];
        event.path = OscAddress::Relative("/pad/xy".into());
        let field = |key: &str| FieldDef::new(FieldKey(key.into()), FieldType::Float, false);
        event.fields = vec![field("x"), field("y")];
    });
    let clip = track.slots[0].clip.as_mut().unwrap();
    for (event, (_, place)) in clip.events.iter_mut().zip(hits) {
        event.arguments = place.map(OscArgument::Float).to_vec();
    }
    track
}

fn run(p: Project, until: u64) -> Sim {
    let sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire();
    let mut sim = sim.launched();
    sim.run_until(sim.start + MS(until));
    sim
}

/// The first argument of each message that left.
fn firsts(sim: &Sim) -> Vec<OscType> {
    let messages = sent(&sim.datagrams).into_iter();
    messages.map(|message| message.args[0].clone()).collect()
}

#[test]
fn a_pad_from_0_to_1_leaves_as_pixels_with_its_top_at_0() {
    let hits = [(0, [0.0, 0.0]), (240, [1.0, 1.0]), (480, [0.42, 0.71])];
    let mut track = pad(0.0, &hits);
    let rows = vec![
        row(1, [0.0, 1920.0], RemapType::Int),
        row(2, [1080.0, 0.0], RemapType::Int),
    ];
    track
        .devices
        .push(device(remap("/pad/xy", RemapOutside::Clamp, rows)));
    let sim = run(project(120.0, &[A], vec![track]), 400);
    let left: Vec<_> = sent(&sim.datagrams).into_iter().map(|m| m.args).collect();
    let ints = |x, y| vec![OscType::Int(x), OscType::Int(y)];
    assert_eq!(left, [ints(0, 1080), ints(1920, 0), ints(806, 313)]);
}

#[test]
fn what_leaves_is_what_came_changed_whole_and_in_order_from_every_producer() {
    let rows = vec![row(1, [100.0, -400.0], RemapType::Same)];
    let settings = remap("", RemapOutside::Extend, rows);
    let remapper = crate::remap::Remapper::of(&settings).unwrap();
    let play = |p: Project| {
        let (mut sim, _) = streamed(p, (400, 40), 390, |_| {});
        sim.run_until(sim.start + MS(419));
        sent(&sim.datagrams)
    };
    let hits = [(0, [0.1, 0.2]), (120, [0.3, 0.4]), (240, [0.5, 0.6])];
    let hits = ("hits", project(120.0, &[A], vec![pad(0.0, &hits)]));
    // The first of the producers sends no arguments.
    for (producer, p) in producers().into_iter().skip(1).chain([hits]) {
        for bundle in [false, true] {
            let mut p = p.clone();
            p.outputs[0].output.as_mut().unwrap().stage.bundle = bundle;
            let mut with = p.clone();
            with.main.devices.push(device(settings.clone()));
            let came = play(p);
            let mut changed = came.clone();
            for message in &mut changed {
                remapper.change(message, &mut crate::remap::Stored);
            }
            assert!(came.len() >= 3, "{producer}");
            assert_ne!(changed, came, "{producer}");
            assert_eq!(play(with), changed, "{producer}, Bundle {bundle}");
        }
    }
}

/// Hits of 1 every 125 ms, each 50 ms late, past a Remap on their own track that sends 0 to 100.
fn eighths() -> Project {
    let hits = [0, 240, 480, 720].map(|at| (at, [1.0, 0.0]));
    let mut track = pad(50.0, &hits);
    let rows = vec![row(1, [0.0, 100.0], RemapType::Int)];
    track
        .devices
        .push(device(remap("/pad", RemapOutside::Clamp, rows)));
    project(120.0, &[A], vec![track])
}

#[test]
fn a_lane_moves_a_bound_by_the_beat_of_the_message() {
    let mut p = eighths();
    let point = |at, value| Breakpoint::new(BeatTime(at), value);
    // From 100 down to 0 over the clip: 100, 75, 50 and 25 at the hits. By the time each leaves, 50 ms
    // on, the lane stands 10 lower.
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef {
            device: DeviceRef::Chain(REMAP),
            parameter: RemapRow::new(1).parameter_key(),
            field: FieldKey(RemapNumber::OutEnd.key().into()),
        },
        points: vec![point(0, 100.0), point(960, 0.0)],
    }));
    assert_eq!(firsts(&run(p, 460)), [100, 75, 50, 25].map(OscType::Int));
}

/// An open row passes its numbers as they come until something moves them: a modulator does, as a lane does,
/// and only while it is there.
#[test]
fn a_modulator_on_an_open_row_sets_it() {
    use crate::scheduler::values::ramp::{Segment, ramps};
    let mut p = eighths();
    let DeviceKind::Remap(settings) = &mut p.tracks[0].device_mut(REMAP).unwrap().kind else {
        unreachable!("made above")
    };
    settings.rows = vec![RemapRow {
        open: true,
        ..RemapRow::new(1)
    }];
    let bound = ArgumentRef {
        device: DeviceRef::Chain(REMAP),
        parameter: RemapRow::new(1).parameter_key(),
        field: FieldKey(RemapNumber::OutEnd.key().into()),
    };
    let bound = bound.on(p.tracks[0].id);
    let stored = p.field(&bound).unwrap().value;
    let left = |offset: Option<f64>| {
        let mut sim = Sim::new(p.clone(), MS(20), Duration::ZERO).on_the_wire();
        if let Some(offset) = offset {
            let steady = Segment::constant(offset, sim.start - MS(1000));
            sim.stages.set_offsets(ramps([(bound.clone(), steady)]));
        }
        let mut sim = sim.launched();
        sim.run_until(sim.start + MS(100));
        firsts(&sim)
    };
    assert_eq!(left(None), [OscType::Float(1.0)]);
    let to = (stored - 0.75) as f32;
    assert_eq!(left(Some(-0.75)), [OscType::Float(to)]);
}

#[test]
fn a_bound_moved_by_hand_goes_with_the_beats_after_it() {
    let p = eighths();
    let target = ParameterRef {
        track: p.tracks[0].id,
        device: DeviceRef::Chain(REMAP),
        key: RemapRow::new(1).parameter_key(),
    };
    let values = vec![(FieldKey(RemapNumber::OutEnd.key().into()), 40.0)];
    let mut moved = p.clone();
    edit::apply(&mut moved, ProjectEdit::SetParameter { target, values }).unwrap();
    let sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire();
    let mut sim = sim.launched();
    // After the third hit's beat (250 ms) and before it leaves (300 ms).
    sim.post_at(SchedulerCommand::UpdateProject(moved), sim.start + MS(270));
    sim.run_until(sim.start + MS(460));
    assert_eq!(firsts(&sim), [100, 100, 100, 40].map(OscType::Int));
}

#[test]
fn its_record_holds_what_came_and_the_next_device_meets_what_left() {
    let mut p = eighths();
    p.main.devices.push(monitor(90));
    let (tap, met) = place_channel(64);
    let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire();
    sim.stages.record_places(tap);
    let mut sim = sim.launched();
    sim.run_until(sim.start + MS(100));
    let met = met.try_iter().map(|(at, sent)| (at, sent.args[0].clone()));
    let came = (REMAP, OscType::Float(1.0));
    let left = (MAIN_MONITOR, OscType::Int(100));
    assert_eq!(met.collect::<Vec<_>>(), [came, left]);
}

#[test]
fn a_remap_that_is_off_changes_nothing() {
    let mut p = eighths();
    switch_off(&mut p, REMAP.0);
    assert_eq!(firsts(&run(p, 460)), vec![OscType::Float(1.0); 4]);
}

/// `eighths`, with Send As `/{t}` in place of the pick's `/pad`.
fn sent_as_t() -> Project {
    let mut p = eighths();
    let held = p.tracks[0].device_mut(REMAP).unwrap();
    let DeviceKind::Remap(remap) = &mut held.kind else {
        unreachable!("made above")
    };
    remap.set_send_as("/{t}").unwrap();
    p
}

/// The variable of `sent_as_t`, as a lane targets it.
fn t(p: &Project) -> ArgumentRef {
    let held = p.tracks[0].device(REMAP).unwrap();
    ArgumentRef {
        device: DeviceRef::Chain(REMAP),
        parameter: ParameterKey(TARGET_PATH.into()),
        field: held.path_variables()[0].field_key(),
    }
}

fn addresses(sim: &Sim) -> Vec<String> {
    let messages = sent(&sim.datagrams).into_iter();
    messages.map(|message| message.addr).collect()
}

#[test]
fn a_lane_steps_the_variable_on_the_tick_of_the_message_it_routes() {
    let mut p = sent_as_t();
    let point = |at, value| Breakpoint::new(BeatTime(at), value);
    // Each step stands on a hit's own tick, and the hits leave 50 ms after it.
    let points = [(0, 1.0), (240, 1.0), (240, 3.0), (480, 3.0), (480, 0.0)];
    let target = t(&p);
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target,
        points: points.map(|(at, value)| point(at, value)).to_vec(),
    }));
    for latency in [0, 40] {
        let mut p = p.clone();
        // However far the output puts it off, the beat decides.
        p.outputs[0].delay_ms = f64::from(latency);
        let left = addresses(&run(p, 490));
        assert_eq!(left, ["/1/xy", "/3/xy", "/0/xy", "/0/xy"], "{latency} ms");
    }
}

#[test]
fn turning_the_variable_sends_nothing_and_routes_the_beats_after_it() {
    let p = sent_as_t();
    let target = t(&p);
    let set = ProjectEdit::SetParameter {
        target: ParameterRef {
            track: p.tracks[0].id,
            device: target.device,
            key: target.parameter,
        },
        values: vec![(target.field, 2.0)],
    };
    let mut turned = p.clone();
    edit::apply(&mut turned, set).unwrap();
    let sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire();
    let mut sim = sim.launched();
    // After the third hit's beat (250 ms) and before it leaves (300 ms).
    sim.post_at(SchedulerCommand::UpdateProject(turned), sim.start + MS(270));
    sim.run_until(sim.start + MS(460));
    assert_eq!(addresses(&sim), ["/0/xy", "/0/xy", "/0/xy", "/2/xy"]);
}

#[test]
fn a_delivery_after_it_remembers_by_the_address_it_made() {
    let mut p = sent_as_t();
    let point = |at, value| Breakpoint::new(BeatTime(at), value);
    // The same numbers at each hit, to 0, 1, 1 and 0.
    let target = t(&p);
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target,
        points: [(0, 0.0), (240, 0.0), (240, 1.0), (720, 1.0), (720, 0.0)]
            .map(|(at, value)| point(at, value))
            .to_vec(),
    }));
    let delivery = DeliveryDevice {
        hits: DeliveryHits::Filter,
        ..DeliveryDevice::default()
    };
    let delivery = Device::new(DeviceId(81), DeviceKind::Delivery(delivery));
    let mut before = p.clone();
    p.tracks[0].devices.push(delivery.clone());
    assert_eq!(addresses(&run(p, 460)), ["/0/xy", "/1/xy"]);
    // Before it, it sees one address, and can't tell the two apart.
    let at = before.tracks[0].devices.iter().position(|d| d.id == REMAP);
    before.tracks[0].devices.insert(at.unwrap(), delivery);
    assert_eq!(addresses(&run(before, 460)), ["/0/xy"]);
}

/// One project for each producer, whose every message holds two numbers: twenty hits at one instant and
/// twenty at another, sixteen parameters' values, and a stream's ticks (`play_pairs`).
fn pairs() -> [(&'static str, Project); 3] {
    let of = |track| project(120.0, &[A], vec![track]);
    let hits: Vec<_> = (0..40_u8)
        .map(|n| (240 * u64::from(n / 20), [f32::from(n) / 40.0, 0.5]))
        .collect();
    let hits = of(pad(0.0, &hits));
    let values = ramp_track_on(A, 1, 1920);
    edit_built(1, |definition| {
        for parameter in &mut definition.parameters {
            let key = FieldKey("other".into());
            let field = FieldDef::new(key, FieldType::Float, true);
            parameter.fields.push(field);
        }
    });
    let values = of(values);
    let stream = of(generator_track(A, 0.0));
    [("hits", hits), ("values", values), ("stream", stream)]
}

fn play_pairs(p: Project) -> Vec<Datagram> {
    let second = |block: &mut crate::generator::Block| {
        for message in &mut block.messages {
            message.args.push(OscArgument::Float(0.25));
        }
    };
    let (mut sim, _) = streamed_as(p, (400, 40), 390, |_| {}, second);
    sim.run_until(sim.start + MS(419));
    sim.datagrams
}

#[test]
fn numbers_at_addresses_of_their_own_leave_once_in_order_and_together_under_bundle() {
    // At one of these lengths or the other, a datagram of each producer has room for the first part of a
    // message and not for the second.
    for length in [100, 130] {
        leaves_whole_and_together(length);
    }
}

/// Each message of `pairs` past a Remap that sends its numbers to two addresses, the second `length` long.
fn leaves_whole_and_together(length: usize) {
    let addresses = ["/x".into(), format!("/y/{}", "y".repeat(length))];
    let mut rows = vec![
        row(1, [0.0, 100.0], RemapType::Same),
        row(2, [0.0, 10.0], RemapType::Int),
    ];
    for (row, address) in rows.iter_mut().zip(addresses) {
        row.address = address;
    }
    let settings = remap("", RemapOutside::Extend, rows);
    let remapper = crate::remap::Remapper::of(&settings).unwrap();
    for (producer, p) in pairs() {
        for bundle in [false, true] {
            let shown = format!("{producer}, Bundle {bundle}");
            let mut p = p.clone();
            p.outputs[0].output.as_mut().unwrap().stage.bundle = bundle;
            let mut with = p.clone();
            with.main.devices.push(device(settings.clone()));
            let parts = |came: OscMessage| {
                let mut parts = Vec::new();
                remapper.pass(came, &mut crate::remap::Stored, &mut parts);
                parts
            };
            let came = sent(&play_pairs(p));
            let split: Vec<_> = came.into_iter().map(parts).collect();
            let pairs = split.iter().filter(|parts| parts.len() == 2).count();
            assert!(pairs >= 40, "{shown}: {pairs}");
            let left = play_pairs(with);
            assert_eq!(sent(&left), split.concat(), "{shown}");
            if !bundle {
                continue;
            }
            // Each message's parts are in the datagram that holds the first of them.
            let mut datagrams = left.iter().map(std::slice::from_ref).map(sent);
            let mut room = 0;
            for parts in &split {
                if room == 0 {
                    room = datagrams.next().unwrap().len();
                }
                assert!(parts.len() <= room, "{shown}: {parts:?}");
                room -= parts.len();
            }
            for datagram in &left {
                assert!(datagram.bytes.len() <= 1472, "{shown}");
            }
        }
    }
}

#[test]
fn a_delivery_after_it_drops_the_number_that_stood_still() {
    let mut rows = vec![
        row(1, [0.0, 1.0], RemapType::Same),
        row(2, [0.0, 1.0], RemapType::Same),
    ];
    rows[0].address = "/x".into();
    rows[1].address = "/y".into();
    let mut track = pad(0.0, &[(0, [0.25, 0.5]), (240, [0.75, 0.5])]);
    let split = device(remap("/pad/xy", RemapOutside::Clamp, rows));
    let delivery = DeliveryDevice {
        hits: DeliveryHits::Filter,
        ..DeliveryDevice::default()
    };
    let delivery = Device::new(DeviceId(81), DeviceKind::Delivery(delivery));
    track.devices.extend([split, delivery]);
    let sim = run(project(120.0, &[A], vec![track]), 400);
    assert_eq!(addresses(&sim), ["/pad/xy/x", "/pad/xy/y", "/pad/xy/x"]);
}

/// `eighths`, whose Remap's row is open and shows 0 to 0.5, which its hits of 1 lie past.
fn open() -> Project {
    let mut p = eighths();
    let held = p.tracks[0].device_mut(REMAP).unwrap();
    let DeviceKind::Remap(remap) = &mut held.kind else {
        unreachable!("made above")
    };
    let mut row = RemapRow::new(1);
    row.input = [0.0, 0.5];
    row.output = row.input;
    row.open = true;
    remap.rows = vec![row];
    p.validate().unwrap();
    p
}

fn out_end(value: f64) -> Lane {
    Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef {
            device: DeviceRef::Chain(REMAP),
            parameter: RemapRow::new(1).parameter_key(),
            field: FieldKey(RemapNumber::OutEnd.key().into()),
        },
        points: vec![Breakpoint::new(BeatTime(0), value)],
    })
}

#[test]
fn an_open_row_is_set_while_any_clip_has_a_lane_on_it() {
    assert_eq!(firsts(&run(open(), 460)), vec![OscType::Float(1.0); 4]);
    let mut playing = open();
    let clip = playing.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(out_end(0.25));
    assert_eq!(firsts(&run(playing, 460)), vec![OscType::Float(0.25); 4]);
    // A clip that doesn't play has as much say: else its first play would change every clip after it.
    let mut resting = open();
    let mut other = resting.tracks[0].slots[0].clone();
    let clip = other.clip.as_mut().unwrap();
    clip.id = ClipId(900);
    clip.lanes = vec![out_end(0.25)];
    resting.tracks[0].slots.push(other);
    let mut scene = resting.scenes[0].clone();
    scene.id = SceneId(900);
    resting.scenes.push(scene);
    resting.validate().unwrap();
    assert_eq!(firsts(&run(resting, 460)), vec![OscType::Float(0.5); 4]);
}

#[test]
fn a_hand_sets_an_open_row_for_the_beats_after_it_and_leaves_the_chains() {
    let p = open();
    let target = ParameterRef {
        track: p.tracks[0].id,
        device: DeviceRef::Chain(REMAP),
        key: RemapRow::new(1).parameter_key(),
    };
    let field = FieldKey(RemapNumber::OutEnd.key().into());
    let values = vec![(field.clone(), 0.25)];
    let sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire();
    let mut sim = sim.launched();
    let mut moved = (*sim.planner.project).clone();
    let set = ProjectEdit::SetParameter {
        target: target.clone(),
        values,
    };
    edit::apply(&mut moved, set).unwrap();
    let named = vec![FieldRef {
        parameter: target,
        field,
    }];
    // After the third hit's beat (250 ms) and before it leaves (300 ms).
    let edit = crate::ingress::ValueEdit::new(moved, named);
    sim.post_at(
        SchedulerCommand::UpdateParameters(edit),
        sim.start + MS(270),
    );
    sim.run_until(sim.start + MS(460));
    assert_eq!(firsts(&sim), [1.0, 1.0, 1.0, 0.25].map(OscType::Float));
}
