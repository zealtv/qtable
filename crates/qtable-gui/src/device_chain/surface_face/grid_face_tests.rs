//! The keys that step a variable, the list that stands open, and drags across modules of one row and of
//! both, through the real face in a retained widget tree.
use super::reorder_drag::{drag, input, moved};
use super::*;
use crate::device_chain::surface_face::grid::{self, Cell};
use crate::style::detail;
use qtable_engine::edit::SurfaceEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{PathValue, TARGET_PATH, VariableValues};

/// A closed Surface with variables of these values, and nothing else.
fn variables(values: &[&str]) -> (App, DeviceId) {
    let (mut app, id) = app();
    for (index, values) in values.iter().enumerate() {
        let add = SurfaceEdit::AddVariable {
            name: format!("v{index}"),
            values: VariableValues::parse(values).unwrap(),
        };
        run(&mut app, edit(id, add)).unwrap();
    }
    crate::device_chain::press_fold(&mut app, id);
    (app, id)
}

fn number(id: DeviceId, index: usize) -> ControlId {
    ControlId::field(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Variable(index)),
    )
}

fn value(app: &App, id: DeviceId, index: usize) -> PathValue {
    surface(app, id).unwrap().1.variables()[index].current()
}

/// The middle of a variable's `−` and `+`, by where its number stands.
fn keys(app: &App, id: DeviceId, index: usize) -> [Point; 2] {
    let number = Interaction::bounds(app, id, number(id, index));
    if number.width > 100.0 {
        // Under it, side by side.
        let y = number.y + number.height + 4.0 + 22.0;
        return [26.0, 84.0].map(|x| Point::new(number.x + x, y));
    }
    let y = number.center_y();
    [
        Point::new(number.x - 3.0 - 12.0, y),
        Point::new(number.x + number.width + 3.0 + 12.0, y),
    ]
}

fn click(interaction: &mut Interaction, app: &mut App, id: DeviceId, point: Point) {
    interaction.clock.advance(Duration::from_millis(400));
    drag(interaction, app, id, point, &[]);
}

fn undo_steps(app: &mut App) -> usize {
    let mut steps = 0;
    while app.engine.can_undo() {
        app.engine.execute(Command::Undo).unwrap();
        steps += 1;
    }
    for _ in 0..steps {
        app.engine.execute(Command::Redo).unwrap();
    }
    steps
}

#[test]
fn the_keys_step_a_variable_by_one_value_and_one_undo_each_and_send_nothing() {
    // Alone it stands on both rows, its keys under its number; of two each has a row.
    for values in [&["0..3"][..], &["0..3", "5..9"]] {
        let (mut app, id) = variables(values);
        let receiver = receiver(&mut app);
        let before = undo_steps(&mut app);
        let [down, up] = keys(&app, id, 0);
        let mut interaction = Interaction::new();
        click(&mut interaction, &mut app, id, up);
        assert_eq!(value(&app, id, 0), PathValue::Int(1), "{values:?}");
        assert!(
            app.control_focus.has(number(id, 0)),
            "the number has the keys"
        );
        click(&mut interaction, &mut app, id, up);
        assert_eq!(value(&app, id, 0), PathValue::Int(2));
        click(&mut interaction, &mut app, id, down);
        assert_eq!(value(&app, id, 0), PathValue::Int(1));
        assert_eq!(undo_steps(&mut app), before + 3);
        app.engine.execute(Command::Undo).unwrap();
        assert_eq!(value(&app, id, 0), PathValue::Int(2), "one step back");
        no_send(&receiver);
    }
}

