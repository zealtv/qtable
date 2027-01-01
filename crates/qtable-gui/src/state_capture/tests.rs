use super::*;
use crate::context_menu::{Entry, MenuTarget, current_entries};
use crate::grid::Selection;
use crate::info::{EntryRef, Subject};
use crate::inspector_panel::Tab;
use crate::messages::Message;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::model::{
    Device, DeviceKind, DeviceRef, EntryKey, FieldKey, MonitorDevice, ParameterKey, Project, Scene,
    SceneId, TARGET_PATH,
};

const TRACK: TrackId = TrackId(1);
/// The mixed project's Surface, "BopOS".
const BOP: DeviceId = DeviceId(1);
const PARTICLES: DeviceId = DeviceId(50);
const MONITOR: DeviceId = DeviceId(51);

/// The lane tests' mixed project ("Visuals": the BopOS Surface, its clip "Mixed" in slot 0) with
/// a Particles device before the Surface and a Monitor after it, and `scenes` scenes in all.
fn project(scenes: usize) -> Project {
    let mut p = crate::inspector::lane_model::tests::mixed_project();
    for i in p.scenes.len()..scenes {
        p.scenes.push(Scene {
            id: SceneId(i as u64 + 1),
            name: format!("Scene {}", i + 1),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        });
        for track in &mut p.tracks {
            track.slots.push(Default::default());
        }
    }
    // The generator first, the Monitor last.
    let devices = &mut p.tracks[0].devices;
    devices.insert(
        0,
        Device::new(PARTICLES, DeviceKind::Particles(Box::default())),
    );
    devices.push(Device::new(
        MONITOR,
        DeviceKind::Monitor(MonitorDevice::default()),
    ));
    p.seed_values();
    p.validate().unwrap();
    p
}

/// The app on `project`, with the track's devices shown in the Detail View.
fn app_with(project: Project) -> App {
    let engine = qtable_engine::engine::Engine::new(project).unwrap();
    let mut app = App::new(engine, "120".into(), None);
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(TRACK, false)),
    );
    app.chrome.detail_open = true;
    crate::device_chain::reconcile(&mut app);
    app
}

fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}

fn select_slot(app: &mut App, slot: usize) {
    app.selection.clip = Some(Selection { track: TRACK, slot });
    app.selection.inspector_tab = Tab::Track;
}

fn select_devices(app: &mut App, devices: &[DeviceId]) {
    app.selection.devices = devices.to_vec();
}

fn labels(entries: &[Entry]) -> Vec<&str> {
    entries
        .iter()
        .map(|entry| match entry {
            Entry::Command { label, .. } | Entry::Heading(label) => *label,
            Entry::Choice { label, .. } => label,
            Entry::Separator => "—",
            Entry::Palette { .. } => "?",
        })
        .collect()
}

/// The entry labelled `label`: whether it is enabled, its message and its help.
fn row(entries: &[Entry], wanted: &str) -> Option<(bool, Message, Id)> {
    entries.iter().find_map(|entry| match entry {
        Entry::Command {
            label,
            enabled,
            message,
            info,
            ..
        } if *label == wanted => Some((*enabled, message.clone(), *info)),
        _ => None,
    })
}

fn device_menu(app: &App, device: DeviceId) -> Vec<Entry> {
    crate::device_chain::menu_entries(app, device)
}

fn clip_names(app: &App) -> Vec<Option<String>> {
    app.project()
        .track(TRACK)
        .unwrap()
        .slots
        .iter()
        .map(|slot| slot.clip.as_ref().map(|clip| clip.name.clone()))
        .collect()
}

fn lanes(app: &App, slot: usize) -> Vec<ArgumentRef> {
    app.project()
        .clip(TRACK, slot)
        .unwrap()
        .lanes
        .iter()
        .filter_map(|lane| lane.envelope().map(|e| e.target.clone()))
        .collect()
}

fn point(app: &App, slot: usize, argument: &ArgumentRef) -> Option<Vec<f64>> {
    app.project()
        .clip(TRACK, slot)?
        .lanes
        .iter()
        .find_map(|lane| lane.envelope().filter(|e| e.target == *argument))
        .map(|e| e.points.iter().map(|p| p.value).collect())
}

fn argument(device: DeviceId, parameter: &str, field: &str) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(device),
        parameter: ParameterKey(parameter.into()),
        field: FieldKey(field.into()),
    }
}

