//! An entry's name stands on its pad or key, or on a line above its control, with no strip (decided
//! 2026-12-23). Open, the name selects, drags and renames while the control below stays live; closed,
//! nothing selects and everything plays. The line at the foot follows the pointer over the modules.
use super::reorder_drag::{drag, input, moved};
use super::*;
use crate::device_chain::Renaming;
use crate::device_chain::foot_line::Touched;
use crate::device_chain::hover;
use crate::style::detail;

/// The controls that stand under a name, and the key that has it on itself.
const KINDS: [Control; 6] = [
    Control::Slider,
    Control::Dial,
    Control::NumberBox,
    Control::Text,
    Control::Enum,
    Control::Toggle,
];

/// The name of the first parameter, on the top row under its heading.
fn name(app: &App, id: DeviceId) -> Point {
    let at = Interaction::bounds(app, id, control(id, true));
    let rows = detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_INSET + detail::DEVICE_HEADING;
    let line = detail::DEVICE_CELL_EDGE + detail::DEVICE_CELL_STRIP / 2.0;
    Point::new(at.x + 20.0, rows + line)
}

/// A press and release at `point`, with what the window's subscription makes of them.
fn click(interaction: &mut Interaction, app: &mut App, id: DeviceId, point: Point) {
    drag(interaction, app, id, point, &[]);
}

fn typed(interaction: &mut Interaction, app: &mut App, id: DeviceId, text: &str, at: Point) {
    for letter in text.chars() {
        let letter = letter.to_string();
        let press = key(
            keyboard::Key::Character(letter.as_str().into()),
            Some(&letter),
            keyboard::Modifiers::NONE,
        );
        input(interaction, app, id, press, at);
    }
}

fn named(app: &App, id: DeviceId, key: &EntryKey) -> String {
    super::super::super::entry_name(app, id, key)
        .unwrap()
        .to_owned()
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
fn open_a_name_selects_and_sends_nothing_and_closed_it_selects_nothing() {
    for kind in KINDS {
        for expanded in [true, false] {
            let (mut app, id, field) = fixture(kind, true, expanded);
            let receiver = receiver(&mut app);
            let before = selected(&app, id);
            let at = name(&app, id);
            let mut interaction = Interaction::new();
            click(&mut interaction, &mut app, id, at);
            if expanded {
                assert_eq!(selected(&app, id), Some(field.entry), "{kind:?}");
            } else {
                assert_eq!(selected(&app, id), before, "{kind:?}");
            }
            // Closed, a name on a key is part of the key.
            if kind == Control::Toggle && !expanded {
                one_send(&receiver);
            } else {
                no_send(&receiver);
            }
        }
    }
}

#[test]
fn open_a_control_plays_and_selects_its_argument() {
    let (mut app, id, field) = fixture(Control::Slider, true, true);
    let receiver = receiver(&mut app);
    let at = Interaction::bounds(&app, id, control(id, true)).center();
    let mut interaction = Interaction::new();
    drag(
        &mut interaction,
        &mut app,
        id,
        at,
        &[Point::new(at.x + 20.0, at.y)],
    );
    selection(&app, id, &field, true);
    receiver
        .wait_for_messages(1, Duration::from_secs(1))
        .unwrap();
}

#[test]
fn a_double_click_on_a_name_renames_it_in_place_in_one_step_and_plays_nothing() {
    for kind in KINDS {
        let (mut app, id, field) = fixture(kind, true, true);
        let receiver = receiver(&mut app);
        let steps = undo_steps(&mut app);
        let at = name(&app, id);
        let mut interaction = Interaction::new();
        click(&mut interaction, &mut app, id, at);
        assert_eq!(app.device_chain.renaming, None, "one click");
        click(&mut interaction, &mut app, id, at);
        let renaming = Some(Renaming::Entry(id, field.entry.clone()));
        assert_eq!(app.device_chain.renaming, renaming, "{kind:?}");
        typed(&mut interaction, &mut app, id, "Glow", at);
        let enter = keyboard::Key::Named(keyboard::key::Named::Enter);
        let enter = key(enter, None, keyboard::Modifiers::NONE);
        input(&mut interaction, &mut app, id, enter, at);
        assert_eq!(named(&app, id, &field.entry), "Glow", "{kind:?}");
        assert_eq!(app.device_chain.renaming, None);
        assert_eq!(undo_steps(&mut app), steps + 1, "{kind:?}");
        no_send(&receiver);
    }
}

#[test]
fn a_pads_name_renames_without_a_hit() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    let entry = selected(&app, id).unwrap();
    let receiver = receiver(&mut app);
    let draft = DraftKey::Surface(id, SurfaceField::Face(false, 0, 0));
    let pad = Interaction::bounds(
        &app,
        id,
        ControlId::field_action(View::Track, draft, "fire"),
    );
    let at = Point::new(pad.x + 20.0, pad.y + 6.0);
    let mut interaction = Interaction::new();
    click(&mut interaction, &mut app, id, at);
    click(&mut interaction, &mut app, id, at);
    typed(&mut interaction, &mut app, id, "Go", at);
    no_send(&receiver);
    // A click elsewhere keeps the name, and does its own work.
    let burst = Point::new(pad.x + 60.0, pad.y + pad.height - 6.0);
    click(&mut interaction, &mut app, id, burst);
    assert_eq!(named(&app, id, &entry), "Go");
    assert_eq!(app.device_chain.renaming, None);
    one_send(&receiver);
}

