//! The line at the foot of the closed face: what a touch is, and that the line reads the message as
//! it goes out (decided 2026-12-23).
use super::super::capture::shipped_preset;
use super::message::line;
use super::*;
use crate::control::path_readout::{Note, Sends};
use crate::control_focus::View;
use crate::device_chain::foot_line::Touched;
use crate::drafts::ControlId;
use crate::inspector::message_line;
use crate::messages::Message;
use crate::style::detail;
use iced::{Rectangle, Size};
use qtable_engine::engine::Engine;
use qtable_engine::model::{
    DeviceRef, FieldKey, FieldRef, ParameterKey, ParameterRef, TARGET_PATH, canonical_argument,
};
use qtable_engine::scheduler::{AutomationState, AutomationValue};
use qtable_engine::sent::OscType;
use std::time::Duration;

/// The shipped Track preset, closed, on a new set's track, its Output turned from Live.
pub(super) fn track_preset() -> (App, DeviceId) {
    let engine = Engine::new(crate::files::new_project()).unwrap();
    let mut app = App::new(engine, "120".into(), None);
    select_track(&mut app, 0);
    let track = app.project().tracks[0].id;
    let device = shipped_preset(&mut app, track, "Track");
    expand(&mut app, device, false);
    (app, device)
}

/// Another Track preset, closed, to the right of the first.
pub(super) fn second_track_preset(app: &mut App) -> DeviceId {
    let track = app.project().tracks[0].id;
    let device = shipped_preset(app, track, "Track");
    expand(app, device, false);
    device
}

fn select_track(app: &mut App, index: usize) {
    let track = app.project().tracks[index].id;
    let select = crate::grid::Action::SelectTrack(track, false);
    let _ = crate::update::update(app, Message::Grid(select));
}

fn edit(app: &mut App, edit: ProjectEdit) {
    assert!(crate::edit_actions::run_edit(app, Command::Edit(edit)));
}

pub(super) fn expand(app: &mut App, device: DeviceId, expanded: bool) {
    edit(app, ProjectEdit::SetDeviceExpanded { device, expanded });
}

fn act(app: &mut App, action: Action) {
    let message = crate::device_chain::Action::Surface(action);
    let _ = crate::update::update(app, Message::Device(message));
}

fn hover(app: &mut App, id: DeviceId, what: Touched, on: bool) {
    let message = crate::device_chain::Action::Hover(id, what, on);
    let _ = crate::update::update(app, Message::Device(message));
}

fn control(device: DeviceId, entry: &str, field: &str) -> FaceField {
    FaceField {
        device,
        entry: EntryKey(entry.into()),
        field: FieldKey(field.into()),
        parameter: true,
    }
}

fn track_variable(app: &App, id: DeviceId) -> FaceField {
    let (_, surface) = surface(app, id).unwrap();
    let field = surface.variables()[0].field_key();
    control(id, TARGET_PATH, &field.0)
}

fn reference(app: &App, key: &FaceField) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track: app.project().device(key.device).unwrap().0.id,
            device: DeviceRef::Chain(key.device),
            key: ParameterKey(key.entry.0.clone()),
        },
        field: key.field.clone(),
    }
}

fn follows(app: &mut App, key: &FaceField, value: f64) {
    let field = reference(app, key);
    app.snapshot.automation = vec![AutomationValue {
        field,
        value,
        state: AutomationState::Following,
        clip: None,
    }];
}

/// The line as text: the name, the address, then each value after what fills it.
fn reads(app: &App, device: DeviceId) -> Option<String> {
    let (line, boxed) = line(app, device)?;
    let address: String = line.segments().iter().map(|s| s.path.as_str()).collect();
    let values = line.arguments.iter().map(|argument| {
        let from = argument.variable.as_ref();
        let from = from.map(|name| format!("{name} ")).unwrap_or_default();
        format!("[{from}{}]", argument.reads())
    });
    let sends = (boxed.sends != Sends::Never).then(|| "sends".to_owned());
    let head = boxed.name.into_iter().chain(sends);
    let parts = head.chain([address]).chain(values);
    let parts = parts
        .chain(boxed.note.map(Note::whole))
        .filter(|part| !part.is_empty());
    Some(parts.collect::<Vec<_>>().join(" "))
}

/// Volume at `value`, as a drag step gives it.
fn drag_volume(app: &mut App, device: DeviceId, value: f64) {
    act(
        app,
        Action::Value(control(device, "volume", "volume"), value, false),
    );
}

