//! The face's VARIABLES section: one cell per variable, before EVENTS, shown while the Surface
//! declares one, with a live control (a number box for a lone range, else a dropdown of the
//! values in order) holding the variable's value; the variable reaches lanes and Map Mode
//! through the parameter seam.
use super::collapsed::FaceField;
use super::*;
use crate::control_focus::View;
use crate::drafts::ControlId;
use crate::messages::Message;
use qtable_engine::engine::Engine;
use qtable_engine::model::{
    ArgumentRef, BeatTime, ControlRef, DeviceRef, FieldKey, FieldRef, NewDevice, ParameterKey,
    ParameterRef, PathValue, TARGET_PATH, VariableKey, VariableValues,
};

/// A new set's first track with an empty Surface on it, selected, and one event on the Surface.
fn app() -> (App, DeviceId) {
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
    run_edit(
        &mut app,
        ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        },
    );
    super::super::reconcile(&mut app);
    let id = app.project().track(track).unwrap().devices[0].id;
    act(&mut app, Action::Add(id, false));
    (app, id)
}

fn run_edit(app: &mut App, edit: ProjectEdit) {
    crate::edit_actions::run_edit(app, Command::Edit(edit));
}

fn act(app: &mut App, action: Action) {
    let _ = crate::update::update(
        app,
        Message::Device(crate::device_chain::Action::Surface(action)),
    );
}

fn add_variable(app: &mut App, id: DeviceId, name: &str, values: &str) {
    run_edit(
        app,
        ProjectEdit::EditSurface {
            device: id,
            edit: SurfaceEdit::AddVariable {
                name: name.into(),
                values: VariableValues::parse(values).unwrap(),
            },
        },
    );
}

fn variable_field(id: DeviceId, key: &str) -> FaceField {
    FaceField {
        device: id,
        entry: EntryKey(TARGET_PATH.into()),
        field: FieldKey(key.into()),
        parameter: true,
    }
}

fn stored(app: &App, id: DeviceId, index: usize) -> Option<PathValue> {
    surface(app, id).unwrap().1.variables()[index].value.clone()
}

/// The face's registered controls, as the fixed-height frame lays them out.
fn rectangles(app: &App, id: DeviceId) -> Vec<(ControlId, iced::Rectangle)> {
    let mut widget =
        super::super::frame::device(app, app.project().device(id).unwrap().1, View::Track);
    crate::control_focus::test_registry::rectangles(&mut widget)
}

fn variable_control(id: DeviceId, index: usize) -> ControlId {
    ControlId::field(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Variable(index)),
    )
}

#[test]
fn the_path_section_leads_the_face_with_one_cell_per_variable() {
    let (mut app, id) = app();
    let fire = ControlId::field_action(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Face(false, 0, 0)),
        "fire",
    );
    let found = |app: &App, control: ControlId| {
        rectangles(app, id)
            .into_iter()
            .find(|(c, _)| *c == control)
            .map(|(_, r)| r)
    };
    assert!(
        found(&app, variable_control(id, 0)).is_none(),
        "no PATH without a variable"
    );
    let width = super::super::width(
        app.project().device(id).unwrap().1,
        &app.project().definitions,
    );
    add_variable(&mut app, id, "box", "0..3");
    add_variable(&mut app, id, "group", "strings, brass");
    let first = found(&app, variable_control(id, 0)).expect("the range's control");
    let second = found(&app, variable_control(id, 1)).expect("the names' control");
    let bang = found(&app, fire).unwrap();
    assert!(
        first.x < bang.x && second.x < bang.x,
        "PATH comes before EVENTS"
    );
    // The range's number stands between its step keys, 25 px and a 3 px gap in.
    assert_eq!(first.x, second.x + 28.0, "one column of cells");
    assert!(first.y < second.y);
    assert!(
        super::super::width(
            app.project().device(id).unwrap().1,
            &app.project().definitions,
        ) > width,
        "the section widens the face"
    );
    // A huge range is one number box like any other: nothing enumerates it.
    run_edit(
        &mut app,
        ProjectEdit::EditSurface {
            device: id,
            edit: SurfaceEdit::SetVariableValues {
                variable: VariableKey("box".into()),
                values: VariableValues::range(0, u32::MAX),
            },
        },
    );
    assert_eq!(found(&app, variable_control(id, 0)).unwrap(), first);
}

