//! The display of the open editor: which parts a message has and where each comes from, that it
//! follows what is typed, and that the pointer and the keyboard select its parts (decided 2026-12-23).
use super::display::{Part, columns, fit, part, shown};
use super::panel::INNER_WIDTH;
use super::*;
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::typing_tests::{self, Window};
use crate::drafts::ControlId;
use crate::messages::Message;
use crate::style::detail;
use iced::Point;
use iced::keyboard::{Key, key::Named};
use qtable_engine::model::NewDevice;

fn act(app: &mut App, action: Action) {
    let message = crate::device_chain::Action::Surface(action);
    let _ = crate::update::update(app, Message::Device(message));
}

fn define(app: &mut App, id: DeviceId, edit: DefinitionEdit) {
    run_definition(app, id, edit).unwrap();
}

fn type_in(app: &mut App, id: DeviceId, field: SurfaceField, text: &str) {
    act(
        app,
        Action::Draft(DraftKey::Surface(id, field), text.into()),
    );
}

fn enter(app: &mut App, id: DeviceId, field: SurfaceField, text: &str) {
    type_in(app, id, field, text);
    act(app, Action::Submit(DraftKey::Surface(id, field)));
}

/// `/play` with two arguments, under the Target Path `/voice/{box}/` and the Output's `/choir`.
pub(super) fn voice() -> (App, DeviceId) {
    let (mut app, id) = typing_tests::device(NewDevice::Surface);
    if !app.project().device(id).unwrap().1.expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    act(&mut app, Action::AddVariable(id));
    enter(&mut app, id, SurfaceField::VariableName, "box");
    enter(&mut app, id, SurfaceField::Path, "/voice/{box}");
    act(&mut app, Action::Add(id, false));
    enter(&mut app, id, SurfaceField::EntryPath, "/play");
    let entry = selected(&app, id).unwrap();
    for (at, name) in ["Gain", "Loop"].into_iter().enumerate() {
        let add = DefinitionEdit::AddField {
            entry: entry.clone(),
            value_type: FieldType::Float,
        };
        act(&mut app, Action::Definition(id, add));
        let field = SurfaceField::Definition(at, DefinitionField::Name);
        enter(&mut app, id, field, name);
    }
    let main = app.project().main.id;
    let path = ProjectEdit::SetTrackPath {
        track: main,
        path: "/choir".into(),
    };
    app.engine.execute(Command::Edit(path)).unwrap();
    (app, id)
}

fn argument(app: &App, id: DeviceId, at: usize) -> Part {
    let key = selected(app, id).unwrap();
    let found = entry(surface(app, id).unwrap().1, &key).unwrap();
    Part::Argument(entry_fields(&found)[at].key.clone())
}

/// The display as text: each part as sent, then what stands under it.
fn reads(app: &App, id: DeviceId) -> String {
    let pieces = shown(app, id).unwrap().pieces;
    let parts = pieces.iter().map(|p| format!("{}={}", p.text, p.caption));
    parts.collect::<Vec<_>>().join(" ")
}

const VOICE: &str = "/choir=Output /voice/=Target 0={box} /play=own path 0.00=Gain 0.00=Loop";

#[test]
fn each_part_names_where_it_comes_from() {
    let (mut app, id) = voice();
    assert_eq!(reads(&app, id), VOICE);
    // An absolute entry sends its own path alone.
    act(&mut app, Action::ToggleAbsolute(id));
    assert_eq!(reads(&app, id), "/play=own path 0.00=Gain 0.00=Loop");
    // An argument that takes a variable says which, and sends that one's value.
    let Part::Argument(field) = argument(&app, id, 1) else {
        unreachable!()
    };
    let edit = DefinitionEdit::SetFieldVariable {
        entry: selected(&app, id).unwrap(),
        field,
        variable: qtable_engine::edit::FieldVariable::Named("box".into()),
    };
    define(&mut app, id, edit);
    assert_eq!(reads(&app, id), "/play=own path 0.00=Gain 0.0={box}");
}

