use super::*;
use std::collections::HashSet;

fn relative(path: &str) -> OscAddress {
    OscAddress::Relative(path.into())
}

fn device() -> ParticlesDevice {
    ParticlesDevice::default()
}

#[test]
fn the_defaults_are_one_common_shape_and_name_no_receiver() {
    let particles = device();
    let settings = &particles.settings;
    assert_eq!(settings.update.address, relative("/pt"));
    assert_eq!(
        settings.update.signature(),
        [
            FieldType::Int,
            FieldType::Float,
            FieldType::Float,
            FieldType::Float,
            FieldType::Int
        ]
    );
    assert_eq!(
        settings.update.arguments.last(),
        Some(&TemplateArgument::Constant(OscArgument::Int(1)))
    );
    assert_eq!(settings.start, None);
    let end = settings.end.as_ref().expect("End is on by default");
    assert_eq!(end.address, relative("/pt/clear"));
    assert_eq!(end.signature(), [FieldType::Int]);
    assert_eq!(settings.form, ParticleForm::PerPoint);
    assert_eq!(settings.id_offset, 0);
    assert_eq!(
        (
            settings.bounds.x_min,
            settings.bounds.x_max,
            settings.bounds.y_min,
            settings.bounds.y_max
        ),
        (0.0, 10.0, 0.0, 8.0)
    );
    assert_eq!(settings.units, "m");
    let values = &particles.values;
    assert_eq!(values.points(), 3);
    assert_eq!(values.rate, 25.0);
    assert_eq!(values.keep_alive, 1.0);
    assert_eq!(values.expand_in, 0.0);
    assert_eq!(values.shrink_out, 0.0);
    assert_eq!(values.clear, 0.0);
    particles.validate_with(validate_address).unwrap();
}

#[test]
fn there_are_about_thirty_parameters_each_with_its_own_key_name_and_valid_default() {
    let all = ParticleParameter::ALL;
    assert_eq!(all.len(), 27);
    let keys: HashSet<_> = all.iter().map(|p| p.key()).collect();
    assert_eq!(keys.len(), all.len(), "keys are unique");
    let names: HashSet<_> = all
        .iter()
        .map(|p| p.spec(&ParticleBounds::default()).name.to_string())
        .collect();
    assert_eq!(names.len(), all.len(), "names are unique");
    for (position, parameter) in all.iter().enumerate() {
        assert_eq!(parameter.index(), position);
        assert_eq!(
            ParticleParameter::from_key(parameter.key()),
            Some(*parameter)
        );
        assert!(
            EntryKey(parameter.key().into()).validate().is_ok(),
            "{} is a valid key",
            parameter.key()
        );
        let spec = parameter.spec(&ParticleBounds::default());
        assert_eq!(
            spec.check(spec.default),
            Ok(spec.default),
            "{}'s default fits its own range",
            parameter.key()
        );
    }
    assert_eq!(ParticleParameter::from_key("device_on"), None);
    assert_eq!(ParticleParameter::from_key("nope"), None);
}

#[test]
fn the_parameter_list_follows_the_table_in_order_with_one_value_argument_each() {
    let particles = device();
    let listed = particles.parameters();
    assert_eq!(listed.len(), ParticleParameter::ALL.len());
    for (info, parameter) in listed.iter().zip(ParticleParameter::ALL) {
        assert_eq!(info.key.0, parameter.key());
        assert_eq!(info.fields.len(), 1);
        let field = &info.fields[0];
        assert_eq!(field.key.0, "value");
        assert_eq!(
            field.value,
            parameter.spec(&particles.settings.bounds).default
        );
        assert_eq!(field.value_type, parameter.value_type());
        assert_eq!(field.control, parameter.control());
        assert_eq!(field.axis, parameter.axis());
    }
}