#[test]
fn the_number_box_and_the_dropdown_set_the_variable_s_value() {
    let (mut app, id) = app();
    add_variable(&mut app, id, "box", "0..48");
    add_variable(&mut app, id, "group", "strings, brass, all");
    act(
        &mut app,
        Action::Exact(variable_field(id, "box"), "17".into()),
    );
    act(&mut app, Action::CommitExact(variable_field(id, "box")));
    assert_eq!(stored(&app, id, 0), Some(PathValue::Int(17)));
    // Past the last value: the last one.
    act(
        &mut app,
        Action::Exact(variable_field(id, "box"), "49".into()),
    );
    act(&mut app, Action::CommitExact(variable_field(id, "box")));
    assert!(!app.device_chain.face.error);
    assert_eq!(stored(&app, id, 0), Some(PathValue::Int(48)));
    // The dropdown picks a name by its index.
    act(
        &mut app,
        Action::Value(variable_field(id, "group"), 2.0, true),
    );
    assert_eq!(stored(&app, id, 1), Some(PathValue::String("all".into())));
    // A double click returns the number box to the first value, stored as none, as one undo
    // step.
    crate::gesture_steps::boundary(&mut app);
    act(&mut app, Action::Reset(variable_field(id, "box")));
    assert_eq!(stored(&app, id, 0), None);
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(stored(&app, id, 0), Some(PathValue::Int(48)));
}

#[test]
fn the_variable_reaches_the_envelopes_chooser_and_map_mode_through_the_seam() {
    let (mut app, id) = app();
    add_variable(&mut app, id, "box", "0..3");
    let track = app.project().device(id).unwrap().0.id;
    run_edit(
        &mut app,
        ProjectEdit::CreateClip {
            track,
            slot: 0,
            length: BeatTime(3840),
        },
    );
    let argument = ArgumentRef {
        device: DeviceRef::Chain(id),
        parameter: ParameterKey(TARGET_PATH.into()),
        field: FieldKey("box".into()),
    };
    let entries = crate::inspector::lane_view::chooser::entries::entries(app.project(), track, 0);
    let item = entries
        .iter()
        .flat_map(|device| &device.items)
        .find(|item| item.target == argument)
        .expect("the chooser lists the variable");
    assert_eq!(item.label, "box");
    // The face's control drives the argument, so Map Mode can map it.
    let reference = FieldRef {
        parameter: ParameterRef {
            track,
            device: DeviceRef::Chain(id),
            key: ParameterKey(TARGET_PATH.into()),
        },
        field: FieldKey("box".into()),
    };
    let mut widget =
        super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
    let declared =
        crate::control_focus::test_registry::declared(&mut widget, iced::Size::new(2000.0, 400.0));
    assert!(
        declared.contains(&ControlRef::Argument(reference)),
        "{declared:?}"
    );
}

#[test]
fn a_range_above_2_to_the_31_resets_to_its_first_value() {
    let (mut app, id) = app();
    add_variable(&mut app, id, "box", "3000000000..3000000004");
    act(
        &mut app,
        Action::Exact(variable_field(id, "box"), "3000000002".into()),
    );
    act(&mut app, Action::CommitExact(variable_field(id, "box")));
    assert_eq!(stored(&app, id, 0), Some(PathValue::Int(3_000_000_002)));
    act(&mut app, Action::Reset(variable_field(id, "box")));
    assert_eq!(
        stored(&app, id, 0),
        None,
        "back at 3000000000, stored as none"
    );
}

#[test]
fn moving_a_path_control_selects_its_variable_in_place_of_the_entry() {
    let (mut app, id) = app();
    add_variable(&mut app, id, "box", "0..3");
    assert!(app.project().device(id).unwrap().1.expanded);
    assert!(selected(&app, id).is_some(), "the added event is selected");
    act(
        &mut app,
        Action::Value(variable_field(id, "box"), 2.0, true),
    );
    assert_eq!(stored(&app, id, 0), Some(PathValue::Int(2)));
    assert_eq!(selected(&app, id), None);
    assert_eq!(selected_variable(&app, id), Some(VariableKey("box".into())));
    // Collapsed, the control selects nothing, as an argument's doesn't.
    clear_entry(&mut app, id);
    crate::device_chain::press_fold(&mut app, id);
    act(
        &mut app,
        Action::Value(variable_field(id, "box"), 1.0, true),
    );
    assert_eq!(selected_variable(&app, id), None);
}

