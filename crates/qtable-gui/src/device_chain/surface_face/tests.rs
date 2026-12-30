use super::view::{EDITOR_WIDTH, PANEL_WIDTH, RAIL_WIDTH};

/// Room to lay a device out in: an expanded Surface holds its two editors (555 px) left of a face
/// that grows with its definitions, so a narrower test layout would squeeze the face off its end.
const ROOM: iced::Size = iced::Size {
    width: 1600.0,
    height: 900.0,
};
use super::*;
use crate::messages::Message;
use qtable_engine::engine::Engine;
use qtable_engine::model::NewDevice;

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
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        }),
    );
    super::super::reconcile(&mut app);
    let id = app.project().track(track).unwrap().devices[0].id;
    (app, id)
}

/// An added entry opens on its own path (`display_tests`); here it stands on its first argument, as a
/// chosen entry does, since most of these tests look at the argument's fields.
fn act(app: &mut App, action: Action) {
    let added = match action {
        Action::Add(id, _) => Some(id),
        _ => None,
    };
    let _ = crate::update::update(
        app,
        Message::Device(crate::device_chain::Action::Surface(action)),
    );
    if let Some(id) = added {
        app.device_chain.part.remove(&id);
    }
}

fn field(app: &mut App, key: DraftKey, text: &str) {
    act(app, Action::Draft(key, text.into()));
    act(app, Action::Submit(key));
}

#[test]
fn plus_adds_entries_with_free_paths_and_selects_them() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    act(&mut app, Action::Add(id, false));
    act(&mut app, Action::Add(id, true));
    let (_, t) = surface(&app, id).unwrap();
    assert_eq!(t.events().len(), 2);
    assert_eq!(t.events()[0].path, OscAddress::Relative("/event".into()));
    assert_eq!(t.events()[1].path, OscAddress::Relative("/event2".into()));
    assert_eq!(
        t.parameters()[0].path,
        OscAddress::Relative("/param".into())
    );
    assert_eq!(selected(&app, id), Some(t.parameters()[0].key.clone()));
    assert_eq!(app.selection.devices, [id]);
}

#[test]
fn delete_removes_the_entry_not_the_device_and_arrows_move_the_selection() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    act(&mut app, Action::Add(id, false));
    act(&mut app, Action::Add(id, true));
    let keys = surface_keys(&app, id);
    assert!(move_selection(&mut app, -1));
    assert_eq!(selected(&app, id), Some(keys[1].clone()));
    assert!(move_selection(&mut app, -1));
    assert!(move_selection(&mut app, -1), "clamped at the first entry");
    assert_eq!(selected(&app, id), Some(keys[0].clone()));
    let _ = crate::device_chain::shortcut(&mut app, crate::clip_shortcuts::Shortcut::Delete);
    assert_eq!(surface_keys(&app, id), keys[1..]);
    assert!(app.project().device(id).is_some());
    // Clicking the title clears the entry selection, so Delete then removes the device.
    select_entry(&mut app, id, keys[1].clone());
    let _ = crate::update::update(
        &mut app,
        Message::Device(crate::device_chain::Action::Begin(id, iced::Point::ORIGIN)),
    );
    assert!(selected(&app, id).is_none());
    let _ = crate::device_chain::shortcut(&mut app, crate::clip_shortcuts::Shortcut::Delete);
    assert!(app.project().device(id).is_none());
}

#[test]
fn info_lists_addresses_and_the_use_count() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    let track = app.project().device(id).unwrap().0.id;
    let key = {
        let (_, surface) = surface(&app, id).unwrap();
        surface.events()[0].key.clone()
    };
    let subject =
        crate::info::Subject::SurfaceEntry(crate::info::EntryRef::surface(false, track, id, &key));
    let lines = crate::info::addresses(app.project(), &subject).unwrap();
    assert!(
        lines
            .iter()
            .all(|l| l.ends_with("/event") || l.contains("No destination"))
    );
    assert_eq!(
        crate::info::uses(app.project(), &subject).as_deref(),
        Some("Used by 0 lanes in 0 clips")
    );
}

fn definition(app: &mut App, id: DeviceId, edit: DefinitionEdit) {
    act(app, Action::Definition(id, edit));
}

fn property(app: &mut App, id: DeviceId, index: usize, property: DefinitionField, text: &str) {
    field(
        app,
        DraftKey::Surface(id, SurfaceField::Definition(index, property)),
        text,
    );
}

fn fields(app: &App, id: DeviceId) -> &[FieldDef] {
    let (_, t) = surface(app, id).unwrap();
    match entry(t, &selected(app, id).unwrap()).unwrap() {
        Entry::Event(e) => &e.fields,
        Entry::Parameter(p) => &p.fields,
    }
}

/// The current values the Surface holds for the selected entry's arguments.
fn selected_values(app: &App, id: DeviceId) -> Vec<Option<f64>> {
    let (_, t) = surface(app, id).unwrap();
    let key = selected(app, id).unwrap();
    fields(app, id)
        .iter()
        .map(|f| {
            t.current(&key, &f.key)
                .and_then(qtable_engine::model::CurrentValue::number)
        })
        .collect()
}

/// What each of the selected entry's arguments sends.
fn selected_arguments(app: &App, id: DeviceId) -> Vec<OscArgument> {
    let (_, t) = surface(app, id).unwrap();
    let key = selected(app, id).unwrap();
    fields(app, id)
        .iter()
        .map(|f| t.current_argument(&key, f))
        .collect()
}

#[test]
fn field_blocks_edit_all_fields_and_keep_frozen_keys_after_moves() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    definition(
        &mut app,
        id,
        DefinitionEdit::AddField {
            entry: entry.clone(),
            value_type: FieldType::Int,
        },
    );
    let second = fields(&app, id)[1].key.clone();
    property(&mut app, id, 1, DefinitionField::Name, "radius");
    property(&mut app, id, 1, DefinitionField::Max, "100");
    property(&mut app, id, 1, DefinitionField::Default, "10");
    property(&mut app, id, 1, DefinitionField::Threshold, "0.5");
    // A structural edit clears indexed drafts before their rows move.
    property(&mut app, id, 0, DefinitionField::Min, "-");
    definition(
        &mut app,
        id,
        DefinitionEdit::MoveField {
            entry: entry.clone(),
            field: second.clone(),
            to: 0,
        },
    );
    assert!(app.drafts.values.is_empty());
    property(&mut app, id, 0, DefinitionField::Name, "size");
    let field = &fields(&app, id)[0];
    assert_eq!(field.key, second);
    assert_eq!(field.name, "size");
    assert_eq!(field.range, Some([0.0, 100.0]));
    assert_eq!(field.default, OscArgument::Int(10));
    assert_eq!(field.threshold, 0.5);
    assert_eq!(
        selected_values(&app, id)[0],
        Some(0.0),
        "definitions do not edit held values"
    );
    definition(
        &mut app,
        id,
        DefinitionEdit::RemoveField {
            entry: entry.clone(),
            field: second,
        },
    );
    let last = fields(&app, id)[0].key.clone();
    definition(
        &mut app,
        id,
        DefinitionEdit::RemoveField { entry, field: last },
    );
    assert_eq!(fields(&app, id).len(), 1);
    assert!(app.status.message().is_some());
}

#[test]
fn rejected_defaults_and_ranges_keep_their_draft_and_status_error() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    for (property_kind, text) in [
        (DefinitionField::Min, "nope"),
        (DefinitionField::Default, "NaN"),
        (DefinitionField::Max, "1e100"),
        (DefinitionField::Threshold, "low"),
    ] {
        property(&mut app, id, 0, property_kind, text);
        let key = DraftKey::Surface(id, SurfaceField::Definition(0, property_kind));
        assert_eq!(app.drafts.values[&key], text);
        assert!(app.drafts.errors.contains_key(&key));
        assert!(app.status.message().is_some());
    }
    property(&mut app, id, 0, DefinitionField::Threshold, "-1");
    assert_eq!(fields(&app, id)[0].threshold, 0.0, "the nearest end");
    property(&mut app, id, 0, DefinitionField::Default, "0.125");
    assert_eq!(fields(&app, id)[0].default, OscArgument::Float(0.125));
    assert_eq!(selected_values(&app, id)[0], Some(0.0));
}

fn range_of(app: &App, id: DeviceId) -> Option<[f64; 2]> {
    fields(app, id)[0].range
}

#[test]
fn a_bound_typed_past_the_other_lands_and_the_other_slides_with_a_notice() {
    for (steps, expected, notices) in [
        // A new parameter starts at 0 to 1: Min first, then Max.
        (
            [(DefinitionField::Min, "10"), (DefinitionField::Max, "20")],
            [10.0, 20.0],
            ["Max moved to 11.00", ""],
        ),
        // Max first, then Min: the other order lands too.
        (
            [(DefinitionField::Max, "-5"), (DefinitionField::Min, "-10")],
            [-10.0, -5.0],
            ["Min moved to -6.00", ""],
        ),
    ] {
        let (mut app, id) = app();
        act(&mut app, Action::Add(id, true));
        crate::gesture_steps::boundary(&mut app);
        let mut first = [0.0, 1.0];
        for (n, ((which, text), notice)) in steps.into_iter().zip(notices).enumerate() {
            property(&mut app, id, 0, which, text);
            crate::gesture_steps::boundary(&mut app);
            if n == 0 {
                first = range_of(&app, id).unwrap();
            }
            let key = DraftKey::Surface(id, SurfaceField::Definition(0, which));
            assert!(!app.drafts.errors.contains_key(&key), "{text}");
            if notice.is_empty() {
                // Landing inside the pair moves nothing, so there is nothing to say.
                assert_eq!(app.status.message(), None);
            } else {
                // The notice leads; what the edit itself reported (the Default and the held value
                // that moved with the range) follows it.
                assert!(
                    app.status.message().is_some_and(|m| m.starts_with(notice)),
                    "{:?}",
                    app.status.message()
                );
                assert_eq!(app.status.severity(), crate::status::Severity::Notice);
            }
        }
        assert_eq!(range_of(&app, id), Some(expected));
        // Each landing is one edit: undo steps back through them one at a time.
        app.engine.execute(Command::Undo).unwrap();
        app.snapshot = app.engine.snapshot();
        assert_eq!(
            range_of(&app, id),
            Some(first),
            "one undo takes back one landing"
        );
        let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
        assert_eq!(range_of(&app, id), Some([0.0, 1.0]));
    }
}

/// The key of the selected parameter's first argument's `property` box.
fn box_key(id: DeviceId, property: DefinitionField) -> DraftKey {
    DraftKey::Surface(id, SurfaceField::Definition(0, property))
}

/// What clicking away from the pending field sends once the widget reports the focus gone.
fn click_away(app: &mut App) {
    let key = app.pending_field.expect("a field is pending");
    let value = crate::field_focus::value(app, key).unwrap();
    let message = Message::FieldFocusChecked(key, value, app.project_generation, false);
    let _ = crate::update::update(app, message);
}

#[test]
fn an_empty_number_box_puts_the_stored_value_back_with_no_error() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    for property in [
        DefinitionField::Min,
        DefinitionField::Max,
        DefinitionField::Default,
        DefinitionField::Threshold,
    ] {
        let before = fields(&app, id)[0].clone();
        property_text(&mut app, id, property, "  ");
        let key = box_key(id, property);
        assert!(!app.drafts.values.contains_key(&key), "{property:?}");
        assert!(!app.drafts.errors.contains_key(&key), "{property:?}");
        assert_ne!(app.status.severity(), crate::status::Severity::Error);
        assert_eq!(fields(&app, id)[0], before);
    }
}

fn property_text(app: &mut App, id: DeviceId, property: DefinitionField, text: &str) {
    let key = box_key(id, property);
    act(app, Action::Draft(key, text.into()));
    act(app, Action::Submit(key));
}

#[test]
fn a_fraction_typed_into_an_int_box_rounds() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    let field = fields(&app, id)[0].key.clone();
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldType {
            entry,
            field,
            value_type: FieldType::Int,
        },
    );
    assert_eq!(range_of(&app, id), Some([0.0, 1.0]));
    // "0.5" on a bound rounds to 1; Max 2.5 to 3; a default 1.4 to 1.
    property_text(&mut app, id, DefinitionField::Max, "2.5");
    assert_eq!(range_of(&app, id), Some([0.0, 3.0]));
    property_text(&mut app, id, DefinitionField::Min, "0.5");
    assert_eq!(range_of(&app, id), Some([1.0, 3.0]));
    property_text(&mut app, id, DefinitionField::Default, "1.4");
    assert_eq!(fields(&app, id)[0].default, OscArgument::Int(1));
    assert!(app.drafts.errors.is_empty());
}