#[test]
fn a_parameter_is_answered_directly_and_matches_the_list() {
    let mut particles = device();
    particles.values.rate = 40.0;
    let listed = particles.parameters();
    for expected in &listed {
        let direct = particles
            .parameter(&expected.key)
            .unwrap_or_else(|| panic!("{} answers", expected.key.0));
        assert_eq!(direct.key, expected.key);
        assert_eq!(direct.name, expected.name);
        assert_eq!(direct.fields[0].value, expected.fields[0].value);
        assert_eq!(*direct.fields[0].spec, *expected.fields[0].spec);
        assert_eq!(direct.fields[0].options, expected.fields[0].options);
    }
    assert_eq!(
        particles
            .parameter(&ParameterKey("rate".into()))
            .unwrap()
            .fields[0]
            .value,
        40.0
    );
    assert!(particles.parameter(&ParameterKey("nope".into())).is_none());
}

#[test]
fn no_parameter_has_an_address_a_recipient_or_a_stored_output_to_check() {
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "Track", 0));
    project
        .outputs
        .push(Track::new_output(TrackId(2), "Out", "localhost", 9000));
    project.tracks[0].route = Route::Outputs(vec![TrackId(2)]);
    project.tracks[0]
        .devices
        .push(NewDevice::Particles.build(DeviceId(1), &mut Definitions::default()));
    // The device's own output (disabled, with an empty address) would fail a send's validation.
    project.validate().unwrap();
    let device = DeviceHost::new(&project.tracks[0].devices[0], &project.definitions);
    for info in device.parameters() {
        assert_eq!(device.address_piece(&info.key), None, "{}", info.key.0);
        let target = ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(DeviceId(1)),
            key: info.key.clone(),
        };
        assert!(!project.parameter_has_address(&target));
        assert!(project.parameter_recipients(&target).is_empty());
        assert_eq!(project.parameter_address(&target, TrackId(2)), None);
    }
}

#[test]
fn set_values_stores_by_key_and_ignores_a_key_that_is_not_its_own() {
    let mut particles = device();
    let value = |v: f64| [(FieldKey("value".into()), v)];
    particles.set_values(&ParameterKey("count".into()), &value(12.0));
    particles.set_values(&ParameterKey("motion".into()), &value(2.0));
    particles.set_values(&ParameterKey("clear".into()), &value(1.0));
    particles.set_values(&ParameterKey("nope".into()), &value(9.0));
    assert_eq!(particles.values.points(), 12);
    assert_eq!(particles.values.motion_mode(), ParticleMotion::Orbit);
    assert_eq!(particles.values.clear, 1.0);
    let mut expected = device();
    expected.values.count = 12.0;
    expected.values.motion = 2.0;
    expected.values.clear = 1.0;
    assert_eq!(particles, expected);
}

#[test]
fn a_set_through_the_project_checks_the_range_and_the_steps() {
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "Track", 0));
    project.tracks[0]
        .devices
        .push(NewDevice::Particles.build(DeviceId(1), &mut Definitions::default()));
    let target = |key: &str| ParameterRef {
        track: TrackId(1),
        device: DeviceRef::Chain(DeviceId(1)),
        key: ParameterKey(key.into()),
    };
    let value = |v: f64| vec![(FieldKey("value".into()), v)];
    // Count stops at 64, motion has four options, Clear is a toggle.
    assert!(
        project
            .set_parameter_values(&target("count"), value(65.0))
            .is_err()
    );
    assert!(
        project
            .set_parameter_values(&target("motion"), value(4.0))
            .is_err()
    );
    assert!(
        project
            .set_parameter_values(&target("rate"), value(0.5))
            .is_err()
    );
    project
        .set_parameter_values(&target("count"), value(64.0))
        .unwrap();
    project
        .set_parameter_values(&target("motion"), value(3.0))
        .unwrap();
    let DeviceKind::Particles(particles) = &project.tracks[0].devices[0].kind else {
        unreachable!()
    };
    assert_eq!(particles.values.points(), 64);
    assert_eq!(particles.values.motion_mode(), ParticleMotion::Flock);
    project.validate().unwrap();
}