fn variables(app: &App, id: DeviceId) -> Vec<(String, VariableValues)> {
    surface(app, id)
        .unwrap()
        .1
        .variables()
        .iter()
        .map(|v| (v.name.clone(), v.values.clone()))
        .collect()
}

fn target_path(app: &App, id: DeviceId) -> String {
    surface(app, id).unwrap().1.path().as_str().to_owned()
}

/// The text fragments the expanded device lays out.
fn words(app: &App, id: DeviceId) -> Vec<String> {
    crate::inspector::hit_path::tests::texts(
        super::super::frame::device(app, app.project().device(id).unwrap().1, View::Track),
        2000.0,
    )
}

#[test]
fn plus_var_declares_var_0_to_3_places_it_and_selects_it_in_one_undo_step() {
    let (mut app, id) = app();
    assert!(words(&app, id).iter().any(|w| w == "+ Var"));
    let before = target_path(&app, id);
    crate::gesture_steps::boundary(&mut app);
    act(&mut app, Action::AddVariable(id));
    assert_eq!(
        variables(&app, id),
        [("var".to_owned(), VariableValues::range(0, 3))]
    );
    assert_eq!(target_path(&app, id), format!("{before}/{{var}}"));
    assert_eq!(selected_variable(&app, id), Some(VariableKey("var".into())));
    assert_eq!(selected(&app, id), None, "the event is no longer selected");
    assert_eq!(app.engine.undo_label(), Some("Add Variable"));
    // A second takes the next free name.
    crate::gesture_steps::boundary(&mut app);
    act(&mut app, Action::AddVariable(id));
    assert_eq!(variables(&app, id)[1].0, "var2");
    assert_eq!(target_path(&app, id), format!("{before}/{{var}}/{{var2}}"));
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert!(variables(&app, id).is_empty());
    assert_eq!(
        target_path(&app, id),
        before,
        "one step each, braces included"
    );
}

/// + Var says where it wrote, and the new braces flash in the field, then rest.
#[test]
fn plus_var_flashes_its_braces_in_the_path_and_says_where_they_are() {
    use crate::device_chain::typing_tests::Window;
    use std::time::Duration;
    let (mut app, id) = app();
    if !app.project().device(id).unwrap().1.expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    run_edit(
        &mut app,
        ProjectEdit::EditSurface {
            device: id,
            edit: SurfaceEdit::SetPath("/a/long/way/to/the/kites".into()),
        },
    );
    let flash = iced::Color::from_rgb8(255, 0, 255);
    app.theme.pad_hit = flash;
    let mut window = Window::new(app);
    let path = DraftKey::Surface(id, SurfaceField::Path);
    let field = window.bounds(ControlId::field(View::Track, path));
    // The columns of the field that have the flash's ground, along the row over its words.
    let lit = |window: &mut Window| -> Vec<usize> {
        let width = window.size().width as usize;
        let pixels = window.picture(1.0);
        let row = (field.y as usize + 2) * width;
        let own = field.x as usize..(field.x + field.width) as usize;
        let is = |x: &usize| pixels[(row + x) * 4..][..4] == flash.into_rgba8();
        own.filter(is).collect()
    };
    assert_eq!(lit(&mut window), [0; 0], "at rest");
    act(&mut window.app, Action::AddVariable(id));
    assert_eq!(
        window.app.status.message(),
        Some("Added {var} to the end of the Target Path")
    );
    assert_eq!(
        crate::performance::tick_interval(&window.app),
        Duration::from_millis(33),
        "drawn again in time to end it"
    );
    let shown = lit(&mut window);
    assert!(
        (15..45).contains(&shown.len()),
        "the braces alone: {shown:?}"
    );
    assert!(shown[0] as f32 > field.center_x(), "at the path's end");
    let placed = window.app.device_chain.placed.as_mut().unwrap();
    assert_eq!(placed.what, Wrote::Braces("{var}".into()));
    placed.at -= Duration::from_secs(1);
    assert_eq!(lit(&mut window), [0; 0], "and over");
    assert_eq!(
        crate::performance::tick_interval(&window.app),
        Duration::from_millis(250)
    );
}