#[test]
fn a_key_at_the_last_value_takes_the_press_and_steps_no_further() {
    let (mut app, id) = variables(&["0..1"]);
    let [down, up] = keys(&app, id, 0);
    let before = undo_steps(&mut app);
    let mut interaction = Interaction::new();
    click(&mut interaction, &mut app, id, down);
    assert_eq!(value(&app, id, 0), PathValue::Int(0));
    assert_eq!(undo_steps(&mut app), before);
    assert!(app.control_focus.has(number(id, 0)));
    for _ in 0..3 {
        click(&mut interaction, &mut app, id, up);
        assert_eq!(value(&app, id, 0), PathValue::Int(1));
    }
    assert_eq!(undo_steps(&mut app), before + 1);
    // Up on the keyboard goes the way `+` does, and Down the way `−` does.
    let press = |named| key(keyboard::Key::Named(named), None, keyboard::Modifiers::NONE);
    let arrow = press(keyboard::key::Named::ArrowDown);
    input(&mut interaction, &mut app, id, arrow, down);
    let enter = press(keyboard::key::Named::Enter);
    input(&mut interaction, &mut app, id, enter, down);
    assert_eq!(value(&app, id, 0), PathValue::Int(0));
}

#[test]
fn a_number_being_typed_lands_before_a_key_steps_it() {
    let (mut app, id) = variables(&["0..9"]);
    let [_, up] = keys(&app, id, 0);
    let field = FaceField {
        device: id,
        entry: EntryKey(TARGET_PATH.into()),
        field: surface(&app, id).unwrap().1.variables()[0].field_key(),
        parameter: true,
    };
    act(&mut app, Action::Exact(field, "6".into()));
    click(&mut Interaction::new(), &mut app, id, up);
    assert_eq!(value(&app, id, 0), PathValue::Int(7));
}

#[test]
fn a_refused_number_goes_with_its_error_when_a_key_steps() {
    for (typed, entered, times) in [("abc", false, 1), ("-", true, 1), ("abc", true, 4)] {
        let case = format!("{typed}, Return {entered}, {times} times before");
        let (mut app, id) = variables(&["0..3"]);
        let [_, up] = keys(&app, id, 0);
        let mut interaction = Interaction::new();
        // The last case starts at the last value, where the key steps no further.
        for _ in 1..times {
            click(&mut interaction, &mut app, id, up);
        }
        let field = FaceField {
            device: id,
            entry: EntryKey(TARGET_PATH.into()),
            field: surface(&app, id).unwrap().1.variables()[0].field_key(),
            parameter: true,
        };
        act(&mut app, Action::Exact(field.clone(), typed.into()));
        if entered {
            act(&mut app, Action::CommitExact(field));
            assert!(app.device_chain.face.error, "{case}");
        }
        click(&mut interaction, &mut app, id, up);
        assert_eq!(value(&app, id, 0), PathValue::Int(times.min(3)), "{case}");
        assert_eq!(app.device_chain.face.exact, None, "{case}");
        assert!(!app.device_chain.face.error, "{case}");
        assert_eq!(app.status.message(), None, "{case}");
    }
}

#[test]
fn while_map_mode_picks_the_keys_do_nothing_and_with_the_device_off_they_still_step() {
    let (mut app, id) = variables(&["0..3"]);
    let [_, up] = keys(&app, id, 0);
    app.map_mode.on = true;
    click(&mut Interaction::new(), &mut app, id, up);
    assert_eq!(value(&app, id, 0), PathValue::Int(0));
    app.map_mode.on = false;
    crate::detail_switch::capture(&mut app, "device-off");
    click(&mut Interaction::new(), &mut app, id, up);
    assert_eq!(value(&app, id, 0), PathValue::Int(1));
}

/// The middle of the list's row at `slot`, of the six in sight.
fn row(app: &App, id: DeviceId, control: ControlId, slot: usize) -> Point {
    let list = Interaction::bounds(app, id, control);
    let height = (list.height - 2.0) / 6.0;
    let y = list.y + 1.0 + height * (slot as f32 + 0.5);
    Point::new(list.center_x(), y)
}