fn set(app: &mut App, argument: &ArgumentRef, value: f64) {
    let field = argument.on(TRACK);
    assert!(crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::SetParameter {
            target: field.parameter,
            values: vec![(field.field, value)],
        }),
    ));
    // The hand edit's span ends, as its release would end it, so a capture is a step of its own.
    crate::gesture_steps::boundary(app);
}

fn status(app: &App) -> &str {
    app.status.message().unwrap_or_default()
}

// ---- The device row ----

#[test]
fn the_device_row_follows_delete_and_precedes_a_surface_s_definition_rows() {
    let mut app = app_with(project(1));
    select_devices(&mut app, &[PARTICLES]);
    assert_eq!(
        labels(&device_menu(&app, PARTICLES)),
        [
            "Rename",
            "Copy",
            "Paste",
            "Duplicate",
            "Delete",
            "—",
            "Capture to New Clip",
            "—",
            "Save Preset"
        ]
    );
    select_devices(&mut app, &[BOP]);
    let target = device_menu(&app, BOP);
    let target = labels(&target);
    assert_eq!(&target[4..8], ["Delete", "—", "Capture to New Clip", "—"]);
}

#[test]
fn the_device_row_is_enabled_for_parameters_and_disabled_with_a_reason_otherwise() {
    let mut app = app_with(project(1));
    select_devices(&mut app, &[PARTICLES]);
    let (enabled, message, info) =
        row(&device_menu(&app, PARTICLES), "Capture to New Clip").unwrap();
    assert!(enabled && info == Id::CaptureDevices);
    assert!(matches!(
        message,
        Message::Device(crate::device_chain::Action::CaptureToNewClip(PARTICLES))
    ));

    // A Monitor holds nothing beyond Device On.
    select_devices(&mut app, &[MONITOR]);
    let (enabled, _, info) = row(&device_menu(&app, MONITOR), "Capture to New Clip").unwrap();
    assert!(!enabled && info == Id::CaptureDevicesNothing);
    // With a Particles device beside it in the selection, the row captures that one.
    select_devices(&mut app, &[PARTICLES, MONITOR]);
    assert!(
        row(&device_menu(&app, MONITOR), "Capture to New Clip")
            .unwrap()
            .0
    );

    // A Monitor on Main: a strip with no clips.
    let mut p = project(1);
    p.main.devices.push(Device::new(
        DeviceId(60),
        DeviceKind::Monitor(MonitorDevice::default()),
    ));
    let mut app = app_with(p);
    select_devices(&mut app, &[DeviceId(60)]);
    let (enabled, _, info) = row(&device_menu(&app, DeviceId(60)), "Capture to New Clip").unwrap();
    assert!(!enabled && info == Id::CaptureDevicesNoClips);
    // Pressed anyway (a stale menu), it does nothing.
    let revision = app.project_revision();
    send(
        &mut app,
        Message::Device(crate::device_chain::Action::CaptureToNewClip(DeviceId(60))),
    );
    assert_eq!(app.project_revision(), revision);
}

#[test]
fn a_device_capture_fills_the_selected_empty_slot_and_selects_it_keeping_the_devices_shown() {
    let mut app = app_with(project(3));
    let size = argument(PARTICLES, "size", "value");
    set(&mut app, &size, 1.2);
    select_slot(&mut app, 1);
    select_devices(&mut app, &[PARTICLES]);
    send(
        &mut app,
        Message::Device(crate::device_chain::Action::CaptureToNewClip(PARTICLES)),
    );
    assert_eq!(
        clip_names(&app),
        [Some("Mixed".into()), Some("Particles".into()), None]
    );
    let every = device_arguments(app.project(), TRACK, PARTICLES);
    assert!(every.len() > 20, "every Particles parameter and Device On");
    assert_eq!(lanes(&app, 1), every);
    assert_eq!(point(&app, 1, &size), Some(vec![1.2]));
    // The selection moves to the new clip; the Detail View stays on the devices, still selected.
    assert_eq!(
        app.selection.clip,
        Some(Selection {
            track: TRACK,
            slot: 1
        })
    );
    assert_eq!(app.selection.inspector_tab, Tab::Track);
    assert_eq!(app.selection.devices, [PARTICLES]);
    assert_eq!(
        status(&app),
        format!("Captured Particles to a new clip: {} values", every.len())
    );
    assert_eq!(app.engine.undo_label(), Some("Capture to Clip"));
}