#[test]
fn a_refusal_on_enter_keeps_the_text_the_red_frame_and_the_keyboard() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    property(&mut app, id, 0, DefinitionField::Min, "-");
    let key = box_key(id, DefinitionField::Min);
    assert_eq!(app.drafts.values.get(&key).map(String::as_str), Some("-"));
    assert!(app.drafts.errors.contains_key(&key));
    assert_eq!(app.pending_field, Some(key));
    assert!(
        app.last_message_rejected,
        "Enter does not let go of the field"
    );
    assert_eq!(range_of(&app, id), Some([0.0, 1.0]));
}

#[test]
fn a_refusal_on_click_away_restores_the_value_and_names_the_field() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let key = box_key(id, DefinitionField::Min);
    act(&mut app, Action::Draft(key, "-".into()));
    app.pending_field = Some(key);
    click_away(&mut app);
    assert!(
        !app.drafts.values.contains_key(&key),
        "the box shows the stored value"
    );
    assert!(!app.drafts.errors.contains_key(&key));
    assert_eq!(range_of(&app, id), Some([0.0, 1.0]));
    assert_eq!(app.status.severity(), crate::status::Severity::Error);
    assert_eq!(app.status.message(), Some("Min: \"-\" is not a number"));
    // Enter's refusal, then a click away, ends the same way.
    property(&mut app, id, 0, DefinitionField::Max, "x");
    click_away(&mut app);
    assert!(
        !app.drafts
            .values
            .contains_key(&box_key(id, DefinitionField::Max))
    );
    assert_eq!(app.status.message(), Some("Max: \"x\" is not a number"));
}

#[test]
fn a_default_typed_outside_the_range_lands_and_moves_the_nearer_bound() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    let field = fields(&app, id)[0].key.clone();
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldType {
            entry,
            field,
            value_type: FieldType::Int,
        },
    );
    crate::gesture_steps::boundary(&mut app);
    // 64 on a 0 to 1 Int: the Default lands and Max goes to 64, with a notice.
    property_text(&mut app, id, DefinitionField::Default, "64");
    assert!(app.drafts.errors.is_empty(), "{:?}", app.drafts.errors);
    assert_eq!(fields(&app, id)[0].default, OscArgument::Int(64));
    assert_eq!(range_of(&app, id), Some([0.0, 64.0]));
    assert_eq!(app.status.message(), Some("Max moved to 64"));
    // Below the range, Min follows.
    property_text(&mut app, id, DefinitionField::Default, "-3");
    assert_eq!(range_of(&app, id), Some([-3.0, 64.0]));
    assert_eq!(app.status.message(), Some("Min moved to -3"));
    // Inside the range moves nothing and says nothing.
    property_text(&mut app, id, DefinitionField::Default, "10");
    assert_eq!(range_of(&app, id), Some([-3.0, 64.0]));
    assert_eq!(app.status.message(), None);
    // One undo takes the Default and its bound back together.
    crate::gesture_steps::boundary(&mut app);
    property_text(&mut app, id, DefinitionField::Default, "100");
    crate::gesture_steps::boundary(&mut app);
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(fields(&app, id)[0].default, OscArgument::Int(10));
    assert_eq!(range_of(&app, id), Some([-3.0, 64.0]));
}

#[test]
fn narrowing_a_range_past_the_default_says_what_moved() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    property_text(&mut app, id, DefinitionField::Min, "0.7");
    assert_eq!(range_of(&app, id), Some([0.7, 1.0]));
    assert_eq!(fields(&app, id)[0].default, OscArgument::Float(0.7));
    assert_eq!(
        app.status.message(),
        Some("Default moved to 0.70; 1 Surface's value moved")
    );
    assert_eq!(app.status.severity(), crate::status::Severity::Notice);
}

#[test]
fn a_type_trip_through_bool_says_what_it_set_aside_and_brought_back() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    property_text(&mut app, id, DefinitionField::Max, "127");
    let entry = selected(&app, id).unwrap();
    let field = fields(&app, id)[0].key.clone();
    let retype = |value_type| DefinitionEdit::SetFieldType {
        entry: entry.clone(),
        field: field.clone(),
        value_type,
    };
    definition(&mut app, id, retype(FieldType::Bool));
    assert_eq!(app.status.message(), Some("Range 0 to 127 set aside"));
    assert_eq!(app.status.severity(), crate::status::Severity::Notice);
    assert_eq!(range_of(&app, id), None);
    definition(&mut app, id, retype(FieldType::Float));
    assert_eq!(app.status.message(), Some("Range 0 to 127 brought back"));
    assert_eq!(range_of(&app, id), Some([0.0, 127.0]));
}

#[test]
fn a_range_the_model_refuses_is_still_refused_from_any_client() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let field = fields(&app, id)[0].key.clone();
    let before = range_of(&app, id);
    let entry = selected(&app, id).unwrap();
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldRange {
            entry,
            field,
            range: Some([5.0, 2.0]),
        },
    );
    assert_eq!(range_of(&app, id), before);
    assert_eq!(app.status.severity(), crate::status::Severity::Error);
}

#[test]
fn events_share_blocks_with_typed_defaults_and_optional_ranges() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    let entry = selected(&app, id).unwrap();
    for kind in [
        FieldType::Float,
        FieldType::Int,
        FieldType::Bool,
        FieldType::String,
    ] {
        definition(
            &mut app,
            id,
            DefinitionEdit::AddField {
                entry: entry.clone(),
                value_type: kind,
            },
        );
    }
    for (index, text) in ["0.25", "3", "true", "hello"].into_iter().enumerate() {
        property(&mut app, id, index, DefinitionField::Default, text);
    }
    let f = fields(&app, id);
    assert_eq!(
        f.iter().map(|f| f.default.clone()).collect::<Vec<_>>(),
        [
            OscArgument::Float(0.25),
            OscArgument::Int(3),
            OscArgument::Bool(true),
            OscArgument::String("hello".into())
        ]
    );
    // Editing a default leaves the current value as it was.
    assert_eq!(
        selected_arguments(&app, id),
        [
            OscArgument::Float(0.0),
            OscArgument::Int(0),
            OscArgument::Bool(false),
            OscArgument::String(String::new())
        ]
    );
    let key = f[0].key.clone();
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldRange {
            entry: entry.clone(),
            field: key.clone(),
            range: Some([0.0, 1.0]),
        },
    );
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldControl {
            entry: entry.clone(),
            field: key.clone(),
            control: qtable_engine::model::Control::Dial,
        },
    );
    assert_eq!(
        fields(&app, id)[0].control,
        qtable_engine::model::Control::Dial
    );
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldType {
            entry,
            field: key,
            value_type: FieldType::String,
        },
    );
    assert_eq!(
        fields(&app, id)[0].control,
        qtable_engine::model::Control::Text
    );
}

#[test]
fn enum_editor_keeps_typed_values_and_string_labels_together() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    let key = fields(&app, id)[0].key.clone();
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldControl {
            entry: entry.clone(),
            field: key.clone(),
            control: qtable_engine::model::Control::Enum,
        },
    );
    property(&mut app, id, 0, DefinitionField::OptionLabel(1), "High");
    property(&mut app, id, 0, DefinitionField::OptionValue(1), "99.5");
    assert_eq!(fields(&app, id)[0].options[1].label, "High");
    assert_eq!(
        fields(&app, id)[0].options[1].value,
        OscArgument::Float(99.5)
    );
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldType {
            entry,
            field: key,
            value_type: FieldType::String,
        },
    );
    property(&mut app, id, 0, DefinitionField::OptionLabel(1), "wide");
    assert_eq!(fields(&app, id)[0].options[1].label, "wide");
    assert_eq!(
        fields(&app, id)[0].options[1].value,
        OscArgument::String("wide".into())
    );
}

/// Find a real widget by its registered help and click through its focus/help wrappers.
fn click_help(app: &App, id: DeviceId, help: crate::info::Id) -> Vec<Message> {
    use crate::control_focus::View;
    use iced::advanced::{Layout, Shell, layout, widget::Tree};
    use iced::{Event, Point, Rectangle, Size, mouse};
    let mut widget = super::panel::view(app, id, View::Track);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&widget);
    let size = Size::new(super::view::PANEL_WIDTH - 16.0, 2000.0);
    let node =
        widget
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    fn centers(layout: Layout<'_>, points: &mut Vec<Point>) {
        points.push(layout.bounds().center());
        for child in layout.children() {
            centers(child, points);
        }
    }
    let mut points = vec![];
    centers(Layout::new(&node), &mut points);
    for point in points {
        let mut messages = vec![];
        widget.as_widget_mut().update(
            &mut tree,
            &Event::Mouse(mouse::Event::CursorMoved { position: point }),
            Layout::new(&node),
            mouse::Cursor::Available(point),
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut Shell::new(&mut messages),
            &Rectangle::with_size(size),
        );
        if !messages.iter().any(|m| {
            matches!(m,
            Message::Info(crate::info::Hover::Enter(_, found, _)) if *found == help)
        }) {
            continue;
        }
        messages.clear();
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            widget.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(event),
                Layout::new(&node),
                mouse::Cursor::Available(point),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(size),
            );
        }
        messages.retain(|m| matches!(m, Message::Device(..)));
        return messages;
    }
    panic!("No widget with help {help:?}");
}

#[test]
fn rendered_field_buttons_add_remove_and_keep_the_last_parameter_field() {
    use crate::info::Id;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    assert!(click_help(&app, id, Id::SurfaceFieldRemove).is_empty());
    let messages = click_help(&app, id, Id::SurfaceFieldAdd);
    assert!(matches!(
        messages.as_slice(),
        [Message::Device(crate::device_chain::Action::Surface(
            Action::Definition(_, DefinitionEdit::AddField { .. })
        ))]
    ));
    for message in messages {
        let _ = crate::update::update(&mut app, message);
    }
    assert_eq!(fields(&app, id).len(), 2);
    let messages = click_help(&app, id, Id::SurfaceFieldRemove);
    for message in messages {
        let _ = crate::update::update(&mut app, message);
    }
    assert_eq!(fields(&app, id).len(), 1);
}

#[test]
fn rendered_bool_default_is_a_dropdown() {
    use crate::info::Id;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    let entry = selected(&app, id).unwrap();
    definition(
        &mut app,
        id,
        DefinitionEdit::AddField {
            entry,
            value_type: FieldType::Bool,
        },
    );
    // A click opens the False/True dropdown; it never flips the default like a toggle did.
    for message in click_help(&app, id, Id::SurfaceDefault) {
        let _ = crate::update::update(&mut app, message);
    }
    assert_eq!(fields(&app, id)[0].default, OscArgument::Bool(false));
}

#[test]
fn entry_name_path_and_absolute_keep_their_existing_edits() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    field(&mut app, DraftKey::Surface(id, SurfaceField::Name), "Kick");
    field(
        &mut app,
        DraftKey::Surface(id, SurfaceField::EntryPath),
        "kick",
    );
    field(&mut app, DraftKey::Surface(id, SurfaceField::Path), "bop");
    act(&mut app, Action::ToggleAbsolute(id));
    let (_, surface) = surface(&app, id).unwrap();
    assert_eq!(surface.events()[0].name, "Kick");
    assert_eq!(
        surface.events()[0].path,
        OscAddress::Absolute("/kick".into())
    );
    assert_eq!(surface.path().as_str(), "/bop");
}

fn commit_exact(app: &mut App) {
    let field = app.device_chain.face.exact.as_ref().unwrap().0.clone();
    act(app, Action::CommitExact(field));
}

fn face_field(
    app: &App,
    id: DeviceId,
    parameter: bool,
    index: usize,
    position: usize,
) -> FaceField {
    let (_, t) = surface(app, id).unwrap();
    let (entry, fields) = if parameter {
        let p = &t.parameters()[index];
        (&p.key, &p.fields)
    } else {
        let e = &t.events()[index];
        (&e.key, &e.fields)
    };
    FaceField {
        device: id,
        entry: entry.clone(),
        field: fields[position].key.clone(),
        parameter,
    }
}

#[test]
fn folded_controls_keep_entry_selection_and_delete_the_device() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    crate::device_chain::press_fold(&mut app, id);
    let field = face_field(&app, id, true, 0, 0);
    act(&mut app, Action::Value(field, 0.75, true));
    assert_eq!(held(&app, id, 0, 0), Some(0.75));
    assert_eq!(selected(&app, id), Some(entry));
    assert!(selected_of_device(&app).is_none());
    let _ = crate::device_chain::shortcut(&mut app, crate::clip_shortcuts::Shortcut::Delete);
    assert!(app.project().device(id).is_none());
}