#[test]
fn a_touch_puts_the_entrys_message_on_the_line() {
    let (mut app, id) = track_preset();
    assert_eq!(reads(&app, id), None, "nothing touched");
    drag_volume(&mut app, id, 0.5);
    assert_eq!(
        reads(&app, id).unwrap(),
        "Volume sends /live/track/set/volume [track 0] [0.50]"
    );
    // The next touch takes its place: a fired event, then a typed value.
    act(&mut app, Action::Fire(id, EntryKey("stop-clips".into())));
    assert_eq!(
        reads(&app, id).unwrap(),
        "Stop Clips sends /live/track/stop_all_clips [track 0]"
    );
    act(
        &mut app,
        Action::Exact(control(id, "pan", "pan"), "0".into()),
    );
    assert_eq!(
        reads(&app, id).unwrap(),
        "Pan sends /live/track/set/panning [track 0] [0.00]"
    );
    // A press that moves nothing is a touch as well.
    let (_, surface) = surface(&app, id).unwrap();
    let send = |p: &ParameterDef| p.key.0 == "send";
    let index = surface.parameters().iter().position(send).unwrap();
    let key = DraftKey::Surface(id, SurfaceField::Face(true, index, 1));
    let pressed = Message::ControlFocused(ControlId::field(View::Track, key));
    let _ = crate::update::update(&mut app, pressed);
    assert!(
        reads(&app, id)
            .unwrap()
            .starts_with("Send sends /live/track/set/send [track 0] [0]")
    );
}

#[test]
fn a_touched_variable_shows_its_value_and_how_many_messages_it_fills() {
    let (mut app, id) = track_preset();
    let track = track_variable(&app, id);
    act(&mut app, Action::Value(track, 3.0, true));
    assert_eq!(
        reads(&app, id).unwrap(),
        "{ track } [3] fills 8 of 8 messages"
    );
    // In the Target Path it fills every relative entry, and none of these, which are absolute.
    drag_volume(&mut app, id, 0.5);
    assert!(reads(&app, id).unwrap().contains("[track 3]"));
    let volume = EntryKey("volume".into());
    let define = |edit| ProjectEdit::EditDefinition {
        definition: surface(&app, id).unwrap().1.instance.definition,
        edit,
    };
    let relative = define(DefinitionEdit::SetEntryPath {
        key: volume.clone(),
        path: OscAddress::Relative("/volume".into()),
    });
    let own = define(DefinitionEdit::SetFieldControl {
        entry: volume,
        field: FieldKey("track".into()),
        control: FieldControl::NumberBox,
    });
    edit(&mut app, relative);
    edit(&mut app, own);
    let variable = track_variable(&app, id);
    act(&mut app, Action::Value(variable.clone(), 4.0, true));
    assert!(reads(&app, id).unwrap().ends_with("fills 7 of 8 messages"));
    let path = SurfaceEdit::SetPath("/t/{track}".into());
    edit(&mut app, super::edit(id, path));
    act(&mut app, Action::Value(variable, 5.0, true));
    assert!(reads(&app, id).unwrap().ends_with("fills 8 of 8 messages"));
    drag_volume(&mut app, id, 0.25);
    let line = reads(&app, id).unwrap();
    assert!(line.starts_with("Volume sends /t/5/volume ["), "{line}");
}

/// What moves a control from elsewhere isn't a touch; the line still reads the value in force.
#[test]
fn a_controller_or_an_envelope_moves_the_value_and_not_the_line() {
    let (mut app, id) = track_preset();
    let pan = reference(&app, &control(id, "pan", "pan"));
    let elsewhere = |app: &mut App, target: &FieldRef, value: f64| {
        let set = ProjectEdit::SetParameter {
            target: target.parameter.clone(),
            values: vec![(target.field.clone(), value)],
        };
        app.engine.execute(Command::Edit(set)).unwrap();
        let _ = crate::update::update(app, Message::Tick);
    };
    elsewhere(&mut app, &pan, 0.25);
    assert_eq!(reads(&app, id), None, "nobody touched it");
    drag_volume(&mut app, id, 0.5);
    elsewhere(&mut app, &pan, 0.75);
    assert!(reads(&app, id).unwrap().starts_with("Volume "));
    // The touched entry's own value moves with whatever moves it, a variable's value too.
    let volume = reference(&app, &control(id, "volume", "volume"));
    elsewhere(&mut app, &volume, 0.75);
    assert!(reads(&app, id).unwrap().ends_with("[track 0] [0.75]"));
    let track = track_variable(&app, id);
    follows(&mut app, &track, 6.0);
    assert!(reads(&app, id).unwrap().ends_with("[track 6] [0.75]"));
    // The volume was just set by hand, which its control shows until the engine answers.
    follows(&mut app, &control(id, "pan", "pan"), 1.0);
    assert!(reads(&app, id).unwrap().starts_with("Volume "));
}

