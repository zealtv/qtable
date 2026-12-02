use super::*;

/// A track with one Target holding a one-argument parameter ("level", relative path) and a
/// two-argument one ("position", absolute path).
fn project() -> Project {
    let mut track = Track::new(TrackId(1), "Track", 0);
    let device = track.first_target_mut_or_insert(|| DeviceId(1));
    let target = device.target_mut().unwrap();
    target.path = Path::new("/synth").unwrap();
    let float = |key: &str| FieldDef::new(FieldKey(key.into()), FieldType::Float, true);
    target.parameters.push(ParameterDef {
        key: EntryKey("level".into()),
        name: "Level".into(),
        path: OscAddress::Relative("/level".into()),
        fields: vec![float("value")],
        send_mode: SendMode::Continuous,
    });
    target.parameters.push(ParameterDef {
        key: EntryKey("position".into()),
        name: "Position".into(),
        path: OscAddress::Absolute("/pos".into()),
        fields: vec![float("x"), float("y")],
        send_mode: SendMode::OnRelease,
    });
    Project {
        tracks: vec![track.with_probe()],
        ..Project::default()
    }
}

fn probe() -> DeviceRef {
    DeviceRef::Chain(probe_id(TrackId(1)))
}

fn reference(device: DeviceRef, key: &str) -> ParameterRef {
    ParameterRef {
        track: TrackId(1),
        device,
        key: ParameterKey(key.into()),
    }
}

#[test]
fn a_track_lists_its_chain_hosts_in_order() {
    let project = project();
    let track = project.track(TrackId(1)).unwrap();
    let hosts: Vec<_> = track
        .hosts()
        .map(|(device, host)| (device, host.host_name().into_owned()))
        .collect();
    assert_eq!(
        hosts,
        [
            (DeviceRef::Chain(DeviceId(1)), "Target".to_owned()),
            (probe(), "Probe".to_owned()),
        ]
    );
    let keys: Vec<_> = track.parameters().map(|p| p.key.0).collect();
    assert_eq!(keys, ["level", "position", "level"]);
    let fields: Vec<_> = track
        .fields()
        .map(|f| format!("{}.{}", f.parameter.key.0, f.field.0))
        .collect();
    assert_eq!(
        fields,
        ["level.value", "position.x", "position.y", "level.value"]
    );
    assert!(track.host(DeviceRef::Chain(DeviceId(9))).is_none());
}

#[test]
fn device_on_enables_every_chain_devices_parameters() {
    let mut project = project();
    project.tracks[0].set_probe_on(true);
    let level = reference(DeviceRef::Chain(DeviceId(1)), "level");
    let view = project.parameter(&level).unwrap();
    assert!(view.enabled && view.output.enabled);
    project.tracks[0].device_mut(DeviceId(1)).unwrap().active = false;
    let view = project.parameter(&level).unwrap();
    assert!(!view.enabled && !view.output.enabled);
    // A kind that stores its own output answers to Device On the same way.
    let probe_level = ParameterRef::probe_level(TrackId(1));
    assert!(project.parameter(&probe_level).unwrap().enabled);
    project.tracks[0].set_probe_on(false);
    let view = project.parameter(&probe_level).unwrap();
    assert!(!view.enabled && !view.output.enabled);
}

#[test]
fn each_host_answers_the_address_piece_before_track_and_output_resolution() {
    let project = project();
    let track = project.track(TrackId(1)).unwrap();
    let device = DeviceRef::Chain(DeviceId(1));
    let piece = |device: DeviceRef, key: &str| {
        track
            .host(device)
            .unwrap()
            .address_piece(&ParameterKey(key.into()))
    };
    assert_eq!(
        piece(device, "level"),
        Some(OscAddress::Relative("/synth/level".into()))
    );
    assert_eq!(
        piece(device, "position"),
        Some(OscAddress::Absolute("/pos".into()))
    );
    assert_eq!(
        piece(probe(), "level"),
        Some(OscAddress::Relative("/level".into()))
    );
    assert_eq!(piece(device, "mode"), None);
    assert_eq!(piece(probe(), "position"), None);
}

#[test]
fn only_a_kind_that_stores_an_output_lets_it_be_edited() {
    let mut project = project();
    assert!(
        project
            .parameter_output_mut(&reference(DeviceRef::Chain(DeviceId(1)), "level"))
            .is_none()
    );
    assert!(
        project
            .parameter_output_mut(&ParameterRef::probe_level(TrackId(1)))
            .is_some()
    );
}