#[test]
fn reset_returns_a_field_to_its_default_as_one_edit_and_clears_the_hold_and_draft() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    definition(
        &mut app,
        id,
        DefinitionEdit::AddField {
            entry: entry.clone(),
            value_type: FieldType::Float,
        },
    );
    definition(
        &mut app,
        id,
        DefinitionEdit::SetParameterSendMode {
            key: entry,
            mode: qtable_engine::model::SendMode::OnRelease,
        },
    );
    crate::device_chain::press_fold(&mut app, id);
    let field = face_field(&app, id, true, 0, 1);
    let default = surface(&app, id).unwrap().1.parameters()[0].fields[1].default_value();
    act(&mut app, Action::Value(field.clone(), 0.625, true));
    assert_eq!(held(&app, id, 0, 1), Some(0.625));
    // An On Release hold and a typed draft are both pending when the double click lands.
    act(&mut app, Action::Value(field.clone(), 0.75, false));
    act(&mut app, Action::Exact(field.clone(), "0.5".into()));
    assert!(super::collapsed::held(&app, &field).is_some());
    act(&mut app, Action::Reset(field));
    assert_eq!(held(&app, id, 0, 1), Some(default));
    assert!(app.parameter_gesture.is_empty());
    assert!(app.device_chain.face.exact.is_none());
    assert!(!app.device_chain.face.error);
}

#[test]
fn face_drag_defers_on_release_and_exact_entry_rejects_then_commits() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    definition(
        &mut app,
        id,
        DefinitionEdit::AddField {
            entry: entry.clone(),
            value_type: FieldType::Float,
        },
    );
    definition(
        &mut app,
        id,
        DefinitionEdit::SetParameterSendMode {
            key: entry,
            mode: qtable_engine::model::SendMode::OnRelease,
        },
    );
    crate::device_chain::press_fold(&mut app, id);
    let field = face_field(&app, id, true, 0, 1);
    act(&mut app, Action::Value(field.clone(), 0.625, false));
    assert_eq!(held(&app, id, 0, 1), Some(0.0));
    act(&mut app, Action::Value(field.clone(), 0.625, true));
    assert_eq!(held(&app, id, 0, 0), Some(0.0));
    assert_eq!(held(&app, id, 0, 1), Some(0.625));
    let width = super::super::width(
        app.project().device(id).unwrap().1,
        &app.project().definitions,
    );
    act(&mut app, Action::Exact(field.clone(), "-".into()));
    act(&mut app, Action::CommitExact(field.clone()));
    assert!(app.device_chain.face.error);
    assert!(app.device_chain.face.exact.is_some());
    // The refusal names the argument, never a bare "Enter a valid value".
    let message = app.status.message().unwrap().to_owned();
    assert!(
        message.starts_with("Enter a valid ") && message != "Enter a valid value",
        "{message}"
    );
    assert_eq!(held(&app, id, 0, 1), Some(0.625));
    act(&mut app, Action::Exact(field.clone(), "0.125".into()));
    let other = face_field(&app, id, true, 0, 0);
    act(&mut app, Action::CommitExact(other));
    assert!(
        app.device_chain.face.exact.is_some(),
        "another input cannot submit this draft"
    );
    commit_exact(&mut app);
    assert!(app.device_chain.face.exact.is_none());
    assert_eq!(held(&app, id, 0, 1), Some(0.125));
    assert_eq!(
        super::super::width(
            app.project().device(id).unwrap().1,
            &app.project().definitions
        ),
        width
    );
    act(&mut app, Action::Exact(field, "0.7".into()));
    let _ = crate::update::update(&mut app, Message::CancelField);
    assert!(app.device_chain.face.exact.is_none());
    assert_eq!(held(&app, id, 0, 1), Some(0.125));
}

#[test]
fn event_face_edits_typed_current_values_and_inactive_parameter_values() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    let entry = selected(&app, id).unwrap();
    for kind in [FieldType::Int, FieldType::Bool, FieldType::String] {
        definition(
            &mut app,
            id,
            DefinitionEdit::AddField {
                entry: entry.clone(),
                value_type: kind,
            },
        );
    }
    act(&mut app, Action::Add(id, true));
    crate::device_chain::press_fold(&mut app, id);
    let int = face_field(&app, id, false, 0, 0);
    let boolean = face_field(&app, id, false, 0, 1);
    let string = face_field(&app, id, false, 0, 2);
    act(&mut app, Action::Value(boolean, 1.0, true));
    act(&mut app, Action::Exact(int, "42".into()));
    commit_exact(&mut app);
    act(&mut app, Action::Exact(string, "cue".into()));
    commit_exact(&mut app);
    let (_, view) = surface(&app, id).unwrap();
    let event = &view.events()[0];
    // The face edits current values; the defaults stay as the definition set them.
    assert_eq!(
        event
            .fields
            .iter()
            .map(|f| f.default.clone())
            .collect::<Vec<_>>(),
        vec![
            OscArgument::Int(0),
            OscArgument::Bool(false),
            OscArgument::String(String::new())
        ]
    );
    assert_eq!(
        event
            .fields
            .iter()
            .map(|f| view.current_argument(&event.key, f))
            .collect::<Vec<_>>(),
        vec![
            OscArgument::Int(42),
            OscArgument::Bool(true),
            OscArgument::String("cue".into())
        ]
    );
    let _ = crate::device_chain::update(&mut app, crate::device_chain::Action::Toggle(id));
    let parameter = face_field(&app, id, true, 0, 0);
    act(&mut app, Action::Value(parameter, 0.25, true));
    assert_eq!(held(&app, id, 0, 0), Some(0.25));
}

/// Click a registered control in the actual fixed-height frame.
fn click_face(
    app: &App,
    id: DeviceId,
    control: crate::drafts::ControlId,
    press_only: bool,
) -> Vec<Message> {
    face_gesture(app, id, control, press_only, None, false)
}

fn face_gesture(
    app: &App,
    id: DeviceId,
    control: crate::drafts::ControlId,
    press_only: bool,
    motion: Option<f32>,
    blur: bool,
) -> Vec<Message> {
    use iced::advanced::{Layout, Shell, layout, widget::Tree};
    use iced::{Event, Rectangle, Size, mouse};
    let mut widget = super::super::frame::device(
        app,
        app.project().device(id).unwrap().1,
        crate::control_focus::View::Track,
    );
    let bounds = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM)
        .into_iter()
        .find(|(id, _)| *id == control)
        .unwrap()
        .1;
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&widget);
    let size = ROOM;
    let node =
        widget
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    let point = bounds.center();
    let mut messages = vec![];
    let mut events = vec![Event::Mouse(mouse::Event::ButtonPressed(
        mouse::Button::Left,
    ))];
    if let Some(dy) = motion {
        events.push(Event::Mouse(mouse::Event::CursorMoved {
            position: iced::Point::new(point.x, point.y + dy),
        }));
    }
    if blur {
        events.push(Event::Window(iced::window::Event::Unfocused));
    } else if !press_only {
        events.push(Event::Mouse(mouse::Event::ButtonReleased(
            mouse::Button::Left,
        )));
    }
    let mut cursor = point;
    for event in events {
        if let Event::Mouse(mouse::Event::CursorMoved { position }) = &event {
            cursor = *position;
        }
        widget.as_widget_mut().update(
            &mut tree,
            &event,
            Layout::new(&node),
            mouse::Cursor::Available(cursor),
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut Shell::new(&mut messages),
            &Rectangle::with_size(size),
        );
    }
    messages
}

#[test]
fn disclosure_draws_a_centred_triangle_on_the_title_background() {
    use crate::control_focus::{ControlOwner, View};
    use crate::drafts::ControlId;
    use iced::advanced::{Layout, layout, renderer::Headless, widget::Tree};
    use iced::{Color, Rectangle, Size, mouse};

    let (mut app, id) = app();
    for selected in [false, true] {
        app.selection.devices = if selected { vec![id] } else { vec![] };
        for expanded in [false, true] {
            crate::device_chain::press_fold(&mut app, id);
            assert_eq!(app.project().device(id).unwrap().1.expanded, expanded);
            for hovered in [false, true] {
                let mut widget = super::super::frame::device(
                    &app,
                    app.project().device(id).unwrap().1,
                    View::Track,
                );
                let bounds = crate::control_focus::test_registry::rectangles(&mut widget)
                    .into_iter()
                    .find(|(control, _)| {
                        *control
                            == ControlId::action(
                                View::Track,
                                "device-fold",
                                ControlOwner::Device(id),
                            )
                    })
                    .unwrap()
                    .1;
                assert_eq!(bounds.size(), Size::new(20.0, 20.0));
                let mut renderer = crate::grid::test_renderer();
                let mut tree = Tree::new(&widget);
                let size = Size::new(600.0, 900.0);
                let node = widget.as_widget_mut().layout(
                    &mut tree,
                    &renderer,
                    &layout::Limits::new(Size::ZERO, size),
                );
                widget.as_widget().draw(
                    &tree,
                    &mut renderer,
                    &iced::Theme::Dark,
                    &iced::advanced::renderer::Style::default(),
                    Layout::new(&node),
                    if hovered {
                        mouse::Cursor::Available(bounds.center())
                    } else {
                        mouse::Cursor::Unavailable
                    },
                    &Rectangle::with_size(size),
                );
                let pixels = renderer.screenshot(Size::new(600, 900), 1.0, Color::BLACK);
                let pixel = |x: u32, y: u32| {
                    let at = ((bounds.y as u32 + y) * 600 + bounds.x as u32 + x) as usize * 4;
                    &pixels[at..at + 4]
                };
                let background = if selected {
                    app.theme.selection_background
                } else {
                    app.theme.device_title_background
                }
                .into_rgba8();
                for (x, y) in [(0, 0), (19, 0), (0, 19), (19, 19), (10, 2), (10, 17)] {
                    assert_eq!(
                        pixel(x, y),
                        background,
                        "disclosure must keep the title background"
                    );
                }
                let painted: Vec<_> = (0..20)
                    .flat_map(|y| (0..20).map(move |x| (x, y)))
                    .filter(|&(x, y)| pixel(x, y) != background)
                    .collect();
                let left = painted.iter().map(|p| p.0).min().unwrap();
                let right = painted.iter().map(|p| p.0).max().unwrap();
                let top = painted.iter().map(|p| p.1).min().unwrap();
                let bottom = painted.iter().map(|p| p.1).max().unwrap();
                assert!((left + right).abs_diff(19) <= 1);
                assert!((top + bottom).abs_diff(19) <= 1);
                assert!(right - left <= 8 && bottom - top <= 9);
                let left_half = painted.iter().filter(|p| p.0 < 10).count();
                let right_half = painted.iter().filter(|p| p.0 >= 10).count();
                assert_eq!(
                    left_half < right_half,
                    expanded,
                    "triangle must point toward the other face"
                );
                let ink = if selected {
                    crate::control::theme::ink_on(&app.theme, app.theme.selection_background)
                } else {
                    app.theme.control_foreground
                };
                assert_eq!(pixel(10, 10), ink.into_rgba8());
            }
        }
    }
}

#[test]
fn rendered_disclosure_toggle_slider_and_trigger_use_their_own_controls() {
    use crate::control_focus::{ControlOwner, View};
    use crate::drafts::ControlId;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldType {
            entry: entry.clone(),
            field: qtable_engine::model::FieldKey("f1".into()),
            value_type: FieldType::Bool,
        },
    );
    act(&mut app, Action::Add(id, true));
    let selected_entry = selected(&app, id);
    for message in click_face(
        &app,
        id,
        ControlId::action(View::Track, "device-fold", ControlOwner::Device(id)),
        false,
    ) {
        let _ = crate::update::update(&mut app, message);
    }
    assert!(!app.project().device(id).unwrap().1.expanded);
    let toggle = ControlId::field(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Face(true, 0, 0)),
    );
    for message in click_face(&app, id, toggle, false) {
        let _ = crate::update::update(&mut app, message);
    }
    assert_eq!(held(&app, id, 0, 0), Some(1.0));
    assert_eq!(selected(&app, id), selected_entry);
    let slider = ControlId::field(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Face(true, 1, 0)),
    );
    for message in click_face(&app, id, slider, false) {
        let _ = crate::update::update(&mut app, message);
    }
    assert_eq!(held(&app, id, 1, 0), Some(0.0));
    assert!(app.control_focus.has(slider));
    let _ = crate::update::update(&mut app, Message::NumberTyped(slider, "0".into()));
    assert!(app.device_chain.face.exact.is_some());
    let _ = crate::update::update(&mut app, Message::CancelField);
    let fire = ControlId::field_action(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Face(false, 0, 0)),
        "fire",
    );
    let messages = click_face(&app, id, fire, true);
    assert_eq!(
        messages
            .iter()
            .filter(|m| matches!(
                m,
                Message::Device(crate::device_chain::Action::Surface(Action::Fire(..)))
            ))
            .count(),
        1
    );
}