#[test]
fn each_motion_modes_parameters_apply_in_that_mode_only() {
    let applies = |mode: ParticleMotion| -> Vec<&'static str> {
        ParticleParameter::ALL
            .iter()
            .filter(|p| p.mode().is_some() && p.applies_to(mode))
            .map(|p| p.key())
            .collect()
    };
    assert_eq!(
        applies(ParticleMotion::Drift),
        ["drift-speed", "drift-wander"]
    );
    assert_eq!(applies(ParticleMotion::Bounce).len(), 2);
    assert_eq!(applies(ParticleMotion::Orbit).len(), 5);
    assert_eq!(applies(ParticleMotion::Flock).len(), 5);
    // Whatever the mode, the shared ones apply.
    for mode in ParticleMotion::ALL {
        for key in [
            "count", "size", "motion", "centre-x", "spread", "edges", "rate", "clear",
        ] {
            assert!(
                ParticleParameter::from_key(key).unwrap().applies_to(mode),
                "{key}"
            );
        }
    }
    // Every parameter belongs to the shared set or to exactly one mode.
    let owned: usize = ParticleMotion::ALL.iter().map(|m| applies(*m).len()).sum();
    let shared = ParticleParameter::ALL
        .iter()
        .filter(|p| p.mode().is_none())
        .count();
    assert_eq!(owned + shared, ParticleParameter::ALL.len());
}

#[test]
fn the_enum_parameters_name_their_options() {
    let labels = |key: &str| -> Vec<String> {
        ParticleParameter::from_key(key)
            .unwrap()
            .options()
            .iter()
            .map(|option| option.label.clone())
            .collect()
    };
    assert_eq!(labels("motion"), ["Drift", "Bounce", "Orbit", "Flock"]);
    assert_eq!(labels("edges"), ["Wrap", "Bounce", "Clamp"]);
    assert!(labels("rate").is_empty());
    // An option index out of range takes the nearest option, never panics.
    assert_eq!(ParticleMotion::from_value(-3.0), ParticleMotion::Drift);
    assert_eq!(ParticleMotion::from_value(99.0), ParticleMotion::Flock);
    assert_eq!(ParticleEdges::from_value(f64::NAN), ParticleEdges::Wrap);
}

// ---- The stream declaration. ----

#[test]
fn the_stream_declares_update_and_end_by_default_in_that_order() {
    let decl = device().stream();
    assert_eq!(decl.seed, 1);
    assert_eq!(
        decl.outputs
            .iter()
            .map(|o| (o.key.as_ref(), o.name.as_ref(), o.address.text(), o.class))
            .collect::<Vec<_>>(),
        [
            ("update", "Update", "/pt", StreamClass::Value),
            ("end", "End", "/pt/clear", StreamClass::Event),
        ]
    );
    assert_eq!(
        DeviceKind::Particles(Box::new(device())).stream(),
        Some(decl)
    );
}

#[test]
fn start_comes_between_update_and_end_when_it_is_on_and_the_indices_follow() {
    let mut particles = device();
    let mut settings = particles.settings.clone();
    assert_eq!(settings.output_index(ParticleOutput::Update), Some(0));
    assert_eq!(settings.output_index(ParticleOutput::Start), None);
    assert_eq!(settings.output_index(ParticleOutput::End), Some(1));
    settings.start = Some(MessageTemplate {
        address: relative("/objectStart"),
        arguments: vec![TemplateArgument::point(PointField::Id)],
    });
    settings.seed = 77;
    particles.settings = settings;
    let decl = particles.stream();
    assert_eq!(decl.seed, 77);
    let keys: Vec<_> = decl.outputs.iter().map(|o| o.key.to_string()).collect();
    assert_eq!(keys, ["update", "start", "end"]);
    assert_eq!(decl.outputs[1].class, StreamClass::Event);
    for output in [
        ParticleOutput::Update,
        ParticleOutput::Start,
        ParticleOutput::End,
    ] {
        let index = particles.settings.output_index(output).unwrap();
        assert_eq!(decl.outputs[index].key, output.key());
    }
    // With End off as well, only Update is left.
    particles.settings.end = None;
    assert_eq!(particles.stream().outputs.len(), 2);
    particles.settings.start = None;
    let only = particles.stream();
    assert_eq!(only.outputs.len(), 1);
    assert_eq!(only.outputs[0].key, "update");
}

