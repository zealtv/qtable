//! A press on a sine: let go there it opens the Mod tab, moved it is the control's, and the window's own layer has
//! the first word.
use super::*;
use crate::control::corner::Place;
use crate::control::dial::{Form, sine_x};
use crate::messages::Message;
use crate::sidebar::modulation::shown_control;

/// The control of each kind that a drag to the right and up moves.
const DRAGGED: [&str; 10] = [
    "Speed",
    "Voices",
    "Gain",
    "Sides",
    "Rate",
    "Taps",
    "Offset",
    "Beam X",
    "Pan X",
    "Window Low",
];

/// The middle of the place that takes the sine's click.
fn sine_of(place: Rectangle) -> Point {
    Place::default().hit(place).center()
}

/// The same for the control called `name`: a dial has its sine right of the arc where the band has the corner.
fn sine_on(face: &mut Face, name: &str) -> Point {
    let place = face.place(name);
    let sine = sine_x(place.size(), Form::Fit).filter(|_| matches!(name, "Gain" | "Sides"));
    let on = Place {
        sine,
        ..Place::default()
    };
    on.hit(place).center()
}

#[test]
fn a_click_on_the_sine_of_each_kind_opens_the_tab_on_it_and_plays_nothing() {
    for name in DRAGGED {
        let mut face = every_kind();
        let before = face.stored(name);
        let at = sine_on(&mut face, name);
        face.window.click(at);
        assert_eq!(
            shown_control(&face.window.app),
            Some(face.control(name)),
            "{name}"
        );
        assert_eq!(face.stored(name), before, "{name}");
    }
    // One that nothing moves has no sine, and its corner is its own.
    let mut face = every_kind();
    let at = sine_of(face.place("Plain"));
    face.window.click(at);
    assert_eq!(shown_control(&face.window.app), None);
}

/// The same drag as on a face without the LFO, from the same place, comes to the same value.
#[test]
fn a_press_on_the_sine_that_is_dragged_plays_the_control() {
    for name in DRAGGED {
        let dragged = |mut face: Face| {
            let (before, from) = (face.stored(name), sine_on(&mut face, name));
            face.hold(from, Vector::new(60.0, -60.0));
            face.release();
            assert_eq!(shown_control(&face.window.app), None, "{name}");
            (before, face.stored(name))
        };
        let mut without = every_kind();
        let devices = vec![without.lfo];
        run(
            &mut without.window.app,
            ProjectEdit::RemoveDevices { devices },
        );
        without.play(true);
        let (before, plain) = dragged(without);
        assert_eq!(dragged(every_kind()), (before, plain), "{name}");
        assert_ne!(before, plain, "{name}");
    }
}

/// The small dials of a Particles, whose sine stands right of the arc, and its lowest boxes.
#[test]
fn the_place_of_the_click_goes_with_the_sine_of_a_small_dial() {
    let (mut window, controls) = particles();
    let sizes = [("Drift Speed", Form::Under), ("Size", Form::Beside)];
    for (name, form) in sizes {
        let target = controls.iter().find(|(held, _)| held == name);
        let target = target.unwrap_or_else(|| panic!("no {name} in {controls:?}"));
        let target = target.1.clone();
        let place = shown(&mut window, &target);
        let sine = sine_x(place.size(), form);
        let hit = Place {
            sine,
            ..Place::default()
        }
        .hit(place);
        assert!(sine.is_some(), "{name}: right of its arc");
        let stored = |window: &Window| window.app.project().field(&target).unwrap().value;
        let before = stored(&window);

        // Its usual corner is the dial's.
        window.rest();
        window.click(place.position() + Vector::new(2.0, 2.0));
        assert_eq!(shown_control(&window.app), None, "{name}");
        // A press that is dragged plays the dial.
        window.rest();
        hold(&mut window, hit.center(), Vector::new(0.0, -20.0));
        let_go(&mut window);
        let dragged = stored(&window);
        assert!(dragged > before, "{name}: {before} to {dragged}");
        assert_eq!(shown_control(&window.app), None, "{name}");
        // One that isn't is the sine's.
        window.rest();
        window.click(hit.center());
        assert_eq!(shown_control(&window.app), Some(target.clone()), "{name}");
        assert_eq!(stored(&window), dragged, "{name}");
        let tab = crate::sidebar::Action::Show(crate::sidebar::ColumnView::Browser);
        let _ = crate::update::update(&mut window.app, Message::Sidebar(tab));
    }
}

