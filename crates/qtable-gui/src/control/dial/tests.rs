use super::*;
use crate::control_focus::test_registry::TestHelp;
use crate::control_focus::test_registry::TestKey;
use crate::control_focus::{ControlId, View};
use iced::widget::canvas::Program;
use iced::{Color, Size};

fn dial(fraction: f64, value: &str) -> Dial {
    Dial {
        fraction,
        value: value.into(),
        ..Default::default()
    }
}

fn hosted(fraction: f64) -> Hosted<impl Fn(f64) -> f64, impl Fn(f64) -> f64, TestKey> {
    Hosted {
        control: Control::new(
            ControlId::action(
                View::Track,
                "dial",
                crate::control_focus::ControlOwner::Track(qtable_engine::model::TrackId(1)),
            ),
            TestHelp::SurfaceValue,
            dial(fraction, "0"),
        ),
        focused: false,
        shift: false,
        theme: crate::control::LIVE_DARK,
        on_change: |fraction: f64| fraction,
        // A release reports itself as the negative of the value.
        on_release: |fraction: f64| -fraction,
    }
}

/// Alone in a cell on one row, on both, and in a row of controls.
const SIZES: [Size; 3] = [SIZE, Size::new(110.0, 101.0), Size::new(53.0, 20.0)];

#[test]
fn the_value_draws_beside_the_knob_or_under_a_large_one() {
    use iced::Element;
    use iced::advanced::renderer::Headless;
    use iced::advanced::{Layout, layout, renderer, widget::Tree};

    for (size, value) in SIZES
        .into_iter()
        .flat_map(|size| [(size, "0.25"), (size, "1")])
    {
        let whole = Rectangle::with_size(size);
        let (knob, number) = parts(whole, Form::Fit);
        assert!(
            knob.is_within(&whole) && number.is_within(&whole),
            "{size:?}"
        );
        assert!(knob.intersection(&number).is_none(), "{size:?}");
        assert_eq!(number.y > knob.y + knob.height, size.height > 100.0);
        let mut renderer = crate::grid::test_renderer();
        let mut widget: Element<'_, ()> = crate::control::pixels::Canvas::new(
            crate::control::pixels::Pixels::UNFITTED,
            Hosted {
                control: Control::new(
                    ControlId::<TestKey>::action(
                        View::Track,
                        "dial",
                        crate::control_focus::ControlOwner::Track(qtable_engine::model::TrackId(1)),
                    ),
                    TestHelp::SurfaceValue,
                    dial(0.25, value),
                ),
                focused: false,
                shift: false,
                theme: crate::control::LIVE_DARK,
                on_change: |_| (),
                on_release: |_| (),
            },
        )
        .width(size.width)
        .height(size.height)
        .into();
        let mut tree = Tree::new(&widget);
        let node = widget.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        assert_eq!(node.size(), size);
        widget.as_widget().draw(
            &tree,
            &mut renderer,
            &iced::Theme::Dark,
            &renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &whole,
        );
        let drawn = Size::new(size.width as u32, size.height as u32);
        let pixels = renderer.screenshot(drawn, 1.0, Color::BLACK);
        let inked = |place: Rectangle| {
            let rows = place.y as u32..(place.y + place.height) as u32;
            let columns = place.x as u32..(place.x + place.width) as u32;
            let mut places = rows.flat_map(|y| columns.clone().map(move |x| (x, y)));
            places.any(|(x, y)| pixels[((y * drawn.width + x) * 4) as usize..][..3] != [0, 0, 0])
        };
        assert!(inked(knob) && inked(number), "{size:?} {value}");
    }
}

#[test]
fn relative_drag_clamps_and_reverses_at_endpoints_without_dead_travel() {
    let mut drag = Drag {
        y: 200.0,
        fraction: 0.375,
    };
    assert!(!drag.move_to(200.0, false));
    assert!(drag.move_to(175.0, false));
    assert_eq!(drag.fraction, 0.625);
    assert!(drag.move_to(-500.0, false));
    assert_eq!(drag.fraction, 1.0);
    assert!(!drag.move_to(-600.0, false));
    assert!(drag.move_to(500.0, false));
    assert_eq!(drag.fraction, 0.0);
    assert!(drag.move_to(200.0, false));
    assert_eq!(drag.fraction, 1.0);
}