#[test]
fn a_taken_slot_sends_the_capture_below_and_a_full_track_gains_a_scene() {
    let mut app = app_with(project(3));
    select_devices(&mut app, &[PARTICLES]);
    let capture = Message::Device(crate::device_chain::Action::CaptureToNewClip(PARTICLES));
    // Slot 0 holds "Mixed": the first free slot below it.
    select_slot(&mut app, 0);
    send(&mut app, capture.clone());
    assert_eq!(app.selection.clip.map(|s| s.slot), Some(1));
    // The selection moved there, so the second capture stacks below it, like takes.
    send(&mut app, capture.clone());
    assert_eq!(app.selection.clip.map(|s| s.slot), Some(2));
    assert_eq!(app.project().scenes.len(), 3);
    // The track is full: a scene is added at the bottom.
    send(&mut app, capture.clone());
    assert_eq!(app.project().scenes.len(), 4);
    assert_eq!(
        clip_names(&app),
        [
            Some("Mixed".into()),
            Some("Particles".into()),
            Some("Particles".into()),
            Some("Particles".into())
        ]
    );
    assert_eq!(app.selection.clip.map(|s| s.slot), Some(3));
    // With nothing selected on the track, the first free slot from the top.
    let mut app = app_with(project(3));
    select_devices(&mut app, &[PARTICLES]);
    app.selection.clip = None;
    send(&mut app, capture);
    assert_eq!(app.selection.clip.map(|s| s.slot), Some(1));
}

#[test]
fn several_selected_devices_go_into_one_clip_named_after_the_track() {
    let mut app = app_with(project(2));
    select_slot(&mut app, 1);
    select_devices(&mut app, &[BOP, PARTICLES, MONITOR]);
    send(
        &mut app,
        Message::Device(crate::device_chain::Action::CaptureToNewClip(PARTICLES)),
    );
    // In chain order, whatever order they were selected in.
    let mut both = device_arguments(app.project(), TRACK, PARTICLES);
    both.extend(device_arguments(app.project(), TRACK, BOP));
    // The Monitor adds nothing, not even its Device On.
    assert_eq!(lanes(&app, 1), both);
    assert_eq!(clip_names(&app)[1].as_deref(), Some("Visuals"));
    assert_eq!(
        status(&app),
        format!(
            "Captured Particles and BopOS to a new clip: {} values",
            both.len()
        )
    );
}

// ---- The control row ----

fn control_subject(argument: &ArgumentRef) -> Subject {
    let DeviceRef::Chain(device) = argument.device;
    Subject::SurfaceField(
        EntryRef::surface(true, TRACK, device, &EntryKey(argument.parameter.0.clone())),
        argument.field.clone(),
    )
}

fn control_menu(app: &App, subject: &Subject) -> Vec<Entry> {
    current_entries(
        app,
        MenuTarget::Argument {
            subject: subject.clone(),
            revision: app.engine.project_revision(),
        },
    )
}

fn opacity() -> ArgumentRef {
    argument(BOP, "opacity", "value")
}

#[test]
fn the_control_row_reads_selected_or_new_by_where_the_selection_sits() {
    let mut p = project(2);
    p.tracks
        .push(qtable_engine::model::Track::new(TrackId(2), "Other", 2));
    let mut app = app_with(p);
    let subject = control_subject(&opacity());
    let field = opacity().on(TRACK);

    // A clip selected on this track: into it.
    select_slot(&mut app, 0);
    let entries = control_menu(&app, &subject);
    assert_eq!(
        labels(&entries),
        [
            "Re-Enable Automation",
            "Copy Reference",
            "—",
            "Capture to Selected Clip",
            "Show Envelope",
            "—",
            "Rename",
            "Delete",
            "—",
            "Show in Mod",
            "Modulate with",
            "New LFO"
        ]
    );
    let (enabled, message, info) = row(&entries, "Capture to Selected Clip").unwrap();
    assert!(enabled && info == Id::CaptureToSelectedClip);
    assert!(matches!(message, Message::CaptureToClip(ref f) if *f == field));

    // An empty slot on this track, a slot on another track, or nothing: a new clip.
    for selected in [
        Some(Selection {
            track: TRACK,
            slot: 1,
        }),
        Some(Selection {
            track: TrackId(2),
            slot: 0,
        }),
        None,
    ] {
        app.selection.clip = selected;
        let entries = control_menu(&app, &subject);
        assert_eq!(
            labels(&entries)[1..4],
            ["Copy Reference", "—", "Capture to New Clip"],
            "{selected:?}"
        );
        let (enabled, _, info) = row(&entries, "Capture to New Clip").unwrap();
        assert!(enabled && info == Id::CaptureToNewClip);
    }
}

