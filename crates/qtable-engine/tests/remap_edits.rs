//! Edits to a Remap, and what goes with its rows: their lanes, their mappings and how far automation
//! moves an Out bound.
use qtable_engine::edit::{EditReport, PickedNumber, Preset, ProjectEdit, RemapEdit, apply};
use qtable_engine::file;
use qtable_engine::model::*;

const DEVICE: DeviceId = DeviceId(700);

/// A track with a Remap of two rows, a clip with a lane on row 2's Out End, and a knob on the same.
fn set() -> (Project, TrackId) {
    let mut project = Project::default();
    apply(&mut project, ProjectEdit::AddTrack { name: "a".into() }).unwrap();
    run(
        &mut project,
        ProjectEdit::AddScene {
            at: 0,
            name: "1".into(),
        },
    );
    let track = project.tracks.last().unwrap().id;
    let remap = RemapDevice {
        rows: vec![RemapRow::new(1), RemapRow::new(2)],
        ..RemapDevice::default()
    };
    let device = Device::new(DEVICE, DeviceKind::Remap(remap));
    project.track_mut(track).unwrap().devices.push(device);
    run(
        &mut project,
        ProjectEdit::CreateClip {
            track,
            slot: 0,
            length: BeatTime::from_beats(4).unwrap(),
        },
    );
    (project, track)
}

fn run(project: &mut Project, edit: ProjectEdit) -> EditReport {
    apply(project, edit).unwrap()
}

fn edit(project: &mut Project, edit: RemapEdit) -> EditReport {
    run(
        project,
        ProjectEdit::EditRemap {
            device: DEVICE,
            edit,
        },
    )
}

fn remap(project: &Project) -> &RemapDevice {
    match &project.device(DEVICE).unwrap().1.kind {
        DeviceKind::Remap(remap) => remap,
        other => panic!("{other:?}"),
    }
}

fn row(project: &Project, argument: u8) -> RemapRow {
    remap(project).row(argument).unwrap().clone()
}

fn target(argument: u8, number: RemapNumber) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(DEVICE),
        parameter: RemapRow::new(argument).parameter_key(),
        field: FieldKey(number.key().into()),
    }
}

fn field(track: TrackId, argument: u8, number: RemapNumber) -> FieldRef {
    let target = target(argument, number);
    FieldRef {
        parameter: ParameterRef {
            track,
            device: target.device,
            key: target.parameter,
        },
        field: target.field,
    }
}

fn turn(project: &mut Project, track: TrackId, argument: u8, number: RemapNumber, value: f64) {
    let field = field(track, argument, number);
    run(
        project,
        ProjectEdit::SetParameter {
            target: field.parameter,
            values: vec![(field.field, value)],
        },
    );
}

fn lane(project: &mut Project, track: TrackId, target: &ArgumentRef, values: &[f64]) {
    let add = qtable_engine::edit::EnvelopeEdit::Add {
        target: target.clone(),
    };
    let slot = 0;
    let edit = ProjectEdit::EditEnvelope {
        track,
        slot,
        edit: add,
    };
    run(project, edit);
    lane_points(project, track, target, values);
}

/// Gives the lane on `target` a point on each beat, with these values.
fn lane_points(project: &mut Project, track: TrackId, target: &ArgumentRef, values: &[f64]) {
    let points = (0..)
        .zip(values)
        .map(|(beat, value)| Breakpoint::new(BeatTime::from_beats(beat).unwrap(), *value));
    let points = qtable_engine::edit::EnvelopeEdit::SetPoints {
        target: target.clone(),
        points: points.collect(),
    };
    let slot = 0;
    let edit = ProjectEdit::EditEnvelope {
        track,
        slot,
        edit: points,
    };
    run(project, edit);
}

/// Each lane of the clip: the parameter it moves and its points' values.
fn lanes(project: &Project, track: TrackId) -> Vec<(ArgumentRef, Vec<f64>)> {
    let clip = project.track(track).unwrap().slots[0]
        .clip
        .as_ref()
        .unwrap();
    let envelopes = clip.lanes.iter().filter_map(Lane::envelope);
    envelopes
        .map(|e| (e.target.clone(), e.points.iter().map(|p| p.value).collect()))
        .collect()
}

