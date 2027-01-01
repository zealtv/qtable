use super::*;
use iced::widget::Space;
use qtable_engine::model::{DeviceId, DeviceRef, FieldKey, ParameterKey, ParameterRef, TrackId};

/// How often a click on the sine says so, seen through `viewport`, where something before it may have `taken` the
/// press.
fn clicks(viewport: Rectangle, taken: bool) -> usize {
    let plays = FieldRef {
        parameter: ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(DeviceId(1)),
            key: ParameterKey("level".into()),
        },
        field: FieldKey("value".into()),
    };
    let marks = Marks {
        led: None,
        sine: Some(Sine::Moving),
    };
    let content = Space::new().width(60).height(20);
    let theme = crate::control::theme::LIVE_DARK;
    let place = Place::default();
    let mut element = marked(place, content, marks, Some(()), Some(&plays), &theme);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let limits = layout::Limits::new(Size::ZERO, Size::new(60.0, 20.0));
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let at = place.hit(node.bounds()).center();
    let mut said = Vec::new();
    for event in [
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        let mut shell = Shell::new(&mut said);
        if taken && matches!(event, mouse::Event::ButtonPressed(_)) {
            shell.capture_event();
        }
        element.as_widget_mut().update(
            &mut tree,
            &Event::Mouse(event),
            Layout::new(&node),
            mouse::Cursor::Available(at),
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut shell,
            &viewport,
        );
    }
    said.len()
}

#[test]
fn a_press_that_something_else_took_or_that_is_out_of_view_is_no_click_on_the_sine() {
    let whole = Rectangle::with_size(Size::new(60.0, 20.0));
    assert_eq!(clicks(whole, false), 1);
    assert_eq!(clicks(whole, true), 0, "taken");
    // Scrolled so that only the control's right half shows.
    let half = Rectangle {
        x: 30.0,
        width: 30.0,
        ..whole
    };
    assert_eq!(clicks(half, false), 0, "out of view");
}
