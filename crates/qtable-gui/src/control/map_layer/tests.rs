use super::*;
use crate::control::help::{Hover, Identity, widget_with};
use crate::control_focus::test_registry::TestHelp;
use iced::advanced::widget::Tree;
use iced::widget::{Space, button, column, scrollable};
use iced::{Point, Size};
use qtable_engine::model::SceneId;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Hover(Hover<TestHelp>),
    Pick(ControlRef),
    Touched(ControlRef),
    Pressed(&'static str),
}

fn scene(id: u64) -> ControlRef {
    ControlRef::Scene(SceneId(id))
}

fn declaring<'a>(content: impl Into<Element<'a, Msg>>, drives: ControlRef) -> Element<'a, Msg> {
    widget_with(
        content,
        Identity {
            help: TestHelp::Volume,
            drives: Some(drives),
        },
        None,
        Msg::Hover,
    )
}

fn run(
    mut element: Element<'_, Msg>,
    size: Size,
    events: &[(Event, Point)],
) -> (Vec<Msg>, Vec<bool>, Vec<(Rectangle, ControlRef)>) {
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, size),
    );
    let viewport = Rectangle::with_size(size);
    let mut messages = Vec::new();
    let mut captured = Vec::new();
    for (event, at) in events {
        let mut shell = Shell::new(&mut messages);
        element.as_widget_mut().update(
            &mut tree,
            event,
            Layout::new(&node),
            mouse::Cursor::Available(*at),
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut shell,
            &viewport,
        );
        captured.push(shell.is_event_captured());
    }
    let regions = collect(|operation| {
        element
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, operation)
    });
    (messages, captured, regions)
}

fn click(at: Point) -> Vec<(Event, Point)> {
    vec![
        (Event::Mouse(mouse::Event::CursorMoved { position: at }), at),
        (
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            at,
        ),
        (
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            at,
        ),
    ]
}

fn two_buttons<'a>(active: bool) -> Element<'a, Msg> {
    map_layer(
        column![
            declaring(
                button("mapped")
                    .on_press(Msg::Pressed("mapped"))
                    .width(100)
                    .height(20),
                scene(1)
            ),
            button("plain")
                .on_press(Msg::Pressed("plain"))
                .width(100)
                .height(20),
        ],
        active,
        crate::control::LIVE_DARK,
        crate::control::LIVE_DARK.learn_midi,
        HashMap::new(),
        Vec::new(),
        None,
        move |hit, modifiers| {
            let control = hit.control()?.clone();
            (active || modifiers.command()).then_some(Msg::Pick(control))
        },
        |control| Some(Msg::Touched(control)),
    )
}

fn picks(messages: &[Msg]) -> Vec<&Msg> {
    messages
        .iter()
        .filter(|m| !matches!(m, Msg::Hover(_)))
        .collect()
}

#[test]
fn a_click_on_a_mappable_control_picks_it_and_does_not_operate_it() {
    let (messages, captured, _) = run(
        two_buttons(true),
        Size::new(100.0, 40.0),
        &click(Point::new(10.0, 10.0)),
    );
    assert_eq!(picks(&messages), [&Msg::Pick(scene(1))]);
    assert_eq!(captured, [false, true, false]);
}

#[test]
fn a_control_that_declares_nothing_still_operates_in_map_mode() {
    let (messages, _, _) = run(
        two_buttons(true),
        Size::new(100.0, 40.0),
        &click(Point::new(10.0, 30.0)),
    );
    assert_eq!(picks(&messages), [&Msg::Pressed("plain")]);
}

#[test]
fn outside_map_mode_the_layer_only_says_which_control_was_pressed() {
    let (messages, _, regions) = run(
        two_buttons(false),
        Size::new(100.0, 40.0),
        &click(Point::new(10.0, 10.0)),
    );
    // The press, then the click the button makes of its release.
    assert_eq!(
        picks(&messages)[..],
        [&Msg::Touched(scene(1)), &Msg::Pressed("mapped")]
    );
    // The declaration is still there for the operation; only the layer is off.
    assert_eq!(regions.len(), 1);
    let plain = click(Point::new(10.0, 30.0));
    let (messages, ..) = run(two_buttons(false), Size::new(100.0, 40.0), &plain);
    assert_eq!(picks(&messages), [&Msg::Pressed("plain")]);
}

