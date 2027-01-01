use super::*;

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} is not {b}");
}

/// Where each wave stands at its start, a quarter, a half and three quarters of the way round, and just
/// before it comes round again.
#[test]
fn each_wave_has_its_shape() {
    for (wave, ways) in [
        (LfoWave::Sine, [0.5, 1.0, 0.5, 0.0]),
        (LfoWave::Triangle, [0.5, 1.0, 0.5, 0.0]),
        (LfoWave::SawUp, [0.0, 0.25, 0.5, 0.75]),
        (LfoWave::SawDown, [1.0, 0.75, 0.5, 0.25]),
        (LfoWave::Square, [1.0, 1.0, 0.0, 0.0]),
    ] {
        for (turns, way) in [0.0, 0.25, 0.5, 0.75].into_iter().zip(ways) {
            for whole in [0.0, 1.0, 7.0, 4000.0] {
                near(wave.way(whole + turns), way);
            }
        }
    }
    near(LfoWave::Triangle.way(0.125), 0.75);
    near(LfoWave::Triangle.way(0.875), 0.25);
    near(LfoWave::Sine.way(1.0 / 12.0), 0.75);
    near(LfoWave::SawUp.way(0.999), 0.999);
}

/// An edge's instant is worked out from its place and rounded, so a place a hair short of it is past it.
#[test]
fn a_place_a_hair_short_of_an_edge_is_on_it() {
    for hair in [-1e-9, 0.0, 1e-9] {
        near(LfoWave::Square.way(3.5 + hair), 0.0);
        near(LfoWave::Square.way(4.0 + hair), 1.0);
        near(LfoWave::SawUp.way(4.0 + hair), 0.0);
        near(LfoWave::Square.to_next_edge(3.5 + hair).unwrap(), 0.5);
    }
    near(LfoWave::Square.to_next_edge(3.2).unwrap(), 0.3);
    assert_eq!(LfoWave::Sine.to_next_edge(3.2), None);
}

/// What `ways_between` allows takes in everything the wave does there, and no more than it needs.
#[test]
fn the_ways_between_two_places_hold_every_way_there() {
    for wave in LfoWave::ALL {
        for from in (0..40).map(|n| f64::from(n) / 16.0) {
            for length in (0..40).map(|n| f64::from(n) / 23.0) {
                let [low, high] = wave.ways_between(from, from + length);
                let steps = 2000;
                let ways =
                    (0..=steps).map(|n| wave.way(from + length * f64::from(n) / f64::from(steps)));
                let (mut least, mut most) = (f64::INFINITY, f64::NEG_INFINITY);
                for way in ways {
                    assert!(
                        (low - 1e-9..=high + 1e-9).contains(&way),
                        "{wave:?} {from} {length}"
                    );
                    (least, most) = (least.min(way), most.max(way));
                }
                let slack = (least - low).max(high - most);
                assert!(slack < 0.01, "{wave:?} {from} {length}: {slack}");
            }
        }
    }
}

#[test]
fn a_rate_is_as_long_as_its_name() {
    let (common, waltz) = (TimeSignature::default(), TimeSignature::new(3, 4).unwrap());
    let beats = |rate: LfoRate, signature| rate.length(signature).ticks() as f64 / 960.0;
    assert_eq!(
        LfoRate::ALL.map(|rate| beats(rate, common)),
        [32.0, 16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.25]
    );
    assert_eq!(
        LfoRate::ALL.map(|rate| beats(rate, waltz)),
        [24.0, 12.0, 6.0, 3.0, 2.0, 1.0, 0.5, 0.25]
    );
}

#[test]
fn a_new_lfo_stores_nothing() {
    let text = ron::to_string(&LfoDevice::default()).unwrap();
    assert_eq!(text, "()");
    let read: LfoDevice = ron::from_str("()").unwrap();
    assert_eq!(read, LfoDevice::default());
    assert_eq!((read.sync, read.rate), (LfoSync::Clip, LfoRate::Bar));
    assert!(read.repeats);
}

#[test]
fn what_a_later_build_does_is_refused_by_name() {
    let refusal = |change: &dyn Fn(&mut LfoDevice)| {
        let mut lfo = LfoDevice::default();
        assert!(lfo.validate().is_ok());
        change(&mut lfo);
        lfo.validate().unwrap_err().0
    };
    for text in [
        refusal(&|lfo| lfo.wave = LfoWave::Jump),
        refusal(&|lfo| lfo.wave = LfoWave::Glide),
        refusal(&|lfo| lfo.wave = LfoWave::Wander),
        refusal(&|lfo| lfo.spread = 50.0),
        refusal(&|lfo| lfo.repeats = false),
    ] {
        assert!(text.contains("a newer build"), "{text}");
    }
    let offered = LfoDevice::default();
    let info = offered.info(LfoParameter::Wave);
    let names: Vec<_> = info.fields[0].value_labels();
    assert_eq!(names, ["Sine", "Triangle", "Saw Up", "Saw Down", "Square"]);
}

#[test]
fn values_out_of_range_are_refused() {
    let with = |change: &dyn Fn(&mut LfoDevice)| {
        let mut lfo = LfoDevice::default();
        change(&mut lfo);
        lfo.validate().is_ok()
    };
    for (rate, valid) in [
        (0.01, true),
        (20.0, true),
        (0.0, false),
        (20.1, false),
        (f64::NAN, false),
    ] {
        assert_eq!(with(&|lfo| lfo.free_rate = rate), valid, "{rate} Hz");
    }
    for (phase, valid) in [
        (0.0, true),
        (360.0, true),
        (-1.0, false),
        (361.0, false),
        (f64::NAN, false),
    ] {
        assert_eq!(with(&|lfo| lfo.phase = phase), valid, "{phase} degrees");
    }
}

#[test]
fn its_values_are_parameters_that_send_nothing() {
    let mut lfo = LfoDevice::default();
    let set = |lfo: &mut LfoDevice, key: &str, value: f64| {
        lfo.set_values(
            &ParameterKey(key.into()),
            &[(FieldKey("value".into()), value)],
        );
    };
    set(&mut lfo, "wave", 4.0);
    set(&mut lfo, "rate", 5.0);
    set(&mut lfo, "free-rate", 2.5);
    set(&mut lfo, "phase", 90.0);
    assert_eq!((lfo.wave, lfo.rate), (LfoWave::Square, LfoRate::Quarter));
    assert_eq!((lfo.free_rate, lfo.phase), (2.5, 90.0));
    for parameter in lfo.parameters() {
        assert_eq!(lfo.address_piece(&parameter.key), None);
        assert_eq!(lfo.parameter(&parameter.key).unwrap().name, parameter.name);
    }
}