#[test]
fn escape_leaves_the_name_and_an_unchanged_one_is_no_step() {
    let (mut app, id, field) = fixture(Control::Slider, true, true);
    let steps = undo_steps(&mut app);
    let was = named(&app, id, &field.entry);
    let at = name(&app, id);
    let mut interaction = Interaction::new();
    let open = |interaction: &mut Interaction, app: &mut App| {
        interaction.clock.advance(Duration::from_secs(1));
        click(interaction, app, id, at);
        click(interaction, app, id, at);
        assert!(app.device_chain.renaming.is_some());
    };
    open(&mut interaction, &mut app);
    typed(&mut interaction, &mut app, id, "Not this", at);
    let _ = crate::update::update(&mut app, Message::CancelField);
    assert_eq!(app.device_chain.renaming, None);
    assert_eq!(named(&app, id, &field.entry), was);
    open(&mut interaction, &mut app);
    let slider = Interaction::bounds(&app, id, control(id, true)).center();
    click(&mut interaction, &mut app, id, slider);
    assert_eq!(app.device_chain.renaming, None, "a click away closes it");
    assert_eq!(undo_steps(&mut app), steps);
}

#[test]
fn an_entry_that_goes_while_it_is_renamed_takes_the_field_with_it() {
    let (mut app, id, field) = fixture(Control::Slider, true, true);
    let _ = super::super::super::rename(&mut app, id, field.entry.clone());
    assert!(app.device_chain.renaming.is_some());
    // Not through `update`, whose every message but a few commits an open name first.
    let keys = vec![field.entry];
    let gone = DefinitionEdit::RemoveEntries { keys };
    let gone = ProjectEdit::edit_definition_of(app.project(), id, gone).unwrap();
    app.engine.execute(Command::Edit(gone)).unwrap();
    assert!(app.device_chain.renaming.is_some());
    crate::device_chain::reconcile(&mut app);
    assert_eq!(app.device_chain.renaming, None);
}

/// Two number boxes, one above the other: the first two parameters, on a face closed or open. One
/// entry was touched before: the second.
fn two_modules(expanded: bool) -> (App, DeviceId, [Touched; 2], [Rectangle; 2]) {
    let (mut app, id) = app();
    let mut keys = Vec::new();
    for _ in 0..2 {
        act(&mut app, Action::Add(id, true));
        keys.push(Touched::Entry(selected(&app, id).unwrap()));
    }
    if !expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    let at = [0, 1].map(|index| {
        let draft = DraftKey::Surface(id, SurfaceField::Face(true, index, 0));
        let control = Interaction::bounds(&app, id, ControlId::field(View::Track, draft));
        let above = detail::DEVICE_ROW_GAP + detail::DEVICE_CELL_STRIP + detail::DEVICE_CELL_EDGE;
        let below = detail::DEVICE_CELL_PADDING + detail::DEVICE_CELL_EDGE;
        Rectangle {
            x: control.x - detail::CONTROL_GAP,
            y: control.y - above,
            width: detail::DEVICE_CELL_WIDTH,
            height: above + control.height + below,
        }
    });
    assert_eq!(at[1].y - at[0].y - at[0].height, detail::CONTROL_GAP);
    let keys: [Touched; 2] = keys.try_into().unwrap();
    app.device_chain.touched.insert(id, keys[1].clone());
    (app, id, keys, at)
}

fn redraw() -> Event {
    Event::Window(iced::window::Event::RedrawRequested(
        std::time::Instant::now(),
    ))
}