/// A Float reads as the control beside it, at every step of a drag; a whole number and a toggle's
/// value, which no control writes as a decimal, stay as sent.
#[test]
fn a_number_reads_as_its_control_shows_it() {
    let (mut app, id) = track_preset();
    for (value, shown) in [(0.8, "0.80"), (1.0 / 3.0, "0.3333"), (1.0, "1.00")] {
        drag_volume(&mut app, id, value);
        let line = line(&app, id).unwrap().0;
        assert_eq!(line.arguments[1].reads(), shown);
    }
    act(
        &mut app,
        Action::Value(control(id, "send", "send"), 2.0, true),
    );
    assert!(reads(&app, id).unwrap().ends_with("[track 0] [2] [0.00]"));
    act(
        &mut app,
        Action::Value(control(id, "mute", "on"), 1.0, true),
    );
    assert!(reads(&app, id).unwrap().ends_with("[track 0] [1]"));
}

/// The Track preset with a variable of three digits in its Target Path and in Volume's message, and a Volume
/// from -1 to 1. A clip then gives both values of changing length.
fn moving() -> (App, DeviceId, Vec<Vec<AutomationValue>>) {
    let (mut app, id) = track_preset();
    let definition = surface(&app, id).unwrap().1.instance.definition;
    let volume = EntryKey("volume".into());
    let relative = DefinitionEdit::SetEntryPath {
        key: volume.clone(),
        path: OscAddress::Relative("/volume/set".into()),
    };
    let ranged = DefinitionEdit::SetFieldRange {
        entry: volume,
        field: FieldKey("volume".into()),
        range: Some([-1.0, 1.0]),
    };
    for edit in [relative, ranged] {
        self::edit(&mut app, ProjectEdit::EditDefinition { definition, edit });
    }
    let path = SurfaceEdit::SetPath("/a/{track}/b".into());
    edit(&mut app, super::edit(id, path));
    let variable = surface(&app, id).unwrap().1.variables()[0].key.clone();
    let values = qtable_engine::model::VariableValues::range(0, 120);
    edit(
        &mut app,
        super::edit(id, SurfaceEdit::SetVariableValues { variable, values }),
    );
    let track = reference(&app, &track_variable(&app, id));
    let volume = reference(&app, &control(id, "volume", "volume"));
    let now = |field: &FieldRef, value| AutomationValue {
        field: field.clone(),
        value,
        state: AutomationState::Following,
        clip: None,
    };
    let frames = [(0.5, 0.0), (-0.4831, 111.0), (0.1111, 48.0), (-1.0, 120.0)];
    let frames = frames.map(|(v, t)| vec![now(&volume, v), now(&track, t)]);
    (app, id, frames.into())
}

/// While a clip moves its values the line stands still, at a roomy width and at every short one: no box moves
/// or changes width, nothing after one moves, and the same of the line is there.
#[test]
fn no_part_of_the_line_moves_while_a_clip_plays_its_values() {
    let (mut app, id, frames) = moving();
    let volume = Touched::Entry(EntryKey("volume".into()));
    let variable = surface(&app, id).unwrap().1.variables()[0].key.clone();
    for (touched, boxes) in [(volume, 2), (Touched::Variable(variable), 1)] {
        crate::device_chain::foot_line::touch(&mut app, id, touched);
        let mut read = Vec::new();
        for width in (0..800).step_by(3).map(|w| w as f32) {
            let mut first = None;
            for frame in &frames {
                app.snapshot.automation.clone_from(frame);
                let (line, boxed) = line(&app, id).unwrap();
                let mut places = message_line::boxed_places(&line, boxed, width);
                assert!(width < 600.0 || places.boxes.len() == boxes);
                // The address reads otherwise with another value in it, and may move its own end.
                let parts = places.texts.len();
                places.texts.truncate(1);
                places.texts.push(parts as f32);
                assert_eq!(
                    places,
                    *first.get_or_insert_with(|| places.clone()),
                    "{width}"
                );
                read.push(reads(&app, id).unwrap());
            }
        }
        read.truncate(frames.len());
        read.sort();
        read.dedup();
        assert_eq!(read.len(), frames.len(), "each frame reads otherwise");
    }
}