fn type_output(project: &mut Project, argument: u8, output: [f64; 2]) -> EditReport {
    let mut row = row(project, argument);
    row.type_output(output);
    edit(project, RemapEdit::SetRow { argument, row })
}

#[test]
fn a_choice_makes_a_row_for_each_number_and_keeps_what_was_set() {
    let (mut project, _) = set();
    type_output(&mut project, 2, [1080.0, 0.0]);
    let picked = |argument, name: &str, range| PickedNumber {
        argument,
        name: name.into(),
        range,
        came: Some(440.0),
    };
    edit(
        &mut project,
        RemapEdit::Pick {
            messages: "/pad/xy".into(),
            numbers: vec![picked(2, "Y", Some([-1.0, 1.0])), picked(3, "", None)],
        },
    );
    let found = remap(&project);
    assert_eq!(found.messages, "/pad/xy");
    let rows: Vec<_> = found
        .rows
        .iter()
        .map(|r| (r.argument, &*r.name, r.input, r.output))
        .collect();
    assert_eq!(
        rows,
        [
            (2, "Y", [-1.0, 1.0], [1080.0, 0.0]),
            (3, "", [0.0, 1000.0], [0.0, 1000.0])
        ]
    );
}

#[test]
fn a_rows_numbers_are_parameters_a_knob_moves_and_turns_back() {
    let (mut project, track) = set();
    type_output(&mut project, 1, [0.0, 1920.0]);
    turn(&mut project, track, 1, RemapNumber::OutEnd, 960.0);
    turn(&mut project, track, 1, RemapNumber::OutEnd, 480.0);
    turn(&mut project, track, 1, RemapNumber::OutEnd, 1900.0);
    turn(&mut project, track, 1, RemapNumber::Curve, -0.5);
    let found = row(&project, 1);
    assert_eq!((found.output, found.curve), ([0.0, 1900.0], -0.5));
    // Past the typed end it doesn't go.
    let field = field(track, 1, RemapNumber::OutEnd);
    let past = ProjectEdit::SetParameter {
        target: field.parameter.clone(),
        values: vec![(field.field.clone(), 1921.0)],
    };
    assert!(apply(&mut project, past).is_err());
    // The file keeps how far it goes.
    let path = std::env::temp_dir().join(format!("qtable-remap-{}.qtable", std::process::id()));
    file::save(&path, &project).unwrap();
    let loaded = file::load(&path);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(row(&loaded.unwrap(), 1), found);
}

#[test]
fn a_smaller_typed_range_brings_the_points_of_its_lanes_inside_it() {
    let (mut project, track) = set();
    type_output(&mut project, 2, [0.0, 100.0]);
    let end = target(2, RemapNumber::OutEnd);
    let curve = target(2, RemapNumber::Curve);
    lane(&mut project, track, &end, &[0.0, 40.0, 100.0]);
    lane(&mut project, track, &curve, &[-1.0, 1.0]);
    let report = type_output(&mut project, 2, [10.0, 50.0]);
    assert_eq!(report.converted_points, 2);
    assert_eq!(
        lanes(&project, track),
        [(end, vec![10.0, 40.0, 50.0]), (curve, vec![-1.0, 1.0])]
    );
}