/// Chooses a control of several numbers for the selected parameter's first, as the Control menu does.
fn choose_joint(app: &mut App, id: DeviceId, kind: qtable_engine::model::JointKind) {
    let entry = selected(app, id).unwrap();
    let field = {
        let (_, view) = surface(app, id).unwrap();
        entry_fields(&super::entry(view, &entry).unwrap())[0]
            .key
            .clone()
    };
    let edit = DefinitionEdit::MakeFieldJoint { entry, field, kind };
    act(app, Action::Definition(id, edit));
}

#[test]
fn a_control_that_adds_values_says_so_flashes_them_and_one_undo_takes_them() {
    use qtable_engine::model::{ColourControl, ColourSize, JointKind};
    let (mut app, id) = app();
    if !app.project().device(id).unwrap().1.expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    act(&mut app, Action::Add(id, true));
    let before = app.project().clone();
    let swatch = JointKind::Colour(ColourControl::new(ColourSize::Swatch));
    let path = {
        let key = selected(&app, id).unwrap();
        let (_, view) = surface(&app, id).unwrap();
        let Some(Entry::Parameter(new)) = entry(view, &key) else {
            panic!("a new parameter is selected")
        };
        new.path.text().to_owned()
    };
    for (kind, said, added) in [
        (JointKind::Xy, "XY added 1 value", 1),
        (swatch, "Swatch added 2 values", 2),
    ] {
        crate::gesture_steps::boundary(&mut app);
        choose_joint(&mut app, id, kind);
        let now = added + 1;
        let said = format!("{said}: {path} now sends {now}");
        assert_eq!(app.status.message(), Some(said.as_str()));
        let placed = app.device_chain.placed.clone().unwrap();
        let Wrote::Values(_, values) = &placed.what else {
            panic!("the new values flash, not {placed:?}")
        };
        assert_eq!(values.len(), added);
        assert!(placed.lit(placed.at) && Placed::on(&app, id).is_some());
        history(&mut app, false);
        assert_eq!(*app.project(), before, "one undo takes all of it");
    }
    // Over enough numbers nothing is added, and nothing is said.
    choose_joint(&mut app, id, swatch);
    app.device_chain.placed = None;
    choose_joint(&mut app, id, JointKind::Xy);
    assert_eq!(app.device_chain.placed, None);
    let said = app.status.message().unwrap_or("");
    assert!(!said.contains("added"), "{said}");
}

#[test]
fn the_boxes_of_new_values_flash_and_no_other() {
    use crate::device_chain::typing_tests::Window;
    use std::time::Duration;
    let (mut app, id) = app();
    if !app.project().device(id).unwrap().1.expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    act(&mut app, Action::Add(id, true));
    let flash = iced::Color::from_rgb8(255, 0, 255);
    app.theme.pad_hit = flash;
    let mut window = Window::new(app);
    // How wide the flash is on the row where it shows most.
    let lit = |window: &mut Window| {
        let width = window.size().width as usize;
        let pixels = window.picture(1.0);
        let rows = pixels.chunks_exact(width * 4).map(|row| {
            let is = |pixel: &&[u8; 4]| **pixel == flash.into_rgba8();
            row.as_chunks::<4>().0.iter().filter(is).count()
        });
        rows.max().unwrap_or(0)
    };
    assert_eq!(lit(&mut window), 0);
    choose_joint(&mut window.app, id, qtable_engine::model::JointKind::Xy);
    let one = lit(&mut window);
    assert!((10..80).contains(&one), "one box: {one}");
    let placed = window.app.device_chain.placed.as_mut().unwrap();
    placed.at -= Duration::from_secs(1);
    assert_eq!(lit(&mut window), 0, "and over");
}