#[test]
fn one_name_for_an_argument() {
    let project = project();
    let name = |parameter: ParameterRef, field: &str| {
        let info = project.parameter(&parameter).unwrap();
        let field = info.fields.iter().find(|f| f.key.0 == field).unwrap();
        info.argument_name(field)
    };
    let device = DeviceRef::Chain(DeviceId(1));
    assert_eq!(name(reference(device, "level"), "value"), "Level");
    assert_eq!(name(reference(device, "position"), "y"), "Position Arg 2");
    assert_eq!(
        name(ParameterRef::probe_level(TrackId(1)), "value"),
        "Level"
    );
}

#[test]
fn set_values_writes_through_the_host_to_each_kinds_storage() {
    let mut project = project();
    let device = DeviceRef::Chain(DeviceId(1));
    let position = reference(device, "position");
    project
        .set_parameter_values(
            &position,
            vec![(FieldKey("y".into()), 0.75), (FieldKey("x".into()), 0.25)],
        )
        .unwrap();
    let info = project.parameter(&position).unwrap();
    assert_eq!(
        info.fields.iter().map(|f| f.value).collect::<Vec<_>>(),
        [0.25, 0.75]
    );
    let target = project.tracks[0]
        .device(DeviceId(1))
        .unwrap()
        .target()
        .unwrap();
    assert_eq!(target.parameters[1].fields[1].value, Some(0.75));
    project
        .set_parameter_values(
            &ParameterRef::probe_level(TrackId(1)),
            vec![(FieldKey("value".into()), 0.5)],
        )
        .unwrap();
    assert_eq!(project.tracks[0].probe().level, 0.5);
}

#[test]
fn only_a_kind_with_a_mapping_reports_one() {
    let project = project();
    let level = project
        .parameter(&reference(DeviceRef::Chain(DeviceId(1)), "level"))
        .unwrap();
    assert_eq!(level.mapping, None);
    let mut project = project;
    let mapping = Mapping::new([0.0, 1.0], [10.0, 20.0], 1.0, 0.0).unwrap();
    project.tracks[0].probe_mut().level_output.mapping = mapping;
    let probe_level = project
        .parameter(&ParameterRef::probe_level(TrackId(1)))
        .unwrap();
    assert_eq!(probe_level.mapping, Some(mapping));
}

#[test]
fn an_argument_is_described_with_its_device_and_names_and_value_labels() {
    let mut project = project();
    let device = DeviceRef::Chain(DeviceId(1));
    let argument = |device: DeviceRef, parameter: &str, field: &str| ArgumentRef {
        device,
        parameter: ParameterKey(parameter.into()),
        field: FieldKey(field.into()),
    };
    let track = project.track(TrackId(1)).unwrap();
    let y = track
        .argument_info(&argument(device, "position", "y"))
        .unwrap();
    assert_eq!(
        (y.device_name.as_ref(), y.name().as_str()),
        ("Target", "Position Arg 2")
    );
    let level = track
        .argument_info(&ArgumentRef::probe_level(TrackId(1)))
        .unwrap();
    assert_eq!(
        (level.device_name.as_ref(), level.name().as_str()),
        ("Probe", "Level")
    );
    assert!(level.field().value_labels().is_empty());
    assert!(
        track
            .argument_info(&argument(device, "position", "z"))
            .is_none()
    );
    assert!(
        track
            .argument_info(&argument(device, "mode", "value"))
            .is_none()
    );
    // A Toggle names Off and On, an Enum its options, whatever device kind holds them.
    let target = project.tracks[0].devices[0].target_mut().unwrap();
    target.parameters[0].fields[0] = {
        let mut f = FieldDef::new(FieldKey("value".into()), FieldType::Bool, true);
        f.control = Control::Toggle;
        f
    };
    let track = project.track(TrackId(1)).unwrap();
    let toggle = track
        .argument_info(&argument(device, "level", "value"))
        .unwrap();
    assert_eq!(toggle.field().value_labels(), ["Off", "On"]);
    assert_eq!(
        track.argument_axis(&argument(device, "level", "value")),
        Some(Axis::Discrete)
    );
}

#[test]
fn a_track_lists_the_events_its_devices_define_in_chain_order() {
    let mut project = project();
    let track = &mut project.tracks[0];
    let target = track.devices[0].target_mut().unwrap();
    for key in ["a", "b"] {
        target.events.push(EventDef {
            key: EntryKey(key.into()),
            name: String::new(),
            path: OscAddress::Relative(format!("/{key}")),
            fields: vec![],
        });
    }
    let refs: Vec<_> = track.event_refs().map(|e| (e.device.0, e.key.0)).collect();
    assert_eq!(refs, [(1, "a".to_owned()), (1, "b".to_owned())]);
}