#[test]
fn typing_rewrites_the_display_before_return() {
    let (mut app, id) = voice();
    let argument = |at, property| SurfaceField::Definition(at, property);
    for (field, text, expected) in [
        (
            SurfaceField::EntryPath,
            "/sing",
            VOICE.replace("/play", "/sing"),
        ),
        (
            SurfaceField::Path,
            "/v/{box}",
            VOICE.replace("/voice/", "/v/"),
        ),
        // A brace not closed yet is still words.
        (
            SurfaceField::Path,
            "/v/{bo",
            VOICE.replace("/voice/=Target 0={box}", "/v/{bo=Target"),
        ),
        (
            argument(0, DefinitionField::Name),
            "Level",
            VOICE.replace("Gain", "Level"),
        ),
        (
            argument(1, DefinitionField::Name),
            "",
            VOICE.replace("Loop", "Arg 2"),
        ),
        // A default isn't what goes out now: the argument holds its value beside it.
        (argument(1, DefinitionField::Default), "0.25", VOICE.into()),
    ] {
        let revision = app.project_revision();
        type_in(&mut app, id, field, text);
        assert_eq!(reads(&app, id), expected, "{field:?}");
        assert_eq!(app.project_revision(), revision, "nothing is entered yet");
        crate::field_focus::cancel(&mut app);
        assert_eq!(reads(&app, id), VOICE, "{field:?} cancelled");
    }
}

/// The whole window with the voice, and its display found by the Delete button above its right end.
struct Editor {
    window: Window,
    id: DeviceId,
}

impl Editor {
    fn new() -> Self {
        let (app, id) = voice();
        let window = Window::new(app).sized(iced::Size::new(2000.0, 900.0));
        Self { window, id }
    }

    fn field(&self, field: SurfaceField) -> ControlId {
        ControlId::field(View::Track, DraftKey::Surface(self.id, field))
    }

    /// The middle of what `part` sends, on the display.
    fn place(&self, part: &Part) -> Point {
        // Delete ends the row above the display, at its right end.
        let owner = ControlOwner::Device(self.id);
        let delete = ControlId::action(View::Track, "target-delete-entry", owner);
        let delete = self.window.bounds(delete);
        let width = INNER_WIDTH;
        let left = delete.x + delete.width - width;
        let row_end = delete.center_y() + detail::INLINE_ROW_HEIGHT / 2.0;
        let top = row_end + detail::CONTROL_GAP;
        let mut x = left + f32::from(detail::PANEL_INSET) + display::LEAD;
        for column in columns(shown(&self.window.app, self.id).unwrap(), width) {
            if column.piece.part == *part {
                return Point::new(x + column.width / 2.0, top + display::PADDING + 9.0);
            }
            x += column.width + column.piece.gap();
        }
        panic!("{part:?} isn't on the display");
    }

    fn shows(&self, field: SurfaceField) -> bool {
        let mut widget = crate::view::view(&self.window.app);
        let size = iced::Size::new(2000.0, 900.0);
        crate::control_focus::test_registry::rectangles_in(&mut widget, size)
            .iter()
            .any(|(control, _)| *control == self.field(field))
    }

    fn part(&self) -> Part {
        part(&self.window.app, self.id).unwrap()
    }
}

#[test]
fn a_click_on_a_part_shows_what_can_be_changed_about_it() {
    let mut editor = Editor::new();
    let name = |at| SurfaceField::Definition(at, DefinitionField::Name);
    let first = argument(&editor.window.app, editor.id, 0);
    for (part, path, names) in [
        (Part::Own, true, [false, false]),
        (first, false, [true, false]),
        (Part::Above(0), false, [false, false]),
        (
            argument(&editor.window.app, editor.id, 1),
            false,
            [false, true],
        ),
        (Part::Target(1), false, [false, false]),
        (Part::Target(0), false, [false, false]),
    ] {
        let place = editor.place(&part);
        editor.window.click(place);
        assert_eq!(editor.part(), part);
        assert_eq!(editor.shows(SurfaceField::EntryPath), path, "{part:?}");
        assert_eq!([0, 1].map(|at| editor.shows(name(at))), names, "{part:?}");
        let shown = shown(&editor.window.app, editor.id).unwrap();
        let surface = surface(&editor.window.app, editor.id).unwrap().1;
        let said = display::about(surface, &shown, &part);
        let elsewhere = matches!(part, Part::Above(_) | Part::Target(_));
        assert_eq!(said.is_some(), elsewhere, "{part:?}: {said:?}");
    }
}