#[test]
fn rendered_trigger_sends_current_values_once_while_stopped_without_an_edit() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    use qtable_engine::model::{BeatTime, DeviceId, Project, Route, Track, TrackId};
    use qtable_test_support::TestReceiver;
    use std::time::Duration;
    let receiver = TestReceiver::bind().unwrap();
    let mut track = Track::new(TrackId(1), "Track", 0);
    track.route = Route::single(TrackId(2));
    let mut definitions = qtable_engine::model::Definitions::default();
    let hit = track.hit(
        &mut definitions,
        BeatTime::ZERO,
        OscAddress::Relative("/cue".into()),
        vec![OscArgument::Float(0.0)],
        || DeviceId(1),
    );
    let id = hit.definition.event().unwrap().device;
    track.devices[0].expanded = false;
    let project = Project {
        tracks: vec![track],
        outputs: vec![Track::new_output(
            TrackId(2),
            "Out",
            "127.0.0.1",
            receiver.addr().port(),
        )],
        definitions,
        ..Project::default()
    };
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(TrackId(1), false)),
    );
    let field = face_field(&app, id, false, 0, 0);
    act(&mut app, Action::Exact(field, "0.75".into()));
    commit_exact(&mut app);
    let (_, surface) = surface(&app, id).unwrap();
    assert_eq!(
        surface.events()[0].fields[0].default,
        OscArgument::Float(0.0)
    );
    let revision = app.project_revision();
    let project = app.project().clone();
    let fire = ControlId::field_action(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Face(false, 0, 0)),
        "fire",
    );
    for message in click_face(&app, id, fire, true) {
        let _ = crate::update::update(&mut app, message);
    }
    assert_eq!(app.project_revision(), revision);
    assert_eq!(app.project(), &project);
    assert!(!app.snapshot.playing);
    let packets = receiver
        .wait_for_messages(1, Duration::from_secs(1))
        .unwrap();
    assert_eq!(packets[0].1.addr, "/cue");
    assert_eq!(packets[0].1.args[0].clone().float(), Some(0.75));
    assert!(
        receiver
            .wait_for_messages(1, Duration::from_millis(80))
            .is_err()
    );
}

#[test]
fn rendered_dial_drag_previews_on_release_and_blur_commits_then_exact_entry_works() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldControl {
            entry: entry.clone(),
            field: qtable_engine::model::FieldKey("f1".into()),
            control: qtable_engine::model::Control::Dial,
        },
    );
    definition(
        &mut app,
        id,
        DefinitionEdit::SetParameterSendMode {
            key: entry,
            mode: qtable_engine::model::SendMode::OnRelease,
        },
    );
    crate::device_chain::press_fold(&mut app, id);
    let control = ControlId::field(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Face(true, 0, 0)),
    );
    let key = face_field(&app, id, true, 0, 0);
    let mut widget =
        super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
    let bounds = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM)
        .into_iter()
        .find(|(id, _)| *id == control)
        .unwrap()
        .1;
    // Alone under its heading, the parameter takes both rows, and its dial the room under its name.
    assert_eq!((bounds.width, bounds.height), (110.0, 101.0));
    drop(widget);
    let width = super::super::width(
        app.project().device(id).unwrap().1,
        &app.project().definitions,
    );
    let messages = face_gesture(&app, id, control, true, Some(-25.0), true);
    let mut values = 0;
    for message in messages {
        let release = matches!(
            &message,
            Message::Device(crate::device_chain::Action::Surface(Action::Value(
                _,
                _,
                true
            )))
        );
        if matches!(
            &message,
            Message::Device(crate::device_chain::Action::Surface(Action::Value(..)))
        ) {
            values += 1;
            assert_eq!(held(&app, id, 0, 0), Some(0.0));
        }
        let _ = crate::update::update(&mut app, message);
        if release {
            assert_eq!(held(&app, id, 0, 0), Some(0.25));
        }
    }
    assert_eq!(values, 2, "one drag step and one blur release");
    assert!(app.control_focus.has(control));
    let _ = crate::update::update(&mut app, Message::NumberTyped(control, "0".into()));
    assert!(app.device_chain.face.exact.is_some());
    act(&mut app, Action::Exact(key, "0.625".into()));
    commit_exact(&mut app);
    assert_eq!(held(&app, id, 0, 0), Some(0.625));
    assert_eq!(
        super::super::width(
            app.project().device(id).unwrap().1,
            &app.project().definitions
        ),
        width
    );
}

#[test]
fn dial_int_fields_snap_for_events_and_inactive_parameters() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    for parameter in [false, true] {
        let (mut app, id) = app();
        act(&mut app, Action::Add(id, parameter));
        let entry = selected(&app, id).unwrap();
        if !parameter {
            definition(
                &mut app,
                id,
                DefinitionEdit::AddField {
                    entry: entry.clone(),
                    value_type: FieldType::Int,
                },
            );
        }
        let field = qtable_engine::model::FieldKey("f1".into());
        for edit in [
            DefinitionEdit::SetFieldType {
                entry: entry.clone(),
                field: field.clone(),
                value_type: FieldType::Int,
            },
            DefinitionEdit::SetFieldRange {
                entry: entry.clone(),
                field: field.clone(),
                range: Some([0.0, 10.0]),
            },
            DefinitionEdit::SetFieldControl {
                entry,
                field,
                control: qtable_engine::model::Control::Dial,
            },
        ] {
            definition(&mut app, id, edit);
        }
        run(
            &mut app,
            ProjectEdit::SetDevicesActive {
                devices: vec![id],
                active: false,
            },
        );
        crate::device_chain::press_fold(&mut app, id);
        let control = ControlId::field(
            View::Track,
            DraftKey::Surface(id, SurfaceField::Face(parameter, 0, 0)),
        );
        for message in face_gesture(&app, id, control, false, Some(-26.0), false) {
            let _ = crate::update::update(&mut app, message);
        }
        let (_, t) = surface(&app, id).unwrap();
        if parameter {
            assert_eq!(held(&app, id, 0, 0), Some(3.0));
        } else {
            let event = &t.events()[0];
            assert_eq!(
                t.current_argument(&event.key, &event.fields[0]),
                OscArgument::Int(3)
            );
            assert_eq!(t.events()[0].fields[0].default, OscArgument::Int(0));
        }
    }
}

#[test]
fn adding_options_after_removal_uses_a_free_wire_value() {
    use crate::info::Id;
    for kind in [FieldType::Float, FieldType::Int, FieldType::String] {
        let (mut app, id) = app();
        act(&mut app, Action::Add(id, true));
        let entry = selected(&app, id).unwrap();
        let key = fields(&app, id)[0].key.clone();
        definition(
            &mut app,
            id,
            DefinitionEdit::SetFieldType {
                entry: entry.clone(),
                field: key.clone(),
                value_type: kind,
            },
        );
        definition(
            &mut app,
            id,
            DefinitionEdit::SetFieldControl {
                entry: entry.clone(),
                field: key.clone(),
                control: qtable_engine::model::Control::Enum,
            },
        );
        assert_eq!(
            fields(&app, id)[0]
                .options
                .iter()
                .map(|o| o.label.as_str())
                .collect::<Vec<_>>(),
            ["One", "Two"]
        );
        for message in click_help(&app, id, Id::SurfaceOptionAdd) {
            let _ = crate::update::update(&mut app, message);
        }
        assert_eq!(fields(&app, id)[0].options.len(), 3);
        assert_eq!(fields(&app, id)[0].options[2].label, "Three");
        for message in click_help(&app, id, Id::SurfaceOptionRemove) {
            let _ = crate::update::update(&mut app, message);
        }
        assert_eq!(fields(&app, id)[0].options.len(), 2);
        for message in click_help(&app, id, Id::SurfaceOptionAdd) {
            let _ = crate::update::update(&mut app, message);
        }
        let options = &fields(&app, id)[0].options;
        assert_eq!(options.len(), 3);
        let expected = match kind {
            FieldType::Float => OscArgument::Float(1.0),
            FieldType::Int => OscArgument::Int(1),
            FieldType::String => OscArgument::String("One".into()),
            FieldType::Bool | FieldType::Colour => unreachable!(),
        };
        assert_eq!(options[2].value, expected);
        assert_eq!(options[2].label, "One");
        let before = options.clone();
        property(
            &mut app,
            id,
            0,
            if kind == FieldType::String {
                DefinitionField::OptionLabel(1)
            } else {
                DefinitionField::OptionValue(1)
            },
            if kind == FieldType::String {
                "Two"
            } else {
                "2"
            },
        );
        assert_eq!(fields(&app, id)[0].options, before);
        assert!(
            app.drafts
                .errors
                .values()
                .any(|e| e.contains("Enum option values must be unique"))
        );
    }
}

#[test]
fn option_add_uses_free_small_numbers_even_with_large_existing_values() {
    use crate::info::Id;
    for (kind, values, expected) in [
        (
            FieldType::Float,
            vec![OscArgument::Float(0.0), OscArgument::Float(16_777_216.0)],
            OscArgument::Float(1.0),
        ),
        (
            FieldType::Float,
            vec![OscArgument::Float(0.0), OscArgument::Float(f32::MAX)],
            OscArgument::Float(1.0),
        ),
        (
            FieldType::Int,
            vec![OscArgument::Int(0), OscArgument::Int(i32::MAX)],
            OscArgument::Int(1),
        ),
        (
            FieldType::String,
            vec![
                OscArgument::String("wide".into()),
                OscArgument::String("narrow".into()),
            ],
            OscArgument::String("One".into()),
        ),
    ] {
        let (mut app, id) = app();
        act(&mut app, Action::Add(id, true));
        let entry = selected(&app, id).unwrap();
        let key = fields(&app, id)[0].key.clone();
        definition(
            &mut app,
            id,
            DefinitionEdit::SetFieldType {
                entry: entry.clone(),
                field: key.clone(),
                value_type: kind,
            },
        );
        definition(
            &mut app,
            id,
            DefinitionEdit::SetFieldControl {
                entry: entry.clone(),
                field: key.clone(),
                control: qtable_engine::model::Control::Enum,
            },
        );
        let options = values
            .into_iter()
            .enumerate()
            .map(|(i, value)| {
                let label = match &value {
                    OscArgument::String(v) => v.clone(),
                    _ => i.to_string(),
                };
                qtable_engine::model::EnumOption { label, value }
            })
            .collect();
        definition(
            &mut app,
            id,
            DefinitionEdit::SetFieldOptions {
                entry,
                field: key,
                options,
            },
        );
        let messages = click_help(&app, id, Id::SurfaceOptionAdd);
        assert!(!messages.is_empty());
        for message in messages {
            let _ = crate::update::update(&mut app, message);
        }
        let option = fields(&app, id)[0].options.last().unwrap();
        assert_eq!(option.value, expected);
        assert_eq!(option.label, "One");
    }
}

#[test]
fn cells_are_118_wide_with_a_bare_event_all_pad_and_a_lone_control_as_large_as_its_cell() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    act(&mut app, Action::Add(id, true));
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    definition(
        &mut app,
        id,
        DefinitionEdit::AddField {
            entry,
            value_type: FieldType::Float,
        },
    );
    for message in click_face(
        &app,
        id,
        ControlId::action(
            View::Track,
            "device-fold",
            crate::control_focus::ControlOwner::Device(id),
        ),
        false,
    ) {
        let _ = crate::update::update(&mut app, message);
    }
    let mut widget =
        super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
    let rectangles = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM);
    let bounds = |control: ControlId| rectangles.iter().find(|(id, _)| *id == control).unwrap().1;
    let fire = bounds(ControlId::field_action(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Face(false, 0, 0)),
        "fire",
    ));
    let one = bounds(ControlId::field(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Face(true, 0, 0)),
    ));
    // The event stands alone under its heading, on both rows; the two parameters share a column.
    assert_eq!((fire.width, fire.height), (118.0, 126.0));
    assert_eq!((one.width, one.height), (110.0, 36.0));
    // Parameters always start a new column, 4 px beyond the events' cell, which is all pad.
    assert_eq!(one.x, fire.x + fire.width + 4.0 + 1.0 + 3.0);
    // Both sections sit under a 15 px heading (24 px is the frame's header and 4 px inset); the
    // parameter's control comes under its name's 18 px line.
    assert_eq!(fire.y, 24.0 + 15.0);
    assert!(one.y >= fire.y + 1.0 + 18.0);
}