#[test]
fn remove_from_path_takes_the_braces_and_keeps_the_variable_in_one_undo_step() {
    use crate::device_chain::typing_tests::Window;
    let (mut app, id) = app();
    if !app.project().device(id).unwrap().1.expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    let before = target_path(&app, id);
    act(&mut app, Action::AddVariable(id));
    let placed = target_path(&app, id);
    crate::gesture_steps::boundary(&mut app);
    let owner = crate::control_focus::ControlOwner::Device(id);
    let button = ControlId::action(View::Track, "target-take-out", owner);
    let mut window = Window::new(app);
    let at = window.bounds(button).center();
    window.click(at);
    let var = VariableKey("var".into());
    assert_eq!(target_path(&window.app, id), before);
    assert_eq!(variables(&window.app, id).len(), 1, "the variable stays");
    assert_eq!(selected_variable(&window.app, id), Some(var.clone()));
    assert_eq!(
        window.app.status.message(),
        Some("Removed {var} from the Target Path; the variable stays")
    );
    assert_eq!(
        window.app.engine.undo_label(),
        Some("Remove Variable from Path")
    );
    // There is nothing left for the button to do, and Delete still takes the variable itself.
    assert!(!super::take_out_of_path(&mut window.app, id, var));
    let _ = crate::undo::update(&mut window.app, crate::undo::Step::Undo);
    assert_eq!(target_path(&window.app, id), placed);
}

#[test]
fn delete_on_a_chosen_variable_of_the_address_takes_it_out_of_the_path_alone() {
    use crate::clip_shortcuts::Shortcut;
    let (mut app, id) = super::display_tests::voice();
    let event = selected(&app, id).unwrap();
    act(&mut app, Action::SelectPart(id, display::Part::Target(1)));
    let _ = crate::device_chain::shortcut(&mut app, Shortcut::Delete);
    assert_eq!(target_path(&app, id), "/voice");
    assert_eq!(variables(&app, id)[0].0, "box", "the variable stays");
    assert_eq!(selected(&app, id), Some(event), "and so does the event");
    // On a piece that isn't a variable Delete is the event's, as it was.
    act(&mut app, Action::SelectPart(id, display::Part::Target(0)));
    let _ = crate::device_chain::shortcut(&mut app, Shortcut::Delete);
    assert_eq!(selected(&app, id), None);
    assert_eq!(target_path(&app, id), "/voice");
}

/// Giving the variable to an argument leaves the path as it is; without its braces there the
/// variable still fills the argument.
#[test]
fn an_argument_keeps_its_variable_when_the_path_gives_it_up() {
    let (mut app, id) = super::display_tests::voice();
    let entry = selected(&app, id).unwrap();
    let display::Part::Argument(field) = display::part(&app, id).unwrap() else {
        panic!("an argument")
    };
    let edit = DefinitionEdit::SetFieldVariable {
        entry,
        field,
        variable: qtable_engine::edit::FieldVariable::Named("box".into()),
    };
    run_definition(&mut app, id, edit).unwrap();
    assert_eq!(target_path(&app, id), "/voice/{box}");
    let variable = surface(&app, id).unwrap().1.variables()[0].clone();
    act(&mut app, Action::TakeOutOfPath(id, variable.key.clone()));
    assert_eq!(target_path(&app, id), "/voice");
    let surface = surface(&app, id).unwrap().1;
    assert_eq!(surface.variables(), [variable]);
    let mut fields = surface.events()[0].fields.iter();
    assert!(fields.any(|field| field.variable.as_deref() == Some("box")));
}

#[test]
fn a_selected_variable_shows_name_and_values_and_an_empty_inspector() {
    let (mut app, id) = app();
    add_variable(&mut app, id, "box", "0..48");
    let event = words(&app, id);
    assert!(event.iter().any(|w| w == "Event Path"), "{event:?}");
    act(
        &mut app,
        Action::SelectVariable(id, VariableKey("box".into())),
    );
    let shown = words(&app, id);
    for label in ["Name", "Values", "Delete"] {
        assert!(shown.iter().any(|w| w == label), "{label} in {shown:?}");
    }
    assert!(!shown.iter().any(|w| w == "Event Path"), "{shown:?}");
    assert!(edited_field(&app, id).is_none(), "no argument tabs");
    // An entry's title takes the selection back.
    let key = surface_keys(&app, id)[0].clone();
    act(&mut app, Action::Select(id, key.clone()));
    assert_eq!(selected(&app, id), Some(key));
    assert_eq!(selected_variable(&app, id), None);
}

