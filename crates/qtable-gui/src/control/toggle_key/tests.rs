//! The key's three parts, each drawn or left out, and the switch's two values.
use super::*;
use crate::control::{LIVE_DARK, map_layer};
use crate::control_focus::ControlFocus;
use crate::control_focus::test_registry::{TestHelp, TestKey, TestMessage};
use iced::advanced::{Layout, Shell, layout, renderer, widget};
use iced::{Color, Event, Point, Size, keyboard, mouse};
use widget::{Operation, Tree};

type Id = crate::control_focus::ControlId<TestKey>;

const KEY: Size = Size::new(118.0, 61.0);

fn id() -> Id {
    Id::field(crate::control_focus::View::Track, TestKey(1))
}

fn key(parts: Parts, on: bool) -> Element<'static, TestMessage> {
    let focus = ControlFocus::<TestKey>::default();
    let kind = ToggleKey {
        word: if on { "On" } else { "Off" }.into(),
        value: if on { "1" } else { "0" }.into(),
        parts,
        name_room: 18.0,
    };
    let track = qtable_engine::model::TrackId(1);
    let control = Control::new(id(), TestHelp::SurfaceToggle, kind)
        .drives(qtable_engine::model::ControlRef::TrackActivator(track))
        .lit(on)
        .role(SizeRole::Fixed {
            width: KEY.width,
            height: KEY.height,
        });
    Controls::new(LIVE_DARK, &focus).toggle_key(control, TestMessage::Tick)
}

fn switch(values: [&str; 2], high: bool, inactive: bool) -> Element<'static, TestMessage> {
    let mut focus = ControlFocus::<TestKey>::default();
    focus.claim(id());
    let kind = ToggleSwitch {
        values: values.map(Into::into),
        high,
    };
    let control = Control::new(id(), TestHelp::SurfaceToggle, kind).inactive(inactive);
    Controls::new(LIVE_DARK, &focus)
        .toggle_switch(control, [TestMessage::Commit, TestMessage::Cancel])
}

/// A control drawn as a window draws it, after its first redraw.
struct Drawn {
    texts: Vec<(String, Rectangle)>,
    pixels: Vec<[u8; 4]>,
    size: Size,
}

fn draw(mut element: Element<'_, TestMessage>, size: Size) -> Drawn {
    use iced::advanced::renderer::Headless;
    struct Texts(Vec<(String, Rectangle)>);
    impl Operation for Texts {
        fn text(&mut self, _: Option<&widget::Id>, bounds: Rectangle, text: &str) {
            self.0.push((text.to_owned(), bounds));
        }
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
    }
    let mut renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let limits = layout::Limits::new(Size::ZERO, size);
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let mut texts = Texts(vec![]);
    element
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut texts);
    let redraw = iced::window::Event::RedrawRequested(iced::time::Instant::now());
    update(&mut element, &mut tree, &node, &Event::Window(redraw), None);
    element.as_widget().draw(
        &tree,
        &mut renderer,
        &iced::Theme::Dark,
        &renderer::Style::default(),
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::with_size(size),
    );
    let whole = Size::new(size.width as u32, size.height as u32);
    let pixels = renderer.screenshot(whole, 1.0, Color::BLACK);
    Drawn {
        texts: texts.0,
        pixels: pixels.as_chunks::<4>().0.to_vec(),
        size,
    }
}

fn update(
    element: &mut Element<'_, TestMessage>,
    tree: &mut Tree,
    node: &layout::Node,
    event: &Event,
    at: Option<Point>,
) -> Vec<TestMessage> {
    let mut messages = vec![];
    element.as_widget_mut().update(
        tree,
        event,
        Layout::new(node),
        at.map_or(mouse::Cursor::Unavailable, mouse::Cursor::Available),
        &crate::grid::test_renderer(),
        &mut iced::advanced::clipboard::Null,
        &mut Shell::new(&mut messages),
        &Rectangle::with_size(Size::new(200.0, 100.0)),
    );
    messages.retain(|message| !matches!(message, TestMessage::Info(_)));
    messages
}

/// What one event does to a fresh control.
fn sends(
    mut element: Element<'_, TestMessage>,
    event: &Event,
    at: Option<Point>,
) -> Vec<TestMessage> {
    let mut tree = Tree::new(&element);
    let limits = layout::Limits::new(Size::ZERO, KEY);
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &crate::grid::test_renderer(), &limits);
    update(&mut element, &mut tree, &node, event, at)
}

impl Drawn {
    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        self.pixels[y * self.size.width as usize + x]
    }

    fn words(&self) -> Vec<&str> {
        let texts = self.texts.iter().map(|(text, _)| text.as_str());
        texts.filter(|text| !text.is_empty()).collect()
    }
}

fn bytes(color: Color) -> [u8; 4] {
    color.into_rgba8()
}