#[test]
fn a_rows_lane_and_mapping_follow_the_argument_it_takes_and_go_with_it() {
    let (mut project, track) = set();
    lane(&mut project, track, &target(1, RemapNumber::OutEnd), &[0.5]);
    lane(
        &mut project,
        track,
        &target(2, RemapNumber::OutEnd),
        &[0.25],
    );
    for argument in [1, 2] {
        let control = ControlRef::Argument(field(track, argument, RemapNumber::OutEnd));
        let id = project.next_mapping_id().unwrap();
        let source = Source::Key(KeySource {
            key: KeyName(if argument == 1 { "a" } else { "b" }.into()),
        });
        project
            .mappings
            .push(RemoteMapping::new(id, source, control, 0.0, 1.0));
    }
    project.validate().unwrap();
    let mapped = |project: &Project| -> Vec<ControlRef> {
        project.mappings.iter().map(|m| m.control.clone()).collect()
    };
    let moved = RemapRow {
        argument: 5,
        ..row(&project, 2)
    };
    edit(
        &mut project,
        RemapEdit::SetRow {
            argument: 2,
            row: moved,
        },
    );
    assert_eq!(
        lanes(&project, track),
        [
            (target(1, RemapNumber::OutEnd), vec![0.5]),
            (target(5, RemapNumber::OutEnd), vec![0.25])
        ]
    );
    let control = |argument| ControlRef::Argument(field(track, argument, RemapNumber::OutEnd));
    assert_eq!(mapped(&project), [control(1), control(5)]);

    let report = edit(&mut project, RemapEdit::RemoveRow { argument: 5 });
    assert_eq!((report.removed_lanes, report.removed_mappings), (1, 1));
    assert_eq!(lanes(&project, track).len(), 1);
    assert_eq!(mapped(&project), [control(1)]);
}

#[test]
fn an_edit_that_would_leave_a_bad_row_changes_nothing() {
    let (mut project, _) = set();
    let before = project.clone();
    let refused = [
        RemapEdit::SetMessages("pad".into()),
        RemapEdit::RemoveRow { argument: 9 },
        RemapEdit::SetRow {
            argument: 1,
            row: RemapRow::new(2),
        },
        RemapEdit::SetRow {
            argument: 1,
            row: RemapRow::new(0),
        },
        RemapEdit::SetRow {
            argument: 9,
            row: RemapRow::new(9),
        },
    ];
    for edit in refused {
        let device = DEVICE;
        let text = format!("{edit:?}");
        assert!(
            apply(&mut project, ProjectEdit::EditRemap { device, edit }).is_err(),
            "{text}"
        );
        assert_eq!(project, before, "{text}");
    }
    let next = |project: &Project| PickedNumber {
        argument: remap(project).next_argument().unwrap_or(17),
        name: String::new(),
        range: None,
        came: None,
    };
    for _ in 2..16 {
        let next = next(&project);
        edit(&mut project, RemapEdit::AddRow(next));
    }
    assert_eq!(remap(&project).rows.last().unwrap().argument, 16);
    let more = ProjectEdit::EditRemap {
        device: DEVICE,
        edit: RemapEdit::AddRow(next(&project)),
    };
    assert!(apply(&mut project, more).is_err());
}

/// The parameter of Send As's variable, as a lane targets it.
fn variable(project: &Project) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(DEVICE),
        parameter: ParameterKey(TARGET_PATH.into()),
        field: remap(project).variable.as_ref().unwrap().field_key(),
    }
}

fn send_as(project: &mut Project, text: &str) -> EditReport {
    edit(project, RemapEdit::SetSendAs(text.into()))
}

/// Send As `/{t}`, with a lane on `t` and a key mapped to it.
fn with_t() -> (Project, TrackId) {
    let (mut project, track) = set();
    send_as(&mut project, "/{t}");
    let target = variable(&project);
    lane(&mut project, track, &target, &[0.0, 2.0, 3.0]);
    let control = ControlRef::Argument(FieldRef {
        parameter: ParameterRef {
            track,
            device: target.device,
            key: target.parameter,
        },
        field: target.field,
    });
    let id = project.next_mapping_id().unwrap();
    let source = Source::Key(KeySource {
        key: KeyName("a".into()),
    });
    let mapping = RemoteMapping::new(id, source, control, 0.0, 1.0);
    project.mappings.push(mapping);
    project.validate().unwrap();
    (project, track)
}

