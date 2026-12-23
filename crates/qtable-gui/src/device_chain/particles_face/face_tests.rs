//! What a hand does to the face's controls, in the whole window.
use super::layout::{self, Part};
use super::tests::{collapse, set};
use super::*;
use crate::control_focus::View;
use crate::device_chain::typing_tests::{self, Window};
use crate::messages::Message;
use iced::keyboard::{Key, key::Named};
use iced::{Event, Point, Rectangle, mouse};
use qtable_engine::model::{NewDevice, ParticleParameter as P};

fn window(motion: ParticleMotion) -> (Window, DeviceId) {
    let (mut app, id) = typing_tests::device(NewDevice::Particles);
    collapse(&mut app, id);
    set(&mut app, id, P::Motion, motion as usize as f64);
    let _ = crate::update::update(&mut app, Message::CheckFieldFocus);
    (Window::new(app), id)
}

fn value(app: &App, id: DeviceId, parameter: P) -> f64 {
    particles_of(app, id).unwrap().1.values.get(parameter)
}

fn key(id: DeviceId, parameter: P) -> DraftKey {
    DraftKey::Particles(id, ParticlesField::Parameter(parameter))
}

fn control(id: DeviceId, parameter: P) -> ControlId {
    ControlId::field(View::Track, key(id, parameter))
}

fn part(mode: ParticleMotion, parameter: P) -> Part {
    let parts = layout::parts(mode);
    *parts.iter().find(|p| p.parameter == parameter).unwrap()
}

/// `place` on the face, in the window.
fn on_face(window: &Window, id: DeviceId, place: Rectangle) -> Rectangle {
    let count = window.bounds(control(id, P::Count));
    let own = part(ParticleMotion::Drift, P::Count).place;
    place + (count.position() - own.position())
}

#[test]
fn a_step_key_takes_count_one_up_or_down_and_gives_its_number_the_keyboard() {
    let (mut window, id) = window(ParticleMotion::Drift);
    let [down, up] = layout::STEPS.map(|place| on_face(&window, id, place).center());
    window.click(up);
    assert_eq!(value(&window.app, id, P::Count), 4.0);
    assert!(window.app.control_focus.has(control(id, P::Count)));
    window.click(down);
    window.click(down);
    assert_eq!(value(&window.app, id, P::Count), 2.0);
    window.undo();
    assert_eq!(value(&window.app, id, P::Count), 3.0, "a press is one step");
    // A number still being typed lands first, and the step starts from it.
    window.click(window.bounds(control(id, P::Count)).center());
    window.type_text("20");
    window.click(up);
    assert_eq!(value(&window.app, id, P::Count), 21.0);
    // At the ends there is no further to go.
    set(&mut window.app, id, P::Count, 64.0);
    window.click(up);
    assert_eq!(value(&window.app, id, P::Count), 64.0);
    set(&mut window.app, id, P::Count, 0.0);
    window.click(down);
    assert_eq!(value(&window.app, id, P::Count), 0.0);
}

#[test]
fn in_map_mode_a_step_key_steps_nothing() {
    let (mut window, id) = window(ParticleMotion::Drift);
    let up = on_face(&window, id, layout::STEPS[1]).center();
    window.app.map_mode.on = true;
    window.click(up);
    assert_eq!(value(&window.app, id, P::Count), 3.0);
}

#[test]
fn a_tab_chooses_its_mode_in_one_undo_step_and_the_arrows_go_along_them() {
    let (mut window, id) = window(ParticleMotion::Drift);
    let tabs = window.bounds(control(id, P::Motion));
    let tab = |n: f32| Point::new(tabs.x + tabs.width * (n + 0.5) / 4.0, tabs.center_y());
    for (index, mode) in ParticleMotion::ALL.into_iter().enumerate().rev() {
        window.click(tab(index as f32));
        let shown = particles_of(&window.app, id)
            .unwrap()
            .1
            .values
            .motion_mode();
        assert_eq!(shown, mode);
    }
    window.undo();
    assert_eq!(value(&window.app, id, P::Motion), 1.0);
    window.click(tab(1.0));
    window.key(Key::Named(Named::ArrowRight));
    assert_eq!(value(&window.app, id, P::Motion), 2.0);
    window.key(Key::Named(Named::ArrowLeft));
    window.key(Key::Named(Named::ArrowLeft));
    window.key(Key::Named(Named::ArrowLeft));
    assert_eq!(
        value(&window.app, id, P::Motion),
        0.0,
        "they stop at the end"
    );
}

#[test]
fn clear_points_stays_down_until_it_is_pressed_again() {
    let (mut window, id) = window(ParticleMotion::Drift);
    let clear = window.bounds(control(id, P::Clear)).center();
    window.click(clear);
    assert_eq!(value(&window.app, id, P::Clear), 1.0);
    window.click(clear);
    assert_eq!(value(&window.app, id, P::Clear), 0.0);
    window.key(Key::Named(Named::Enter));
    assert_eq!(value(&window.app, id, P::Clear), 1.0, "Return presses it");
}