/// A press that strays less than a drag does is still a click, and one that has left can come back as the control's.
#[test]
fn a_hand_that_shakes_still_clicks() {
    let mut face = every_kind();
    let before = face.stored("Speed");
    let at = sine_of(face.place("Speed"));
    face.hold(at, Vector::new(2.0, 1.0));
    face.release();
    assert_eq!(shown_control(&face.window.app), Some(face.control("Speed")));
    assert_eq!(face.stored("Speed"), before);
}

/// The boxes of an open Remap, the smallest that a modulator can move.
#[test]
fn the_sine_of_the_smallest_boxes_takes_a_click_and_lets_a_drag_by() {
    let (mut window, controls) = moved_whole(crate::number_box_tests::remap());
    assert_eq!(controls.len(), 3);
    for (name, target) in controls {
        let stored = |window: &Window| window.app.project().field(&target).unwrap().value;
        let before = stored(&window);
        let at = sine_of(shown(&mut window, &target));
        window.rest();
        window.click(at);
        assert_eq!(shown_control(&window.app), Some(target.clone()), "{name}");
        assert_eq!(stored(&window), before, "{name}");
        let tab = crate::sidebar::Action::Show(crate::sidebar::ColumnView::Browser);
        let _ = crate::update::update(&mut window.app, Message::Sidebar(tab));
        window.rest();
        let at = sine_of(shown(&mut window, &target));
        // Away from the end of the range it may stand at.
        let way = if before >= 0.5 { 40.0 } else { -40.0 };
        hold(&mut window, at, Vector::new(0.0, way));
        let_go(&mut window);
        assert_ne!(stored(&window), before, "{name}: dragged");
        assert_eq!(shown_control(&window.app), None, "{name}");
    }
}

fn particles() -> (Window, Vec<(String, FieldRef)>) {
    moved_whole(crate::number_box_tests::particles())
}

/// `app` with an LFO that moves all of its first device that can be moved, and each of those by its name.
fn moved_whole(mut app: App) -> (Window, Vec<(String, FieldRef)>) {
    let project = app.project();
    let owner = project.clip_tracks().next().unwrap();
    let controls: Vec<_> = (project
        .modulation_targets(owner, &owner.devices[0])
        .into_iter())
    .map(|(target, name)| (name, target))
    .collect();
    let (track, kind, at) = (owner.id, NewDevice::Lfo, None);
    run(&mut app, ProjectEdit::AddDevice { track, kind, at });
    let device = app.project().modulators().next().unwrap().1.id;
    let targets = controls.iter().map(|(_, target)| target.clone()).collect();
    let edit = ModulationEdit::AddRows(targets);
    run(&mut app, ProjectEdit::EditModulation { device, edit });
    app.snapshot = app.engine.snapshot();
    let window = Window::new(app).sized(Size::new(1900.0, 900.0));
    (window, controls)
}

/// Presses at `at` and keeps the button down there.
fn press(window: &mut Window, at: Point) {
    hold(window, at, Vector::ZERO);
}

/// Clicks a number box at `place`, types at it, and clicks where its sine is.
fn types_and_clicks(window: &mut Window, place: Rectangle) {
    window.rest();
    window.click(Point::new(place.x + place.width - 6.0, place.center_y()));
    window.rest();
    window.type_text("0.75");
    window.click(sine_of(place));
}

/// The sine stands over the text's start there, and a hand that puts the caret at it means the text.
#[test]
fn a_press_in_a_box_that_is_being_typed_in_is_the_texts() {
    let mut face = every_kind();
    let place = face.place("Rate");
    types_and_clicks(&mut face.window, place);
    assert_eq!(shown_control(&face.window.app), None);
    assert_eq!(face.sine("Rate"), Some(Sine::Moving), "it still shows");
    // Once it has landed the sine takes its click again.
    let enter = iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter);
    face.window.key(enter);
    assert!(close(face.stored("Rate"), 0.75));
    face.window.rest();
    face.window.click(sine_of(place));
    assert_eq!(shown_control(&face.window.app), Some(face.control("Rate")));
    // The boxes of the devices that have their own.
    let particles = crate::number_box_tests::particles();
    for (app, name) in [
        (crate::number_box_tests::remap(), None),
        (particles, Some("Rate")),
    ] {
        let (mut window, controls) = moved_whole(app);
        let named = |(held, _): &&(String, FieldRef)| name.is_none_or(|name| held == name);
        let (name, target) = controls.iter().find(named).unwrap();
        let place = shown(&mut window, target);
        types_and_clicks(&mut window, place);
        assert_eq!(shown_control(&window.app), None, "{name}");
    }
}