#[test]
fn a_variable_of_names_alone_is_a_list_that_a_click_an_arrow_and_the_wheel_work() {
    let (mut app, id) = variables(&["a, b, c, d, e, f, g, h"]);
    let receiver = receiver(&mut app);
    let list = number(id, 0);
    assert_eq!(
        Interaction::bounds(&app, id, list).size(),
        Size::new(110.0, 101.0)
    );
    let name = |name: &str| PathValue::String(name.into());
    let mut interaction = Interaction::new();
    let at = |app: &App, slot| row(app, id, list, slot);
    let point = at(&app, 3);
    click(&mut interaction, &mut app, id, point);
    assert_eq!(value(&app, id, 0), name("d"));
    let arrow = |named| key(keyboard::Key::Named(named), None, keyboard::Modifiers::NONE);
    let mut press = |app: &mut App, named, times: usize| {
        for _ in 0..times {
            interaction.step(app, id, arrow(named), point);
        }
    };
    press(&mut app, keyboard::key::Named::ArrowUp, 1);
    assert_eq!(value(&app, id, 0), name("c"));
    press(&mut app, keyboard::key::Named::ArrowUp, 5);
    assert_eq!(value(&app, id, 0), name("a"), "it stops at the first");
    press(&mut app, keyboard::key::Named::ArrowDown, 9);
    assert_eq!(value(&app, id, 0), name("h"), "and at the last");
    // The last is in sight, so the first row now shows `c`; two rows up the wheel shows `a` there.
    let top = at(&app, 0);
    let wheel = Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Lines { x: 0.0, y: 2.0 },
    });
    interaction.step(&mut app, id, wheel, top);
    click(&mut interaction, &mut app, id, top);
    assert_eq!(value(&app, id, 0), name("a"));
    click(&mut interaction, &mut app, id, top);
    assert_eq!(value(&app, id, 0), name("a"));
    no_send(&receiver);
}

/// A closed Surface with one parameter, an Enum of four options, which stands as an open list.
fn enum_list() -> (App, DeviceId) {
    let (mut app, id, field) = fixture(Control::Enum, true, true);
    let other = surface_keys(&app, id)
        .into_iter()
        .find(|key| *key != field.entry);
    act(&mut app, Action::RemoveEntry(id, other.unwrap()));
    // The first is the argument's default.
    let names = ["One", "Two", "Three", "Four"];
    let option = |name: &&str| qtable_engine::model::EnumOption {
        label: (*name).into(),
        value: OscArgument::String((*name).into()),
    };
    let options = DefinitionEdit::SetFieldOptions {
        entry: field.entry,
        field: field.field,
        options: names.iter().map(option).collect(),
    };
    definition(&mut app, id, options);
    crate::device_chain::press_fold(&mut app, id);
    (app, id)
}

#[test]
fn a_parameters_list_sends_once_for_each_choice_and_nothing_for_the_chosen_row() {
    let (mut app, id) = enum_list();
    let receiver = receiver(&mut app);
    let list = control(id, true);
    assert_eq!(Interaction::bounds(&app, id, list).height, 101.0);
    let mut interaction = Interaction::new();
    let third = row(&app, id, list, 2);
    click(&mut interaction, &mut app, id, third);
    assert_eq!(held(&app, id, 0, 0), Some(2.0));
    one_send(&receiver);
    let sets = |messages: Vec<Message>| {
        let set = |message: &Message| {
            matches!(
                message,
                Message::Device(crate::device_chain::Action::Surface(Action::Value(..)))
            )
        };
        messages.iter().any(set)
    };
    // The chosen row sets nothing at all.
    assert!(!sets(interaction.step(&mut app, id, button(true), third)));
    interaction.step(&mut app, id, button(false), third);
    no_send(&receiver);
    let down = keyboard::Key::Named(keyboard::key::Named::ArrowDown);
    let down = key(down, None, keyboard::Modifiers::NONE);
    interaction.step(&mut app, id, down.clone(), third);
    assert_eq!(held(&app, id, 0, 0), Some(3.0));
    one_send(&receiver);
    // At the last one the arrow is taken and nothing changes, and below it there is no row.
    assert!(!sets(interaction.step(&mut app, id, down, third)));
    let empty = row(&app, id, list, 5);
    click(&mut interaction, &mut app, id, empty);
    assert_eq!(held(&app, id, 0, 0), Some(3.0));
    no_send(&receiver);
}

/// An open Surface with these parameters, each one Slider, by path.
fn sliders(paths: &[&str]) -> (App, DeviceId) {
    let (mut app, id) = app();
    for path in paths {
        act(&mut app, Action::Add(id, true));
        let key = selected(&app, id).unwrap();
        let path = OscAddress::Absolute((*path).into());
        definition(&mut app, id, DefinitionEdit::SetEntryPath { key, path });
    }
    (app, id)
}