/// Each kind of control on the face takes a typed number, in every mode.
#[test]
fn a_number_typed_at_each_control_lands_on_return() {
    for mode in ParticleMotion::ALL {
        let (mut window, id) = window(mode);
        for part in layout::parts(mode) {
            let parameter = part.parameter;
            if [P::Motion, P::Edges, P::Clear].contains(&parameter) {
                continue;
            }
            // Away from where a click would leave a slider's value as it was.
            window.click(window.bounds(control(id, parameter)).center());
            window.type_text("1");
            window.key(Key::Named(Named::Enter));
            assert_eq!(
                value(&window.app, id, parameter),
                1.0,
                "{mode:?} {parameter:?}"
            );
            assert_eq!(window.app.status.message(), None, "{parameter:?}");
        }
    }
}

/// The unit and the sign stand round the number and are no part of what is typed.
#[test]
fn a_number_shows_its_unit_and_types_without_it() {
    let (mut window, id) = window(ParticleMotion::Orbit);
    let period = control(id, P::OrbitPeriod);
    let area = window.bounds(period);
    // How wide the text in the box is, by its ink.
    let wide = |window: &mut Window| {
        let pixels = window.pixels();
        let across = typing_tests::SIZE.width as usize;
        let rows = area.y as usize + 4..(area.y + area.height) as usize - 4;
        let inked = |x: &usize| rows.clone().any(|y| pixels[(y * across + x) * 4] > 100);
        let columns = area.x as usize + 3..(area.x + area.width) as usize - 3;
        let inked: Vec<usize> = columns.filter(inked).collect();
        inked.last().unwrap() - inked[0]
    };
    let resting = wide(&mut window);
    set(&mut window.app, id, P::OrbitPeriod, 7.0);
    let one = wide(&mut window);
    assert!(one > 24, "7.00 s is {one} px wide, 20.00 s {resting}");
    window.click(area.center());
    window.type_text("7");
    let typed = wide(&mut window);
    assert!(typed < 10, "a 7 and the caret are {typed} px wide");
    window.key(Key::Named(Named::Enter));
    assert_eq!(value(&window.app, id, P::OrbitPeriod), 7.0);
}

#[test]
fn a_handle_held_brackets_the_controls_it_moves() {
    let (mut window, id) = window(ParticleMotion::Flock);
    let mouse = |window: &mut Window, event| window.event(Event::Mouse(event));
    let press = mouse::Event::ButtonPressed(mouse::Button::Left);
    let release = mouse::Event::ButtonReleased(mouse::Button::Left);
    // The cross stands in the middle of the picture, over the middle of the default room.
    let cross = on_face(&window, id, layout::PICTURE).center();
    window.cursor = cross;
    mouse(&mut window, mouse::Event::CursorMoved { position: cross });
    mouse(&mut window, press);
    assert_eq!(window.app.device_chain.particles.held, None);
    let position = cross + iced::Vector::new(20.0, 10.0);
    window.cursor = position;
    mouse(&mut window, mouse::Event::CursorMoved { position });
    let held = window.app.device_chain.particles.held;
    assert_eq!(held, Some((id, Handle::Centre)));
    // A bracket's corner stands just outside each of the two boxes, and by no other.
    let white = crate::control::LIVE_DARK.focus_stroke.into_rgba8();
    let bracketed = |window: &mut Window| -> Vec<P> {
        let pixels = window.pixels();
        let across = typing_tests::SIZE.width as usize;
        let parts = layout::parts(ParticleMotion::Flock);
        let parts = parts.iter().map(|p| p.parameter);
        let corner = |&p: &P| {
            let area = window.bounds(control(id, p));
            let at = ((area.y as usize - 2) * across + area.x as usize - 2) * 4;
            pixels[at..at + 3] == white[..3]
        };
        parts.filter(corner).collect()
    };
    assert_eq!(bracketed(&mut window), [P::CentreX, P::CentreY]);
    mouse(&mut window, release);
    assert_eq!(window.app.device_chain.particles.held, None);
    assert_eq!(bracketed(&mut window), []);
}

/// Count keeps its number and its keys while the points are cleared, but has no effect.
#[test]
fn count_dims_while_the_points_are_cleared() {
    let (mut window, id) = window(ParticleMotion::Drift);
    let brightest = |window: &mut Window| {
        let area = window.bounds(control(id, P::Count)).shrink(3.0);
        let pixels = window.pixels();
        let across = typing_tests::SIZE.width as usize;
        let rows = area.y as usize..(area.y + area.height) as usize;
        let columns = area.x as usize..(area.x + area.width) as usize;
        rows.flat_map(|y| columns.clone().map(move |x| (y * across + x) * 4))
            .map(|at| pixels[at])
            .max()
            .unwrap()
    };
    let lit = brightest(&mut window);
    set(&mut window.app, id, P::Clear, 1.0);
    let dim = brightest(&mut window);
    assert!(dim + 40 < lit, "{dim} against {lit}");
    window.click(on_face(&window, id, layout::STEPS[1]).center());
    assert_eq!(value(&window.app, id, P::Count), 4.0);
}