#[test]
fn left_and_right_move_along_the_parts_and_return_types_in_one() {
    let mut editor = Editor::new();
    let app = &editor.window.app;
    let (gain, looped) = (argument(app, editor.id, 0), argument(app, editor.id, 1));
    editor.window.click(editor.place(&Part::Own));
    let left = Key::Named(Named::ArrowLeft);
    let right = Key::Named(Named::ArrowRight);
    for (key, expected) in [
        (&right, &gain),
        (&right, &looped),
        (&right, &looped),
        (&left, &gain),
        (&left, &Part::Own),
        (&left, &Part::Target(1)),
        (&left, &Part::Target(0)),
        (&left, &Part::Above(0)),
        (&left, &Part::Above(0)),
    ] {
        editor.window.key(key.clone());
        assert_eq!(editor.part(), *expected);
    }
    // A part from elsewhere has no field here: Return does nothing.
    editor.window.key(Key::Named(Named::Enter));
    editor.window.type_text("x");
    assert!(editor.window.app.drafts.values.is_empty());
    for _ in 0..3 {
        editor.window.key(right.clone());
    }
    assert_eq!(editor.part(), Part::Own);
    editor.window.key(Key::Named(Named::Enter));
    editor.window.type_text("/x");
    assert_eq!(
        editor.window.app.drafts.values[&DraftKey::Surface(editor.id, SurfaceField::EntryPath)],
        "/x/play"
    );
    // While typing, Left is the caret's; Escape goes back to the part.
    editor.window.key(left.clone());
    assert_eq!(editor.part(), Part::Own);
    editor.window.key(Key::Named(Named::Escape));
    assert_eq!(reads(&editor.window.app, editor.id), VOICE);
    editor.window.key(left);
    assert_eq!(editor.part(), Part::Target(1));
}

/// A new event or parameter opens on its own path, ready to be typed over; a new argument on itself.
#[test]
fn a_new_entry_opens_with_its_path_ready_to_type() {
    for (button, stand_in) in [
        ("target-add-event", "/event"),
        ("target-add-parameter", "/param"),
    ] {
        let mut editor = Editor::new();
        let id = editor.id;
        let add = ControlId::action(View::Track, button, ControlOwner::Device(id));
        editor.window.click(editor.window.bounds(add).center());
        assert_eq!(editor.part(), Part::Own);
        assert!(reads(&editor.window.app, id).contains(&format!(" {stand_in}=own path")));
        editor.window.type_text("/new");
        editor.window.key(Key::Named(Named::Enter));
        let app = &mut editor.window.app;
        let key = selected(app, id).unwrap();
        let found = entry(surface(app, id).unwrap().1, &key).unwrap();
        assert_eq!(*entry_path(&found), OscAddress::Relative("/new".into()));
        let new = DefinitionEdit::AddField {
            entry: key,
            value_type: FieldType::Float,
        };
        act(app, Action::Definition(id, new));
        assert!(matches!(editor.part(), Part::Argument(_)));
    }
}

/// Up and Down keep their job, and a face control that was clicked keeps Left and Right from the display.
#[test]
fn the_display_takes_no_key_that_is_another_controls() {
    let mut editor = Editor::new();
    act(&mut editor.window.app, Action::Add(editor.id, false));
    let second = selected(&editor.window.app, editor.id);
    editor.window.key(Key::Named(Named::ArrowUp));
    assert_ne!(selected(&editor.window.app, editor.id), second);
    let gain = argument(&editor.window.app, editor.id, 0);
    // A slider leaves Right alone, where a number box would take it for its caret.
    let (entry, field) = edited_field(&editor.window.app, editor.id).unwrap();
    let slider = DefinitionEdit::SetFieldControl {
        entry,
        field,
        control: FieldControl::Slider,
    };
    define(&mut editor.window.app, editor.id, slider);
    let face = editor.field(SurfaceField::Face(false, 0, 0));
    editor.window.click(editor.window.bounds(face).center());
    assert_eq!(editor.part(), gain);
    editor.window.key(Key::Named(Named::ArrowRight));
    assert_eq!(editor.part(), gain);
}