/// The modules of an open face, in order: the last segment of each parameter's path, its place under
/// its heading, and where it stands.
fn modules(app: &App, id: DeviceId) -> Vec<(String, grid::Place, Rectangle)> {
    let (_, view) = surface(app, id).unwrap();
    let step = detail::DEVICE_CELL_WIDTH + detail::CONTROL_GAP;
    let left = super::super::super::view::EDITOR_WIDTH + 1.0 + detail::DEVICE_BODY_INSET;
    let top = detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_INSET + detail::DEVICE_HEADING;
    let mut found = Vec::new();
    for section in grid::sections(view) {
        for module in section.modules {
            let Cell::Entry { index, .. } = module.cell else {
                continue;
            };
            let path = view.parameters()[index].path.text().to_owned();
            let place = module.place;
            let corner = Point::new(
                left + (section.column + place.column) as f32 * step,
                top + place.row as f32 * 65.0,
            );
            let name = path.rsplit('/').next().unwrap().to_owned();
            found.push((name, place, Rectangle::new(corner, place.size())));
        }
    }
    found
}

fn names(app: &App, id: DeviceId) -> Vec<String> {
    modules(app, id)
        .into_iter()
        .map(|(name, ..)| name)
        .collect()
}

/// Each of five sliders dragged to each side of each other one: the first stands on both rows, and the
/// rest on one. The side a drop lands on is the one its line shows on.
#[test]
fn a_drag_lands_on_the_side_of_the_module_its_line_shows_on_whatever_its_height() {
    let paths = ["/p/a", "/p/b", "/p/c", "/p/d", "/p/e"];
    let (app, id) = sliders(&paths);
    let faces = modules(&app, id);
    let rows: Vec<_> = faces
        .iter()
        .map(|(_, place, _)| (place.row, place.rows))
        .collect();
    assert_eq!(rows, [(0, 2), (0, 1), (1, 1), (0, 1), (1, 1)]);
    drop(app);
    for from in 0..5 {
        for onto in (0..5).filter(|onto| *onto != from) {
            for after in [false, true] {
                let (mut app, id) = sliders(&paths);
                let faces = modules(&app, id);
                let (_, place, at) = &faces[onto];
                // Near the edge the line shows on: over or under it within a column, else beside it.
                let near = match (place.rows, place.row, after) {
                    (1, 1, false) => Point::new(at.center_x(), at.y + 5.0),
                    (1, 0, true) => Point::new(at.center_x(), at.y + at.height - 5.0),
                    (_, _, false) => Point::new(at.x + 5.0, at.center_y()),
                    (_, _, true) => Point::new(at.x + at.width - 5.0, at.center_y()),
                };
                let grab = faces[from].2;
                let grab = Point::new(grab.x + 30.0, grab.y + 10.0);
                let start = Point::new(grab.x, grab.y + 6.0);
                let mut expected = names(&app, id);
                let taken = expected.remove(from);
                let beside = expected.iter().position(|name| *name == faces[onto].0);
                expected.insert(beside.unwrap() + usize::from(after), taken);
                let mut interaction = Interaction::new();
                drag(&mut interaction, &mut app, id, grab, &[start, near, near]);
                let case = format!("{from} beside {onto}, after: {after}");
                assert_eq!(names(&app, id), expected, "{case}");
            }
        }
    }
}