#[test]
fn the_line_follows_the_pointer_over_a_module_and_goes_back_to_the_last_touched() {
    let (mut app, id, [first, second], [a, b]) = two_modules(false);
    let touched = app.device_chain.touched.clone();
    let receiver = receiver(&mut app);
    let revision = app.project_revision();
    let mut interaction = Interaction::new();
    let mut at = |app: &mut App, x: f32, y: f32| {
        let point = Point::new(x, y);
        input(&mut interaction, app, id, moved(point), point);
        hover::shown(app, id).cloned().unwrap()
    };
    let x = a.x + 30.0;
    assert_eq!(at(&mut app, x, a.y - 12.0), second, "over the heading");
    // Every pixel down from the first module to the second: its name, its control, the space round
    // them, and the gap, which never shows what was touched last.
    app.device_chain.touched.clear();
    app.device_chain
        .touched
        .insert(id, Touched::Entry(EntryKey("none".into())));
    let mut y = a.y;
    while y < b.y + b.height {
        let on = if y < a.y + a.height + detail::CONTROL_GAP / 2.0 {
            &first
        } else {
            &second
        };
        assert_eq!(at(&mut app, x, y), *on, "at {y}");
        y += 1.0;
    }
    app.device_chain.touched = touched.clone();
    assert_eq!(at(&mut app, x, a.y + 5.0), first);
    assert_eq!(at(&mut app, x, b.y + b.height + 20.0), second, "off it");
    assert_eq!(at(&mut app, a.x + a.width + 40.0, a.y + 5.0), second);
    // Nothing was touched, selected, sent or changed.
    assert_eq!(app.device_chain.touched, touched);
    assert_eq!(app.project_revision(), revision);
    no_send(&receiver);
}

#[test]
fn a_still_pointer_publishes_nothing_and_nor_does_one_moving_within_a_module() {
    let (mut app, id, _, [a, _]) = two_modules(false);
    let hovers = |messages: Vec<Message>| {
        let hover = |message: &Message| {
            matches!(
                message,
                Message::Device(crate::device_chain::Action::Hover(..))
            )
        };
        messages.iter().filter(|message| hover(message)).count()
    };
    let mut interaction = Interaction::new();
    let point = Point::new(a.x + 30.0, a.y + 8.0);
    assert_eq!(
        hovers(interaction.step(&mut app, id, moved(point), point)),
        1
    );
    for _ in 0..5 {
        assert!(interaction.step(&mut app, id, redraw(), point).is_empty());
    }
    let near = Point::new(a.x + 60.0, a.y + 30.0);
    assert_eq!(hovers(interaction.step(&mut app, id, moved(near), near)), 0);
}

#[test]
fn a_drag_keeps_the_line_wherever_the_pointer_goes_until_the_release() {
    let (mut app, id, [first, second], [a, b]) = two_modules(false);
    // Dragged over the other module, whose own touch is older.
    let from = Point::new(a.x + 30.0, a.y + 30.0);
    let over = Point::new(b.x + 30.0, b.y + 30.0);
    let mut interaction = Interaction::new();
    input(&mut interaction, &mut app, id, moved(from), from);
    input(&mut interaction, &mut app, id, button(true), from);
    app.device_chain.touched.insert(id, first.clone());
    for point in [over, from, over] {
        input(&mut interaction, &mut app, id, moved(point), point);
        input(&mut interaction, &mut app, id, redraw(), point);
        assert_eq!(hover::shown(&app, id), Some(&first));
    }
    input(&mut interaction, &mut app, id, button(false), over);
    // One module lets go and the other takes the line, with the pointer still.
    for _ in 0..2 {
        input(&mut interaction, &mut app, id, redraw(), over);
    }
    assert_eq!(hover::shown(&app, id), Some(&second));
}

#[test]
fn open_the_pointer_changes_nothing_and_opening_forgets_where_it_was() {
    let (mut app, id, _, [a, _]) = two_modules(true);
    let point = Point::new(a.x + 30.0, a.y + 8.0);
    let mut interaction = Interaction::new();
    input(&mut interaction, &mut app, id, moved(point), point);
    assert_eq!(app.device_chain.hovered, None);

    let (mut app, id, [first, _], [a, _]) = two_modules(false);
    let point = Point::new(a.x + 30.0, a.y + 8.0);
    let mut interaction = Interaction::new();
    input(&mut interaction, &mut app, id, moved(point), point);
    assert_eq!(app.device_chain.hovered, Some((id, first)));
    crate::device_chain::press_fold(&mut app, id);
    crate::device_chain::reconcile(&mut app);
    assert_eq!(app.device_chain.hovered, None);
}

#[test]
fn deleting_the_module_under_the_pointer_gives_the_line_back_and_an_undo_does_not_take_it() {
    let (mut app, id, [first, second], [a, _]) = two_modules(false);
    let Touched::Entry(key) = first.clone() else {
        unreachable!()
    };
    let point = Point::new(a.x + 30.0, a.y + 8.0);
    input(&mut Interaction::new(), &mut app, id, moved(point), point);
    assert_eq!(hover::shown(&app, id), Some(&first));
    act(&mut app, Action::RemoveEntry(id, key));
    assert_eq!(app.device_chain.hovered, None);
    assert_eq!(hover::shown(&app, id), Some(&second));
    assert!(crate::edit_actions::run_edit(&mut app, Command::Undo));
    assert_eq!(hover::shown(&app, id), Some(&second));
}