#[test]
fn the_frame_form_still_declares_update_as_the_one_value_output() {
    let mut particles = device();
    particles.settings.form = ParticleForm::Frame;
    let decl = particles.stream();
    assert_eq!(decl.outputs[0].key, "update");
    assert_eq!(decl.outputs[0].class, StreamClass::Value);
}

#[test]
fn an_absolute_template_address_stays_absolute_in_the_declaration() {
    let mut particles = device();
    particles.settings.update.address = OscAddress::Absolute("/abs/pt".into());
    assert_eq!(
        particles.stream().outputs[0].address,
        OscAddress::Absolute("/abs/pt".into())
    );
}

// ---- Validation. ----

fn invalid(change: impl FnOnce(&mut ParticlesDevice)) -> bool {
    let mut particles = device();
    change(&mut particles);
    particles.validate_with(validate_address).is_err()
}

#[test]
fn bounds_must_be_finite_and_ordered() {
    assert!(invalid(|p| p.settings.bounds.x_min = 10.0));
    assert!(invalid(
        |p| p.settings.bounds.y_max = p.settings.bounds.y_min
    ));
    assert!(invalid(|p| p.settings.bounds.x_max = f64::INFINITY));
    assert!(invalid(|p| p.settings.bounds.y_min = f64::NAN));
    assert!(invalid(|p| p.settings.bounds.x_max = 1.0e12));
    assert!(!invalid(|p| {
        p.settings.bounds.x_min = -1920.0;
        p.settings.bounds.x_max = 1920.0
    }));
    let bounds = ParticleBounds::default();
    assert_eq!(
        (bounds.x_span(), bounds.y_span(), bounds.size_scale()),
        (10.0, 8.0, 10.0)
    );
}

#[test]
fn ids_must_fit_an_int_for_every_slot() {
    assert!(invalid(|p| p.settings.id_offset = -1));
    assert!(invalid(|p| p.settings.id_offset = i32::MAX - 63));
    assert!(!invalid(|p| p.settings.id_offset = i32::MAX - 64));
    assert!(!invalid(|p| p.settings.id_offset = 1000));
}

#[test]
fn the_units_label_is_short_and_plain() {
    assert!(invalid(|p| p.settings.units = "x".repeat(17)));
    assert!(invalid(|p| p.settings.units = "m\n".into()));
    assert!(!invalid(|p| p.settings.units = String::new()));
    assert!(!invalid(|p| p.settings.units = "px".into()));
}

#[test]
fn templates_need_a_valid_address_and_few_enough_sound_arguments() {
    assert!(invalid(
        |p| p.settings.update.address = relative("/bad address")
    ));
    assert!(invalid(|p| p.settings.update.address = relative("")));
    assert!(invalid(|p| {
        p.settings.end = Some(MessageTemplate {
            address: relative("/bad address"),
            arguments: vec![],
        })
    }));
    let many = |n: usize| vec![TemplateArgument::point(PointField::X); n];
    assert!(!invalid(|p| p.settings.update.arguments = many(16)));
    assert!(invalid(|p| p.settings.update.arguments = many(17)));
    assert!(invalid(|p| {
        p.settings.start = Some(MessageTemplate {
            address: relative("/s"),
            arguments: many(17),
        })
    }));
    assert!(invalid(|p| {
        p.settings.update.arguments = vec![TemplateArgument::Constant(OscArgument::Float(f32::NAN))]
    }));
    assert!(invalid(|p| {
        p.settings.update.arguments = vec![TemplateArgument::Constant(OscArgument::String(
            "x".repeat(MAX_CONSTANT_TEXT + 1),
        ))]
    }));
    assert!(!invalid(|p| {
        p.settings.update.arguments = vec![
            TemplateArgument::Constant(OscArgument::String("hello".into())),
            TemplateArgument::Constant(OscArgument::Bool(true)),
            TemplateArgument::Point {
                field: PointField::Slot,
                value_type: FieldType::String,
            },
        ]
    }));
}