/// So does the open editor's display, every part of it.
#[test]
fn no_part_of_the_display_moves_while_a_clip_plays_its_values() {
    let (mut app, id, frames) = moving();
    expand(&mut app, id, true);
    act(&mut app, Action::Select(id, EntryKey("volume".into())));
    for width in (60..800).step_by(3).map(|w| w as f32) {
        let mut first = None;
        for frame in &frames {
            app.snapshot.automation.clone_from(frame);
            let shown = super::display::shown(&app, id).unwrap();
            let columns = super::display::columns(shown, width);
            let columns: Vec<_> = (columns.iter())
                .map(|column| (column.width, column.dots, column.laid().width))
                .collect();
            assert_eq!(
                columns,
                *first.get_or_insert_with(|| columns.clone()),
                "{width}"
            );
        }
    }
}

/// The line against the packets: a parameter's, as its control moves, and an event's, as it fires.
#[test]
fn the_line_reads_what_goes_out() {
    let (mut app, id) = track_preset();
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let outputs = app.project().outputs.iter().map(|output| output.id);
    let outputs: Vec<_> = outputs.chain([app.project().main.id]).collect();
    for output in outputs {
        let sends = app.project().destination(output).unwrap().output.clone();
        let mut sends = sends.unwrap();
        sends.destination.port = receiver.addr().port();
        let destination = Some(sends);
        edit(
            &mut app,
            ProjectEdit::SetDestination {
                output,
                destination,
            },
        );
    }
    let track = track_variable(&app, id);
    act(&mut app, Action::Value(track, 2.0, true));
    drag_volume(&mut app, id, 0.25);
    let volume = line(&app, id).unwrap().0;
    act(&mut app, Action::Fire(id, EntryKey("select".into())));
    let select = line(&app, id).unwrap().0;
    let mut packets = std::collections::HashMap::new();
    for line in [volume, select] {
        let address = line.addresses()[0].address.clone();
        while !packets.contains_key(&address) {
            let batch = receiver.wait_for_messages(1, Duration::from_secs(5));
            let batch = batch.unwrap_or_else(|e| panic!("no packet to {address}: {e}"));
            packets.extend(batch.into_iter().map(|(_, m)| (m.addr, m.args)));
        }
        let sent = packets[&address].iter().map(|argument| match argument {
            OscType::Int(n) => canonical_argument(&OscArgument::Int(*n)),
            OscType::Float(n) => canonical_argument(&OscArgument::Float(*n)),
            other => panic!("{other:?}"),
        });
        let sent: Vec<_> = sent.collect();
        let read = line.arguments.iter().map(|a| a.text().into_owned());
        assert_eq!(read.collect::<Vec<_>>(), sent, "{address}");
    }
}

#[test]
fn each_face_keeps_its_touch_until_its_device_or_the_set_goes() {
    let (mut app, id) = track_preset();
    drag_volume(&mut app, id, 0.5);
    let _ = crate::update::update(
        &mut app,
        Message::Edit(crate::messages::EditMessage::AddTrack),
    );
    let other = app
        .project()
        .tracks
        .iter()
        .position(|t| t.devices.is_empty());
    let other = other.expect("a track with no device");
    select_track(&mut app, other);
    let second = app.project().tracks[other].id;
    let second = shipped_preset(&mut app, second, "Track");
    assert_eq!(reads(&app, second), None, "a face of its own");
    act(&mut app, Action::Fire(second, EntryKey("select".into())));
    let first = app.project().device(id).unwrap().0.id;
    let first = app.project().tracks.iter().position(|t| t.id == first);
    select_track(&mut app, first.unwrap());
    assert!(reads(&app, id).unwrap().starts_with("Volume "));
    assert!(reads(&app, second).unwrap().starts_with("Select "));
    // An entry that goes leaves no line; the device that goes takes its touch along.
    let remove = DefinitionEdit::RemoveEntries {
        keys: vec![EntryKey("volume".into())],
    };
    run_definition(&mut app, id, remove).unwrap();
    assert_eq!(reads(&app, id), None);
    let devices = vec![second];
    edit(&mut app, ProjectEdit::RemoveDevices { devices });
    let _ = crate::update::update(&mut app, Message::Tick);
    assert_eq!(app.device_chain.touched.get(&second), None);
    let volume = Touched::Entry(EntryKey("volume".into()));
    assert_eq!(app.device_chain.touched.get(&id), Some(&volume));
    app.reset_for_project();
    assert!(app.device_chain.touched.is_empty());
}