/// A press on a control of the face shows its argument in the panel: what was typed there lands first, and
/// what the set refuses says so and is given up, as on a press on a pad.
#[test]
fn a_press_on_the_face_keeps_what_was_typed_in_the_panel() {
    let kinds = [
        FieldControl::Slider,
        FieldControl::Dial,
        FieldControl::NumberBox,
    ];
    let min = SurfaceField::Definition(0, DefinitionField::Min);
    let name = SurfaceField::Definition(0, DefinitionField::Name);
    for kind in kinds {
        for (field, text, refused) in [
            (name, "Level", false),
            (SurfaceField::EntryPath, "/sing", false),
            (min, "-1", false),
            (min, "nonsense", true),
        ] {
            let what = format!("{kind:?}, {field:?} {text}");
            let mut editor = Editor::new();
            let (app, id) = (&mut editor.window.app, editor.id);
            let first = argument(app, id, 0);
            let (Part::Argument(typed_in), Part::Argument(second)) =
                (first.clone(), argument(app, id, 1))
            else {
                unreachable!()
            };
            let entry = selected(app, id).unwrap();
            let control = DefinitionEdit::SetFieldControl {
                entry: entry.clone(),
                field: second.clone(),
                control: kind,
            };
            define(app, id, control);
            // Min takes typing only while there is a range.
            let ranged = DefinitionEdit::SetFieldRange {
                entry: entry.clone(),
                field: typed_in,
                range: Some([0.0, 10.0]),
            };
            define(app, id, ranged);
            let part = match field {
                SurfaceField::EntryPath => Part::Own,
                _ => first,
            };
            act(app, Action::SelectPart(id, part));
            let before = app.project_revision();
            // Typed for real, in place of what the field held, so that it has the keyboard at the press.
            let input = DraftKey::Surface(id, field).input_id();
            let focus = iced::widget::operation::focus(input.clone());
            let whole = focus.chain(iced::widget::operation::select_all(input));
            editor.window.task(whole);
            editor.window.type_text(text);
            let typed = DraftKey::Surface(id, field);
            assert_eq!(editor.window.app.pending_field, Some(typed), "{what}");
            assert_eq!(editor.window.app.drafts.values[&typed], text, "{what}");
            let face = editor.field(SurfaceField::Face(false, 0, 1));
            editor.window.click(editor.window.bounds(face).center());
            let app = &editor.window.app;
            assert_eq!(editor.part(), Part::Argument(second), "{what}");
            assert_eq!(app.pending_field, None, "{what}");
            assert!(app.drafts.values.is_empty(), "{what}");
            let steps = app.project_revision() - before;
            assert_eq!(steps, u64::from(!refused), "{what}");
            let said = app.status.message();
            assert_eq!(said.is_some(), refused, "{what}: {said:?}");
            let shown =
                &entry_fields(&super::entry(surface(app, id).unwrap().1, &entry).unwrap())[0];
            match (field, refused) {
                (SurfaceField::EntryPath, _) => assert!(reads(app, id).contains(" /sing=own path")),
                (_, true) => assert_eq!(shown.range, Some([0.0, 10.0]), "{what}"),
                (f, _) if f == name => assert_eq!(shown.name, "Level"),
                _ => assert_eq!(shown.range.map(|r| r[0]), Some(-1.0), "{what}"),
            }
        }
    }
}

