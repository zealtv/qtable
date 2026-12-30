//! An argument that takes a variable, in the Surface editor and everywhere a control of its own
//! would show: on the shipped AbletonOSC Track preset, whose eight entries each start with a Track
//! number (decided 2026-12-23).
use super::super::capture::{choose_variable, track_preset, unlink_arguments};
use super::*;
use crate::control_focus::View;
use crate::drafts::ControlId;
use crate::messages::Message;
use crate::style::detail;
use qtable_engine::edit::{FieldVariable, NewSurface, PlacedDefinition};
use qtable_engine::engine::Engine;
use qtable_engine::model::{DeviceRef, FieldKey, ParameterKey};

/// The preset on a new set's first track, selected and expanded, each Track argument with its own
/// box, and its device.
fn preset() -> (App, DeviceId) {
    let mut app = App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    );
    let track = app.project().tracks[0].id;
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    let device = track_preset(&mut app, track);
    unlink_arguments(&mut app, device);
    if !app.project().device(device).unwrap().1.expanded {
        crate::device_chain::press_fold(&mut app, device);
    }
    (app, device)
}

/// The preset with every Track argument taking the one variable, chosen entry by entry.
fn linked() -> (App, DeviceId) {
    let (mut app, device) = preset();
    for key in surface_keys(&app, device) {
        choose_variable(&mut app, device, &key, "track");
    }
    (app, device)
}

fn act(app: &mut App, action: Action) {
    let _ = crate::update::update(
        app,
        Message::Device(crate::device_chain::Action::Surface(action)),
    );
}

/// A second Surface on the track that uses the first's definition.
fn share(app: &mut App, device: DeviceId) -> DeviceId {
    let track = app.project().device(device).unwrap().0.id;
    let definition = shared::definition_of(app, device).unwrap();
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::PlaceSurfaces {
            definitions: vec![],
            surfaces: vec![NewSurface {
                track,
                definition: PlacedDefinition::Existing(definition),
                path: Default::default(),
                at: None,
            }],
        }),
    );
    let devices = &app.project().track(track).unwrap().devices;
    devices.last().unwrap().id
}

fn key(name: &str) -> EntryKey {
    EntryKey(name.into())
}

fn words(app: &App, id: DeviceId) -> Vec<String> {
    let device = app.project().device(id).unwrap().1;
    crate::inspector::hit_path::tests::texts(
        super::super::frame::device(app, device, View::Track),
        3000.0,
    )
}

fn rectangles(app: &App, id: DeviceId) -> Vec<(ControlId, iced::Rectangle)> {
    let device = app.project().device(id).unwrap().1;
    let mut widget = super::super::frame::device(app, device, View::Track);
    crate::control_focus::test_registry::rectangles_in(&mut widget, iced::Size::new(3000.0, 900.0))
}

fn columns(app: &App, id: DeviceId) -> usize {
    collapsed::column_count(surface(app, id).unwrap().1)
}

fn variable_names(app: &App, id: DeviceId) -> Vec<String> {
    let (_, surface) = surface(app, id).unwrap();
    surface.variables().iter().map(|v| v.name.clone()).collect()
}

#[test]
fn one_box_stands_for_every_track_argument_and_the_face_grows_no_wider() {
    let (app, id) = preset();
    assert_eq!(columns(&app, id), 5);
    let before = words(&app, id);
    assert!(
        !before.iter().any(|w| w.starts_with("VARIABLE")),
        "{before:?}"
    );

    let (app, id) = linked();
    assert_eq!(
        variable_names(&app, id),
        ["track"],
        "each found the first's"
    );
    // The variable's own column takes the room the shorter cells give back.
    assert_eq!(columns(&app, id), 5);
    let drawn = rectangles(&app, id);
    let on_face = |field| {
        let id = ControlId::field(View::Track, DraftKey::Surface(id, field));
        drawn.iter().any(|(control, _)| *control == id)
    };
    assert!(on_face(SurfaceField::Variable(0)));
    let (_, surface) = surface(&app, id).unwrap();
    for index in 0..surface.events().len() {
        assert!(
            !on_face(SurfaceField::Face(false, index, 0)),
            "event {index}"
        );
        let bang = DraftKey::Surface(id, SurfaceField::Face(false, index, 0));
        let bang = ControlId::field_action(View::Track, bang, "fire");
        assert!(drawn.iter().any(|(control, _)| *control == bang));
    }
    for index in 0..surface.parameters().len() {
        assert!(!on_face(SurfaceField::Face(true, index, 0)));
        // The argument after it keeps the place it has in the message.
        assert!(on_face(SurfaceField::Face(true, index, 1)), "{index}");
    }
    let after = words(&app, id);
    let heading = after.iter().position(|w| w == "VARIABLE").unwrap();
    assert!(heading < after.iter().position(|w| w == "TRACK · VIEW SET").unwrap());
    // A lone toggle says its state, as any one-argument parameter's does: its title names it.
    assert_eq!(after.iter().filter(|w| *w == "Off").count(), 3, "{after:?}");
}