/// The key and the press can come in one batch, before the app has heard of the key.
#[test]
fn a_press_is_judged_by_the_keys_held_as_it_lands() {
    let at = Point::new(10.0, 10.0);
    let held = |modifiers| {
        let changed = iced::keyboard::Event::ModifiersChanged(modifiers);
        (Event::Keyboard(changed), at)
    };
    let mut events = vec![held(Modifiers::COMMAND)];
    events.extend(click(at));
    events.push(held(Modifiers::NONE));
    events.extend(click(at));
    let (messages, ..) = run(two_buttons(false), Size::new(100.0, 40.0), &events);
    let picked = Msg::Pick(scene(1));
    let (touched, pressed) = (Msg::Touched(scene(1)), Msg::Pressed("mapped"));
    assert_eq!(picks(&messages), [&picked, &touched, &pressed]);
}

/// A control in two parts, a point between them, has one frame, one that shows twice has two, and no other has any.
#[test]
fn a_frame_goes_round_each_place_a_control_shows() {
    let at = |x: f32, y: f32| Rectangle::new(Point::new(x, y), Size::new(20.0, 40.0));
    let regions = [
        (at(0.0, 0.0), scene(1)),
        (at(21.0, 0.0), scene(2)),
        (at(60.0, 0.0), scene(3)),
        (at(100.0, 60.0), scene(1)),
    ];
    let halves = Rectangle::new(Point::ORIGIN, Size::new(41.0, 40.0));
    let framed = frames(&regions, &[scene(1), scene(2)]);
    assert_eq!(framed, [halves, at(100.0, 60.0)]);
    assert!(frames(&regions, &[]).is_empty());
}

/// What a press selects is known by the time the layer says where it was.
#[test]
fn the_layer_speaks_after_what_the_press_itself_did() {
    let at_once = iced::widget::mouse_area(Space::new().width(100).height(20))
        .on_press(Msg::Pressed("at once"));
    let layered = map_layer(
        declaring(at_once, scene(1)),
        false,
        crate::control::LIVE_DARK,
        crate::control::LIVE_DARK.learn_midi,
        HashMap::new(),
        Vec::new(),
        None,
        |_, _| None,
        |control| Some(Msg::Touched(control)),
    );
    let click = click(Point::new(10.0, 10.0));
    let (messages, ..) = run(layered, Size::new(100.0, 20.0), &click);
    assert_eq!(
        picks(&messages)[..],
        [&Msg::Pressed("at once"), &Msg::Touched(scene(1))]
    );
}

#[test]
fn regions_scrolled_out_of_their_viewport_are_cut_or_dropped() {
    let rows = column((1..=4).map(|id| declaring(Space::new().width(100).height(20), scene(id))));
    let (_, _, regions) = run(
        scrollable(rows).height(50).into(),
        Size::new(100.0, 50.0),
        &[],
    );
    let found: Vec<_> = regions
        .iter()
        .map(|(rect, control)| (control.clone(), rect.y, rect.height))
        .collect();
    assert_eq!(
        found,
        [
            (scene(1), 0.0, 20.0),
            (scene(2), 20.0, 20.0),
            (scene(3), 40.0, 10.0)
        ]
    );
}

#[test]
fn a_low_cell_says_its_name_and_source_on_one_line() {
    assert_eq!(written("Hue", "CC20", 36.0), "Hue\nCC20");
    assert_eq!(written("Brightness", "CC20", 10.0), "Brightness  CC20");
    assert_eq!(written("", "C1", 11.0), "C1");
    assert_eq!(written("B", "", 40.0), "B");
}

/// A number box that is scrolled out of view has no frame, and its pad still says where to click.
#[test]
fn a_number_box_out_of_view_is_not_framed() {
    let pad = Rectangle::new(Point::new(0.0, 0.0), Size::new(100.0, 100.0));
    let number = |x: f32| Rectangle::new(Point::new(x, 80.0), Size::new(30.0, 16.0));
    let mut declared = DeclaredNumbers::new(
        ["X", "Y"],
        [number(0.0), number(60.0)],
        [Some(scene(1)), Some(scene(2))],
    );
    // What shows of the pad, and the boxes that do.
    for (width, height, boxes) in [(100.0, 100.0, 2), (50.0, 100.0, 1), (100.0, 40.0, 0)] {
        let mut collector = Collector::default();
        let port = Rectangle::with_size(Size::new(width, height));
        collector.shown.scrollable(port, Vector::ZERO);
        collector.shown.enter();
        collector.custom(None, pad, &mut declared);
        let at = Point::new(10.0, 10.0);
        let frames = collector.out.pointed(at, &|_| Some(true));
        assert_eq!(frames.len(), boxes, "{width} x {height}: {frames:?}");
        assert!(
            frames.iter().all(|(place, _)| place.width > 0.0),
            "{frames:?}"
        );
        assert_eq!(collector.out.hit(at), Some(Hit::Between(["X", "Y"])));
    }
}