#[test]
fn press_publishes_nothing_and_a_drag_steps_from_the_held_value_then_releases() {
    let host = hosted(0.5);
    let bounds = Rectangle::with_size(SIZE);
    let mut state = Gesture::default();
    let at = |y| mouse::Cursor::Available(Point::new(20.0, y));
    let press = canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    let press = host.update(&mut state, &press, bounds, at(30.0)).unwrap();
    assert!(press.into_inner().0.is_none());
    let moved = canvas::Event::Mouse(mouse::Event::CursorMoved {
        position: Point::new(20.0, 10.0),
    });
    let (message, ..) = host
        .update(&mut state, &moved, bounds, at(10.0))
        .unwrap()
        .into_inner();
    assert_eq!(message, Some(0.7));
    let release = canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
    let (message, ..) = host
        .update(&mut state, &release, bounds, at(10.0))
        .unwrap()
        .into_inner();
    assert_eq!(message, Some(-0.7));
    assert!(host.update(&mut state, &moved, bounds, at(0.0)).is_none());
}

#[test]
fn a_window_losing_focus_ends_the_drag_with_a_release() {
    let host = hosted(0.25);
    let bounds = Rectangle::with_size(SIZE);
    let mut state = Gesture::default();
    let press = canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    host.update(
        &mut state,
        &press,
        bounds,
        mouse::Cursor::Available(Point::new(20.0, 30.0)),
    );
    let blur = canvas::Event::Window(iced::window::Event::Unfocused);
    let (message, ..) = host
        .update(&mut state, &blur, bounds, mouse::Cursor::Unavailable)
        .unwrap()
        .into_inner();
    assert_eq!(message, Some(-0.25));
}

#[test]
fn a_disabled_dial_ignores_the_pointer() {
    let mut host = hosted(0.5);
    host.control.state.enabled = false;
    let bounds = Rectangle::with_size(SIZE);
    let press = canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    let mut state = Gesture::default();
    assert!(
        host.update(
            &mut state,
            &press,
            bounds,
            mouse::Cursor::Available(Point::new(20.0, 30.0))
        )
        .is_none()
    );
    assert!(state.drag.is_none());
}

#[test]
fn the_arc_follows_live_and_goes_grey_when_inactive_or_disabled_while_text_keeps_its_ink() {
    let t = crate::control::LIVE_DARK;
    let kind = dial(0.5, "0.5");
    let active = kind.look(&t, State::default(), Interaction::Idle);
    assert_eq!(active.accent, t.value_arc);
    assert_eq!(active.ink, t.control_foreground);
    // Inactive but editable: the arc greys; the label, value and needle keep their ink.
    let inactive = State {
        inactive: true,
        ..State::default()
    };
    let look = kind.look(&t, inactive, Interaction::Idle);
    assert_eq!(look.accent, t.value_arc_inactive);
    assert_eq!(look.ink, t.control_foreground);
    // Disabled dims the ink too.
    let disabled = State {
        enabled: false,
        ..State::default()
    };
    let look = kind.look(&t, disabled, Interaction::Idle);
    assert_eq!(look.accent, t.value_arc_inactive);
    assert_eq!(look.ink, t.text_disabled);
}

#[test]
fn a_double_click_publishes_the_default_as_a_release_and_starts_no_drag() {
    let clock = crate::gesture_clock::test::Clock::new();
    let mut host = hosted(0.5);
    host.control = host.control.default_to(0.25);
    let mut state = Gesture::default();
    let at = |y| mouse::Cursor::Available(Point::new(20.0, y));
    let bounds = Rectangle::with_size(SIZE);
    let press = canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    let release = canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
    let message = |action: Option<canvas::Action<f64>>| action.and_then(|a| a.into_inner().0);
    // A press publishes nothing; the release reports the unchanged value.
    assert_eq!(
        message(host.update(&mut state, &press, bounds, at(30.0))),
        None
    );
    assert_eq!(
        message(host.update(&mut state, &release, bounds, at(30.0))),
        Some(-0.5)
    );
    clock.advance(std::time::Duration::from_millis(100));
    assert_eq!(
        message(host.update(&mut state, &press, bounds, at(30.0))),
        Some(-0.25)
    );
    let moved = canvas::Event::Mouse(mouse::Event::CursorMoved {
        position: Point::new(20.0, 10.0),
    });
    assert!(host.update(&mut state, &moved, bounds, at(10.0)).is_none());
    assert!(
        host.update(&mut state, &release, bounds, at(10.0))
            .is_none()
    );
}