#[test]
fn tracks_without_clips_leave_the_capture_row_out() {
    let app = app_with(project(1));
    let main = app.project().main.id;
    let subject = Subject::SurfaceField(
        EntryRef::Parameter(qtable_engine::model::ParameterRef::probe_level(main)),
        FieldKey("value".into()),
    );
    assert_eq!(
        labels(&control_menu(&app, &subject)),
        ["Re-Enable Automation"]
    );
}

#[test]
fn a_control_capture_replaces_the_selected_clip_s_envelope_and_keeps_the_rest() {
    let mut app = app_with(project(1));
    select_slot(&mut app, 0);
    let before = app.project().clip(TRACK, 0).unwrap().clone();
    set(&mut app, &opacity(), 0.25);
    send(&mut app, Message::CaptureToClip(opacity().on(TRACK)));
    let after = app.project().clip(TRACK, 0).unwrap();
    assert_eq!(point(&app, 0, &opacity()), Some(vec![0.25]));
    // The lane keeps its place; hits, other lanes, name and length stay.
    assert_eq!(lanes(&app, 0), {
        let mut same = before.clone();
        same.lanes.retain(|l| l.envelope().is_some());
        same.lanes
            .iter()
            .map(|l| l.envelope().unwrap().target.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(after.events, before.events);
    assert_eq!(
        (&after.name, after.length()),
        (&before.name, before.length())
    );
    assert_eq!(
        status(&app),
        "Captured Opacity 0.25 into \"Mixed\", replacing its envelope"
    );
    // The selection and the Detail View stay where they were.
    assert_eq!(
        app.selection.clip,
        Some(Selection {
            track: TRACK,
            slot: 0
        })
    );
    assert_eq!(app.selection.inspector_tab, Tab::Track);
    assert_eq!(app.engine.undo_label(), Some("Capture to Clip"));
}

#[test]
fn a_control_capture_appends_a_lane_for_one_argument_of_a_multi_argument_parameter() {
    let mut app = app_with(project(1));
    select_slot(&mut app, 0);
    let x = argument(BOP, "position", "x");
    assert_eq!(point(&app, 0, &x), None);
    set(&mut app, &x, 40.0);
    send(&mut app, Message::CaptureToClip(x.on(TRACK)));
    assert_eq!(lanes(&app, 0).last(), Some(&x));
    assert_eq!(point(&app, 0, &x), Some(vec![40.0]));
    // Its sibling keeps its own lane, untouched.
    assert_eq!(
        point(&app, 0, &argument(BOP, "position", "y")),
        Some(vec![])
    );
    assert_eq!(status(&app), "Captured Position x 40.00 into \"Mixed\"");
}

#[test]
fn a_capture_of_a_pad_with_one_lane_says_each_arguments_own_value() {
    use qtable_engine::edit::DefinitionEdit;
    use qtable_engine::model::{JointControl, JointKind, JointLane};
    let mut project = project(1);
    let edit = DefinitionEdit::SetFieldJoint {
        entry: EntryKey("position".into()),
        field: FieldKey("x".into()),
        joint: Some(JointControl {
            lane: JointLane::One,
            ..JointControl::new(JointKind::Xy, 2)
        }),
    };
    let definition = project.definition_of(BOP).unwrap().id;
    let edit = ProjectEdit::EditDefinition { definition, edit };
    qtable_engine::edit::apply(&mut project, edit).unwrap();
    let mut app = app_with(project);
    select_slot(&mut app, 0);
    let y = argument(BOP, "position", "y");
    set(&mut app, &argument(BOP, "position", "x"), 40.0);
    set(&mut app, &y, 70.0);
    send(&mut app, Message::CaptureToClip(y.on(TRACK)));
    // The pad's lane, which joining gave it, holds both now.
    assert_eq!(
        status(&app),
        "Captured Position x 40.00 and Position y 70.00 into \"Mixed\", replacing its envelope"
    );
}

#[test]
fn a_capture_of_a_colour_says_what_its_arguments_are_sent() {
    use crate::inspector::lane_kind::tests::{glow, glowing};
    let form = (qtable_engine::model::ColourModel::Rgb, 3);
    let mut app = app_with(glowing(project(1), form, Vec::new()));
    select_slot(&mut app, 0);
    for (field, value) in [("r", 0.0), ("g", 0.25), ("b", 0.5)] {
        set(&mut app, &glow(field), value);
    }
    send(&mut app, Message::CaptureToClip(glow("g").on(TRACK)));
    // One point, of the colour: its hue, saturation, brightness and alpha.
    let clip = app.project().clip(TRACK, 0).unwrap();
    let mut lanes = clip.lanes.iter().filter_map(|lane| lane.envelope());
    let lane = lanes.find(|lane| lane.target == glow("r")).unwrap();
    let held: Vec<_> = lane.points[0].numbers().collect();
    let expected = [210.0, 1.0, 0.5, 1.0];
    let near = held.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-4);
    assert!(near && held.len() == 4, "{held:?}");
    assert_eq!(
        status(&app),
        "Captured Glow Arg 1 0.00 and Glow Arg 2 0.25 and Glow Arg 3 0.50 into \"Mixed\""
    );
}

#[test]
fn a_control_capture_with_no_clip_selected_makes_one_and_the_next_adds_to_it() {
    // Rule 2: the selected empty slot.
    let mut app = app_with(project(3));
    select_slot(&mut app, 2);
    let size = argument(PARTICLES, "size", "value");
    set(&mut app, &size, 1.2);
    send(&mut app, Message::CaptureToClip(size.on(TRACK)));
    assert_eq!(
        clip_names(&app),
        [Some("Mixed".into()), None, Some("Particles".into())]
    );
    assert_eq!(lanes(&app, 2), std::slice::from_ref(&size));
    assert_eq!(
        app.selection.clip,
        Some(Selection {
            track: TRACK,
            slot: 2
        })
    );
    assert_eq!(app.selection.inspector_tab, Tab::Track);
    assert_eq!(status(&app), "Captured Size 1.20 to a new clip");
    // The new clip is now the selection: the next capture reads "Selected" and adds to it.
    let mode = argument(BOP, "mode", "value");
    let entries = control_menu(&app, &control_subject(&mode));
    assert!(row(&entries, "Capture to Selected Clip").is_some());
    set(&mut app, &mode, 2.0);
    send(&mut app, Message::CaptureToClip(mode.on(TRACK)));
    assert_eq!(lanes(&app, 2), [size, mode]);
    // An Enum's value reads as its label; the clip took the device's name, not the second's.
    assert_eq!(status(&app), "Captured Mode Chase into \"Particles\"");

    // Rule 3: the selection on another track, or none: the track's first empty slot.
    let mut app = app_with(project(3));
    app.selection.clip = None;
    send(&mut app, Message::CaptureToClip(opacity().on(TRACK)));
    assert_eq!(clip_names(&app)[1].as_deref(), Some("BopOS"));
    assert_eq!(
        app.selection.clip,
        Some(Selection {
            track: TRACK,
            slot: 1
        })
    );

    // And a full track gains a scene at the bottom.
    let mut app = app_with(project(1));
    app.selection.clip = None;
    send(&mut app, Message::CaptureToClip(opacity().on(TRACK)));
    assert_eq!(app.project().scenes.len(), 2);
    assert_eq!(
        app.selection.clip,
        Some(Selection {
            track: TRACK,
            slot: 1
        })
    );
}

#[test]
fn a_path_cell_captures_its_path_variable_alone() {
    let mut app = app_with(project(2));
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::EditSurface {
            device: BOP,
            edit: qtable_engine::edit::SurfaceEdit::AddVariable {
                name: "box".into(),
                values: qtable_engine::model::VariableValues::parse("0..3").unwrap(),
            },
        }),
    ));
    let r#box = argument(BOP, TARGET_PATH, "box");
    set(&mut app, &r#box, 3.0);
    select_slot(&mut app, 1);
    // The VARIABLES cell's subject, as the face builds it.
    let subject = control_subject(&r#box);
    let (enabled, message, _) = row(&control_menu(&app, &subject), "Capture to New Clip").unwrap();
    assert!(enabled);
    send(&mut app, message);
    assert_eq!(lanes(&app, 1), std::slice::from_ref(&r#box));
    assert_eq!(point(&app, 1, &r#box), Some(vec![3.0]));
}

#[test]
fn a_capture_is_one_undo_step_that_removes_the_clip_and_its_scene() {
    let mut app = app_with(project(1));
    app.selection.clip = None;
    send(&mut app, Message::CaptureToClip(opacity().on(TRACK)));
    assert_eq!(app.project().scenes.len(), 2);
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(app.project().scenes.len(), 1);
    assert_eq!(clip_names(&app), [Some("Mixed".into())]);
}

#[test]
fn each_capture_help_text_says_what_it_does() {
    assert!(
        Id::CaptureToSelectedClip
            .entry()
            .text
            .contains("selected clip")
    );
    assert!(Id::CaptureToNewClip.entry().text.contains("Make a clip"));
    assert!(Id::CaptureDevices.entry().text.contains("every parameter"));
    assert!(
        Id::CaptureDevicesNothing
            .entry()
            .text
            .starts_with("Unavailable")
    );
    assert!(
        Id::CaptureDevicesNoClips
            .entry()
            .text
            .starts_with("Unavailable")
    );
}

/// Every kind of control lets a right press reach the menu wrapper: a number box or a dropdown
/// must not take the press for itself. Right-presses across a laid-out chain (a Surface with
/// one control of each kind and two variables, and a Particles device) and collects the
/// menus they open.
#[test]
fn a_right_press_on_every_kind_of_control_opens_its_menu() {
    use iced::advanced::{Layout, layout, widget::Tree};
    use iced::{Event, Point, Size, mouse};
    use qtable_engine::model::Control;
    let mut p = project(1);
    let definition = p.definition_of_mut(BOP).unwrap();
    for (parameter, control) in [
        ("opacity", Control::Dial),
        ("steps", Control::NumberBox),
        ("strobe", Control::Toggle),
        ("mode", Control::Enum),
        ("level", Control::Slider),
    ] {
        let entry = definition
            .parameters
            .iter_mut()
            .find(|entry| entry.key.0 == parameter)
            .unwrap();
        entry.fields[0].control = control;
    }
    p.tracks[0].devices.retain(|device| device.id != MONITOR);
    for device in &mut p.tracks[0].devices {
        device.expanded = false;
    }
    let mut app = app_with(p);
    for (name, values) in [("box", "0..3"), ("group", "0..3, all")] {
        assert!(crate::edit_actions::run_edit(
            &mut app,
            Command::Edit(ProjectEdit::EditSurface {
                device: BOP,
                edit: qtable_engine::edit::SurfaceEdit::AddVariable {
                    name: name.into(),
                    values: qtable_engine::model::VariableValues::parse(values).unwrap(),
                },
            }),
        ));
    }
    let track = app.project().track(TRACK).unwrap().clone();
    let mut element = crate::device_chain::view(&app, &track, crate::control_focus::View::Track);
    let mut tree = Tree::new(&element);
    let renderer = crate::grid::test_renderer();
    let size = Size::new(2400.0, 260.0);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, size),
    );
    let mut opened = std::collections::HashSet::new();
    // Every control is at least 14 px tall and wider still.
    let (mut x, step) = (0.0, 6.0);
    while x < size.width {
        let mut y = 0.0;
        while y < size.height {
            let mut messages = vec![];
            for event in [
                mouse::Event::ButtonPressed(mouse::Button::Right),
                mouse::Event::ButtonReleased(mouse::Button::Right),
            ] {
                element.as_widget_mut().update(
                    &mut tree,
                    &Event::Mouse(event),
                    Layout::new(&node),
                    mouse::Cursor::Available(Point::new(x, y)),
                    &renderer,
                    &mut iced::advanced::clipboard::Null,
                    &mut iced::advanced::Shell::new(&mut messages),
                    &iced::Rectangle::with_size(size),
                );
            }
            for message in messages {
                if let Message::AutomationMenu(subject) = message
                    && let Some(field) = subject.parameter_field()
                {
                    opened.insert((field.parameter.key.0, field.field.0));
                }
            }
            y += step;
        }
        x += step;
    }
    let wanted = [
        ("opacity", "value"), // Dial
        ("steps", "value"),   // Number box
        ("strobe", "value"),  // Toggle
        ("mode", "value"),    // Dropdown
        ("level", "value"),   // Slider
        ("position", "x"),    // a multi-argument parameter's controls
        ("position", "y"),
        (TARGET_PATH, "box"),   // a VARIABLES cell: number box for a lone range
        (TARGET_PATH, "group"), // and a dropdown otherwise
        ("count", "value"),     // Particles: number box
        ("size", "value"),      // slider
        ("motion", "value"),    // dropdown
    ];
    for (parameter, field) in wanted {
        assert!(
            opened.contains(&(parameter.to_owned(), field.to_owned())),
            "{parameter} {field}: no menu; opened {opened:?}"
        );
    }
}

/// Polls the engine's published state until `done` holds, for up to two seconds.
fn until(app: &mut App, done: impl Fn(&App) -> bool) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(2) {
        send(app, Message::Tick);
        if done(app) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

fn state(app: &App, field: &FieldRef) -> crate::parameter_gesture::AutomationState {
    crate::parameter_gesture::automation_state(app, field)
}

/// Plays "Mixed" (slot 0, which automates Opacity), then turns Opacity by hand to 0.25, so
/// the hand overrides the envelope. Slot 1 holds another clip.
fn overridden_while_playing() -> (App, FieldRef, qtable_test_support::TestReceiver) {
    use crate::parameter_gesture::AutomationState;
    // A track plays only through a route; the receiver takes what it sends.
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let mut p = project(2);
    let out = TrackId(1001);
    p.outputs.push(qtable_engine::model::Track::new_output(
        out,
        "rx",
        "127.0.0.1",
        receiver.addr().port(),
    ));
    p.tracks[0].route = qtable_engine::model::Route::single(out);
    // Launches start at once rather than on the next bar.
    p.global_quantisation = qtable_engine::model::GlobalQuantisation::None;
    let mut app = app_with(p);
    assert!(crate::edit_actions::create_clip(&mut app, TRACK, 1));
    let field = opacity().on(TRACK);
    crate::edit_actions::execute(&mut app, Command::Play);
    crate::edit_actions::execute(
        &mut app,
        Command::LaunchClip {
            track: TRACK,
            slot: 0,
        },
    );
    assert!(
        until(&mut app, |app| state(app, &field)
            == AutomationState::Following),
        "playing: {:?} {:?}",
        app.snapshot.automation,
        app.status.message()
    );
    set(&mut app, &opacity(), 0.25);
    assert!(until(&mut app, |app| state(app, &field)
        == AutomationState::Overridden));
    (app, field, receiver)
}

#[test]
fn a_capture_into_the_playing_clip_over_an_override_follows_it_again_at_the_same_value() {
    use crate::parameter_gesture::AutomationState;
    let (mut app, field, _receiver) = overridden_while_playing();
    select_slot(&mut app, 0);
    send(&mut app, Message::CaptureToClip(field.clone()));
    assert_eq!(point(&app, 0, &opacity()), Some(vec![0.25]));
    // The LED goes back to Following, and what plays is still the value dialled in.
    assert!(until(&mut app, |app| state(app, &field)
        == AutomationState::Following));
    assert_eq!(
        crate::parameter_gesture::shown_value(&app, &field),
        Some(0.25)
    );
    let _ = app.engine.execute(Command::Stop);
}

#[test]
fn a_capture_into_a_clip_that_is_not_playing_leaves_the_override() {
    use crate::parameter_gesture::AutomationState;
    let (mut app, field, _receiver) = overridden_while_playing();
    select_slot(&mut app, 1);
    send(&mut app, Message::CaptureToClip(field.clone()));
    assert_eq!(point(&app, 1, &opacity()), Some(vec![0.25]));
    // Following again would hand Opacity back to the playing clip's curve.
    std::thread::sleep(std::time::Duration::from_millis(150));
    send(&mut app, Message::Tick);
    assert_eq!(state(&app, &field), AutomationState::Overridden);
    assert_eq!(
        crate::parameter_gesture::shown_value(&app, &field),
        Some(0.25)
    );
    let _ = app.engine.execute(Command::Stop);
}