#[test]
fn the_editor_shows_the_variable_where_default_stood_and_nothing_below() {
    for sharing in [false, true] {
        for entry in ["volume", "stop-clips"] {
            let (mut app, id) = linked();
            if sharing {
                share(&mut app, id);
            }
            act(&mut app, Action::Select(id, key(entry)));
            act(
                &mut app,
                Action::SelectPart(id, display::Part::Argument(FieldKey("track".into()))),
            );
            let drawn = rectangles(&app, id);
            let place = |control: ControlId| drawn.iter().find(|(c, _)| *c == control);
            let field = |property| DraftKey::Surface(id, SurfaceField::Definition(0, property));
            let menu = |name| {
                let id = ControlId::field_action(View::Track, field(DefinitionField::Name), name);
                place(id).unwrap_or_else(|| panic!("no {name}")).1
            };
            let name = place(ControlId::field(View::Track, field(DefinitionField::Name)));
            let (name, variable, control) = (name.unwrap().1, menu("variable"), menu("control"));
            assert_eq!(name.y, control.y, "one row");
            assert_eq!(variable.x, name.x, "the row below starts with it");
            assert!(variable.y >= control.y + control.height);
            for gone in [
                DefinitionField::Default,
                DefinitionField::Min,
                DefinitionField::Max,
                DefinitionField::Threshold,
            ] {
                let id = ControlId::field(View::Track, field(gone));
                assert!(place(id).is_none(), "{gone:?} on {entry}");
            }
            let limit = detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_HEIGHT
                - f32::from(detail::PANEL_INSET);
            for (control, r) in drawn
                .iter()
                .filter(|(_, r)| r.x < super::view::EDITOR_WIDTH)
            {
                assert!(
                    r.y + r.height <= limit,
                    "{control:?} ends at {}",
                    r.y + r.height
                );
            }
        }
    }
}

#[test]
fn another_control_brings_the_argument_back_with_all_it_kept() {
    let (mut app, id) = linked();
    let before = preset();
    let field = |(app, id): (&App, DeviceId)| {
        let (_, surface) = surface(app, id).unwrap();
        surface.parameters()[0].fields[0].clone()
    };
    act(
        &mut app,
        Action::Definition(
            id,
            DefinitionEdit::SetFieldControl {
                entry: key("volume"),
                field: FieldKey("track".into()),
                control: FieldControl::NumberBox,
            },
        ),
    );
    assert_eq!(field((&app, id)), field((&before.0, before.1)));
    assert_eq!(variable_names(&app, id), ["track"], "the variable stays");
}

#[test]
fn a_parameters_last_control_is_neither_removed_nor_given_a_variable() {
    let (mut app, id) = linked();
    act(&mut app, Action::Select(id, key("volume")));
    act(
        &mut app,
        Action::SelectPart(id, display::Part::Argument(FieldKey("volume".into()))),
    );
    let link = DefinitionEdit::SetFieldVariable {
        entry: key("volume"),
        field: FieldKey("volume".into()),
        variable: FieldVariable::New,
    };
    act(&mut app, Action::Definition(id, link));
    assert_eq!(app.status.severity(), crate::status::Severity::Error);
    let said = app.status.message().unwrap();
    assert!(said.ends_with("make it an event instead"), "{said}");
    // × is dim on that tab, and live on the one that takes the variable.
    let enabled = |app: &mut App, field: &str| {
        act(
            app,
            Action::SelectPart(id, display::Part::Argument(FieldKey(field.into()))),
        );
        let (_, surface) = surface(app, id).unwrap();
        let fields = &surface.parameters()[0].fields;
        let at = fields.iter().position(|f| f.key.0 == field).unwrap();
        super::definitions::removable(&fields[at], fields, true)
    };
    assert!(!enabled(&mut app, "volume"));
    assert!(enabled(&mut app, "track"));
}

