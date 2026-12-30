//! An event on the face is a pad with its name on it (decided 2026-12-23): it sends once for each hit,
//! and while the editor is open its name selects the event in place of firing it.
use super::reorder_drag::drag;
use super::*;
use crate::style::detail;

fn pad(id: DeviceId, index: usize) -> ControlId {
    let draft = DraftKey::Surface(id, SurfaceField::Face(false, index, 0));
    ControlId::field_action(View::Track, draft, "fire")
}

/// A Surface with one event that has `arguments` Float arguments of its own, and another selected.
fn event(arguments: usize, expanded: bool) -> (App, DeviceId, EntryKey) {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    let entry = selected(&app, id).unwrap();
    for _ in 0..arguments {
        definition(
            &mut app,
            id,
            DefinitionEdit::AddField {
                entry: entry.clone(),
                value_type: FieldType::Float,
            },
        );
    }
    act(&mut app, Action::Add(id, false));
    if !expanded {
        crate::device_chain::press_fold(&mut app, id);
        app.device_chain.entry.clear();
    }
    (app, id, entry)
}

fn enter(repeat: bool) -> Event {
    let enter = keyboard::Key::Named(keyboard::key::Named::Enter);
    let mut event = key(enter, None, keyboard::Modifiers::NONE);
    if let Event::Keyboard(keyboard::Event::KeyPressed { repeat: held, .. }) = &mut event {
        *held = repeat;
    }
    event
}

/// Points of the pad: its name, the burst's end beside the name, and below the name.
fn points(app: &App, id: DeviceId) -> [Point; 3] {
    let at = Interaction::bounds(app, id, pad(id, 0));
    [
        Point::new(at.x + 20.0, at.y + 6.0),
        Point::new(at.x + at.width - 6.0, at.y + 6.0),
        Point::new(at.x + 20.0, at.y + at.height - 6.0),
    ]
}

fn click(interaction: &mut Interaction, app: &mut App, id: DeviceId, point: Point) {
    interaction.press(app, id, point);
    interaction.release(app, id, point);
}

#[test]
fn closed_every_part_of_a_pad_sends_once_and_open_its_name_selects_instead() {
    for arguments in [0, 1] {
        for expanded in [false, true] {
            let (mut app, id, entry) = event(arguments, expanded);
            let receiver = receiver(&mut app);
            let revision = app.project_revision();
            let mut interaction = Interaction::new();
            let [name, beside, below] = points(&app, id);
            click(&mut interaction, &mut app, id, name);
            if expanded {
                assert_eq!(selected(&app, id), Some(entry.clone()));
                assert!(!app.control_focus.has(pad(id, 0)));
                no_send(&receiver);
            } else {
                assert!(app.control_focus.has(pad(id, 0)));
                one_send(&receiver);
            }
            click(&mut interaction, &mut app, id, below);
            one_send(&receiver);
            click(&mut interaction, &mut app, id, beside);
            // A whole pad's name has the line to itself; on a wide one the burst's end plays.
            if expanded && arguments == 0 {
                no_send(&receiver);
            } else {
                one_send(&receiver);
            }
            assert_eq!(app.project_revision(), revision, "a hit is not an edit");
        }
    }
}

/// Of three events with a control each, one takes both rows and has a high pad under its control. Its title
/// row is a whole pad's: it selects from end to end, burst included, and Map Mode leaves it clear.
#[test]
fn a_high_pad_under_a_control_has_the_title_row_of_a_whole_one() {
    let (mut app, id) = app();
    for _ in 0..3 {
        act(&mut app, Action::Add(id, false));
        let entry = selected(&app, id).unwrap();
        let value_type = FieldType::Float;
        definition(&mut app, id, DefinitionEdit::AddField { entry, value_type });
    }
    let receiver = receiver(&mut app);
    let of = |app: &App| {
        let mut pads = (0..3).map(|index| (index, Interaction::bounds(app, id, pad(id, index))));
        pads.find(|(_, at)| at.height > 45.0).expect("one is high")
    };
    let (index, at) = of(&app);
    let key = surface(&app, id).unwrap().1.events()[index].key.clone();
    let mut interaction = Interaction::new();
    for x in [20.0, at.width - 10.0] {
        app.device_chain.entry.clear();
        interaction.clock.advance(Duration::from_secs(1));
        click(
            &mut interaction,
            &mut app,
            id,
            Point::new(at.x + x, at.y + 10.0),
        );
        assert_eq!(app.device_chain.entry.get(&id), Some(&key), "{x}");
        no_send(&receiver);
    }
    let under = Point::new(at.x + at.width - 10.0, at.y + 20.0);
    click(&mut interaction, &mut app, id, under);
    one_send(&receiver);
    app.map_mode.on = true;
    let (_, at) = of(&app);
    let covered = covered(&app, id);
    for (y, colour) in [(17.0, false), (19.0, true)] {
        let point = Point::new(at.x + at.width - 10.0, at.y + y);
        assert_eq!(
            covered.iter().any(|place| place.contains(point)),
            colour,
            "{y}"
        );
    }
}