fn enter(repeat: bool) -> Event {
    let key = keyboard::Key::Named(keyboard::key::Named::Enter);
    Event::Keyboard(keyboard::Event::KeyPressed {
        modified_key: key.clone(),
        key,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::NONE,
        text: None,
        repeat,
    })
}

const NAME_ALONE: Parts = Parts {
    lamp: false,
    word: false,
    value: false,
};

#[test]
fn a_key_draws_the_parts_it_is_given_and_no_other() {
    let t = LIVE_DARK;
    for on in [false, true] {
        let (fill, ink) = if on {
            (t.chosen_default, t.control_on_foreground)
        } else {
            (t.control_background, t.control_foreground)
        };
        for (parts, words) in [
            (
                Parts::FULL,
                [["Off", "0"], ["On", "1"]][on as usize].to_vec(),
            ),
            (Parts::PLAIN, vec![["Off", "On"][on as usize]]),
            (NAME_ALONE, vec![]),
        ] {
            let drawn = draw(key(parts, on), KEY);
            assert_eq!(drawn.words(), words, "{parts:?}, on={on}");
            assert_eq!(drawn.at(60, 30), bytes(fill), "{parts:?}, on={on}");
            // The lamp's left side, top to bottom, and its middle: filled when on.
            let side = (47..55).all(|y| drawn.at(5, y) == bytes(ink));
            assert_eq!(side, parts.lamp, "{parts:?}, on={on}");
            if parts.lamp {
                let middle = if on { ink } else { fill };
                assert_eq!(drawn.at(10, 51), bytes(middle), "on={on}");
            }
        }
    }
    assert_eq!(PARTS, Parts::FULL, "the accepted key");
}

#[test]
fn map_mode_covers_a_key_below_its_name() {
    let mut element = key(Parts::FULL, false);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let limits = layout::Limits::new(Size::ZERO, KEY);
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let found = map_layer::collect(|operation| {
        element
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, operation);
    });
    let covered: Vec<_> = found.into_iter().map(|(place, _)| place).collect();
    let below = Rectangle::new(Point::new(0.0, 18.0), Size::new(118.0, 43.0));
    assert_eq!(covered, [below]);
}

#[test]
fn a_switch_takes_the_other_value_by_click_or_return_and_leaves_the_chosen_one() {
    let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    let focused = TestMessage::Focused(id());
    // `Commit` stands for the low value and `Cancel` for the high one.
    for (high, other) in [(false, TestMessage::Cancel), (true, TestMessage::Commit)] {
        for (x, chosen) in [(10.0, !high), (43.0, high)] {
            let sent = sends(
                switch(["0", "1"], high, false),
                &press,
                Some(Point::new(x, 10.0)),
            );
            let expected = if chosen {
                vec![focused.clone()]
            } else {
                vec![other.clone(), focused.clone()]
            };
            assert_eq!(sent, expected, "high={high}, x={x}");
        }
        let key = |repeat| sends(switch(["0", "1"], high, false), &enter(repeat), None);
        assert_eq!(key(false), [other]);
        assert_eq!(key(true), [], "a held key doesn't flip it again");
    }
}

#[test]
fn a_switch_raises_the_chosen_value_in_grey_and_lies_flat_when_the_device_is_off() {
    let t = LIVE_DARK;
    let size = Size::new(SWITCH_WIDTH, CONTROL_HEIGHT);
    let (well, chip) = (bytes(t.control_background), bytes(t.pad_background));
    for high in [false, true] {
        let ends = |drawn: &Drawn| [drawn.at(5, 16), drawn.at(47, 16)];
        let drawn = draw(switch(["0", "1"], high, false), size);
        let expected = if high { [well, chip] } else { [chip, well] };
        assert_eq!(ends(&drawn), expected, "high={high}");
        // Nothing in it is coloured, so it doesn't read as a state.
        let inside = (2..18).flat_map(|y| (2..51).map(move |x| (x, y)));
        for (x, y) in inside {
            let [r, _, b, _] = drawn.at(x, y);
            assert!(r.abs_diff(b) < 12, "({x}, {y}): {:?}", drawn.at(x, y));
        }
        let off = draw(switch(["0", "1"], high, true), size);
        assert_eq!(ends(&off), [well, well], "high={high}, device off");
    }
}

#[test]
fn both_words_of_a_bool_fit_the_switch() {
    let size = Size::new(SWITCH_WIDTH, CONTROL_HEIGHT);
    for high in [false, true] {
        let drawn = draw(switch(["false", "true"], high, false), size);
        assert_eq!(drawn.words(), ["false", "true"]);
        let places: Vec<_> = drawn.texts.iter().map(|(_, place)| *place).collect();
        assert!(places[0].x >= 1.5, "{places:?}");
        assert!(
            places[0].x + places[0].width + 2.0 <= places[1].x,
            "{places:?}"
        );
        assert!(
            places[1].x + places[1].width <= SWITCH_WIDTH - 1.5,
            "{places:?}"
        );
    }
}
