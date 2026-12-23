//! A Toggle argument on the face: a parameter's key sends as it flips, and an event's switch only sets
//! what the event sends (decided 2026-12-23).
use super::*;

fn enter(repeat: bool) -> Event {
    let enter = keyboard::Key::Named(keyboard::key::Named::Enter);
    let mut event = key(enter, None, keyboard::Modifiers::NONE);
    if let Event::Keyboard(keyboard::Event::KeyPressed { repeat: held, .. }) = &mut event {
        *held = repeat;
    }
    event
}

fn sent_by_event(app: &App, id: DeviceId) -> OscArgument {
    let (_, view) = surface(app, id).unwrap();
    let event = &view.events()[0];
    view.current_argument(&event.key, &event.fields[0])
}

#[test]
fn open_the_name_on_a_key_selects_and_closed_it_plays() {
    for expanded in [true, false] {
        let (mut app, id, field) = fixture(Control::Toggle, true, expanded);
        let receiver = receiver(&mut app);
        let key = control(id, true);
        let bounds = Interaction::bounds(&app, id, key);
        // Alone under its heading, on both rows.
        assert_eq!(bounds.size(), Size::new(118.0, 126.0), "the whole module");
        let name = Point::new(bounds.x + 20.0, bounds.y + 9.0);
        let mut interaction = Interaction::new();
        interaction.press(&mut app, id, name);
        interaction.release(&mut app, id, name);
        if expanded {
            assert_eq!(selected(&app, id), Some(field.entry.clone()));
            assert_eq!(held(&app, id, 0, 0), Some(0.0), "the name plays nothing");
            assert!(!app.control_focus.has(key));
            no_send(&receiver);
        } else {
            assert_eq!(held(&app, id, 0, 0), Some(1.0));
            one_send(&receiver);
        }
    }
}

#[test]
fn return_flips_a_key_once_however_long_it_is_held() {
    let (mut app, id, _) = fixture(Control::Toggle, true, false);
    let receiver = receiver(&mut app);
    let point = Interaction::bounds(&app, id, control(id, true)).center();
    let mut interaction = Interaction::new();
    interaction.press(&mut app, id, point);
    interaction.release(&mut app, id, point);
    one_send(&receiver);
    interaction.step(&mut app, id, enter(false), point);
    for _ in 0..3 {
        interaction.step(&mut app, id, enter(true), point);
    }
    assert_eq!(held(&app, id, 0, 0), Some(0.0));
    one_send(&receiver);
}

#[test]
fn an_events_switch_sets_the_value_and_sends_nothing() {
    for expanded in [true, false] {
        let (mut app, id, _) = fixture(Control::Toggle, false, expanded);
        let receiver = receiver(&mut app);
        let switch = control(id, false);
        let bounds = Interaction::bounds(&app, id, switch);
        let half = |part: f32| Point::new(bounds.x + bounds.width * part, bounds.center_y());
        let mut interaction = Interaction::new();
        for (at, value) in [(0.9, true), (0.9, true), (0.1, false), (0.1, false)] {
            interaction.press(&mut app, id, half(at));
            interaction.release(&mut app, id, half(at));
            assert_eq!(sent_by_event(&app, id), OscArgument::Bool(value));
            assert!(app.control_focus.has(switch));
        }
        interaction.step(&mut app, id, enter(false), half(0.1));
        interaction.step(&mut app, id, enter(true), half(0.1));
        assert_eq!(sent_by_event(&app, id), OscArgument::Bool(true));
        no_send(&receiver);
    }
}

#[test]
fn a_toggle_beside_other_arguments_is_a_key_one_row_high() {
    let (mut app, id, field) = fixture(Control::Toggle, true, false);
    definition(
        &mut app,
        id,
        DefinitionEdit::AddField {
            entry: field.entry.clone(),
            value_type: FieldType::Float,
        },
    );
    let receiver = receiver(&mut app);
    let bounds = Interaction::bounds(&app, id, control(id, true));
    assert_eq!(bounds.height, 20.0);
    let mut interaction = Interaction::new();
    interaction.press(&mut app, id, bounds.center());
    interaction.release(&mut app, id, bounds.center());
    assert_eq!(held(&app, id, 0, 0), Some(1.0));
    one_send(&receiver);
}