#[test]
fn a_rename_says_how_many_surfaces_it_reached_and_a_delete_in_use_is_refused() {
    let (mut app, id) = linked();
    let copy = share(&mut app, id);
    let variable = surface(&app, id).unwrap().1.variables()[0].key.clone();
    act(&mut app, Action::SelectVariable(id, variable));
    let name = DraftKey::Surface(id, SurfaceField::VariableName);
    act(&mut app, Action::Draft(name, "strip".into()));
    act(&mut app, Action::Submit(name));
    assert_eq!(app.status.message(), Some("Renamed on 2 Surfaces"));
    assert_eq!(variable_names(&app, copy), ["strip"]);
    assert_eq!(columns(&app, copy), 5);
    act(&mut app, Action::Remove(id));
    let said = app.status.message().unwrap();
    assert!(
        said.ends_with(
            "strip is used by Stop Clips, Select and 6 more; choose another Control for them first"
        ),
        "{said}"
    );
    assert_eq!(variable_names(&app, id), ["strip"]);
}

/// Nothing offers the argument as a value of its own: not the envelope chooser, Copy Reference or
/// a control's name.
#[test]
fn a_linked_argument_is_offered_nowhere_as_a_control() {
    let (mut app, id) = linked();
    let track = app.project().tracks[0].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::CreateClip {
            track,
            slot: 0,
            length: qtable_engine::model::BeatTime(3840),
        }),
    );
    let project = app.project();
    let listed: Vec<String> =
        crate::inspector::lane_view::chooser::entries::entries(project, track, 0)
            .into_iter()
            .filter(|device| device.device == DeviceRef::Chain(id))
            .flat_map(|device| device.items)
            .map(|item| item.label)
            .collect();
    for name in ["Volume", "Pan", "Mute", "Send Send", "Send Amount"] {
        assert!(listed.iter().any(|l| l == name), "{name} in {listed:?}");
    }
    assert!(!listed.iter().any(|l| l.ends_with("Track")), "{listed:?}");

    let read = crate::surface_reference::of_parameter(project, track, id, "volume");
    assert_eq!(
        crate::surface_reference::info_line(&read).as_deref(),
        Some("In a message: {surface.volume.volume}")
    );
    let volume = qtable_engine::model::ParameterRef {
        track,
        device: DeviceRef::Chain(id),
        key: ParameterKey("volume".into()),
    };
    assert_eq!(
        crate::source_name::Namer::for_strip(project, track).name(volume.source()),
        "Slider Volume"
    );
    let entry = crate::info::EntryRef::Parameter(volume);
    assert_eq!(
        crate::info::variable_spans(project, &crate::info::Subject::SurfaceEntry(entry)),
        ["track: 0 to 999, 1000 values"]
    );
}

#[test]
fn choosing_variable_works_where_a_sharing_surface_has_another_of_that_name() {
    use qtable_engine::edit::SurfaceEdit;
    use qtable_engine::model::VariableValues;
    let (mut app, id) = preset();
    let copy = share(&mut app, id);
    for (device, values) in [(id, "0..9"), (copy, "strings, brass")] {
        let edit = SurfaceEdit::AddVariable {
            name: "track".into(),
            values: VariableValues::parse(values).unwrap(),
        };
        let edit = ProjectEdit::EditSurface { device, edit };
        crate::edit_actions::run_edit(&mut app, Command::Edit(edit));
    }
    choose_variable(&mut app, id, &key("volume"), "track");
    let takes = |app: &App| {
        let (_, surface) = surface(app, id).unwrap();
        surface.parameters()[0].fields[0].variable.clone()
    };
    assert_eq!(
        takes(&app).as_deref(),
        Some("track-2"),
        "{:?}",
        app.status.message()
    );
    // Picked by its name in the Variable menu, the other is refused, and says where it differs.
    let named = DefinitionEdit::SetFieldVariable {
        entry: key("volume"),
        field: FieldKey("track".into()),
        variable: FieldVariable::Named("track".into()),
    };
    act(&mut app, Action::Definition(id, named));
    let said = app.status.message().unwrap();
    assert!(said.contains("holds strings, brass"), "{said}");
    assert_eq!(takes(&app).as_deref(), Some("track-2"));
}