/// Every control of the rail and the panel hands Left, Right and Return back to the display, once a field
/// has let go of the keyboard; a pad keeps them, as a slider does.
#[test]
fn a_clicked_field_or_button_leaves_the_display_its_keys() {
    let right = Key::Named(Named::ArrowRight);
    let enter = Key::Named(Named::Enter);
    let definition = |property| SurfaceField::Definition(0, property);
    let fields = [
        definition(DefinitionField::Name),
        definition(DefinitionField::Min),
        definition(DefinitionField::Default),
        SurfaceField::Path,
    ];
    for field in fields {
        for ending in [Named::Enter, Named::Escape] {
            let what = format!("{field:?}, {ending:?}");
            let mut editor = Editor::new();
            let (app, id) = (&mut editor.window.app, editor.id);
            let (first, second) = (argument(app, id, 0), argument(app, id, 1));
            act(app, Action::SelectPart(id, first.clone()));
            let ranged = DefinitionEdit::SetFieldRange {
                entry: selected(app, id).unwrap(),
                field: edited_field(app, id).unwrap().1,
                range: Some([0.0, 1.0]),
            };
            define(app, id, ranged);
            let clicked = editor.field(field);
            let at = editor.window.bounds(clicked).center();
            editor.window.click(at);
            assert!(editor.window.app.control_focus.has(clicked), "{what}");
            editor.window.key(Key::Named(ending));
            assert_eq!(editor.part(), first, "{what}");
            editor.window.key(right.clone());
            assert_eq!(editor.part(), second, "{what}");
        }
    }
    // The Range switch: clicked, it is not pressed again by Return, which types in the name.
    let mut editor = Editor::new();
    let (app, id) = (&mut editor.window.app, editor.id);
    let first = argument(app, id, 0);
    act(app, Action::SelectPart(id, first));
    let min = DraftKey::Surface(id, definition(DefinitionField::Min));
    let range = ControlId::field_action(View::Track, min, "range");
    editor.window.click(editor.window.bounds(range).center());
    let steps = editor.window.app.project_revision();
    editor.window.key(enter.clone());
    editor.window.type_text("x");
    assert_eq!(editor.window.app.project_revision(), steps);
    let name = DraftKey::Surface(id, definition(DefinitionField::Name));
    assert_eq!(editor.window.app.drafts.values[&name], "xGain");
    // A dropdown closed without a choice stays selected, and lets the keys by as well.
    let mut editor = Editor::new();
    let first = argument(&editor.window.app, editor.id, 0);
    act(&mut editor.window.app, Action::SelectPart(editor.id, first));
    let name = DraftKey::Surface(editor.id, definition(DefinitionField::Name));
    let kind = ControlId::field_action(View::Track, name, "type");
    editor.window.click(editor.window.bounds(kind).center());
    editor.window.key(Key::Named(Named::Escape));
    assert!(editor.window.app.control_focus.has(kind));
    editor.window.key(right.clone());
    assert_eq!(editor.part(), argument(&editor.window.app, editor.id, 1));
    // The pad of the entry shown keeps the keys: Return fires it, and Right moves nothing.
    let mut editor = Editor::new();
    let (app, id) = (&mut editor.window.app, editor.id);
    act(app, Action::SelectPart(id, Part::Own));
    let face = DraftKey::Surface(id, SurfaceField::Face(false, 0, 0));
    editor
        .window
        .app
        .control_focus
        .claim(ControlId::field_action(View::Track, face, "fire"));
    editor.window.key(right);
    assert_eq!(editor.part(), Part::Own);
    editor.window.key(enter);
    editor.window.type_text("x");
    assert!(editor.window.app.drafts.values.is_empty());
}

/// Undo passes an open list, and can put another argument, with the same options and the same one chosen,
/// in the panel under it: the list closes, and Return retypes nothing.
#[test]
fn an_undo_that_changes_the_argument_closes_its_open_dropdown() {
    let mut editor = Editor::new();
    let id = editor.id;
    let add = DefinitionEdit::AddField {
        entry: selected(&editor.window.app, id).unwrap(),
        value_type: FieldType::Float,
    };
    act(&mut editor.window.app, Action::Definition(id, add));
    let third = argument(&editor.window.app, id, 2);
    assert_eq!(editor.part(), third);
    let name = SurfaceField::Definition(2, DefinitionField::Name);
    let kind = ControlId::field_action(View::Track, DraftKey::Surface(id, name), "type");
    editor.window.click(editor.window.bounds(kind).center());
    assert!(editor.window.covered(), "the list is open");
    // Off the control, so that no tooltip shows either.
    editor.window.cursor = Point::ORIGIN;
    let z = Key::Character("z".into());
    editor.window.chord(z, iced::keyboard::Modifiers::COMMAND);
    assert_eq!(editor.part(), argument(&editor.window.app, id, 0));
    assert!(!editor.window.covered(), "it closed");
    let steps = editor.window.app.project_revision();
    editor.window.key(Key::Named(Named::ArrowDown));
    editor.window.key(Key::Named(Named::Enter));
    assert_eq!(editor.window.app.project_revision(), steps);
}

