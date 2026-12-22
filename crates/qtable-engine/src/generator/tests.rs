use super::*;
use crate::model::{
    DefinitionId, DeviceId, MonitorDevice, PULSE_BEAT_OUTPUT, PULSE_LEVEL_OUTPUT, PulseDevice,
    SurfaceDevice, TrackId,
};
use driver::{Driver, Timeline};
use std::time::Instant;

const STREAM: StreamId = StreamId {
    track: TrackId(1),
    device: DeviceId(2),
};

fn ms(n: u64) -> RunTime {
    RunTime(n * 1_000_000)
}

#[test]
fn the_random_source_is_splitmix64_and_frozen() {
    // SplitMix64's published outputs for seeds 0, 1 and 42: a change of algorithm, constant or
    // seeding changes every seeded stream, so it must fail here first.
    for (seed, expected) in [
        (
            0,
            [
                0xE220_A839_7B1D_CDAF,
                0x6E78_9E6A_A1B9_65F4,
                0x06C4_5D18_8009_454F,
            ],
        ),
        (
            1,
            [
                0x910A_2DEC_8902_5CC1,
                0xBEEB_8DA1_658E_EC67,
                0xF893_A2EE_FB32_555E,
            ],
        ),
        (
            42,
            [
                0xBDD7_3226_2FEB_6E95,
                0x28EF_E333_B266_F103,
                0x4752_6757_130F_9F52,
            ],
        ),
    ] {
        let mut random = Random::new(seed);
        assert_eq!(expected.map(|_| random.next_u64()), expected, "seed {seed}");
    }
    let mut random = Random::new(0);
    assert_eq!(random.next_f64(), 0.883_310_808_213_642_6);
    assert_eq!(random.next_f64(), 0.431_527_997_048_509_97);
}

#[test]
fn floats_from_the_random_source_lie_in_the_unit_interval() {
    let mut random = Random::new(7);
    for _ in 0..10_000 {
        let draw = random.next_f64();
        assert!((0.0..1.0).contains(&draw), "{draw}");
    }
}

fn tick_for<'a>(values: &'a [f64], random: &'a mut Random, outputs: usize) -> Tick<'a> {
    let window = Window {
        index: 0,
        from: RunTime::ZERO,
        to: RunTime::ZERO,
    };
    Tick::new(window, values, random, outputs)
}

#[test]
fn the_emitter_cuts_each_kind_of_bad_message_and_counts_it() {
    let mut random = Random::new(0);
    let mut tick = tick_for(&[], &mut random, 2);
    tick.emit(0, &[OscArgument::Int(1)]);
    tick.emit(2, &[OscArgument::Int(2)]);
    tick.emit(1, &vec![OscArgument::Int(3); MAX_ARGS + 1]);
    tick.emit(1, &[OscArgument::Float(f32::NAN)]);
    tick.emit(1, &[OscArgument::Float(f32::INFINITY)]);
    tick.emit(1, &vec![OscArgument::Int(4); MAX_ARGS]);
    let (messages, faults) = tick.finish();
    assert_eq!(
        messages
            .iter()
            .map(|m| (m.output, m.args.len()))
            .collect::<Vec<_>>(),
        [(0, 1), (1, MAX_ARGS)],
        "good messages pass in emitted order"
    );
    assert_eq!(faults.count(Fault::UndeclaredOutput), 1);
    assert_eq!(faults.count(Fault::TooManyArgs), 1);
    assert_eq!(faults.count(Fault::NonFinite), 2);
    assert_eq!(faults.count(Fault::Flood), 0);
    assert_eq!(faults.total(), 4);
}

#[test]
fn the_emitter_stops_a_flood_at_the_cap() {
    let mut random = Random::new(0);
    let mut tick = tick_for(&[], &mut random, 1);
    for n in 0..MAX_MESSAGES + 10 {
        tick.emit(0, &[OscArgument::Int(n as i32)]);
    }
    let (messages, faults) = tick.finish();
    assert_eq!(messages.len(), MAX_MESSAGES);
    assert_eq!(
        messages.last().unwrap().args,
        [OscArgument::Int(MAX_MESSAGES as i32 - 1)]
    );
    assert_eq!(faults.count(Fault::Flood), 10);
}