#[test]
fn the_frame_form_takes_at_most_seven_arguments_a_point() {
    let seven = vec![TemplateArgument::point(PointField::X); MAX_FRAME_POINT_ARGUMENTS];
    let eight = vec![TemplateArgument::point(PointField::X); MAX_FRAME_POINT_ARGUMENTS + 1];
    assert!(!invalid(|p| {
        p.settings.form = ParticleForm::Frame;
        p.settings.update.arguments = seven.clone()
    }));
    assert!(invalid(|p| {
        p.settings.form = ParticleForm::Frame;
        p.settings.update.arguments = eight.clone()
    }));
    // The per-point form has no such limit.
    assert!(!invalid(|p| p.settings.update.arguments = eight.clone()));
}

#[test]
fn a_stored_value_outside_its_range_or_steps_is_refused() {
    assert!(invalid(|p| p.values.count = 65.0));
    assert!(invalid(|p| p.values.count = 2.5));
    assert!(invalid(|p| p.values.rate = 0.0));
    assert!(invalid(|p| p.values.motion = 4.0));
    assert!(invalid(|p| p.values.size = f64::NAN));
    assert!(!invalid(|p| p.values.count = 0.0));
}

// ---- Lengths and positions are in the device's units; ranges follow the bounds. ----

fn bounds(x_min: f64, x_max: f64, y_min: f64, y_max: f64) -> ParticleBounds {
    ParticleBounds {
        x_min,
        x_max,
        y_min,
        y_max,
    }
}

fn range_of(parameter: ParticleParameter, bounds: &ParticleBounds) -> (f64, f64, f64) {
    let spec = parameter.spec(bounds);
    (spec.min, spec.max, spec.default)
}

#[test]
fn a_position_ranges_over_the_bounds_on_its_axis_and_starts_in_the_middle() {
    use ParticleParameter::*;
    let room = ParticleBounds::default();
    assert_eq!(range_of(CentreX, &room), (0.0, 10.0, 5.0));
    assert_eq!(range_of(CentreY, &room), (0.0, 8.0, 4.0));
    assert_eq!(range_of(OrbitCentreX, &room), (0.0, 10.0, 5.0));
    assert_eq!(range_of(OrbitCentreY, &room), (0.0, 8.0, 4.0));
    // Bounds that do not start at 0 move the range with them.
    let shifted = bounds(-5.0, 5.0, 100.0, 110.0);
    assert_eq!(range_of(CentreX, &shifted), (-5.0, 5.0, 0.0));
    assert_eq!(range_of(CentreY, &shifted), (100.0, 110.0, 105.0));
}

#[test]
fn every_length_ranges_from_zero_to_the_larger_span_on_both_axes() {
    use ParticleParameter::*;
    let lengths = [
        Size,
        SizeSpread,
        DriftSpeed,
        BounceSpeed,
        OrbitRadius,
        FlockSpeedLimit,
        FlockSeparation,
        Spread,
    ];
    // One scale for both axes: a wide room and a tall room give the same range, so a circle
    // keeps one radius on both and a speed stretches neither way.
    for (room, larger) in [
        (bounds(0.0, 10.0, 0.0, 8.0), 10.0),
        (bounds(0.0, 8.0, 0.0, 10.0), 10.0),
        (bounds(-1.0, 1.0, 0.0, 400.0), 400.0),
    ] {
        for parameter in lengths {
            let (min, max, default) = range_of(parameter, &room);
            assert_eq!((min, max), (0.0, larger), "{}", parameter.key());
            assert!(default <= max, "{}", parameter.key());
        }
    }
}