/// Typed over a slider, the text stands clear of the sine, and a click there is a click away from it.
#[test]
fn a_click_on_the_sine_of_a_slider_that_is_typed_at_lands_the_number_and_opens_the_tab() {
    let mut face = every_kind();
    let place = face.place("Speed");
    let before = face.stored("Speed");
    face.window.click(place.center());
    face.window.rest();
    face.window.type_text("0.75");
    assert!(close(face.stored("Speed"), before), "not landed yet");
    face.window.click(sine_of(place));
    assert!(close(face.stored("Speed"), 0.75));
    assert_eq!(shown_control(&face.window.app), Some(face.control("Speed")));
}

/// On a small span the figure of the low end reaches the sine.
#[test]
fn a_press_in_a_spans_figure_that_is_being_typed_in_is_the_texts() {
    let mut face = every_kind();
    let low = face.control("Window Low");
    set(&mut face.window.app, low, 0.0);
    face.play(true);
    let place = face.place("Window Low");
    face.window
        .click(Point::new(place.x + 14.0, place.center_y()));
    face.window.rest();
    face.window.type_text("0.2");
    assert!(face.window.app.device_chain.face.exact.is_some());
    face.window.click(sine_of(place));
    assert_eq!(shown_control(&face.window.app), None);
}

/// Another hand may take the LFO away before this one lets go.
#[test]
fn a_press_on_a_sine_whose_lfo_goes_gives_the_control_nothing() {
    for name in DRAGGED {
        let mut face = every_kind();
        let at = sine_on(&mut face, name);
        let values = |face: &Face| {
            let names = face.controls.iter().map(|(name, _)| name);
            names.map(|name| face.stored(name)).collect::<Vec<_>>()
        };
        let before = values(&face);
        press(&mut face.window, at);
        let devices = vec![face.lfo];
        run(&mut face.window.app, ProjectEdit::RemoveDevices { devices });
        face.play(true);
        face.release();
        assert_eq!(values(&face), before, "{name}");
        assert_eq!(shown_control(&face.window.app), None, "{name}");
    }
}

/// The next control takes the place of one that goes, and it wasn't pressed.
#[test]
fn a_press_on_a_sine_goes_with_its_control() {
    for by in [Vector::ZERO, Vector::new(40.0, 0.0)] {
        let mut face = every_kind();
        let (speed, voices) = (face.control("Speed"), face.stored("Voices"));
        let at = sine_of(face.place("Speed"));
        press(&mut face.window, at);
        let DeviceRef::Chain(surface) = speed.parameter.device;
        let keys = vec![EntryKey(speed.parameter.key.0)];
        define(
            &mut face.window.app,
            surface,
            DefinitionEdit::RemoveEntries { keys },
        );
        face.play(true);
        assert!(face.place("Voices").contains(at), "it stands there now");
        let position = at + by;
        face.window.cursor = position;
        let moved = iced::mouse::Event::CursorMoved { position };
        face.window.event(Event::Mouse(moved));
        face.release();
        assert_eq!(shown_control(&face.window.app), None, "{by:?}");
        assert_eq!(face.stored("Voices"), voices, "{by:?}");
    }
}

#[test]
fn a_press_on_a_sine_is_dropped_when_the_window_loses_the_focus() {
    let mut face = every_kind();
    let before = face.stored("Speed");
    let at = sine_of(face.place("Speed"));
    press(&mut face.window, at);
    face.window
        .event(Event::Window(iced::window::Event::Unfocused));
    face.release();
    assert_eq!(shown_control(&face.window.app), None);
    assert_eq!(face.stored("Speed"), before);
}