#[test]
fn headings_sit_over_each_section_and_an_event_s_enum_stands_after_its_label() {
    use crate::control_focus::{ControlOwner, View};
    use crate::drafts::ControlId;
    let (mut app, id) = app();
    for parameter in [false, true] {
        act(&mut app, Action::Add(id, parameter));
        let entry = selected(&app, id).unwrap();
        // A new parameter already holds one field.
        if !parameter {
            definition(
                &mut app,
                id,
                DefinitionEdit::AddField {
                    entry: entry.clone(),
                    value_type: FieldType::String,
                },
            );
        }
        let field = fields(&app, id)[0].key.clone();
        definition(
            &mut app,
            id,
            DefinitionEdit::SetFieldControl {
                entry,
                field,
                control: qtable_engine::model::Control::Enum,
            },
        );
    }
    let fold = ControlId::action(View::Track, "device-fold", ControlOwner::Device(id));
    for message in click_face(&app, id, fold, false) {
        let _ = crate::update::update(&mut app, message);
    }
    let mut widget =
        super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
    let rectangles = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM);
    let bounds = |control: ControlId| rectangles.iter().find(|(id, _)| *id == control).unwrap().1;
    let fire = bounds(ControlId::field_action(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Face(false, 0, 0)),
        "fire",
    ));
    let field = |parameter| {
        bounds(ControlId::field(
            View::Track,
            DraftKey::Surface(id, SurfaceField::Face(parameter, 0, 0)),
        ))
    };
    // Cells start below the 15 px heading, and each of these takes both rows. An event's Enum stands
    // at the top of its cell, half a cell wide after its label, with the pad 3 px under it; a
    // parameter's, named by the line above it, is a list in the rest of its cell.
    let top = 24.0 + 15.0 + 1.0;
    assert_eq!(fire.y, top + 3.0 + 20.0 + 3.0);
    assert_eq!((fire.width, fire.height), (110.0, 95.0));
    assert_eq!(field(false).width, 53.0);
    assert_eq!(field(false).x + 53.0, fire.x + fire.width);
    // Focus belongs to the dropdown itself, whose natural height fits within the 20 px row.
    let height = field(false).height;
    assert!(height > 0.0 && height <= 20.0, "{height}");
    assert_eq!(field(true).y, top + 18.0 + 2.0);
    assert_eq!((field(true).width, field(true).height), (110.0, 101.0));
}

#[test]
fn a_number_a_text_and_an_enum_share_a_row_in_which_the_text_has_two_places() {
    use crate::control_focus::{ControlOwner, View};
    use crate::drafts::ControlId;
    use qtable_engine::model::Control as Kind;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    let entry = selected(&app, id).unwrap();
    for value_type in [FieldType::Float, FieldType::String, FieldType::String] {
        definition(
            &mut app,
            id,
            DefinitionEdit::AddField {
                entry: entry.clone(),
                value_type,
            },
        );
    }
    let keys: Vec<_> = fields(&app, id).iter().map(|f| f.key.clone()).collect();
    for (key, control) in keys.iter().zip([Kind::NumberBox, Kind::Text, Kind::Enum]) {
        definition(
            &mut app,
            id,
            DefinitionEdit::SetFieldControl {
                entry: entry.clone(),
                field: key.clone(),
                control,
            },
        );
    }
    let fold = ControlId::action(View::Track, "device-fold", ControlOwner::Device(id));
    for message in click_face(&app, id, fold, false) {
        let _ = crate::update::update(&mut app, message);
    }
    let mut widget =
        super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
    let rectangles = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM);
    let field = |position| {
        rectangles
            .iter()
            .find(|(control, _)| {
                *control
                    == ControlId::field(
                        View::Track,
                        DraftKey::Surface(id, SurfaceField::Face(false, 0, position)),
                    )
            })
            .unwrap()
            .1
    };
    let (number, text, enumeration) = (field(0), field(1), field(2));
    // Four places on the 232 px of a module two columns wide, 4 px apart. Focus follows each input's
    // natural bounds inside its 20 px row.
    assert_eq!(
        [number.width, text.width, enumeration.width],
        [55.0, 114.0, 55.0]
    );
    assert_eq!(text.x, number.x + 55.0 + 4.0);
    assert_eq!(enumeration.x, text.x + 114.0 + 4.0);
    let middles = [number, text, enumeration].map(|b| b.center_y());
    assert!(
        middles.iter().all(|y| (y - middles[0]).abs() <= 1.0),
        "{middles:?}"
    );
}

/// Click a point of the device frame, as a pointer would.
fn click_point(app: &App, id: DeviceId, point: iced::Point) -> Vec<Message> {
    use iced::advanced::{Layout, Shell, layout, widget::Tree};
    use iced::{Event, Rectangle, Size, mouse};
    let mut widget = super::super::frame::device(
        app,
        app.project().device(id).unwrap().1,
        crate::control_focus::View::Track,
    );
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&widget);
    let size = ROOM;
    let node =
        widget
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    let mut messages = vec![];
    for button in [
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ] {
        widget.as_widget_mut().update(
            &mut tree,
            &button,
            Layout::new(&node),
            mouse::Cursor::Available(point),
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut Shell::new(&mut messages),
            &Rectangle::with_size(size),
        );
    }
    messages
}

/// The first event's pad, and a point on its name.
fn first_title(app: &App, id: DeviceId) -> (iced::Rectangle, iced::Point) {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    let mut widget =
        super::super::frame::device(app, app.project().device(id).unwrap().1, View::Track);
    let fire = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM)
        .into_iter()
        .find(|(control, _)| {
            *control
                == ControlId::field_action(
                    View::Track,
                    DraftKey::Surface(id, SurfaceField::Face(false, 0, 0)),
                    "fire",
                )
        })
        .unwrap()
        .1;
    (fire, iced::Point::new(fire.x + 20.0, fire.y + 9.0))
}

#[test]
fn clicking_a_name_selects_the_entry_only_while_expanded() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    let first = selected(&app, id).unwrap();
    act(&mut app, Action::Add(id, false));
    assert_ne!(selected(&app, id), Some(first.clone()));
    let (_, title) = first_title(&app, id);
    for message in click_point(&app, id, title) {
        let _ = crate::update::update(&mut app, message);
    }
    assert_eq!(selected(&app, id), Some(first.clone()));
    // Collapsed, the name is part of the pad: it selects nothing, and fires.
    crate::device_chain::press_fold(&mut app, id);
    let second = surface_keys(&app, id)[1].clone();
    act(&mut app, Action::Select(id, second));
    let (_, title) = first_title(&app, id);
    let messages = click_point(&app, id, title);
    let surface = |m: &Message| match m {
        Message::Device(crate::device_chain::Action::Surface(action)) => Some(action.clone()),
        _ => None,
    };
    let actions: Vec<_> = messages.iter().filter_map(surface).collect();
    assert!(
        matches!(&actions[..], [Action::Fire(_, key)] if *key == first),
        "{messages:?}"
    );
}

#[test]
fn expanding_puts_the_entry_editor_left_of_the_face_and_folding_removes_both_editors() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    act(&mut app, Action::Add(id, true));
    let key = selected(&app, id).unwrap();
    let face = surface(&app, id).map(|(_, t)| collapsed::width(t)).unwrap();
    let device = |app: &App| app.project().device(id).unwrap().1.clone();
    assert!(device(&app).expanded);
    assert_eq!(
        super::super::face::width(&device(&app), &app.project().definitions),
        face.max(196.0) + 1.0 + EDITOR_WIDTH
    );
    let expanded_bang = first_title(&app, id).0;
    crate::device_chain::press_fold(&mut app, id);
    assert!(!device(&app).expanded);
    assert_eq!(
        super::super::face::width(&device(&app), &app.project().definitions),
        face
    );
    // Folding shifts the same face left by both editors and their two dividers.
    let collapsed_bang = first_title(&app, id).0;
    assert_eq!(collapsed_bang.x, expanded_bang.x - EDITOR_WIDTH - 1.0);
    assert_eq!(collapsed_bang.y, expanded_bang.y);
    assert_eq!(collapsed_bang.size(), expanded_bang.size());
    let mut widget =
        super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
    let controls = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM);
    drop(widget);
    for field in [
        SurfaceField::Path,
        SurfaceField::Definition(0, DefinitionField::Name),
    ] {
        assert!(!controls.iter().any(|(control, _)| {
            *control == ControlId::field(View::Track, DraftKey::Surface(id, field))
        }));
    }
    assert_eq!(selected(&app, id), Some(key.clone()));
    crate::device_chain::press_fold(&mut app, id);
    assert!(device(&app).expanded);
    assert_eq!(first_title(&app, id).0, expanded_bang);
    assert_eq!(selected(&app, id), Some(key));
}

#[test]
fn the_editor_deletes_the_selected_entry_and_an_empty_surface_offers_both_adds() {
    let (mut app, id) = app();
    assert!(surface_keys(&app, id).is_empty());
    act(&mut app, Action::Add(id, false));
    act(&mut app, Action::Add(id, true));
    assert_eq!(surface_keys(&app, id).len(), 2);
    act(&mut app, Action::Remove(id));
    assert_eq!(surface_keys(&app, id).len(), 1);
    assert!(surface(&app, id).unwrap().1.parameters().is_empty());
}

/// A parameter with two more Float fields, the editor's tab on the last.
fn three_fields() -> (App, DeviceId, EntryKey) {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    for _ in 0..2 {
        definition(
            &mut app,
            id,
            DefinitionEdit::AddField {
                entry: entry.clone(),
                value_type: FieldType::Float,
            },
        );
    }
    (app, id, entry)
}

fn tab(app: &App, id: DeviceId) -> qtable_engine::model::FieldKey {
    edited_field(app, id).unwrap().1
}

#[test]
fn tabs_pick_the_edited_field_and_follow_adds_and_entry_changes() {
    let (mut app, id, entry) = three_fields();
    let keys: Vec<_> = fields(&app, id).iter().map(|f| f.key.clone()).collect();
    assert_eq!(tab(&app, id), keys[2], "a new field opens on its own tab");
    act(
        &mut app,
        Action::SelectPart(id, display::Part::Argument(keys[0].clone())),
    );
    assert_eq!(tab(&app, id), keys[0]);
    // The tab leaves with a different entry, and the new entry opens on its first field.
    act(&mut app, Action::Add(id, true));
    let other = fields(&app, id)[0].key.clone();
    assert_eq!(tab(&app, id), other);
    act(&mut app, Action::Select(id, entry));
    assert_eq!(tab(&app, id), keys[0]);
    // A draft typed under one tab does not carry to the next.
    property(&mut app, id, 0, DefinitionField::Min, "-");
    act(
        &mut app,
        Action::SelectPart(id, display::Part::Argument(keys[1].clone())),
    );
    assert!(app.drafts.values.is_empty());
}

#[test]
fn the_selected_tab_reorders_and_deletes_its_field() {
    let (mut app, id, entry) = three_fields();
    let keys: Vec<_> = fields(&app, id).iter().map(|f| f.key.clone()).collect();
    act(
        &mut app,
        Action::SelectPart(id, display::Part::Argument(keys[1].clone())),
    );
    definition(
        &mut app,
        id,
        DefinitionEdit::MoveField {
            entry: entry.clone(),
            field: keys[1].clone(),
            to: 0,
        },
    );
    let order: Vec<_> = fields(&app, id).iter().map(|f| f.key.clone()).collect();
    assert_eq!(order, [keys[1].clone(), keys[0].clone(), keys[2].clone()]);
    assert_eq!(tab(&app, id), keys[1], "the tab moves with its field");
    definition(
        &mut app,
        id,
        DefinitionEdit::RemoveField {
            entry: entry.clone(),
            field: keys[1].clone(),
        },
    );
    assert_eq!(tab(&app, id), keys[0], "the neighbour takes over");
    act(
        &mut app,
        Action::SelectPart(id, display::Part::Argument(keys[2].clone())),
    );
    definition(
        &mut app,
        id,
        DefinitionEdit::RemoveField {
            entry,
            field: keys[2].clone(),
        },
    );
    assert_eq!(tab(&app, id), keys[0], "removing the last field steps left");
}

#[test]
fn the_editor_renders_one_field_block_and_one_tab_per_field() {
    use crate::info::Id;
    let (mut app, id, entry) = three_fields();
    property(&mut app, id, 0, DefinitionField::Name, "x");
    property(&mut app, id, 1, DefinitionField::Name, "y");
    let keys: Vec<_> = fields(&app, id).iter().map(|f| f.key.clone()).collect();
    // The first tab found is field 1's (named x): clicking it selects that field.
    let messages = click_help(&app, id, Id::SurfacePartArgument);
    assert!(matches!(
        messages.as_slice(),
        [Message::Device(crate::device_chain::Action::Surface(
            Action::SelectPart(_, display::Part::Argument(key))
        ))] if *key == keys[0]
    ));
    // The block under the strip belongs to the tab: field 3's Name input only.
    let (_, surface) = surface(&app, id).unwrap();
    let mode = match entry_of(surface, &entry) {
        Entry::Parameter(p) => Some(p.send_mode),
        Entry::Event(_) => None,
    };
    let mut widget = super::definitions::view(
        &app,
        id,
        &entry,
        fields(&app, id),
        mode,
        crate::control_focus::View::Track,
    );
    let ids: Vec<_> = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM)
        .into_iter()
        .map(|(control, _)| control)
        .collect();
    let name = |index| {
        crate::drafts::ControlId::field(
            crate::control_focus::View::Track,
            DraftKey::Surface(id, SurfaceField::Definition(index, DefinitionField::Name)),
        )
    };
    assert!(ids.contains(&name(2)));
    assert!(!ids.contains(&name(0)) && !ids.contains(&name(1)));
}