/// The bar is drawn in the gap on the side a drop lands on: over or under a module within a column, and
/// else at its left or right.
#[test]
fn the_landing_bar_is_drawn_on_the_side_the_drop_lands_on() {
    let paths = ["/p/a", "/p/b", "/p/c", "/p/d", "/p/e"];
    // `a` stands on both rows, `b` over `c` in the next column and `d` over `e` in the last.
    for (from, onto, after, side) in [
        (4, 0, false, "left"),
        (4, 0, true, "right"),
        (4, 1, false, "left"),
        (4, 1, true, "below"),
        (4, 2, false, "above"),
        (4, 2, true, "right"),
    ] {
        let (mut app, id) = sliders(&paths);
        let faces = modules(&app, id);
        let (from, at) = (faces[from].2, faces[onto].2);
        let gap = detail::CONTROL_GAP / 2.0;
        let sides = [
            ("left", Point::new(at.x - gap, at.center_y())),
            ("right", Point::new(at.x + at.width + gap, at.center_y())),
            ("above", Point::new(at.center_x(), at.y - gap)),
            ("below", Point::new(at.center_x(), at.y + at.height + gap)),
        ];
        let toward = sides.iter().find(|(name, _)| *name == side).unwrap().1;
        let near = at.center() + (toward - at.center()) * 0.8;
        let grab = Point::new(from.x + 30.0, from.y + 10.0);
        let start = Point::new(grab.x, grab.y - 6.0);
        let mut interaction = Interaction::new();
        input(&mut interaction, &mut app, id, button(true), grab);
        for point in [start, near, near] {
            input(&mut interaction, &mut app, id, moved(point), point);
        }
        let landing = app.device_chain.entry_drag.as_ref().unwrap().over.as_ref();
        assert_eq!(landing.map(|landing| landing.after), Some(after));
        let (size, pixels) = crate::device_chain::surface_face::message_tests::drawn(&app, id);
        let ink = app.theme.chosen_default.into_rgba8();
        let barred = sides.iter().filter(|(_, at)| {
            let (x, y) = ((at.x * 2.0) as usize, (at.y * 2.0) as usize);
            pixels[(y * size.width as usize + x) * 4..][..3] == ink[..3]
        });
        let barred: Vec<&str> = barred.map(|(name, _)| *name).collect();
        assert_eq!(barred, [side], "beside {onto}, after: {after}");
    }
}

#[test]
fn entries_under_a_joined_heading_change_places() {
    let (mut app, id) = sliders(&["/p/a/x", "/p/b/y", "/p/c/z", "/p/c/w"]);
    let headings = |app: &App| {
        let sections = grid::sections(surface(app, id).unwrap().1);
        let headings = sections.into_iter().map(|s| s.heading);
        headings.collect::<Vec<_>>()
    };
    assert_eq!(headings(&app), ["A · B", "C"]);
    let faces = modules(&app, id);
    let [x, y, z] = [0, 1, 2].map(|index| faces[index].2);
    let grab = Point::new(y.x + 30.0, y.y + 10.0);
    let start = Point::new(grab.x, grab.y - 6.0);
    let mut interaction = Interaction::new();
    // Over another heading's entry it lands nowhere.
    drag(
        &mut interaction,
        &mut app,
        id,
        grab,
        &[start, z.center(), z.center()],
    );
    assert_eq!(names(&app, id), ["x", "y", "z", "w"]);
    let onto = Point::new(x.center_x(), x.y + 5.0);
    drag(&mut interaction, &mut app, id, grab, &[start, onto, onto]);
    assert_eq!(names(&app, id), ["y", "x", "z", "w"]);
    assert_eq!(
        headings(&app),
        ["B · A", "C"],
        "in the order of their entries"
    );
}

#[test]
fn a_value_a_selection_and_a_drag_move_no_module() {
    let (mut app, id) = sliders(&["/p/a", "/p/b", "/p/c"]);
    let before = modules(&app, id);
    let first = face_field(&app, id, true, 0, 0);
    act(&mut app, Action::Value(first, 0.9, true));
    let at = before[1].2;
    let mut interaction = Interaction::new();
    let grab = Point::new(at.x + 30.0, at.y + 10.0);
    input(&mut interaction, &mut app, id, button(true), grab);
    for point in [Point::new(grab.x, grab.y + 6.0), before[0].2.center()] {
        input(&mut interaction, &mut app, id, moved(point), point);
    }
    assert!(app.device_chain.entry_drag.as_ref().unwrap().moved);
    assert_eq!(modules(&app, id), before);
    let slider = Interaction::bounds(&app, id, control(id, true));
    let cell = before[0].2;
    assert!(
        slider.is_within(&cell) && slider.height > 100.0,
        "{slider:?} in {cell:?}"
    );
}