#[test]
fn shift_drag_is_four_times_finer_and_changing_shift_has_no_jump() {
    let mut host = hosted(0.5);
    host.shift = true;
    let mut state = Gesture::default();
    let bounds = Rectangle::with_size(SIZE);
    let at = |y| mouse::Cursor::Available(Point::new(20.0, y));
    host.update(
        &mut state,
        &canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        bounds,
        at(30.0),
    );
    let moved = |y| {
        canvas::Event::Mouse(mouse::Event::CursorMoved {
            position: Point::new(20.0, y),
        })
    };
    let message = |a: Option<canvas::Action<f64>>| a.and_then(|a| a.into_inner().0);
    assert_eq!(
        message(host.update(&mut state, &moved(-10.0), bounds, at(-10.0))),
        Some(0.6)
    );
    host.update(
        &mut state,
        &canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(keyboard::Modifiers::NONE)),
        bounds,
        at(-10.0),
    );
    assert_eq!(
        message(host.update(&mut state, &moved(-10.0), bounds, at(-10.0))),
        None
    );
    assert_eq!(
        message(host.update(&mut state, &moved(-20.0), bounds, at(-20.0))),
        Some(0.7)
    );
}

#[test]
fn a_dial_with_close_neighbours_cuts_a_long_value_and_says_so() {
    let whole = Rectangle::with_size(Size::new(53.0, 26.0));
    let room = parts(whole, Form::Beside).1.width;
    let small = |value: &str| Dial {
        value: value.into(),
        form: Form::Beside,
        ..Default::default()
    };
    assert_eq!(small("1.00").shown(room), "1.00");
    let long = small("20000.00").shown(room);
    assert!(long.ends_with('…') && long.starts_with('2'), "{long}");
}

#[test]
fn a_window_losing_focus_ends_a_drag_and_the_arrow_held_through_it() {
    use crate::control::hand_events::{BLUR, NONE, NOWHERE, PRESS, key, key_up, moved};
    let up = iced::keyboard::key::Named::ArrowUp;
    let mut host = hosted(0.5);
    host.focused = true;
    let mut state = Gesture::default();
    let bounds = Rectangle::with_size(SIZE);
    let mut said = |event, cursor| {
        let action = host.update(&mut state, &event, bounds, cursor);
        action.and_then(|action| action.into_inner().0)
    };
    let at = |y| mouse::Cursor::Available(Point::new(20.0, y));
    assert_eq!(said(key(up, NONE, false), NOWHERE), Some(0.51));
    said(PRESS, at(30.0));
    assert_eq!(said(moved(at(10.0)), at(10.0)), Some(0.7));
    assert_eq!(said(BLUR, NOWHERE), Some(-0.7));
    assert_eq!(
        said(moved(at(20.0)), at(20.0)),
        None,
        "nothing is held any more"
    );
    assert_eq!(said(key_up(up), NOWHERE), None);
}

/// The sine of a moved dial, at whatever size, is never run through by the band about its arc.
#[test]
fn a_dials_sine_stands_clear_of_its_band() {
    use crate::control::corner::SINE;
    let sizes = [
        (Size::new(110.0, 36.0), Form::Fit),
        (Size::new(110.0, 100.0), Form::Fit),
        (Size::new(53.0, 26.0), Form::Beside),
        (Size::new(52.0, UNDER_HEIGHT), Form::Under),
        (Size::new(60.0, 20.0), Form::Fit),
    ];
    for (size, form) in sizes {
        let x = sine_x(size, form).unwrap_or(SINE.x);
        let (knob, _) = parts(Rectangle::with_size(size), form);
        let [band, _] = moved::round(edge(knob));
        let foot = SINE.y + SINE.height;
        for corner in [Point::new(x, foot), Point::new(x + SINE.width, foot)] {
            let away = corner.distance(knob.center());
            assert!(away >= band, "{size:?} {form:?}: {away} within {band}");
        }
        // The narrowest has its sine past its edge, in the room that dials keep between them.
        assert!(x + SINE.width <= size.width + 6.0, "{size:?}: {x}");
    }
    let wide = sine_x(Size::new(110.0, 100.0), Form::Fit);
    assert_eq!(wide, None, "at the corner where there is room");
}