fn entry_of<'a>(surface: SurfaceView<'a>, key: &EntryKey) -> Entry<'a> {
    entry(surface, key).unwrap()
}

#[test]
fn the_face_outlines_the_control_of_the_edited_field_only() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    use iced::advanced::{Layout, layout, renderer::Headless, widget::Tree};
    use iced::{Color, Rectangle, Size, mouse};
    let (mut app, id, _) = three_fields();
    if !app.project().device(id).unwrap().1.expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    let keys: Vec<_> = fields(&app, id).iter().map(|f| f.key.clone()).collect();
    let outline = app.theme.selection_background.into_rgba8();
    for (shown, other) in [(0, 1), (2, 0)] {
        act(
            &mut app,
            Action::SelectPart(id, display::Part::Argument(keys[shown].clone())),
        );
        let mut widget =
            super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
        let rectangles = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM);
        let bounds = |position: usize| {
            let wanted = ControlId::field(
                View::Track,
                DraftKey::Surface(id, SurfaceField::Face(true, 0, position)),
            );
            rectangles.iter().find(|(c, _)| *c == wanted).unwrap().1
        };
        let mut renderer = crate::grid::test_renderer();
        let mut tree = Tree::new(&widget);
        let size = Size::new(1200.0, 400.0);
        let node = widget.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        widget.as_widget().draw(
            &tree,
            &mut renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &Rectangle::with_size(size),
        );
        let pixels = renderer.screenshot(Size::new(1200, 400), 1.0, Color::BLACK);
        // The left edge, halfway down the control.
        let edge = |position: usize| {
            let b = bounds(position);
            let at = ((b.y as u32 + 10) * 1200 + b.x as u32) as usize * 4;
            pixels[at..at + 4].to_vec()
        };
        assert_eq!(edge(shown), outline, "field {shown} is outlined");
        assert_ne!(edge(other), outline, "field {other} is not");
    }
}

#[test]
fn number_boxes_and_editor_numbers_use_compact_device_widths() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    use crate::style::detail;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    let key = fields(&app, id)[0].key.clone();
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldControl {
            entry,
            field: key,
            control: qtable_engine::model::Control::NumberBox,
        },
    );
    if !app.project().device(id).unwrap().1.expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    let mut widget =
        super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
    let rectangles = crate::control_focus::test_registry::rectangles_in(
        &mut widget,
        iced::Size::new(1000.0, 900.0),
    );
    let bounds = |control| rectangles.iter().find(|(id, _)| *id == control).unwrap().1;
    let field_id = |field| ControlId::field(View::Track, DraftKey::Surface(id, field));
    assert_eq!(
        bounds(field_id(SurfaceField::Face(true, 0, 0))).width,
        detail::DEVICE_NUMBER_WIDTH
    );
    for property in [
        DefinitionField::Min,
        DefinitionField::Max,
        DefinitionField::Default,
        DefinitionField::Threshold,
    ] {
        assert_eq!(
            bounds(field_id(SurfaceField::Definition(0, property))).width,
            detail::DEVICE_NUMBER_WIDTH,
            "{property:?}"
        );
    }
    // Type and Control are short choices, on their own row with the argument's Name.
    let content_end = EDITOR_WIDTH - f32::from(detail::PANEL_INSET);
    for name in ["type", "control"] {
        let control = ControlId::field_action(
            View::Track,
            DraftKey::Surface(id, SurfaceField::Definition(0, DefinitionField::Name)),
            name,
        );
        let r = bounds(control);
        assert!(r.width >= detail::DEVICE_CHOICE_WIDTH, "{name}: {r:?}");
        assert!(r.x + r.width < content_end, "{name}");
    }
    let min = bounds(field_id(SurfaceField::Definition(0, DefinitionField::Min)));
    let max = bounds(field_id(SurfaceField::Definition(0, DefinitionField::Max)));
    assert_eq!(min.y, max.y);
    assert!(min.x + min.width <= max.x);
    assert!(
        bounds(field_id(SurfaceField::Definition(0, DefinitionField::Name))).width
            > detail::DEVICE_NUMBER_WIDTH
    );
}

#[test]
fn the_expanded_surface_lays_out_rail_panel_and_face_without_scrolling() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    use crate::style::detail;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    if !app.project().device(id).unwrap().1.expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    let face = surface(&app, id).map(|(_, t)| collapsed::width(t)).unwrap();
    let mut widget =
        super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
    let rectangles = crate::control_focus::test_registry::rectangles_in(
        &mut widget,
        iced::Size::new(1000.0, 900.0),
    );
    let bounds = |control| rectangles.iter().find(|(id, _)| *id == control).unwrap().1;
    let field = |field| ControlId::field(View::Track, DraftKey::Surface(id, field));
    let target_path = bounds(field(SurfaceField::Path));
    let entry_name = bounds(field(SurfaceField::Name));
    let argument_name = bounds(field(SurfaceField::Definition(0, DefinitionField::Name)));
    let face_control = bounds(field(SurfaceField::Face(true, 0, 0)));
    let rail = 0.0..RAIL_WIDTH;
    let panel = rail.end + 1.0..rail.end + 1.0 + PANEL_WIDTH;
    let face_area = EDITOR_WIDTH + 1.0..EDITOR_WIDTH + 1.0 + face;
    // The Target Path sits in the rail; the entry's Name and the argument's fields in the panel at its
    // right; the face after both.
    assert!(rail.contains(&target_path.x));
    assert!(target_path.x + target_path.width <= rail.end);
    for control in [entry_name, argument_name] {
        assert!(panel.contains(&control.x));
        assert!(control.x + control.width <= panel.end);
    }
    assert!(face_area.contains(&face_control.x));
    assert!(face_control.x + face_control.width <= face_area.end);
    // A typical argument needs no vertical scroll: every control ends above the body inset.
    let limit =
        detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_HEIGHT - f32::from(detail::PANEL_INSET);
    for (control, rectangle) in &rectangles {
        let editor = rectangle.x < face_area.start;
        assert!(
            !editor || rectangle.y + rectangle.height <= limit,
            "{control:?} ends at {}",
            rectangle.y + rectangle.height
        );
    }
}

/// Asked for on 2026-10-16: "type and control should be grouped", and "range should be grouped with
/// minimum and maximum somehow". One row says what the argument is, the next its numbers.
#[test]
fn the_panel_groups_type_with_control_and_a_numbers_limits_in_one_row() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    use crate::style::detail;
    for parameter in [true, false] {
        let (mut app, id) = app();
        act(&mut app, Action::Add(id, parameter));
        if !parameter {
            // A new event has no arguments yet.
            let entry = selected(&app, id).unwrap();
            definition(
                &mut app,
                id,
                DefinitionEdit::AddField {
                    entry,
                    value_type: qtable_engine::model::FieldType::Float,
                },
            );
        }
        if !app.project().device(id).unwrap().1.expanded {
            crate::device_chain::press_fold(&mut app, id);
        }
        let mut widget =
            super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
        let rectangles = crate::control_focus::test_registry::rectangles_in(
            &mut widget,
            iced::Size::new(1000.0, 900.0),
        );
        let bounds = |control: ControlId| {
            rectangles
                .iter()
                .find(|(id, _)| *id == control)
                .unwrap_or_else(|| panic!("no rectangle for {control:?}"))
                .1
        };
        let key = |field| DraftKey::Surface(id, SurfaceField::Definition(0, field));
        let action = |field, name| ControlId::field_action(View::Track, key(field), name);
        let name = bounds(ControlId::field(View::Track, key(DefinitionField::Name)));
        let kind = bounds(action(DefinitionField::Name, "type"));
        let control = bounds(action(DefinitionField::Name, "control"));
        let min = bounds(ControlId::field(View::Track, key(DefinitionField::Min)));
        let max = bounds(ControlId::field(View::Track, key(DefinitionField::Max)));
        // Only a continuous parameter argument has a Send group; an event's is hidden.
        let threshold = parameter.then(|| {
            bounds(ControlId::field(
                View::Track,
                key(DefinitionField::Threshold),
            ))
        });
        // Name, Type and Control in one row, in that order.
        assert_eq!(
            (name.y, kind.y),
            (kind.y, control.y),
            "parameter {parameter}"
        );
        assert!(name.x + name.width <= kind.x && kind.x + kind.width <= control.x);
        // Min and Max share the row below, each under its label.
        assert_eq!(min.y, max.y);
        assert!(min.y >= control.y + control.height + 2.0 * detail::CONTROL_GAP);
        if !parameter {
            // The Range switch heads its row: Range | Min | Max, the switch first and as wide as
            // a column, not shrunk to its label.
            let range = bounds(action(DefinitionField::Min, "range"));
            assert_eq!(range.y + range.height / 2.0, min.y + min.height / 2.0);
            assert!(range.x + range.width <= min.x && min.x < max.x);
            assert_eq!((range.x, range.y), (name.x, min.y), "{range:?}");
            assert!(range.y > control.y + control.height);
        }
        let limit = detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_HEIGHT
            - f32::from(detail::PANEL_INSET);
        let Some(threshold) = threshold else {
            assert!(
                rectangles
                    .iter()
                    .all(|(id, _)| *id
                        != ControlId::field(View::Track, key(DefinitionField::Threshold))),
                "an event shows no Threshold"
            );
            continue;
        };
        // Threshold ends the row, where an event has its Range switch before it. The body still ends
        // below it (no scroll).
        assert_eq!(threshold.y, min.y);
        assert!(threshold.x >= max.x + max.width);
        assert_eq!(threshold.height, min.height, "Threshold is squeezed");
        let slack = limit - (threshold.y + threshold.height);
        assert!(slack >= 0.0, "slack {slack}");
    }
}

/// The buttons for the whole entry end its first row, + Arg and then Delete, and stay put whatever is
/// shown below; ◀ ▶ and Remove are the shown argument's own, level with its fields.
#[test]
fn the_entrys_buttons_hold_still_and_an_arguments_stand_with_its_fields() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let place = |app: &App, name| {
        let key = DraftKey::Surface(id, SurfaceField::Definition(0, DefinitionField::Name));
        let wanted = ControlId::field_action(View::Track, key, name);
        let mut widget =
            super::super::frame::device(app, app.project().device(id).unwrap().1, View::Track);
        let found = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM);
        found
            .into_iter()
            .find(|(c, _)| *c == wanted)
            .map(|(_, r)| r)
    };
    let button = |app: &App, name| {
        let owner = crate::control_focus::ControlOwner::Device(id);
        let wanted = ControlId::action(View::Track, name, owner);
        let mut widget =
            super::super::frame::device(app, app.project().device(id).unwrap().1, View::Track);
        let found = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM);
        found.into_iter().find(|(c, _)| *c == wanted).unwrap().1
    };
    let whole = |app: &App| {
        (
            button(app, "target-add-argument"),
            button(app, "target-delete-entry"),
        )
    };
    let (add, delete) = whole(&app);
    let content_end = EDITOR_WIDTH - f32::from(crate::style::detail::PANEL_INSET);
    assert_eq!((add.y, add.height), (delete.y, delete.height));
    assert!(add.x + add.width <= delete.x);
    assert!((delete.x + delete.width - content_end).abs() < 0.01);
    let (kind, remove) = (place(&app, "type"), place(&app, "remove"));
    let (kind, remove) = (kind.unwrap(), remove.unwrap());
    assert_eq!((kind.y, kind.height), (remove.y, remove.height));
    assert!((remove.x + remove.width - content_end).abs() < 0.01);
    act(&mut app, Action::Add(id, false));
    assert!(
        place(&app, "remove").is_none(),
        "a new event has no argument"
    );
    let (new_add, new_delete) = whole(&app);
    for (now, before) in [(new_add, add), (new_delete, delete)] {
        assert_eq!(now.y, before.y);
        assert!((now.x - before.x).abs() < 0.01, "{now:?} {before:?}");
    }
}

#[test]
fn an_enum_argument_hides_range_and_min_max_and_other_numbers_keep_them() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    let key = fields(&app, id)[0].key.clone();
    let has = |app: &App, field: DefinitionField, action: Option<&'static str>| {
        let mut widget =
            super::super::frame::device(app, app.project().device(id).unwrap().1, View::Track);
        let key = DraftKey::Surface(id, SurfaceField::Definition(0, field));
        let wanted = match action {
            Some(name) => ControlId::field_action(View::Track, key, name),
            None => ControlId::field(View::Track, key),
        };
        crate::control_focus::test_registry::rectangles_in(
            &mut widget,
            iced::Size::new(1000.0, 900.0),
        )
        .iter()
        .any(|(control, _)| *control == wanted)
    };
    assert!(has(&app, DefinitionField::Min, None));
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldControl {
            entry,
            field: key,
            control: qtable_engine::model::Control::Enum,
        },
    );
    for (field, action) in [
        (DefinitionField::Min, None),
        (DefinitionField::Max, None),
        (DefinitionField::Min, Some("range")),
    ] {
        assert!(!has(&app, field, action), "{field:?} {action:?}");
    }
    assert!(has(&app, DefinitionField::Name, Some("add-option")));
    // Threshold applies only to a continuous number, so an Enum's Send group is hidden too and
    // returns with the Slider (2026-11-02).
    assert!(!has(&app, DefinitionField::Threshold, None));
}