#[test]
fn a_variables_lane_and_mapping_stay_with_a_rename_and_go_with_its_braces() {
    let (mut project, track) = with_t();
    let target = variable(&project);
    let report = send_as(&mut project, "/{layer}/pos");
    assert_eq!((report.removed_lanes, report.removed_mappings), (0, 0));
    assert_eq!(remap(&project).variable.as_ref().unwrap().name, "layer");
    assert_eq!(lanes(&project, track), [(target, vec![0.0, 2.0, 3.0])]);
    assert_eq!(project.mappings.len(), 1);
    let report = send_as(&mut project, "/3/pos");
    assert_eq!((report.removed_lanes, report.removed_mappings), (1, 1));
    assert_eq!(lanes(&project, track), []);
    assert_eq!(remap(&project).variable, None);
}

#[test]
fn another_set_of_values_keeps_what_it_still_holds() {
    let (mut project, track) = with_t();
    let target = variable(&project);
    let turn = |project: &mut Project, value| {
        let set = ProjectEdit::SetParameter {
            target: ParameterRef {
                track,
                device: target.device,
                key: target.parameter.clone(),
            },
            values: vec![(target.field.clone(), value)],
        };
        run(project, set);
    };
    let current = |project: &Project| remap(project).variable.as_ref().unwrap().current();
    turn(&mut project, 2.0);
    assert_eq!(current(&project), PathValue::Int(2));
    let values = |text| RemapEdit::SetVariableValues(VariableValues::parse(text).unwrap());
    edit(&mut project, values("2..5"));
    assert_eq!(current(&project), PathValue::Int(2));
    assert_eq!(lanes(&project, track)[0].1, [2.0, 2.0, 3.0]);
    edit(&mut project, values("strings, brass"));
    assert_eq!(current(&project), PathValue::String("strings".into()));
    turn(&mut project, 1.0);
    assert_eq!(current(&project), PathValue::String("brass".into()));
    // A name keeps its points and its place on the control where the set holds it elsewhere.
    lane_points(&mut project, track, &target, &[0.0, 1.0]);
    edit(&mut project, values("brass, choir, strings"));
    assert_eq!(current(&project), PathValue::String("brass".into()));
    assert_eq!(lanes(&project, track)[0].1, [2.0, 0.0]);
    let path = std::env::temp_dir().join(format!("qtable-send-as-{}.qtable", std::process::id()));
    file::save(&path, &project).unwrap();
    let loaded = file::load(&path);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(remap(&loaded.unwrap()), remap(&project));
}

#[test]
fn a_bad_send_as_and_values_for_no_variable_are_refused() {
    let (mut project, _) = set();
    let before = project.clone();
    let values = VariableValues::range(0, 9);
    for edit in [
        RemapEdit::SetSendAs("/a b".into()),
        RemapEdit::SetSendAs("/{a}/{b}".into()),
        RemapEdit::SetVariableValues(values),
    ] {
        let (device, text) = (DEVICE, format!("{edit:?}"));
        let refused = apply(&mut project, ProjectEdit::EditRemap { device, edit });
        assert!(refused.is_err(), "{text}");
        assert_eq!(project, before, "{text}");
    }
}

fn picked(argument: u8, range: Option<[f64; 2]>, came: f64) -> PickedNumber {
    PickedNumber {
        argument,
        name: String::new(),
        range,
        came: Some(came),
    }
}

fn pick(project: &mut Project, numbers: Vec<PickedNumber>) {
    let messages = "/freq".into();
    edit(project, RemapEdit::Pick { messages, numbers });
}