/// Each part says in the Info View where it comes from and where to change it.
#[test]
fn the_info_view_reads_by_the_part_under_the_pointer() {
    use crate::info::Id;
    let mut editor = Editor::new();
    let (app, id) = (&mut editor.window.app, editor.id);
    let track = app.project().device(id).unwrap().0.id;
    let path = ProjectEdit::SetTrackPath {
        track,
        path: "/kick".into(),
    };
    app.engine.execute(Command::Edit(path)).unwrap();
    let gain = argument(app, id, 0);
    for (part, caption, help) in [
        (Part::Above(0), "Output", Id::SurfacePartOutput),
        (Part::Above(1), "Track", Id::SurfacePartAbove),
        (Part::Target(0), "Target", Id::SurfacePartTarget),
        (Part::Target(1), "{box}", Id::SurfacePartTarget),
        (Part::Own, "own path", Id::SurfaceEntryPath),
        (gain, "Gain", Id::SurfacePartArgument),
    ] {
        let pieces = shown(&editor.window.app, id).unwrap().pieces;
        let piece = pieces.iter().find(|p| p.part == part).unwrap();
        assert_eq!(piece.caption, caption);
        let position = editor.place(&part);
        editor.window.cursor = position;
        let moved = iced::mouse::Event::CursorMoved { position };
        editor.window.event(iced::Event::Mouse(moved));
        assert_eq!(editor.window.app.info.id(), help, "{part:?}");
    }
}

/// Every text the window draws, in the order it holds them.
fn texts(window: &mut Window) -> Vec<String> {
    struct Texts(Vec<String>);
    impl iced::advanced::widget::Operation for Texts {
        fn traverse(
            &mut self,
            children: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation),
        ) {
            children(self);
        }
        fn text(&mut self, _: Option<&iced::widget::Id>, _: iced::Rectangle, text: &str) {
            self.0.push(text.to_owned());
        }
    }
    let mut texts = Texts(vec![]);
    window.operate(&mut texts);
    texts.0
}

/// An event's Toggle sends nothing by itself, so it doesn't say what Off and On send (decided 2026-12-23).
#[test]
fn a_toggle_says_what_it_sends_and_an_events_that_the_pad_sends_it() {
    for (event, value_type, expected) in [
        (
            true,
            FieldType::Int,
            "Sends 0 or 1. The pad sends the one chosen.",
        ),
        (
            true,
            FieldType::Bool,
            "Sends false or true. The pad sends the one chosen.",
        ),
        (false, FieldType::Int, "Off sends 0. On sends 1."),
        (false, FieldType::Bool, "Off sends false. On sends true."),
    ] {
        let mut editor = Editor::new();
        let id = editor.id;
        if !event {
            act(&mut editor.window.app, Action::Add(id, true));
            let part = argument(&editor.window.app, id, 0);
            act(&mut editor.window.app, Action::SelectPart(id, part));
        }
        let app = &mut editor.window.app;
        let (entry, field) = edited_field(app, id).unwrap();
        let kind = DefinitionEdit::SetFieldType {
            entry: entry.clone(),
            field: field.clone(),
            value_type,
        };
        define(app, id, kind);
        let toggle = DefinitionEdit::SetFieldControl {
            entry,
            field,
            control: FieldControl::Toggle,
        };
        let edit = ProjectEdit::edit_definition_of(app.project(), id, toggle).unwrap();
        let _ = app.engine.execute(Command::Edit(edit));
        let said: Vec<String> = texts(&mut editor.window)
            .into_iter()
            .filter(|text| text.contains("ends ") && text.ends_with('.'))
            .collect();
        assert_eq!(said, [expected], "event {event}, {value_type:?}");
    }
}