/// The device's controls with their places.
fn places(app: &App, id: DeviceId) -> Vec<(ControlId, Rectangle)> {
    let device = app.project().device(id).unwrap().1;
    let mut widget = super::super::frame::device(app, device, View::Track);
    crate::control_focus::test_registry::rectangles_in(&mut widget, Size::new(3000.0, 200.0))
}

/// The rows of the device, in points from its top, that show the line's display at its left end and at
/// its right, inside the rounded corners; empty where none does.
fn display_rows(app: &App, id: DeviceId) -> Vec<usize> {
    let (size, pixels) = drawn(app, id);
    let ink = app.theme.display_background.into_rgba8();
    let at = |x: u32, y: u32| {
        let start = ((y * size.width + x) * 4) as usize;
        pixels[start..start + 3] == ink[..3]
    };
    let inset = 2 * detail::DEVICE_BODY_INSET as u32 + 6;
    let right = size.width - inset;
    let rows = (0..size.height / 2).filter(|y| at(inset, y * 2 + 1) && at(right, y * 2 + 1));
    rows.map(|y| y as usize).collect()
}

#[test]
fn the_shipped_track_and_clip_stand_on_five_columns() {
    let (mut app, track) = track_preset();
    let owner = app.project().tracks[0].id;
    let clip = shipped_preset(&mut app, owner, "Clip");
    expand(&mut app, clip, false);
    for id in [track, clip] {
        let device = app.project().device(id).unwrap().1;
        let width = super::super::width(device, &app.project().definitions);
        // Five of 118 px, 4 px apart, and 4 px at each side.
        assert_eq!(width, 614.0);
        let headings = super::grid::sections(surface(&app, id).unwrap().1);
        let headings: Vec<_> = headings.into_iter().map(|s| s.heading).collect();
        let expected = if id == track {
            vec!["VARIABLE", "TRACK · VIEW SET", "TRACK SET"]
        } else {
            let own = ["VARIABLES", "CLIP_SLOT", "CLIP"];
            [&own[..], &["TRACK · VIEW SET", "CLIP SET"]].concat()
        };
        assert_eq!(headings, expected);
    }
}

/// Tab goes through the fields in the order the widgets hold them.
#[test]
fn the_controls_stand_in_tab_order_variables_first_then_column_by_column() {
    let (mut app, _) = track_preset();
    let owner = app.project().tracks[0].id;
    let clip = shipped_preset(&mut app, owner, "Clip");
    expand(&mut app, clip, false);
    let at: Vec<(i32, i32)> = places(&app, clip)
        .into_iter()
        .filter(|(control, _)| matches!(control.field_key(), Some(DraftKey::Surface(..))))
        // Its column of 122 px, and its row.
        .map(|(_, at)| ((at.x / 122.0) as i32, i32::from(at.center_y() > 104.0)))
        .collect();
    assert!(at.len() >= 4 && at.is_sorted(), "{at:?}");
    assert_eq!(at[..2], [(0, 0), (0, 1)], "the variables");
}

#[test]
fn the_line_takes_the_foot_of_the_closed_face_and_opening_the_editor_moves_no_cell() {
    let (mut app, id) = track_preset();
    drag_volume(&mut app, id, 0.5);
    let bottom = (detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_HEIGHT) as usize - 4;
    assert_eq!(
        display_rows(&app, id),
        (bottom - message::HEIGHT as usize..bottom).collect::<Vec<_>>()
    );
    let on_face = |places: Vec<(ControlId, Rectangle)>| -> Vec<Rectangle> {
        let face = places.into_iter().filter(|(control, _)| {
            matches!(
                control.field_key(),
                Some(DraftKey::Surface(
                    _,
                    SurfaceField::Face(..) | SurfaceField::Variable(_)
                ))
            )
        });
        face.map(|(_, at)| at).collect()
    };
    let cells = on_face(places(&app, id));
    assert!(cells.len() >= 8, "{cells:?}");
    for cell in &cells {
        assert!(
            cell.y + cell.height <= bottom as f32 - message::HEIGHT - detail::CONTROL_GAP,
            "{cell:?}"
        );
    }
    expand(&mut app, id, true);
    assert_eq!(display_rows(&app, id), [0; 0], "the line gives way");
    let moved = on_face(places(&app, id));
    let along = moved[0].x - cells[0].x;
    let expected: Vec<_> = (cells.iter())
        .map(|cell| Rectangle {
            x: cell.x + along,
            ..*cell
        })
        .collect();
    assert_eq!(moved, expected);
}

/// The device drawn off screen, at two pixels to the point.
pub(super) fn drawn(app: &App, id: DeviceId) -> (Size<u32>, Vec<u8>) {
    drawn_under(app, id, iced::mouse::Cursor::Unavailable)
}