#[test]
fn a_stream_declares_at_most_max_outputs() {
    let mut random = Random::new(0);
    let mut tick = tick_for(&[], &mut random, MAX_OUTPUTS + 4);
    tick.emit(MAX_OUTPUTS - 1, &[]);
    tick.emit(MAX_OUTPUTS, &[]);
    let (messages, faults) = tick.finish();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].output, u8::MAX);
    assert_eq!(faults.count(Fault::UndeclaredOutput), 1);
}

#[test]
fn faults_count_merge_and_saturate() {
    let mut faults = Faults::default();
    assert!(faults.is_empty());
    for fault in Fault::ALL {
        faults.add(fault);
    }
    let mut more = faults;
    more.merge(&faults);
    assert!(Fault::ALL.iter().all(|fault| more.count(*fault) == 2));
    assert_eq!(more.total(), 14);
}

#[test]
fn a_clock_opened_and_closed_out_of_order_never_counts_time_twice() {
    let t0 = Instant::now();
    let at = |n: u64| t0 + std::time::Duration::from_millis(n);
    let mut clock = RunClock::new();
    assert!(!clock.is_open());
    assert_eq!(clock.read(at(50)), RunTime::ZERO);
    assert_eq!(clock.instant_of(ms(10)), None, "closed: no instant");

    clock.open(at(100));
    clock.open(at(150)); // already open: no change
    assert_eq!(clock.read(at(130)), ms(30));
    assert_eq!(clock.read(at(90)), RunTime::ZERO, "before the opening");
    assert_eq!(clock.instant_of(ms(30)), Some(at(130)));

    clock.close(at(200));
    assert_eq!(clock.read(at(500)), ms(100));
    // A reopening stamped before the close is taken at the close.
    clock.open(at(180));
    assert_eq!(clock.read(at(260)), ms(160));
    assert_eq!(clock.instant_of(ms(40)), Some(at(200)), "already passed");
    // A close stamped before the reopening freezes at the reopening.
    clock.close(at(190));
    assert_eq!(clock.read(at(900)), ms(100));
}

#[test]
fn periods_are_clamped_to_sixty_hertz_and_one_second() {
    use std::time::Duration;
    assert_eq!(clamp_period(Duration::ZERO), MIN_PERIOD);
    assert_eq!(
        clamp_period(Duration::from_millis(40)),
        Duration::from_millis(40)
    );
    assert_eq!(clamp_period(Duration::from_secs(9)), MAX_PERIOD);
}

#[test]
fn only_generating_kinds_build_a_generator() {
    assert!(
        build(
            &DeviceKind::Surface(SurfaceDevice::new(DefinitionId(1))),
            None
        )
        .is_none()
    );
    assert!(build(&DeviceKind::Monitor(MonitorDevice::default()), None).is_none());
    assert!(build(&DeviceKind::Pulse(PulseDevice::default()), None).is_some());
}

#[test]
fn a_pulse_rebuilt_with_a_carry_keeps_its_count() {
    let kind = DeviceKind::Pulse(PulseDevice::default());
    let (mut driver, mut first) = Driver::start(STREAM, &kind).unwrap();
    let values = Timeline::new(vec![0.25]);
    driver.run_windows(first.as_mut(), &values, [ms(0), ms(1000), ms(2000)]);

    let mut carried = build(&kind, Some(first)).unwrap();
    let block = driver.render(carried.as_mut(), ms(3000), &values);
    assert_eq!(block.messages[1].args, [OscArgument::Int(3)]);

    let mut fresh = build(&kind, None).unwrap();
    let block = driver.render(fresh.as_mut(), ms(4000), &values);
    assert_eq!(block.messages[1].args, [OscArgument::Int(1)]);
}