#[test]
fn the_defaults_are_metres_for_the_default_room_and_fit_a_smaller_one() {
    use ParticleParameter::*;
    let values = ParticleValues::default();
    assert_eq!(values.size, 1.0, "a point about a metre across");
    assert_eq!(values.spread, 2.5);
    assert_eq!(values.drift_speed, 0.5);
    assert_eq!(values.bounce_speed, 1.0);
    assert_eq!(values.orbit_radius, 3.0);
    assert_eq!((values.centre_x, values.centre_y), (5.0, 4.0));
    assert_eq!(
        values,
        ParticleValues::for_bounds(&ParticleBounds::default())
    );
    // A default stated in metres never exceeds the range of bounds that are smaller.
    let small = bounds(0.0, 0.5, 0.0, 0.25);
    let values = ParticleValues::for_bounds(&small);
    assert_eq!(values.size, 0.5);
    assert_eq!(values.centre_y, 0.125);
    assert_eq!(range_of(Size, &small), (0.0, 0.5, 0.5));
    // And what it makes validates against those bounds.
    values.validate(&small).unwrap();
}

#[test]
fn values_the_new_bounds_leave_out_of_range_are_brought_in_and_the_rest_stay() {
    let values = ParticleValues {
        size: 8.0,
        centre_x: 9.0,
        rate: 40.0,
        ..ParticleValues::default()
    };
    let small = bounds(0.0, 2.0, 0.0, 1.0);
    assert!(values.validate(&small).is_err());
    let conformed = values.conformed(&small);
    assert_eq!((conformed.size, conformed.centre_x), (2.0, 2.0));
    assert_eq!(conformed.rate, 40.0, "a rate does not depend on the bounds");
    conformed.validate(&small).unwrap();
    // Nothing moves when everything already fits.
    assert_eq!(
        ParticleValues::default().conformed(&ParticleBounds::default()),
        ParticleValues::default()
    );
}

#[test]
fn the_project_checks_a_parameter_against_the_bounds_of_its_own_device() {
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "Track", 0));
    let mut device = NewDevice::Particles.build(DeviceId(1), &mut Definitions::default());
    if let DeviceKind::Particles(particles) = &mut device.kind {
        particles.settings.bounds = bounds(0.0, 4.0, 0.0, 3.0);
        particles.values = ParticleValues::for_bounds(&particles.settings.bounds);
    }
    project.tracks[0].devices.push(device);
    project.validate().unwrap();
    let target = ParameterRef {
        track: TrackId(1),
        device: DeviceRef::Chain(DeviceId(1)),
        key: ParameterKey("centre-x".into()),
    };
    let value = |v: f64| vec![(FieldKey("value".into()), v)];
    project
        .set_parameter_values(&target, value(3.5))
        .expect("inside x 0 to 4");
    assert!(
        project.set_parameter_values(&target, value(5.0)).is_err(),
        "5 is outside x 0 to 4"
    );
}

// ---- A frame outgrows a datagram. ----

#[test]
fn the_default_frame_fits_one_datagram_up_to_58_points() {
    let mut particles = device();
    particles.settings.form = ParticleForm::Frame;
    assert_eq!(particles.frame_capacity(), 58);
    let update = &particles.settings.update;
    assert!(update.frame_bytes(58) <= DATAGRAM_LIMIT);
    assert!(update.frame_bytes(59) > DATAGRAM_LIMIT);
    // A frame of no points is just the address and the count.
    assert_eq!(update.frame_bytes(0), 4 + 4 + 4);
}

#[test]
fn the_frame_form_warns_above_its_capacity_and_says_how_many_fit() {
    let mut particles = device();
    particles.settings.form = ParticleForm::Frame;
    particles.values.count = 58.0;
    assert_eq!(particles.frame_notice(), None);
    particles.values.count = 59.0;
    let notice = particles
        .frame_notice()
        .expect("59 points outgrow a datagram");
    assert!(notice.contains("59") && notice.contains("58"), "{notice}");
    particles.values.count = 64.0;
    assert!(particles.frame_notice().is_some());
    // Valid all the same: a notice, not an error.
    particles.validate_with(validate_address).unwrap();
    // The per-point form sends no frame, so it has nothing to warn of.
    particles.settings.form = ParticleForm::PerPoint;
    assert_eq!(particles.frame_notice(), None);
}