/// `drawn` with the pointer at `cursor`.
pub(in crate::device_chain) fn drawn_under(
    app: &App,
    id: DeviceId,
    cursor: iced::mouse::Cursor,
) -> (Size<u32>, Vec<u8>) {
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Tree;
    use iced::advanced::{Layout, layout, renderer};
    let device = app.project().device(id).unwrap().1;
    let height = detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_HEIGHT;
    let size = Size::new(
        super::super::face::width(device, &app.project().definitions),
        height,
    );
    let widget = super::super::frame::device(app, device, View::Track);
    // As the window has it while Map Mode is on.
    let mut widget = crate::control::map_layer::map_layer(
        widget,
        app.map_mode.on,
        app.theme,
        crate::map_mode::ink(app),
        crate::map_mode::marks(app),
        Vec::new(),
        None,
        |hit, _| {
            let pick = crate::map_mode::Action::Pick(hit.control()?.clone());
            app.map_mode.on.then_some(Message::Map(pick))
        },
        crate::sidebar::modulation::pressed,
    );
    let mut renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&widget);
    let limits = layout::Limits::new(Size::ZERO, size);
    let node = widget.as_widget_mut().layout(&mut tree, &renderer, &limits);
    // A window's first redraw comes before its first picture; until one, a button draws disabled.
    let mut messages: Vec<Message> = Vec::new();
    widget.as_widget_mut().update(
        &mut tree,
        &iced::Event::Window(iced::window::Event::RedrawRequested(
            iced::time::Instant::now(),
        )),
        Layout::new(&node),
        cursor,
        &renderer,
        &mut iced::advanced::clipboard::Null,
        &mut iced::advanced::Shell::new(&mut messages),
        &Rectangle::with_size(size),
    );
    widget.as_widget().draw(
        &tree,
        &mut renderer,
        &iced::Theme::Dark,
        &renderer::Style::default(),
        Layout::new(&node),
        cursor,
        &Rectangle::with_size(size),
    );
    let pixels = Size::new((size.width * 2.0) as u32, (size.height * 2.0) as u32);
    let drawn = renderer.screenshot(pixels, 2.0, app.theme.chain_background);
    (pixels, drawn)
}

/// Writes the device as `<folder>/<name>.ppm`.
pub(super) fn picture(app: &App, id: DeviceId, folder: &std::path::Path, name: &str) {
    write(drawn(app, id), folder, name);
}

/// Writes what was drawn as `<folder>/<name>.ppm`.
pub(in crate::device_chain) fn write(
    (pixels, drawn): (Size<u32>, Vec<u8>),
    folder: &std::path::Path,
    name: &str,
) {
    let mut file = format!("P6 {} {} 255\n", pixels.width, pixels.height).into_bytes();
    file.extend(
        drawn
            .chunks(4)
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]),
    );
    std::fs::write(folder.join(format!("{name}.ppm")), file).unwrap();
}

/// Pictures of the line and of the open display on four frames of a clip that moves their values, in Dark and in
/// Light: `QTABLE_FACE_PICTURES=<folder> cargo test -p qtable-gui --features dev-hooks moving_pictures --
/// --ignored`.
#[test]
#[ignore = "writes pictures into QTABLE_FACE_PICTURES"]
fn moving_pictures() {
    let folder = std::env::var("QTABLE_FACE_PICTURES").expect("a folder");
    let folder = std::path::Path::new(&folder);
    let (mut app, id, frames) = moving();
    let volume = EntryKey("volume".into());
    crate::device_chain::foot_line::touch(&mut app, id, Touched::Entry(volume.clone()));
    for (open, face) in [(false, "closed"), (true, "open")] {
        expand(&mut app, id, open);
        act(&mut app, Action::Select(id, volume.clone()));
        for (theme, name) in [
            (crate::control::LIVE_DARK, "dark"),
            (
                crate::theme_setting::ThemeChoice::of_name("Light")
                    .unwrap()
                    .colours(),
                "light",
            ),
        ] {
            app.theme = theme;
            for (at, frame) in frames.iter().enumerate() {
                app.snapshot.automation.clone_from(frame);
                picture(&app, id, folder, &format!("sends-{face}-{name}-{at}"));
            }
        }
    }
}