#[test]
fn a_choice_begins_a_row_anew_until_a_hand_or_a_lane_has_a_part_in_it() {
    let (mut project, track) = set();
    // Chosen while a pad passed, and never touched.
    pick(&mut project, vec![picked(1, Some([0.0, 1.0]), 0.5)]);
    assert!(!row(&project, 1).open, "its source says its range");
    let mut as_int = row(&project, 1);
    as_int.as_type = RemapType::Int;
    as_int.address = "/x".into();
    let set = RemapEdit::SetRow {
        argument: 1,
        row: as_int,
    };
    edit(&mut project, set);
    // Another message, of which nothing says the range: 440 must pass.
    pick(&mut project, vec![picked(1, None, 440.0)]);
    let open = row(&project, 1);
    assert_eq!((open.open, open.input), (true, [0.0, 1000.0]));
    assert_eq!((open.as_type, &*open.address), (RemapType::Int, "/x"));
    pick(&mut project, vec![picked(1, None, 12.0)]);
    assert_eq!(row(&project, 1).output, [0.0, 100.0]);

    // A lane drawn on it keeps its numbers, however small the next one that came.
    let end = target(1, RemapNumber::OutEnd);
    lane(&mut project, track, &end, &[80.0]);
    pick(&mut project, vec![picked(1, None, 0.5)]);
    assert_eq!(row(&project, 1).output, [0.0, 100.0]);
    assert_eq!(lanes(&project, track), [(end, vec![80.0])]);

    // Typed, it keeps where it sends the number, and In too where nothing says another.
    let mut typed = row(&project, 1);
    typed.type_input(RangeEnd::Max, 20.0);
    typed.type_bound(RangeEnd::Max, 7.0);
    let set = RemapEdit::SetRow {
        argument: 1,
        row: typed.clone(),
    };
    edit(&mut project, set);
    pick(&mut project, vec![picked(1, None, 440.0)]);
    assert_eq!(row(&project, 1), typed);
    pick(&mut project, vec![picked(1, Some([-1.0, 1.0]), 0.5)]);
    let found = row(&project, 1);
    assert_eq!((found.input, found.output), ([-1.0, 1.0], [0.0, 7.0]));
    assert!(!found.open);
}

#[test]
fn an_added_row_is_made_as_a_chosen_one_is() {
    let (mut project, _) = set();
    edit(&mut project, RemapEdit::AddRow(picked(3, None, -5.0)));
    let added = row(&project, 3);
    assert_eq!((added.open, added.input), (true, [-10.0, 10.0]));
    edit(
        &mut project,
        RemapEdit::AddRow(picked(4, Some([2.0, 3.0]), 2.5)),
    );
    let added = row(&project, 4);
    assert_eq!(
        (added.open, added.input, added.output),
        (false, [2.0, 3.0], [2.0, 3.0])
    );
    let again = ProjectEdit::EditRemap {
        device: DEVICE,
        edit: RemapEdit::AddRow(picked(4, None, 1.0)),
    };
    assert!(apply(&mut project, again).is_err());
}

#[test]
fn a_knob_that_moves_a_number_sets_an_open_row_and_one_that_stands_there_leaves_it() {
    for (number, value) in [
        (RemapNumber::OutStart, 10.0),
        (RemapNumber::OutEnd, 500.0),
        (RemapNumber::Curve, 0.5),
    ] {
        let (mut project, track) = set();
        pick(&mut project, vec![picked(1, None, 440.0)]);
        turn(&mut project, track, 1, RemapNumber::OutEnd, 1000.0);
        assert!(row(&project, 1).open);
        turn(&mut project, track, 1, number, value);
        let found = row(&project, 1);
        assert!(!found.open, "{number:?}");
        // What was shown is what the others now are.
        assert_eq!(found.input, [0.0, 1000.0]);
        assert_eq!(found.typed_output(), [0.0, 1000.0]);
        project.validate().unwrap();
    }
}

#[test]
fn a_copy_and_a_preset_of_an_open_row_are_open() {
    let (mut project, track) = set();
    pick(&mut project, vec![picked(1, None, 440.0)]);
    let open = row(&project, 1);
    let copy = ProjectEdit::DuplicateDevices {
        devices: vec![DEVICE],
    };
    run(&mut project, copy);
    let preset = Box::new(Preset::of(&project, DEVICE).unwrap());
    let at = None;
    run(&mut project, ProjectEdit::LoadPreset { track, preset, at });
    let devices = &project.track(track).unwrap().devices;
    let remaps = devices.iter().filter_map(|device| match &device.kind {
        DeviceKind::Remap(remap) => Some(remap.row(1).unwrap()),
        _ => None,
    });
    assert_eq!(remaps.collect::<Vec<_>>(), [&open, &open, &open]);
}