/// Types `text` into the field and presses Return, as its own undo step.
fn submit_field(app: &mut App, id: DeviceId, field: SurfaceField, text: &str) {
    crate::gesture_steps::boundary(app);
    let key = DraftKey::Surface(id, field);
    act(app, Action::Draft(key, text.into()));
    act(app, Action::Submit(key));
}

#[test]
fn name_and_values_edit_the_selected_variable_and_refuse_bad_text() {
    let (mut app, id) = app();
    add_variable(&mut app, id, "box", "0..3");
    act(
        &mut app,
        Action::SelectVariable(id, VariableKey("box".into())),
    );
    let path = target_path(&app, id);
    submit_field(&mut app, id, SurfaceField::VariableName, "seat");
    assert_eq!(variables(&app, id)[0].0, "seat");
    assert_eq!(target_path(&app, id), path.replace("{box}", "{seat}"));
    assert_eq!(app.engine.undo_label(), Some("Rename Variable"));
    assert_eq!(
        selected_variable(&app, id),
        Some(VariableKey("box".into())),
        "the key stays"
    );
    submit_field(&mut app, id, SurfaceField::VariableValues, "0..48");
    assert_eq!(variables(&app, id)[0].1, VariableValues::range(0, 48));
    assert_eq!(app.engine.undo_label(), Some("Set Variable Values"));
    submit_field(&mut app, id, SurfaceField::VariableValues, "strings, brass");
    assert_eq!(
        variables(&app, id)[0].1,
        VariableValues::names(["strings", "brass"])
    );
    // A range typed high to low is accepted and kept as typed.
    submit_field(&mut app, id, SurfaceField::VariableValues, "48..0");
    assert_eq!(variables(&app, id)[0].1, VariableValues::range(48, 0));
    assert_eq!(variables(&app, id)[0].1.text(), "48..0");
    submit_field(&mut app, id, SurfaceField::VariableValues, "strings, brass");
    for (field, text) in [
        (SurfaceField::VariableName, "Seat"),
        (SurfaceField::VariableValues, "3..0, 2"),
    ] {
        submit_field(&mut app, id, field, text);
        let key = DraftKey::Surface(id, field);
        assert!(app.drafts.errors.contains_key(&key), "{text} refused");
        assert_eq!(app.drafts.values.get(&key).map(String::as_str), Some(text));
        assert_eq!(app.status.severity(), crate::status::Severity::Error);
    }
    assert_eq!(variables(&app, id)[0].0, "seat");
}

#[test]
fn values_mix_ranges_and_names_and_the_control_lists_them_in_order() {
    let (mut app, id) = app();
    add_variable(&mut app, id, "box", "0..3");
    act(
        &mut app,
        Action::SelectVariable(id, VariableKey("box".into())),
    );
    submit_field(&mut app, id, SurfaceField::VariableValues, "0..3, all, g1");
    let values = &variables(&app, id)[0].1;
    assert_eq!(values.text(), "0..3, all, g1", "the field shows it back");
    // The face control is a dropdown of every value, in the order written.
    let field = super::collapsed::fields(&app, &variable_field(id, "box"))
        .unwrap()
        .into_owned();
    assert_eq!(field.control, qtable_engine::model::Control::Enum);
    let labels: Vec<_> = field.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["0", "1", "2", "3", "all", "g1"]);
    // Choosing the fifth option holds `all`.
    act(
        &mut app,
        Action::Value(variable_field(id, "box"), 4.0, true),
    );
    assert_eq!(stored(&app, id, 0), Some(PathValue::String("all".into())));
    // A refusal names the part at fault, and the set stays.
    for (text, named) in [
        ("0..3, all, all", "all appears twice"),
        ("0..3, 3", "3 appears twice"),
        ("0..3, x..y", "x..y isn't a range"),
        ("0..3, a b", "a b can't be a name"),
    ] {
        submit_field(&mut app, id, SurfaceField::VariableValues, text);
        let key = DraftKey::Surface(id, SurfaceField::VariableValues);
        assert!(app.drafts.errors.contains_key(&key), "{text} refused");
        assert!(
            app.status.message().is_some_and(|m| m.contains(named)),
            "{text}: {:?}",
            app.status.message()
        );
        assert_eq!(variables(&app, id)[0].1.text(), "0..3, all, g1");
    }
}