#[test]
fn a_longer_template_lowers_the_capacity_and_a_shorter_one_raises_it() {
    let mut particles = device();
    particles.settings.form = ParticleForm::Frame;
    particles.settings.update.arguments = vec![
        TemplateArgument::point(PointField::Id),
        TemplateArgument::point(PointField::X),
        TemplateArgument::point(PointField::Y),
    ];
    // 3 arguments a point is 12 bytes of values and 3 tags: 4 + 4 + ceil + ..., checked below
    // against the byte count rather than a hand figure.
    let capacity = particles.frame_capacity();
    assert!(capacity > 58 && capacity <= MAX_POINTS);
    let update = &particles.settings.update;
    assert!(update.frame_bytes(capacity) <= DATAGRAM_LIMIT);
    if capacity < MAX_POINTS {
        assert!(update.frame_bytes(capacity + 1) > DATAGRAM_LIMIT);
    }
    particles.settings.update.arguments =
        vec![TemplateArgument::point(PointField::X); MAX_FRAME_POINT_ARGUMENTS];
    assert!(particles.frame_capacity() < 58);
}

#[test]
fn the_project_names_the_device_whose_frame_outgrows_a_datagram() {
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "Track", 0));
    let mut device = NewDevice::Particles.build(DeviceId(1), &mut Definitions::default());
    device.name = "Room points".into();
    project.tracks[0].devices.push(device);
    assert_eq!(project.particles_notice(), None);
    let DeviceKind::Particles(particles) = &mut project.tracks[0].devices[0].kind else {
        unreachable!()
    };
    particles.settings.form = ParticleForm::Frame;
    particles.values.count = 64.0;
    let notice = project.particles_notice().expect("a notice");
    assert!(notice.starts_with("Room points: "), "{notice}");
    // It is a notice only: the set still validates.
    project.validate().unwrap();
}

/// A project with one clip track holding a Frame-form Particles device at `count` points, routed
/// to an Output whose path is `output_path` and given its own `track_path`.
fn frame_project(count: f64, output_path: &str, track_path: &str) -> Project {
    let mut project = Project::default();
    project
        .outputs
        .push(Track::new_output(TrackId(2), "Out", "localhost", 9000));
    project.outputs[0].path = Path::new(output_path).unwrap();
    project.tracks.push(Track::new(TrackId(1), "Track", 0));
    project.tracks[0].route = Route::Outputs(vec![TrackId(2)]);
    project.tracks[0].path = Path::new(track_path).unwrap();
    let mut device = NewDevice::Particles.build(DeviceId(1), &mut Definitions::default());
    if let DeviceKind::Particles(particles) = &mut device.kind {
        particles.settings.form = ParticleForm::Frame;
        particles.values.count = count;
    }
    project.tracks[0].devices.push(device);
    project.validate().unwrap();
    project
}

#[test]
fn the_notice_counts_the_address_as_sent_with_the_output_and_track_paths() {
    // 58 points fit with the stored "/pt" alone (1464 bytes) ...
    assert_eq!(frame_project(58.0, "", "").particles_notice(), None);
    // ... and a path in front adds its length, rounded: "/stage/room-a" 13 bytes makes the
    // address 16 and the frame 1480 bytes, over the limit.
    let notice = frame_project(58.0, "/stage", "/room-a")
        .particles_notice()
        .expect("the longer address outgrows the datagram");
    assert!(notice.contains("58") && notice.contains("57"), "{notice}");
    // Either path alone is counted.
    assert!(
        frame_project(58.0, "/stage/room-a", "")
            .particles_notice()
            .is_some()
    );
    assert!(
        frame_project(58.0, "", "/stage/room-a")
            .particles_notice()
            .is_some()
    );
    // An absolute address ignores every path, so the stored one is all that is sent.
    let mut project = frame_project(58.0, "/stage", "/room-a");
    let DeviceKind::Particles(particles) = &mut project.tracks[0].devices[0].kind else {
        unreachable!()
    };
    particles.settings.update.address = OscAddress::Absolute("/pt".into());
    assert_eq!(project.particles_notice(), None);
}

