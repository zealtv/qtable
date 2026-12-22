use super::*;

fn project() -> Project {
    let mut track = Track::new(TrackId(1), "T", 0);
    let mut definitions = Definitions::default();
    let mut surface = track.first_surface_mut_or_insert(&mut definitions, || DeviceId(7));
    // The Target Path and the values are per track, so the view reads them from the instance;
    // the entries come from the definition.
    let (instance, definition) = surface.split();
    instance.path = Path::new("/rx").unwrap();
    // "level" holds a value; "gain" holds none, so it reads as its default.
    instance
        .values
        .set_number(&EntryKey("level".into()), &FieldKey("value".into()), 0.75);
    definition.events.push(EventDef {
        key: EntryKey("cue".into()),
        name: String::new(),
        path: OscAddress::Relative("/cue".into()),
        fields: vec![FieldDef::new(FieldKey("n".into()), FieldType::Int, false)],
        description: String::new(),
        source: None,
        trigger_encoding: Default::default(),
    });
    let mut gain = FieldDef::new(FieldKey("value".into()), FieldType::Float, true);
    gain.default = OscArgument::Float(0.25);
    let set = FieldDef::new(FieldKey("value".into()), FieldType::Float, true);
    for (key, field) in [("gain", gain), ("level", set)] {
        definition.parameters.push(ParameterDef {
            key: EntryKey(key.into()),
            name: String::new(),
            path: OscAddress::Relative(format!("/{key}")),
            fields: vec![field],
            send_mode: SendMode::Continuous,
            description: String::new(),
            source: None,
        });
    }
    let mut monitor = Device::new(DeviceId(8), DeviceKind::Monitor(MonitorDevice::default()));
    monitor.name = "Monitor".into();
    track.devices.push(monitor);
    Project {
        tracks: vec![track],
        definitions,
        ..Project::default()
    }
}

#[test]
fn surface_view_resolves_entries_and_values_for_a_device() {
    let project = project();
    let view = project.surface_view(DeviceId(7)).unwrap();
    assert_eq!(view.device.id, DeviceId(7));
    assert_eq!(view.path().as_str(), "/rx");
    // Entries resolve by key, events and parameters in their own lists.
    assert_eq!(view.events().len(), 1);
    assert_eq!(
        view.event(&EntryKey("cue".into())).unwrap().path.text(),
        "/cue"
    );
    assert!(view.event(&EntryKey("gain".into())).is_none());
    let keys: Vec<_> = view.parameters().iter().map(|p| p.key.0.as_str()).collect();
    assert_eq!(keys, ["gain", "level"]);
    assert_eq!(
        view.parameter(&ParameterKey("level".into())).unwrap().key.0,
        "level"
    );
    assert!(view.parameter(&ParameterKey("cue".into())).is_none());
    // A value reads as what is stored, or the argument's default when none is.
    let value =
        |entry: &str, field: &str| view.value(&EntryKey(entry.into()), &FieldKey(field.into()));
    assert_eq!(value("level", "value"), Some(0.75));
    assert_eq!(value("gain", "value"), Some(0.25));
    assert_eq!(value("gain", "missing"), None);
    assert_eq!(value("absent", "value"), None);
    // Other kinds have no view, and the track lists its Surfaces in chain order.
    assert!(project.surface_view(DeviceId(8)).is_none());
    assert!(project.surface_view(DeviceId(99)).is_none());
    let ids: Vec<_> = project.tracks[0]
        .surfaces(&project.definitions)
        .map(|t| t.device.id)
        .collect();
    assert_eq!(ids, [DeviceId(7)]);
    assert_eq!(
        project.tracks[0]
            .surface_view(&project.definitions, DeviceId(7))
            .unwrap()
            .path(),
        view.path()
    );
}