/// Delete removes the entry whichever part is selected, as it did with an argument's tab.
#[test]
fn delete_with_a_part_selected_removes_the_entry() {
    let mut editor = Editor::new();
    editor.window.click(editor.place(&Part::Own));
    editor.window.key(Key::Named(Named::Delete));
    assert!(surface_keys(&editor.window.app, editor.id).is_empty());
}

#[test]
fn a_part_the_address_loses_hands_back_to_the_first_argument() {
    let (mut app, id) = voice();
    let gain = argument(&app, id, 0);
    act(&mut app, Action::SelectPart(id, Part::Target(1)));
    enter(&mut app, id, SurfaceField::Path, "/voice");
    assert_eq!(part(&app, id), Some(gain));
    act(&mut app, Action::SelectPart(id, Part::Above(0)));
    act(&mut app, Action::ToggleAbsolute(id));
    assert_eq!(part(&app, id), Some(argument(&app, id, 0)));
}

#[test]
fn a_long_message_gives_up_the_front_of_its_address_and_keeps_its_arguments() {
    let (app, id) = voice();
    let pieces = shown(&app, id).unwrap().pieces;
    let texts = |budget: f32| -> Vec<String> {
        let columns = fit(pieces.clone(), budget);
        let gaps: f32 = columns.iter().map(|c| c.piece.gap()).sum();
        let gaps = gaps - columns.last().unwrap().piece.gap();
        let width = columns.iter().map(|c| c.width).sum::<f32>() + gaps;
        assert!(width <= budget, "{width} in {budget}");
        columns.into_iter().map(|c| c.piece.text).collect()
    };
    let whole = texts(1000.0);
    assert_eq!(whole, ["/choir", "/voice/", "0", "/play", "0.00", "0.00"]);
    // Every narrower display keeps a tail of the one before, behind one `…`.
    let mut seen = vec![whole.clone()];
    for budget in (150..300).rev() {
        let now = texts(budget as f32);
        assert_eq!(
            now[now.len() - 2..],
            whole[4..],
            "{budget}: the arguments stay"
        );
        if Some(&now) != seen.last() {
            seen.push(now);
        }
    }
    let expected: Vec<Vec<&str>> = vec![
        vec!["/choir", "/voice/", "0", "/play", "0.00", "0.00"],
        vec!["…", "/voice/", "0", "/play", "0.00", "0.00"],
        vec!["…", "0", "/play", "0.00", "0.00"],
        vec!["…", "/play", "0.00", "0.00"],
    ];
    assert_eq!(seen[..4], expected[..]);
}

/// Sixteen arguments with long names and values, the most a message holds, still fit the display.
#[test]
fn the_most_arguments_share_the_display_evenly() {
    let (mut app, id) = voice();
    let entry = selected(&app, id).unwrap();
    for at in 2..FieldDef::MAX_ARGUMENTS {
        let add = DefinitionEdit::AddField {
            entry: entry.clone(),
            value_type: FieldType::Float,
        };
        act(&mut app, Action::Definition(id, add));
        let name = SurfaceField::Definition(at, DefinitionField::Name);
        enter(&mut app, id, name, "A long name");
        let default = SurfaceField::Definition(at, DefinitionField::Default);
        enter(&mut app, id, default, "0.123456");
    }
    let width = INNER_WIDTH;
    let columns = columns(shown(&app, id).unwrap(), width);
    let room = width - 2.0 * f32::from(detail::PANEL_INSET) - display::LEAD;
    let total: f32 = columns.iter().map(|c| c.width + c.piece.gap()).sum();
    assert!(total <= room + columns.last().unwrap().piece.gap());
    let arguments = columns
        .iter()
        .filter(|c| matches!(c.piece.part, Part::Argument(_)));
    let widths: Vec<f32> = arguments.map(|c| c.width).collect();
    assert_eq!(widths.len(), FieldDef::MAX_ARGUMENTS);
    assert!(widths.iter().all(|w| *w >= 15.0), "{widths:?}");
}