/// How far down a low pad the last of its name is, which stands half way down it.
const LOW_NAME: f32 = 21.0;

#[test]
fn on_a_low_pad_the_lower_half_of_the_name_selects_and_renames_too() {
    let (mut app, id, entry) = event(1, true);
    let receiver = receiver(&mut app);
    let at = Interaction::bounds(&app, id, pad(id, 0));
    assert_eq!(at.height, 30.0);
    let name = Point::new(at.x + 20.0, at.y + LOW_NAME);
    let mut interaction = Interaction::new();
    drag(&mut interaction, &mut app, id, name, &[]);
    assert_eq!(selected(&app, id), Some(entry.clone()));
    assert_eq!(app.device_chain.renaming, None);
    drag(&mut interaction, &mut app, id, name, &[]);
    let renaming = crate::device_chain::Renaming::Entry(id, entry);
    assert_eq!(app.device_chain.renaming, Some(renaming));
    // Nor does a press beside the open field play the pad under it.
    click(
        &mut interaction,
        &mut app,
        id,
        Point::new(name.x, at.y + 3.0),
    );
    no_send(&receiver);
    let under = Point::new(name.x, at.y + at.height - 5.0);
    click(&mut interaction, &mut app, id, under);
    one_send(&receiver);
}

#[test]
fn return_fires_a_focused_pad_once_however_long_it_is_held() {
    let (mut app, id, _) = event(0, false);
    let receiver = receiver(&mut app);
    let [_, _, point] = points(&app, id);
    let mut interaction = Interaction::new();
    interaction.step(&mut app, id, enter(false), point);
    no_send(&receiver);
    click(&mut interaction, &mut app, id, point);
    one_send(&receiver);
    interaction.step(&mut app, id, enter(false), point);
    for _ in 0..3 {
        interaction.step(&mut app, id, enter(true), point);
    }
    one_send(&receiver);
}

/// What Map Mode's colour covers on the face.
fn covered(app: &App, id: DeviceId) -> Vec<Rectangle> {
    let mut widget = face(app, id);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&widget);
    let limits = layout::Limits::new(Size::ZERO, SIZE);
    let node = widget.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let places = crate::control::map_layer::collect(|operation| {
        let layout = Layout::new(&node);
        (widget.as_widget_mut()).operate(&mut tree, layout, &renderer, operation);
    });
    places.into_iter().map(|(place, _)| place).collect()
}

/// Map Mode's layer takes the presses on what it colours; the rest of the pad sends nothing either.
#[test]
fn while_map_mode_picks_no_part_of_a_pad_fires() {
    for arguments in [0, 1] {
        for expanded in [false, true] {
            let (mut app, id, _) = event(arguments, expanded);
            let receiver = receiver(&mut app);
            let mut interaction = Interaction::new();
            let [_, _, below] = points(&app, id);
            click(&mut interaction, &mut app, id, below);
            one_send(&receiver);
            app.map_mode.on = true;
            interaction.step(&mut app, id, enter(false), below);
            no_send(&receiver);
            let bounds = Interaction::bounds(&app, id, pad(id, 0));
            let covered = covered(&app, id);
            let covered = |at: Point| covered.iter().any(|place| place.contains(at));
            if arguments == 1 {
                // The colour starts under the name, which stands half way down a low pad.
                let [name, under] =
                    [LOW_NAME, LOW_NAME + 3.0].map(|y| Point::new(bounds.x + 20.0, bounds.y + y));
                assert!(!covered(name) && covered(under));
            }
            let mut open = 0;
            for y in 0..bounds.height as usize {
                for x in [4.0, 40.0, bounds.width - 4.0] {
                    let at = Point::new(bounds.x + x, bounds.y + y as f32 + 0.5);
                    if !covered(at) {
                        open += 1;
                        click(&mut interaction, &mut app, id, at);
                    }
                }
            }
            assert!(open > 0 && open < 3 * bounds.height as usize, "{open}");
            no_send(&receiver);
        }
    }
}