#[test]
fn the_send_group_shows_for_a_continuous_parameter_argument_only() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    use qtable_engine::model::Control;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    let key = fields(&app, id)[0].key.clone();
    let shows = |app: &App| {
        let mut widget =
            super::super::frame::device(app, app.project().device(id).unwrap().1, View::Track);
        let wanted = ControlId::field(
            View::Track,
            DraftKey::Surface(id, SurfaceField::Definition(0, DefinitionField::Threshold)),
        );
        crate::control_focus::test_registry::rectangles_in(
            &mut widget,
            iced::Size::new(1000.0, 900.0),
        )
        .iter()
        .any(|(control, _)| *control == wanted)
    };
    for (control, shown) in [
        (Control::Slider, true),
        (Control::Dial, true),
        (Control::NumberBox, true),
        (Control::Toggle, false),
        (Control::Enum, false),
        (Control::Slider, true),
    ] {
        definition(
            &mut app,
            id,
            DefinitionEdit::SetFieldControl {
                entry: entry.clone(),
                field: key.clone(),
                control,
            },
        );
        assert_eq!(shows(&app), shown, "{control:?}");
    }
    for value_type in [FieldType::Bool, FieldType::String] {
        definition(
            &mut app,
            id,
            DefinitionEdit::SetFieldType {
                entry: entry.clone(),
                field: key.clone(),
                value_type,
            },
        );
        assert!(!shows(&app), "{value_type:?}");
    }
}

/// What the panel for the first argument of a new parameter or event shows of its kind-
/// dependent controls: (Range switch, Min, Max, option Value).
fn kind_dependent_controls(app: &App, id: DeviceId) -> (bool, bool, bool, bool) {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    let mut widget =
        super::super::frame::device(app, app.project().device(id).unwrap().1, View::Track);
    let rectangles = crate::control_focus::test_registry::rectangles_in(
        &mut widget,
        iced::Size::new(1000.0, 900.0),
    );
    let has = |wanted: ControlId| rectangles.iter().any(|(control, _)| *control == wanted);
    let key = |field| DraftKey::Surface(id, SurfaceField::Definition(0, field));
    (
        has(ControlId::field_action(
            View::Track,
            key(DefinitionField::Min),
            "range",
        )),
        has(ControlId::field(View::Track, key(DefinitionField::Min))),
        has(ControlId::field(View::Track, key(DefinitionField::Max))),
        has(ControlId::field(
            View::Track,
            key(DefinitionField::OptionValue(0)),
        )),
    )
}

#[test]
fn range_controls_show_only_for_a_kind_that_has_a_range() {
    use qtable_engine::model::Control;
    for parameter in [true, false] {
        let (mut app, id) = app();
        act(&mut app, Action::Add(id, parameter));
        let entry = selected(&app, id).unwrap();
        if !parameter {
            definition(
                &mut app,
                id,
                DefinitionEdit::AddField {
                    entry: entry.clone(),
                    value_type: FieldType::Float,
                },
            );
        }
        let key = fields(&app, id)[0].key.clone();
        let set_control = |app: &mut App, control| {
            definition(
                app,
                id,
                DefinitionEdit::SetFieldControl {
                    entry: entry.clone(),
                    field: key.clone(),
                    control,
                },
            );
        };
        // An event's Range switch comes with its Min and Max; a parameter has no switch.
        let continuous = (!parameter, true, true, false);
        let none = (false, false, false, false);
        if !parameter {
            // Turn the range on, as a Toggle or Enum needs one.
            definition(
                &mut app,
                id,
                DefinitionEdit::SetFieldRange {
                    entry: entry.clone(),
                    field: key.clone(),
                    range: Some([0.0, 1.0]),
                },
            );
        }
        for (control, expected) in [
            (Control::Slider, continuous),
            (Control::Dial, continuous),
            (Control::NumberBox, continuous),
            (Control::Toggle, none),
            // An Enum shows its options (with a Value each, for a Float) where a range would be.
            (Control::Enum, (false, false, false, true)),
            (Control::NumberBox, continuous),
        ] {
            set_control(&mut app, control);
            assert_eq!(
                kind_dependent_controls(&app, id),
                expected,
                "parameter {parameter}, {control:?}"
            );
        }
        for value_type in [FieldType::Int, FieldType::Bool, FieldType::String] {
            definition(
                &mut app,
                id,
                DefinitionEdit::SetFieldType {
                    entry: entry.clone(),
                    field: key.clone(),
                    value_type,
                },
            );
            let expected = match value_type {
                FieldType::Int => continuous,
                _ => none,
            };
            assert_eq!(
                kind_dependent_controls(&app, id),
                expected,
                "parameter {parameter}, {value_type:?}"
            );
        }
    }
}

#[test]
fn a_range_switched_off_keeps_its_min_and_max_in_place_dimmed() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    let entry = selected(&app, id).unwrap();
    definition(
        &mut app,
        id,
        DefinitionEdit::AddField {
            entry,
            value_type: FieldType::Float,
        },
    );
    // A new event's Float argument has no range yet: the controls apply but are off.
    assert_eq!(kind_dependent_controls(&app, id), (true, true, true, false));
}

#[test]
fn a_string_enum_option_shows_no_value_field_but_a_numeric_one_does() {
    use qtable_engine::model::Control;
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    let entry = selected(&app, id).unwrap();
    definition(
        &mut app,
        id,
        DefinitionEdit::AddField {
            entry: entry.clone(),
            value_type: FieldType::Float,
        },
    );
    let key = fields(&app, id)[0].key.clone();
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldRange {
            entry: entry.clone(),
            field: key.clone(),
            range: Some([0.0, 1.0]),
        },
    );
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldControl {
            entry: entry.clone(),
            field: key.clone(),
            control: Control::Enum,
        },
    );
    assert!(kind_dependent_controls(&app, id).3, "Float options");
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldType {
            entry,
            field: key,
            value_type: FieldType::String,
        },
    );
    assert_eq!(
        kind_dependent_controls(&app, id),
        (false, false, false, false)
    );
}

/// An event, then a two-argument parameter, with the event selected.
fn event_and_two_argument_parameter() -> (App, DeviceId) {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let parameter = selected(&app, id).unwrap();
    definition(
        &mut app,
        id,
        DefinitionEdit::AddField {
            entry: parameter,
            value_type: FieldType::Float,
        },
    );
    act(&mut app, Action::Add(id, false));
    (app, id)
}

#[test]
fn a_face_edit_while_expanded_selects_its_entry_and_argument_and_still_applies() {
    let (mut app, id) = event_and_two_argument_parameter();
    let event = selected(&app, id).unwrap();
    let field = face_field(&app, id, true, 0, 1);
    act(&mut app, Action::Value(field.clone(), 0.5, true));
    assert_eq!(held(&app, id, 0, 1), Some(0.5));
    assert_eq!(selected(&app, id), Some(field.entry.clone()));
    assert_ne!(selected(&app, id), Some(event));
    assert_eq!(edited_field(&app, id), Some((field.entry, field.field)));
    // Another argument of the same entry moves only the tab.
    let first = face_field(&app, id, true, 0, 0);
    act(&mut app, Action::Value(first.clone(), 0.25, false));
    assert_eq!(edited_field(&app, id), Some((first.entry, first.field)));
}

#[test]
fn typing_in_a_face_number_box_and_firing_a_bang_select_while_expanded() {
    let (mut app, id) = event_and_two_argument_parameter();
    let event = selected(&app, id).unwrap();
    let field = face_field(&app, id, true, 0, 1);
    act(&mut app, Action::Exact(field.clone(), "0.3".into()));
    assert_eq!(edited_field(&app, id), Some((field.entry, field.field)));
    act(&mut app, Action::Fire(id, event.clone()));
    assert_eq!(selected(&app, id), Some(event));
}

#[test]
fn pressing_a_face_control_while_expanded_selects_its_argument() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    let (mut app, id) = event_and_two_argument_parameter();
    let control = ControlId::field(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Face(true, 0, 1)),
    );
    for message in click_face(&app, id, control, true) {
        let _ = crate::update::update(&mut app, message);
    }
    let field = face_field(&app, id, true, 0, 1);
    assert_eq!(edited_field(&app, id), Some((field.entry, field.field)));
}

#[test]
fn a_face_edit_while_collapsed_selects_no_entry() {
    let (mut app, id) = event_and_two_argument_parameter();
    crate::device_chain::press_fold(&mut app, id);
    app.device_chain.entry.clear();
    app.device_chain.part.clear();
    let field = face_field(&app, id, true, 0, 1);
    act(&mut app, Action::Value(field.clone(), 0.5, true));
    assert_eq!(held(&app, id, 0, 1), Some(0.5));
    assert_eq!(selected(&app, id), None);
    assert!(app.device_chain.part.is_empty());
    let control = crate::drafts::ControlId::field(
        crate::control_focus::View::Track,
        DraftKey::Surface(id, SurfaceField::Face(true, 0, 0)),
    );
    for message in click_face(&app, id, control, true) {
        let _ = crate::update::update(&mut app, message);
    }
    assert_eq!(selected(&app, id), None);
}

#[path = "live_selection_tests.rs"]
mod live_selection;

#[test]
fn the_face_declares_its_parameter_arguments_and_event_bangs() {
    use qtable_engine::model::{ControlRef, EventRef, describe_control};
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    act(&mut app, Action::Add(id, false));
    let (track, _) = app.project().device(id).unwrap();
    let (_, surface) = surface(&app, id).unwrap();
    let parameter = surface.parameters()[0].key.clone();
    let event = surface.events()[0].key.clone();
    let field = surface.parameters()[0].fields[0].key.clone();
    let track = track.id;
    let mut element = super::super::face::view(
        &app,
        app.project().device(id).unwrap().1,
        crate::control_focus::View::Track,
    );
    let declared =
        crate::control_focus::test_registry::declared(&mut element, iced::Size::new(1600.0, 600.0));
    let argument = ControlRef::Argument(qtable_engine::model::FieldRef {
        parameter: qtable_engine::model::ParameterRef {
            track,
            device: qtable_engine::model::DeviceRef::Chain(id),
            key: qtable_engine::model::ParameterKey(parameter.0),
        },
        field,
    });
    let bang = ControlRef::Event {
        track,
        event: EventRef {
            device: id,
            key: event,
        },
    };
    // The event's argument defaults drive nothing; only the parameter and the bang do.
    assert_eq!(declared.len(), 2, "{declared:?}");
    for control in [argument, bang] {
        assert!(declared.contains(&control), "{control:?}");
        assert!(
            describe_control(app.project(), &control).is_some(),
            "{control:?}"
        );
    }
}

/// A Text argument whose Surface holds no value shows its default, as the engine sends it.
#[test]
fn a_text_argument_with_no_held_value_shows_its_default() {
    use qtable_engine::model::{
        Control, DefinitionData, DefinitionId, Definitions, Device, DeviceKind, EventDef, FieldKey,
        FieldType, Project, SurfaceDevice, Track, TrackId,
    };
    let mut field = FieldDef::new(FieldKey("f1".into()), FieldType::String, false);
    field.control = Control::Text;
    field.default = OscArgument::String("intro".into());
    let mut definition = DefinitionData::new(DefinitionId(0), "Target");
    definition.events.push(EventDef {
        key: EntryKey("cue".into()),
        name: "Cue".into(),
        path: OscAddress::Relative("/cue".into()),
        fields: vec![field.clone()],
        description: String::new(),
        source: None,
        trigger_encoding: Default::default(),
    });
    let mut definitions = Definitions::default();
    let instance = SurfaceDevice::new(definitions.add(definition));
    let mut track = Track::new(TrackId(1), "Track", 0);
    track
        .devices
        .push(Device::new(DeviceId(1), DeviceKind::Surface(instance)));
    let project = Project {
        tracks: vec![track],
        definitions,
        ..Project::default()
    };
    let app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    let (_, view) = surface(&app, DeviceId(1)).unwrap();
    assert!(view.current(&EntryKey("cue".into()), &field.key).is_none());
    let key = super::collapsed::FaceField {
        device: DeviceId(1),
        entry: EntryKey("cue".into()),
        field: field.key.clone(),
        parameter: false,
    };
    assert_eq!(super::collapsed::stored_text(&app, &key, &field), "intro");
}