/// With the editor open the add buttons stand where the closed face has its line.
#[test]
fn the_add_buttons_take_the_lines_place_under_the_open_face() {
    let editor = Editor::new();
    let add = |name| {
        let owner = ControlOwner::Device(editor.id);
        editor
            .window
            .bounds(ControlId::action(View::Track, name, owner))
    };
    let (event, parameter, variable) = (
        add("target-add-event"),
        add("target-add-parameter"),
        add("target-add-variable"),
    );
    let face = editor
        .window
        .bounds(editor.field(SurfaceField::Variable(0)));
    assert!(event.x <= face.x && event.y >= face.y + face.height);
    assert_eq!(event.height, message::HEIGHT);
    assert!(event.x + event.width < parameter.x && parameter.x + parameter.width < variable.x);
    assert_eq!((event.y, event.y), (parameter.y, variable.y));
    let mut editor = editor;
    let before = surface_keys(&editor.window.app, editor.id).len();
    editor.window.click(parameter.center());
    assert_eq!(
        surface_keys(&editor.window.app, editor.id).len(),
        before + 1
    );
}

/// Pictures of the open editor with no window: `QTABLE_FACE_PICTURES=<folder> cargo test -p
/// qtable-gui --features dev-hooks editor_pictures -- --ignored`.
#[test]
#[ignore = "writes pictures into QTABLE_FACE_PICTURES"]
fn editor_pictures() {
    use super::message_tests::picture;
    let folder = std::env::var("QTABLE_FACE_PICTURES").expect("a folder");
    let folder = std::path::Path::new(&folder);
    let (mut app, id) = voice();
    for (name, part) in [
        ("voice-own-path", Part::Own),
        ("voice-output", Part::Above(0)),
        ("voice-target", Part::Target(0)),
        ("voice-variable", Part::Target(1)),
        ("voice-argument", argument(&app, id, 0)),
    ] {
        act(&mut app, Action::SelectPart(id, part));
        picture(&app, id, folder, name);
    }
    let entry = selected(&app, id).unwrap();
    for control in [
        FieldControl::Dial,
        FieldControl::NumberBox,
        FieldControl::Toggle,
        FieldControl::Enum,
    ] {
        let add = DefinitionEdit::AddField {
            entry: entry.clone(),
            value_type: FieldType::Float,
        };
        act(&mut app, Action::Definition(id, add));
        let (_, field) = edited_field(&app, id).unwrap();
        let entry = entry.clone();
        let set = DefinitionEdit::SetFieldControl {
            entry,
            field,
            control,
        };
        act(&mut app, Action::Definition(id, set));
    }
    picture(&app, id, folder, "voice-enum");
    act(&mut app, Action::Add(id, true));
    picture(&app, id, folder, "new-parameter");
    enter(
        &mut app,
        id,
        SurfaceField::Path,
        "/a/rather/long/target/path/for/{box}/of/many",
    );
    act(&mut app, Action::Select(id, entry));
    act(&mut app, Action::SelectPart(id, Part::Above(0)));
    picture(&app, id, folder, "voice-long");
    clear_entry(&mut app, id);
    picture(&app, id, folder, "voice-list-long");
    let (mut app, id) = super::message_tests::track_preset();
    crate::device_chain::press_fold(&mut app, id);
    picture(&app, id, folder, "track-list");
    let variable = surface(&app, id).unwrap().1.variables()[0].key.clone();
    act(&mut app, Action::SelectVariable(id, variable));
    picture(&app, id, folder, "track-variable");
    for (entry, field) in [
        ("volume", "volume"),
        ("mute", "on"),
        ("volume", "track"),
        ("send", "send"),
    ] {
        let entry = EntryKey(entry.into());
        let field = qtable_engine::model::FieldKey(field.into());
        act(&mut app, Action::Select(id, entry.clone()));
        act(
            &mut app,
            Action::SelectPart(id, Part::Argument(field.clone())),
        );
        picture(&app, id, folder, &format!("track-{}-{}", entry.0, field.0));
    }
    super::shared_tests::linked(&mut app, id);
    picture(&app, id, folder, "track-shared");
    let (mut app, id) = typing_tests::device(NewDevice::Surface);
    if !app.project().device(id).unwrap().1.expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    picture(&app, id, folder, "empty");
}