/// Pictures of the closed face with no window: `QTABLE_FACE_PICTURES=<folder> cargo test -p
/// qtable-gui --features dev-hooks face_pictures -- --ignored`.
#[test]
#[ignore = "writes pictures into QTABLE_FACE_PICTURES"]
fn face_pictures() {
    let folder = std::env::var("QTABLE_FACE_PICTURES").expect("a folder");
    let folder = std::path::Path::new(&folder);
    let (mut app, id) = track_preset();
    picture(&app, id, folder, "track-untouched");
    drag_volume(&mut app, id, 0.85);
    picture(&app, id, folder, "track-volume");
    // Volume was touched last; the pointer rests on Mute.
    let mute = Touched::Entry(EntryKey("mute".into()));
    hover(&mut app, id, mute.clone(), true);
    picture(&app, id, folder, "track-hover");
    hover(&mut app, id, mute, false);
    act(&mut app, Action::Fire(id, EntryKey("stop-clips".into())));
    picture(&app, id, folder, "track-stop-clips");
    let track = track_variable(&app, id);
    act(&mut app, Action::Value(track, 3.0, true));
    picture(&app, id, folder, "track-variable");
    expand(&mut app, id, true);
    picture(&app, id, folder, "track-open");
    // Keys: Mute on, then the same with the device off, and the entry selected in the open editor.
    act(
        &mut app,
        Action::Value(control(id, "mute", "on"), 1.0, true),
    );
    picture(&app, id, folder, "track-mute-open");
    for entry in ["volume", "mute"] {
        let _ = super::rename(&mut app, id, EntryKey(entry.into()));
        picture(&app, id, folder, &format!("track-rename-{entry}"));
    }
    app.device_chain.renaming = None;
    expand(&mut app, id, false);
    picture(&app, id, folder, "track-mute-on");
    crate::detail_switch::capture(&mut app, "device-off");
    picture(&app, id, folder, "track-off");
    let owner = app.project().tracks[0].id;
    let clip = shipped_preset(&mut app, owner, "Clip");
    expand(&mut app, clip, false);
    let (_, surface) = surface(&app, clip).unwrap();
    let first = surface.events()[0].key.clone();
    act(&mut app, Action::Fire(clip, first));
    picture(&app, clip, folder, "clip-event");
    app.event_feedback = Default::default();
    app.map_mode.on = true;
    picture(&app, clip, folder, "clip-map-mode");
    app.map_mode.on = false;
    // Events with several arguments of their own: one that fits, one that scrolls over its pad.
    for (entry, more) in [("mute", 1), ("stop-track", 6)] {
        for _ in 0..more {
            let add = DefinitionEdit::AddField {
                entry: EntryKey(entry.into()),
                value_type: FieldType::Int,
            };
            let _ = run_definition(&mut app, clip, add);
        }
    }
    picture(&app, clip, folder, "clip-arguments");
    // Marks that must shorten, beside names of several lengths.
    let variables = super::surface(&app, clip).unwrap().1.variables().iter();
    let keys: Vec<_> = variables.map(|v| v.key.clone()).collect();
    for (variable, name) in keys.into_iter().zip(["instrument", "articulation"]) {
        act(&mut app, Action::SelectVariable(clip, variable));
        let field = DraftKey::Surface(clip, SurfaceField::VariableName);
        act(&mut app, Action::Draft(field, name.into()));
        act(&mut app, Action::Submit(field));
    }
    for (key, name) in [("launch", "A"), ("stop", "Go")] {
        let key = EntryKey(key.into());
        let name = name.into();
        let _ = run_definition(&mut app, clip, DefinitionEdit::SetName { key, name });
    }
    picture(&app, clip, folder, "clip-long-names");
    expand(&mut app, clip, true);
    clear_entry(&mut app, clip);
    picture(&app, clip, folder, "clip-long-names-open");
    // One entry under a Target Path, on the narrowest face there is.
    let one = crate::test_level::device_id(owner);
    let mut definitions = qtable_engine::model::Definitions::default();
    let mut project = crate::files::new_project();
    let track = project.tracks[0].clone();
    let level = crate::test_level::with_level(track, &mut definitions);
    project.definitions = definitions;
    project.tracks[0] = level;
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    select_track(&mut app, 0);
    edit(
        &mut app,
        super::edit(one, SurfaceEdit::SetPath("/choir/3".into())),
    );
    act(
        &mut app,
        Action::Value(crate::test_level::face(owner), 0.8, false),
    );
    picture(&app, one, folder, "one-entry");
    // A name and an address longer than that face is wide.
    let key = surface_keys(&app, one)[0].clone();
    let name = "Level of the whole choir".into();
    let _ = run_definition(&mut app, one, DefinitionEdit::SetName { key, name });
    picture(&app, one, folder, "one-entry-long-name");
}