#[test]
fn delete_removes_the_selected_variable_and_its_braces_and_counts_the_hits_it_unpins() {
    let (mut app, id) = app();
    add_variable(&mut app, id, "box", "0..3");
    let track = app.project().device(id).unwrap().0.id;
    run_edit(
        &mut app,
        ProjectEdit::CreateClip {
            track,
            slot: 0,
            length: BeatTime(3840),
        },
    );
    let event = qtable_engine::model::EventRef {
        device: id,
        key: surface_keys(&app, id)[0].clone(),
    };
    let mut hit = qtable_engine::model::Event {
        position: BeatTime::ZERO,
        definition: event.into(),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    };
    hit.variables
        .insert(VariableKey("box".into()), PathValue::Int(2));
    run_edit(
        &mut app,
        ProjectEdit::AddEvent {
            track,
            slot: 0,
            event: hit,
            carried: None,
        },
    );
    let path = target_path(&app, id);
    act(
        &mut app,
        Action::SelectVariable(id, VariableKey("box".into())),
    );
    crate::gesture_steps::boundary(&mut app);
    assert!(remove_selected(&mut app), "Delete acts on the variable");
    assert!(variables(&app, id).is_empty());
    assert_eq!(target_path(&app, id), path.replace("/{box}", ""));
    assert_eq!(selected_variable(&app, id), None);
    assert!(
        app.status
            .message()
            .is_some_and(|m| m.contains("box") && m.contains("1 hit")),
        "{:?}",
        app.status.message()
    );
    assert_eq!(app.engine.undo_label(), Some("Delete Variable"));
    assert!(
        app.project().clip(track, 0).unwrap().events[0]
            .variables
            .is_empty()
    );
    // The button does the same.
    add_variable(&mut app, id, "box", "0..3");
    act(
        &mut app,
        Action::SelectVariable(id, VariableKey("box".into())),
    );
    act(&mut app, Action::Remove(id));
    assert!(variables(&app, id).is_empty());
}

/// ⌘Z, or with Shift ⇧⌘Z, through the window's key message, as the keyboard sends it.
fn history(app: &mut App, redo: bool) {
    use iced::keyboard::{Key, Modifiers};
    let modifiers = if redo {
        Modifiers::COMMAND | Modifiers::SHIFT
    } else {
        Modifiers::COMMAND
    };
    let _ = crate::update::update(
        app,
        Message::KeyPressed {
            key: Key::Character("z".into()),
            modifiers,
            repeat: false,
            ignored: false,
        },
    );
}

#[test]
fn undo_and_redo_never_leave_a_variable_selected_that_isn_t_there() {
    let (mut app, id) = app();
    crate::gesture_steps::boundary(&mut app);
    act(&mut app, Action::AddVariable(id));
    assert_eq!(selected_variable(&app, id), Some(VariableKey("var".into())));
    crate::gesture_steps::boundary(&mut app);
    history(&mut app, false);
    assert!(variables(&app, id).is_empty());
    assert_eq!(selected_variable(&app, id), None, "+ Var undone");
    assert!(
        !app.device_chain.variable.contains_key(&id),
        "nothing kept for it"
    );
    history(&mut app, true);
    assert_eq!(variables(&app, id).len(), 1, "redone");
    assert_eq!(
        selected_variable(&app, id),
        None,
        "redo restores the variable, not the selection"
    );
    // Delete, then undo: the variable comes back unselected, and its draft is gone.
    act(
        &mut app,
        Action::SelectVariable(id, VariableKey("var".into())),
    );
    let key = crate::drafts::DraftKey::Surface(id, SurfaceField::VariableName);
    let _ = crate::update::update(
        &mut app,
        Message::Device(crate::device_chain::Action::Surface(Action::Draft(
            key,
            "half typed".into(),
        ))),
    );
    crate::gesture_steps::boundary(&mut app);
    act(&mut app, Action::Remove(id));
    assert!(variables(&app, id).is_empty());
    assert_eq!(selected_variable(&app, id), None);
    assert!(
        !app.drafts.values.contains_key(&key),
        "the Name draft went with it"
    );
    crate::gesture_steps::boundary(&mut app);
    history(&mut app, false);
    assert_eq!(variables(&app, id).len(), 1, "undone");
    assert_eq!(selected_variable(&app, id), None);
}