#[test]
fn the_notice_counts_the_most_an_envelope_or_a_mapping_can_make_the_count() {
    let mut project = frame_project(3.0, "", "");
    assert_eq!(project.particles_notice(), None);
    // A clip's envelope on Count that rises to 64.
    project.scenes.push(Scene {
        id: SceneId(1),
        name: "scene".into(),
        follow_actions: SceneFollowActions::default(),
        tempo: None,
        time_signature: None,
    });
    let track = &mut project.tracks[0];
    track.slots = vec![Slot::default()];
    track.slots[0].clip =
        Some(Clip::new(ClipId(1), "Clip", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap());
    let lane = |value: f64| {
        Lane::Envelope(AutomationEnvelope {
            region: None,
            target: ArgumentRef {
                device: DeviceRef::Chain(DeviceId(1)),
                parameter: ParameterKey("count".into()),
                field: FieldKey("value".into()),
            },
            points: [0, 240]
                .into_iter()
                .zip([3.0, value])
                .map(|(time, value)| Breakpoint {
                    time: BeatTime(time),
                    value,
                    curve: 0.0,
                })
                .collect(),
        })
    };
    track.slots[0].clip.as_mut().unwrap().lanes.push(lane(40.0));
    project.validate().unwrap();
    assert_eq!(project.particles_notice(), None, "40 fits");
    let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.lanes.clear();
    clip.lanes.push(lane(64.0));
    project.validate().unwrap();
    let notice = project.particles_notice().expect("the envelope reaches 64");
    assert!(notice.contains("64"), "{notice}");
    // A mapped Count can reach its whole range.
    let mut project = frame_project(3.0, "", "");
    project.mappings.push(RemoteMapping::new(
        MappingId(1),
        Source::Key(KeySource {
            key: KeyName("a".into()),
        }),
        ControlRef::Argument(FieldRef {
            parameter: ParameterRef {
                track: TrackId(1),
                device: DeviceRef::Chain(DeviceId(1)),
                key: ParameterKey("count".into()),
            },
            field: FieldKey("value".into()),
        }),
        0.0,
        64.0,
    ));
    project.validate().unwrap();
    assert!(project.particles_notice().is_some());
}

// ---- The device kind itself. ----

#[test]
fn it_is_a_source_that_needs_clips_with_parameters_and_no_events() {
    let kind = DeviceKind::Particles(Box::new(device()));
    let capabilities = kind.capabilities();
    assert_eq!(capabilities.role, DeviceRole::Source);
    assert!(capabilities.needs_clips);
    assert!(capabilities.has_parameters && !capabilities.has_events);
    assert!(kind.events(&Definitions::default()).is_empty());
    assert!(kind.surface().is_none());
    assert_eq!(kind.default_name(), "Particles");
    assert!(NewDevice::ALL.contains(&NewDevice::Particles));
    assert_eq!(NewDevice::Particles.role(), DeviceRole::Source);
    assert_eq!(NewDevice::Particles.name(), "Particles");
}

#[test]
fn particles_sit_either_side_of_a_surface_but_only_on_a_track_with_clips() {
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "Track", 0));
    project.tracks[0]
        .devices
        .push(NewDevice::Particles.build(DeviceId(1), &mut Definitions::default()));
    project.tracks[0]
        .devices
        .push(NewDevice::Surface.build(DeviceId(2), &mut project.definitions));
    project.validate().unwrap();
    // Any order is valid (decided 2026-12-21).
    project.tracks[0].devices.reverse();
    project.validate().unwrap();
    project.tracks[0].devices.reverse();

    for host in 0..3 {
        let mut other = project.clone();
        let particles = other.tracks[0].devices.remove(0);
        other.tracks[0].devices.clear();
        let place = match host {
            0 => {
                other.tracks.push(Track::new_group(TrackId(9), "Group", 0));
                &mut other.tracks[1]
            }
            1 => {
                other
                    .outputs
                    .push(Track::new_output(TrackId(8), "Out", "localhost", 9000));
                &mut other.outputs[0]
            }
            _ => &mut other.main,
        };
        place.devices.push(particles);
        assert!(other.validate().is_err(), "host {host} refuses Particles");
    }
}