/// Where the key of the parameter `entry` lies, in points.
fn key_place(app: &App, id: DeviceId, entry: &str) -> Rectangle {
    let (_, surface) = surface(app, id).unwrap();
    let mut entries = surface.parameters().iter();
    let index = entries.position(|p| p.key.0 == entry).unwrap();
    let position = FieldDef::only_control(&surface.parameters()[index].fields).unwrap();
    let draft = DraftKey::Surface(id, SurfaceField::Face(true, index, position));
    let key = ControlId::field(View::Track, draft);
    let device = app.project().device(id).unwrap().1;
    let mut widget = super::super::frame::device(app, device, View::Track);
    let controls =
        crate::control_focus::test_registry::rectangles_in(&mut widget, Size::new(2600.0, 900.0));
    controls.into_iter().find(|(id, _)| *id == key).unwrap().1
}

#[test]
fn a_key_lights_in_the_accent_and_its_automation_light_stands_clear_of_the_name() {
    let (mut app, id) = track_preset();
    let place = key_place(&app, id, "mute");
    let colours = |app: &App, x: f32, y: f32, side: f32| {
        let (size, pixels) = drawn(app, id);
        let of = |v: f32| (v * 2.0) as usize;
        let rows = of(place.y + y)..of(place.y + y + side);
        let columns = of(place.x + x)..of(place.x + x + side);
        let at = |x: usize, y: usize| pixels[(y * size.width as usize + x) * 4..][..3].to_vec();
        rows.flat_map(|y| columns.clone().map(move |x| (x, y)))
            .map(|(x, y)| at(x, y))
            .collect::<Vec<_>>()
    };
    let fill = |app: &App| colours(app, 60.0, 25.0, 1.0)[0].clone();
    let of = |colour: iced::Color| colour.into_rgba8()[..3].to_vec();
    assert_eq!(fill(&app), of(app.theme.control_background));
    let mute = control(id, "mute", "on");
    act(&mut app, Action::Value(mute.clone(), 1.0, true));
    assert_eq!(fill(&app), of(app.theme.chosen_default));
    crate::detail_switch::capture(&mut app, "device-off");
    assert_eq!(fill(&app), of(app.theme.control_on_inactive));
    act(&mut app, Action::Value(mute.clone(), 0.0, true));
    let corners = |app: &App| {
        [1.0, place.width - 6.0].map(|x| {
            let corner = colours(app, x, 1.0, 5.0);
            corner.iter().any(|c| c[0] > c[2].saturating_add(80))
        })
    };
    assert_eq!(corners(&app), [false, false]);
    follows(&mut app, &mute, 0.0);
    assert_eq!(corners(&app), [false, true], "at the right, past the name");
}

/// Over a control that an LFO moves the line reads what was sent, while the control keeps the hand's number.
#[test]
fn the_line_reads_a_moved_control_as_it_last_left_ten_times_a_second() {
    let clock = crate::gesture_clock::test::Clock::new();
    let mut face = crate::modulation_marks::tests::every_kind();
    let speed = face.control("Speed");
    let DeviceRef::Chain(id) = speed.parameter.device;
    let sent = |face: &crate::modulation_marks::tests::Face| {
        let (line, _) = line(&face.window.app, id).unwrap();
        match &line.arguments[0].value {
            message_line::Value::Sent(argument) => format!("{argument:?}"),
            _ => panic!("it reads what it sends"),
        }
    };
    let entry = EntryKey(speed.parameter.key.0.clone());
    crate::device_chain::foot_line::touch(&mut face.window.app, id, Touched::Entry(entry));
    let hand = format!("Float({:?})", face.stored("Speed") as f32);
    face.play(true);
    let moved = sent(&face);
    assert_ne!(moved, hand);
    let shown = crate::parameter_gesture::shown_value(&face.window.app, &speed);
    assert_eq!(shown, Some(face.stored("Speed")));

    let place = |face: &crate::modulation_marks::tests::Face| {
        let fields = &face.window.app.snapshot.modulated.fields;
        fields.iter().position(|field| *field == speed).unwrap()
    };
    let at = place(&face);
    face.window.app.snapshot.modulated.values[at] = 0.125;
    clock.advance(Duration::from_millis(33));
    assert_eq!(sent(&face), moved, "too soon to read");
    clock.advance(Duration::from_millis(67));
    let later = sent(&face);
    assert!(later.contains("0.125"), "{later}");
    // Let go of, it reads the hand's at once.
    face.switch_off();
    assert_eq!(sent(&face), hand);
}