/// Firing an event whose imported Text argument would send empty text says so in the status bar
/// first (the receiver gave it no default); an argument the receiver gave a value, one typed by
/// hand, and one that now holds text raise nothing. The event still fires.
#[test]
fn firing_an_event_with_an_empty_imported_text_argument_says_so_in_the_status_bar() {
    use qtable_engine::model::{
        Control, DefinitionData, DefinitionId, Definitions, Device, DeviceKind, EventDef, FieldKey,
        FieldSource, FieldType, Project, SeedSource, SurfaceDevice, Track, TrackId,
    };
    let text = |key: &str, name: &str, seed: Option<SeedSource>| {
        let mut field = FieldDef::new(FieldKey(key.into()), FieldType::String, false);
        field.control = Control::Text;
        field.name = name.into();
        field.source = seed.map(|seed_source| FieldSource {
            unit: None,
            extended_type: None,
            clipmode: None,
            synthetic_bounds: Vec::new(),
            seed_source,
        });
        field
    };
    let fire = |fields: Vec<FieldDef>| {
        let mut definition = DefinitionData::new(DefinitionId(0), "Target");
        definition.events.push(EventDef {
            key: EntryKey("cue".into()),
            name: "Cue".into(),
            path: OscAddress::Relative("/cue".into()),
            fields,
            description: String::new(),
            source: None,
            trigger_encoding: Default::default(),
        });
        let mut definitions = Definitions::default();
        let instance = SurfaceDevice::new(definitions.add(definition));
        let mut track = Track::new(TrackId(1), "Track", 0);
        track
            .devices
            .push(Device::new(DeviceId(1), DeviceKind::Surface(instance)));
        let project = Project {
            tracks: vec![track],
            definitions,
            ..Project::default()
        };
        let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
        act(&mut app, Action::Fire(DeviceId(1), EntryKey("cue".into())));
        app
    };
    let imported = Some(SeedSource::Synthesized);
    let app = fire(vec![
        text("f1", "text", imported),
        text("f2", "reported", Some(SeedSource::Observed)),
        text("f3", "typed", None),
    ]);
    let message = app.status.message().expect("a notice").to_owned();
    assert!(
        message.contains("text") && !message.contains("reported") && !message.contains("typed"),
        "{message}"
    );
    assert_eq!(app.status.severity(), crate::status::Severity::Notice);
    // Nothing to say when no argument is an imported empty text.
    let app = fire(vec![
        text("f2", "reported", Some(SeedSource::Observed)),
        text("f3", "typed", None),
    ]);
    assert_eq!(app.status.message(), None);
    // An imported argument that holds text sends it, silently.
    let mut with_text = text("f1", "text", imported);
    with_text.default = OscArgument::String("play".into());
    assert_eq!(fire(vec![with_text]).status.message(), None);
}

/// The panel sits between the rail and the face, so an argument that adds
/// a face column grows the device at its right and leaves both where they were (decided
/// 2026-12-19: with the argument's fields after the face, it jumped a column sideways).
#[test]
fn an_argument_that_adds_a_face_column_leaves_the_inspector_in_place() {
    use crate::control_focus::View;
    let (mut app, id) = app();
    // Two parameters share a face column until the second grows past the room left beside the
    // first, which moves it to a column of its own: the case the old order jumped on.
    act(&mut app, Action::Add(id, true));
    act(&mut app, Action::Add(id, true));
    let parameter = selected(&app, id).unwrap();
    // The panel's Name field, wherever the selected argument's tab is, and the face's width.
    let measure = |app: &App| {
        let mut widget =
            super::super::frame::device(app, app.project().device(id).unwrap().1, View::Track);
        let rectangles = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM);
        let name = rectangles
            .iter()
            .find(|(control, _)| {
                matches!(
                    control.field_key(),
                    Some(DraftKey::Surface(device, SurfaceField::Definition(_, DefinitionField::Name)))
                        if device == id
                )
            })
            .expect("the inspector shows the argument's Name")
            .1;
        let face = surface(app, id).map(|(_, t)| collapsed::width(t)).unwrap();
        (name, face)
    };
    let (start, mut face) = measure(&app);
    let inspector = RAIL_WIDTH + 1.0..EDITOR_WIDTH;
    assert!(inspector.contains(&start.x), "{start:?}");
    let mut grew = 0;
    for _ in 0..8 {
        definition(
            &mut app,
            id,
            DefinitionEdit::AddField {
                entry: parameter.clone(),
                value_type: FieldType::Float,
            },
        );
        let (name, now) = measure(&app);
        grew += usize::from(now > face);
        face = now;
        assert_eq!(
            name.x, start.x,
            "the inspector holds still as the face grows to {now}"
        );
    }
    assert!(grew > 0, "an added argument adds a face column");
}

/// The expanded Surface's edges, for the three kinds the editor's captures show: a Float Slider
/// parameter, a String Enum parameter and a Float Number event. Name, Type and Control keep one place
/// whatever the kind; + Option, every × and Delete end on the panel's content edge; and the controls of
/// each row share top and bottom.
#[test]
fn the_surface_editors_share_their_field_edges_and_row_lines() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    use qtable_engine::model::Control as Kind;
    let enum_parameter = |app: &mut App, id| {
        let entry = selected(app, id).unwrap();
        let key = fields(app, id)[0].key.clone();
        definition(
            app,
            id,
            DefinitionEdit::SetFieldType {
                entry: entry.clone(),
                field: key.clone(),
                value_type: FieldType::String,
            },
        );
        definition(
            app,
            id,
            DefinitionEdit::SetFieldControl {
                entry,
                field: key,
                control: Kind::Enum,
            },
        );
    };
    let number_event = |app: &mut App, id| {
        let entry = selected(app, id).unwrap();
        definition(
            app,
            id,
            DefinitionEdit::AddField {
                entry: entry.clone(),
                value_type: FieldType::Float,
            },
        );
        let key = fields(app, id)[0].key.clone();
        definition(
            app,
            id,
            DefinitionEdit::SetFieldControl {
                entry,
                field: key,
                control: Kind::NumberBox,
            },
        );
    };
    type Shape = fn(&mut App, DeviceId);
    let cases: [(&str, bool, Option<Shape>, Kind); 3] = [
        ("Float Slider parameter", true, None, Kind::Slider),
        (
            "String Enum parameter",
            true,
            Some(enum_parameter),
            Kind::Enum,
        ),
        (
            "Float Number event",
            false,
            Some(number_event),
            Kind::NumberBox,
        ),
    ];
    let mut places = None;
    for (name, parameter, shape, kind) in cases {
        let (mut app, id) = app();
        act(&mut app, Action::Add(id, parameter));
        if let Some(shape) = shape {
            shape(&mut app, id);
        }
        assert_eq!(fields(&app, id)[0].control, kind, "{name}");
        let mut widget =
            super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
        let rectangles = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM);
        drop(widget);
        let surface = |field| DraftKey::Surface(id, field);
        let find = |control: ControlId| {
            rectangles
                .iter()
                .find(|(id, _)| *id == control)
                .unwrap_or_else(|| panic!("{name}: no {control:?}"))
                .1
        };
        let field = |field| find(ControlId::field(View::Track, surface(field)));
        let action = |property, action| {
            find(ControlId::field_action(
                View::Track,
                surface(SurfaceField::Definition(0, property)),
                action,
            ))
        };
        let content_end = EDITOR_WIDTH - f32::from(crate::style::detail::PANEL_INSET);
        let end = |r: iced::Rectangle| r.x + r.width;
        let own = [
            field(SurfaceField::Definition(0, DefinitionField::Name)),
            action(DefinitionField::Name, "type"),
            action(DefinitionField::Name, "control"),
        ];
        assert_eq!(*places.get_or_insert(own), own, "{name}");
        // An Enum's own fields end where its options begin.
        let fields_end = match kind {
            Kind::Enum => end(own[2]),
            _ => content_end,
        };
        let remove = end(action(DefinitionField::Name, "remove"));
        assert!(
            (remove - fields_end).abs() < 0.01,
            "{name}: Remove ends at {remove}"
        );
        if kind == Kind::Enum {
            assert_eq!(
                end(action(DefinitionField::Name, "add-option")),
                content_end
            );
            let options = fields(&app, id)[0].options.len();
            assert!(options >= 2, "{name}: {options} options");
            for index in 0..options {
                let remove = action(DefinitionField::OptionLabel(index), "remove");
                let label = field(SurfaceField::Definition(
                    0,
                    DefinitionField::OptionLabel(index),
                ));
                assert_eq!(end(remove), content_end, "{name}: option {index}'s ×");
                // The label field starts at the options' left edge, under the LABEL heading.
                assert_eq!(label.x, fields_end + 8.0, "{name}: {index}");
                assert_eq!((label.y, label.height), (remove.y, remove.height));
            }
        }
        // Every row of the panel's controls share top and bottom edges.
        let inspector = RAIL_WIDTH + 1.0..EDITOR_WIDTH;
        let mut rows: Vec<Vec<(String, iced::Rectangle)>> = Vec::new();
        for (control, r) in &rectangles {
            // An Enum's options are a list of their own beside the rows (checked above).
            let beside = kind == Kind::Enum && r.x > fields_end;
            if !inspector.contains(&r.x) || beside {
                continue;
            }
            let overlaps = |row: &Vec<(String, iced::Rectangle)>| {
                row.iter()
                    .any(|(_, o)| r.y < o.y + o.height && o.y < r.y + r.height)
            };
            match rows.iter_mut().find(|row| overlaps(row)) {
                Some(row) => row.push((format!("{control:?}"), *r)),
                None => rows.push(vec![(format!("{control:?}"), *r)]),
            }
        }
        for row in &rows {
            let (first, line) = &row[0];
            for (control, r) in &row[1..] {
                assert_eq!(
                    (r.y, r.y + r.height),
                    (line.y, line.y + line.height),
                    "{name}: {control} and {first} share a row but not its lines"
                );
            }
        }
    }
}

/// Enough options to scroll keep their × on the panel's content edge, and the list runs on
/// into the right inset, where its floating bar draws, rather than keep a gutter of its own.
#[test]
fn a_long_options_list_scrolls_with_its_bar_in_the_inspectors_right_inset() {
    use crate::control_focus::View;
    use crate::drafts::ControlId;
    use iced::advanced::widget::{Id as WidgetId, Operation, Tree, operation::Scrollable};
    use iced::advanced::{Layout, layout};
    use iced::{Rectangle, Vector};
    use qtable_engine::model::{Control as Kind, EnumOption};
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, true));
    let entry = selected(&app, id).unwrap();
    let key = fields(&app, id)[0].key.clone();
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldControl {
            entry: entry.clone(),
            field: key.clone(),
            control: Kind::Enum,
        },
    );
    let mut options = fields(&app, id)[0].options.clone();
    while options.len() < 8 {
        let value_type = fields(&app, id)[0].value_type;
        options.push(EnumOption::next_unused(value_type, &options).unwrap());
    }
    definition(
        &mut app,
        id,
        DefinitionEdit::SetFieldOptions {
            entry,
            field: key,
            options: options.clone(),
        },
    );
    assert_eq!(fields(&app, id)[0].options.len(), 8);
    struct Lists(Vec<(Rectangle, Rectangle)>);
    impl Operation for Lists {
        fn scrollable(
            &mut self,
            _: Option<&WidgetId>,
            bounds: Rectangle,
            content: Rectangle,
            _: Vector,
            _: &mut dyn Scrollable,
        ) {
            self.0.push((bounds, content));
        }
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
    }
    let mut widget =
        super::super::frame::device(&app, app.project().device(id).unwrap().1, View::Track);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&widget);
    let node = widget.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(iced::Size::ZERO, ROOM),
    );
    let mut lists = Lists(Vec::new());
    widget
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut lists);
    let rectangles = crate::control_focus::test_registry::rectangles_in(&mut widget, ROOM);
    drop(widget);
    let inset = f32::from(crate::style::detail::PANEL_INSET);
    let content_end = EDITOR_WIDTH - inset;
    let (list, rows) = lists
        .0
        .iter()
        .find(|(bounds, _)| bounds.x > RAIL_WIDTH && bounds.y > 80.0)
        .copied()
        .unwrap_or_else(|| panic!("no options list among {:?}", lists.0));
    assert!(rows.height > list.height, "8 options overflow {list:?}");
    assert_eq!(
        list.x + list.width,
        EDITOR_WIDTH,
        "the list reaches into the inset"
    );
    assert!(list.height >= 50.0, "two rows and more: {list:?}");
    for index in 0..8 {
        let remove = ControlId::field_action(
            View::Track,
            DraftKey::Surface(
                id,
                SurfaceField::Definition(0, DefinitionField::OptionLabel(index)),
            ),
            "remove",
        );
        let r = rectangles.iter().find(|(c, _)| *c == remove).unwrap().1;
        assert_eq!(r.x + r.width, content_end, "option {index}'s ×");
    }
}