#[test]
fn an_event_taller_than_the_face_scrolls_its_controls_and_keeps_its_pad_in_sight() {
    let (mut app, id, _) = event(9, false);
    let receiver = receiver(&mut app);
    let at = Interaction::bounds(&app, id, pad(id, 0));
    let bottom = detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_HEIGHT;
    assert!(at.y + at.height < bottom, "{at:?}");
    assert_eq!(at.height, 30.0);
    let last = ControlId::field(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Face(false, 0, 8)),
    );
    assert!(Interaction::bounds(&app, id, last).y > at.y, "scrolled to");
    let mut interaction = Interaction::new();
    click(&mut interaction, &mut app, id, at.center());
    one_send(&receiver);
}

#[test]
fn a_pad_of_a_deactivated_device_sends_nothing_and_dims_its_name_and_burst() {
    let (mut app, id, _) = event(0, false);
    let receiver = receiver(&mut app);
    crate::detail_switch::capture(&mut app, "device-off");
    let device = app.project().device(id).unwrap().1;
    assert!(!crate::device_chain::shown_on(&app, device));
    let [_, _, point] = points(&app, id);
    let mut interaction = Interaction::new();
    click(&mut interaction, &mut app, id, point);
    no_send(&receiver);
    // Drawn after the flash.
    app.event_feedback = Default::default();
    // The scenario switches the device over, so its second run turns it on.
    let (name, burst) = ((4.0, 2.0), (102.0, 3.0));
    for (x, y) in [name, burst] {
        let off = reds(&app, id, x, y).1;
        assert!(off < 140, "{off}");
    }
    crate::detail_switch::capture(&mut app, "device-off");
    for (x, y) in [name, burst] {
        let on = reds(&app, id, x, y).1;
        assert!(on > 200, "{on}");
    }
}

/// The darkest and the brightest red within 14 px of a place on the first event's pad.
fn reds(app: &App, id: DeviceId, x: f32, y: f32) -> (u8, u8) {
    let at = Interaction::bounds(app, id, pad(id, 0));
    let (size, pixels) = super::super::super::message_tests::drawn(app, id);
    let of = |v: f32| (v * 2.0) as usize;
    let rows = of(at.y + y)..of(at.y + y + 14.0);
    let columns = of(at.x + x)..of(at.x + x + 14.0);
    let red = |x: usize, y: usize| pixels[(y * size.width as usize + x) * 4];
    let all = rows.flat_map(|y| columns.clone().map(move |x| (x, y)));
    let all: Vec<_> = all.map(|(x, y)| red(x, y)).collect();
    (*all.iter().min().unwrap(), *all.iter().max().unwrap())
}

#[test]
fn a_hit_pad_flashes_white_under_a_dark_name() {
    let (mut app, id, key) = event(0, false);
    let track = app.project().device(id).unwrap().0.id;
    let (dark, bright) = reds(&app, id, 4.0, 2.0);
    assert!(dark > 80 && bright > 200, "{dark}, {bright}");
    // A flash that outlasts the drawing.
    let later = std::time::Instant::now() + Duration::from_secs(60);
    let event = qtable_engine::model::EventRef { device: id, key };
    app.event_feedback.fired(track, event, later);
    let (dark, bright) = reds(&app, id, 4.0, 2.0);
    assert!(dark < 60 && bright == 228, "{dark}, {bright}");
}