#[test]
fn pulse_echoes_level_and_beats_each_second_its_window_crosses() {
    let kind = DeviceKind::Pulse(PulseDevice::default());
    assert_eq!(
        value_slots(&kind),
        [(ParameterKey("level".into()), FieldKey("value".into()))]
    );
    let (mut driver, mut pulse) = Driver::start(STREAM, &kind).unwrap();
    let values = Timeline::new(vec![0.25]).set(ms(500), 0, 0.75);

    let first = driver.render(pulse.as_mut(), ms(0), &values);
    assert_eq!((first.tick, first.at, first.next), (0, ms(0), ms(40)));
    assert_eq!(first.messages.len(), 1);
    assert_eq!(first.messages[0].output as usize, PULSE_LEVEL_OUTPUT);
    assert_eq!(first.messages[0].args[0], OscArgument::Float(0.25));

    // One stretched window over 2.5 s of run time: the level in force at its end, two beats.
    let stretched = driver.render(pulse.as_mut(), ms(2500), &values);
    assert_eq!(stretched.tick, 1);
    assert_eq!(stretched.messages[0].args[0], OscArgument::Float(0.75));
    let beats: Vec<_> = stretched.messages[1..]
        .iter()
        .map(|m| (m.output as usize, m.args.clone()))
        .collect();
    assert_eq!(
        beats,
        [
            (PULSE_BEAT_OUTPUT, vec![OscArgument::Int(1)]),
            (PULSE_BEAT_OUTPUT, vec![OscArgument::Int(2)]),
        ]
    );
    assert!(stretched.faults.is_empty());
}

#[test]
fn the_driver_follows_the_periods_the_generator_asks_for() {
    let kind = DeviceKind::Pulse(PulseDevice::default());
    let (mut driver, mut pulse) = Driver::start(STREAM, &kind).unwrap();
    let blocks = driver.run_until(pulse.as_mut(), &Timeline::new(vec![0.5]), ms(1000));
    assert_eq!(blocks.len(), 26, "0, 40, …, 1000 ms");
    assert!(
        blocks
            .iter()
            .enumerate()
            .all(|(n, b)| b.tick == n as u64 && b.at == ms(40 * n as u64) && b.stream == STREAM)
    );
    assert_eq!(driver.next(), ms(1040));
}

#[test]
fn a_timeline_applies_changes_at_or_before_the_instant_in_order() {
    let timeline = Timeline::new(vec![1.0, 2.0])
        .set(ms(20), 0, 5.0)
        .set(ms(10), 1, 3.0)
        .set(ms(20), 0, 6.0);
    let read = |at| {
        let mut out = [0.0; 2];
        driver::Values::read(&timeline, at, &mut out);
        out
    };
    assert_eq!(read(ms(9)), [1.0, 2.0]);
    assert_eq!(read(ms(10)), [1.0, 3.0]);
    assert_eq!(read(ms(20)), [6.0, 3.0]);
}

/// Device On leads every device's parameters in the device host (decided 2026-12-11, generators
/// included), but a generator reads its own parameters by position from its kind's own list, so
/// it never shifts their value slots: Pulse's slot 0 is Level, and Particles' slots are its own
/// parameters' arguments, none of them Device On.
#[test]
fn device_on_leading_the_device_host_shifts_no_value_slot() {
    use crate::model::{
        DEVICE_ON, Definitions, Device, DeviceHost, DeviceKind, FieldKey, ParameterKey,
    };
    let pulse = Device::new(DeviceId(1), DeviceKind::Pulse(PulseDevice::default()));
    let particles = Device::new(DeviceId(2), DeviceKind::Particles(Box::default()));
    let definitions = Definitions::default();
    for device in [&pulse, &particles] {
        let host = DeviceHost::new(device, &definitions).parameters();
        assert_eq!(host[0].key.0, DEVICE_ON, "{}", device.name);
        let KindParameters::Own(own) = device.kind.parameters() else {
            panic!("a generator keeps its own parameters");
        };
        let own: Vec<_> = own
            .parameters()
            .into_iter()
            .flat_map(|p| {
                let key = p.key;
                p.fields
                    .into_iter()
                    .map(move |f| (key.clone(), f.key.into_owned()))
            })
            .collect();
        let slots = value_slots(&device.kind);
        assert_eq!(slots, own, "{}", device.name);
        assert!(
            slots.iter().all(|(key, _)| key.0 != DEVICE_ON),
            "{}",
            device.name
        );
    }
    assert_eq!(
        value_slots(&pulse.kind),
        [(ParameterKey("level".into()), FieldKey("value".into()))]
    );
}
