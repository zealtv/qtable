//! Free chain order in the app (decided 2026-12-21): one pointer-to-gap answer for every drag,
//! the gap before a Surface taking a moved Monitor (the case asked for on 2026-12-19), a drag
//! ended by the pointer leaving the window, the empty chain's words on every kind of track, and
//! a Monitor's Info View saying what its place shows.
use super::*;
use crate::info::{Subject, monitor_lines};
use iced::advanced::{Layout, Shell, layout, widget::Tree};
use iced::{Event, Rectangle, Size, mouse};
use qtable_engine::engine::Engine;
use qtable_engine::model::{ChainGap, NewDevice};

fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}

fn add(app: &mut App, track: TrackId, kind: NewDevice, at: Option<ChainGap>) -> DeviceId {
    let old: Vec<_> = app
        .project()
        .track(track)
        .unwrap()
        .devices
        .iter()
        .map(|d| d.id)
        .collect();
    assert!(crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::AddDevice { track, kind, at }),
    ));
    let added = app
        .project()
        .track(track)
        .unwrap()
        .devices
        .iter()
        .find(|d| !old.contains(&d.id))
        .unwrap()
        .id;
    reconcile(app);
    added
}

/// The first track shown, with Particles, a Surface and a Monitor added unplaced: each lands where
/// its role puts it, so the chain reads Particles, Surface, Monitor.
fn app() -> (App, TrackId, [DeviceId; 3]) {
    let mut app = App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    );
    let track = app.project().tracks[0].id;
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    // An Output too, for the chains of every kind of track.
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddOutput {
            name: "Out".into(),
            host: "127.0.0.1".into(),
            port: 9,
        }),
    ));
    let particles = add(&mut app, track, NewDevice::Particles, None);
    let surface = add(&mut app, track, NewDevice::Surface, None);
    let monitor = add(&mut app, track, NewDevice::Monitor, None);
    assert_eq!(chain(&app, track), [particles, surface, monitor]);
    (app, track, [particles, surface, monitor])
}

fn chain(app: &App, track: TrackId) -> Vec<DeviceId> {
    app.project()
        .track(track)
        .unwrap()
        .devices
        .iter()
        .map(|d| d.id)
        .collect()
}

/// Every message the chain's host publishes for `event` with the pointer at `x` (in the chain's
/// own coordinates), the chain laid out as the app lays it out.
fn host_messages(app: &App, track: TrackId, event: Event, x: f32) -> Vec<Message> {
    let model = app.project().track(track).unwrap().clone();
    let renderer = crate::grid::test_renderer();
    let mut widget = host::region(
        iced::widget::row(
            model
                .devices
                .iter()
                .map(|d| frame::device(app, d, crate::control_focus::View::Track)),
        )
        .spacing(detail::CHAIN_GAP)
        .height(Length::Fill),
        &model,
        &app.project().definitions,
        &app.device_chain,
        Point::ORIGIN,
        app.theme,
    );
    let mut tree = Tree::new(&widget);
    let size = Size::new(5000.0, 200.0);
    let node =
        widget
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    let mut messages = vec![];
    widget.as_widget_mut().update(
        &mut tree,
        &event,
        Layout::new(&node),
        mouse::Cursor::Available(Point::new(x, 100.0)),
        &renderer,
        &mut iced::advanced::clipboard::Null,
        &mut Shell::new(&mut messages),
        &Rectangle::with_size(size),
    );
    messages
}

#[test]
fn every_x_over_a_chain_lands_in_the_gap_whose_stretch_holds_it() {
    let (app, track, [particles, target, monitor]) = app();
    let model = app.project().track(track).unwrap();
    let definitions = &app.project().definitions;
    let end = 3000.0;
    let spans = gaps::spans(model, definitions, end);
    assert_eq!(
        spans.iter().map(|(.., gap)| *gap).collect::<Vec<_>>(),
        [
            ChainGap::Before(particles),
            ChainGap::Before(target),
            ChainGap::Before(monitor),
            ChainGap::End
        ],
        "every gap, both ends included"
    );
    // The stretches tile the chain, and the pointer answer agrees with them everywhere.
    assert_eq!(spans[0].0, 0.0);
    for pair in spans.windows(2) {
        assert_eq!(pair[0].1, pair[1].0);
    }
    let mut x = 0.0;
    while x < end {
        let (.., gap) = spans
            .iter()
            .find(|(start, stop, _)| x >= *start && x < *stop)
            .unwrap();
        assert_eq!(gaps::gap_at(model, definitions, x), *gap, "at {x}");
        x += 7.0;
    }
    // Each bar stands just left of the device after its gap, the end's after the last device.
    for (i, gap) in [particles, target, monitor]
        .map(ChainGap::Before)
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            gaps::bar_x(model, definitions, gap, end),
            (gaps::offset(model, definitions, i) - 2.0).max(0.0)
        );
    }
    assert_eq!(
        gaps::bar_x(model, definitions, ChainGap::End, end),
        gaps::offset(model, definitions, 3) - 2.0
    );
}

#[test]
fn a_monitor_dragged_before_the_surface_lands_there_and_says_it_shows_particles_only() {
    // The case asked for on 2026-12-19: watch what Particles sends, not what the Surface sends.
    let (mut app, track, [particles, target, monitor]) = app();
    send(
        &mut app,
        Message::Device(Action::Begin(monitor, Point::ORIGIN)),
    );
    app.device_chain.drag.as_mut().unwrap().moved = true;
    let model = app.project().track(track).unwrap();
    // The left half of the Surface: the gap before it.
    let x = gaps::offset(model, &app.project().definitions, 1) + 10.0;
    let over = |messages: &[Message]| {
        messages
            .iter()
            .filter_map(|m| match m {
                Message::Device(Action::Over(over)) => Some(*over),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let moved = host_messages(
        &app,
        track,
        Event::Mouse(mouse::Event::CursorMoved {
            position: Point::ORIGIN,
        }),
        x,
    );
    assert_eq!(over(&moved), [Some(ChainGap::Before(target))]);
    for message in moved {
        send(&mut app, message);
    }
    let released = host_messages(
        &app,
        track,
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        x,
    );
    for message in released {
        send(&mut app, message);
    }
    assert_eq!(chain(&app, track), [particles, monitor, target]);
    assert_eq!(
        monitor_lines(app.project(), &Subject::Monitor(monitor)),
        [
            "Shows the clip's own messages and what Particles sends.",
            "Control Surface sits after it and isn't shown."
        ]
    );
}

#[test]
fn the_pointer_leaving_the_window_ends_a_chain_drag_and_a_later_release_moves_nothing() {
    let (mut app, track, [particles, target, monitor]) = app();
    send(
        &mut app,
        Message::Device(Action::Begin(monitor, Point::ORIGIN)),
    );
    drag_cursor(&mut app, Point::new(40.0, 0.0));
    send(
        &mut app,
        Message::Device(Action::Over(Some(ChainGap::Before(particles)))),
    );
    assert!(app.device_chain.drag.as_ref().is_some_and(|d| d.moved));
    let left = crate::window_event(
        Event::Mouse(mouse::Event::CursorLeft),
        iced::event::Status::Ignored,
    )
    .expect("the window reports the pointer leaving");
    send(&mut app, left);
    assert!(app.device_chain.drag.is_none(), "the drag ended");
    // The button comes up after the pointer comes back: no drag is left to drop.
    send(&mut app, Message::Device(Action::Finish));
    assert_eq!(chain(&app, track), [particles, target, monitor]);
}

/// The texts `element` draws, laid out 800 by 200.
fn rendered_texts(mut element: Element<'_, Message>) -> Vec<String> {
    use iced::advanced::widget::Operation;
    struct Texts(Vec<String>);
    impl Operation for Texts {
        fn text(&mut self, _: Option<&iced::widget::Id>, _: Rectangle, text: &str) {
            self.0.push(text.to_owned());
        }
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
    }
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, Size::new(800.0, 200.0)),
    );
    let mut texts = Texts(Vec::new());
    element
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut texts);
    texts.0
}

#[test]
fn an_empty_chain_asks_for_a_device_on_every_kind_of_track() {
    let (app, ..) = app();
    let project = app.project();
    let empty: Vec<_> = project
        .outputs
        .iter()
        .chain([&project.main])
        .chain(project.tracks.iter().skip(1).take(1))
        .filter(|t| t.devices.is_empty())
        .collect();
    assert!(
        empty
            .iter()
            .any(|t| t.kind == qtable_engine::model::TrackKind::Main)
    );
    assert!(
        empty
            .iter()
            .any(|t| t.kind == qtable_engine::model::TrackKind::Output)
    );
    for track in empty {
        let texts = rendered_texts(view(&app, track, crate::control_focus::View::Track));
        assert!(
            texts.iter().any(|t| t == EMPTY_CHAIN),
            "{:?}: {texts:?}",
            track.kind
        );
        assert!(
            !texts.iter().any(|t| t.contains("require")),
            "{:?}: {texts:?}",
            track.kind
        );
    }
}

#[test]
fn a_monitors_info_names_what_sits_before_and_after_it_from_the_chain() {
    let (mut app, track, [particles, target, monitor]) = app();
    let lines = |app: &App, id| monitor_lines(app.project(), &Subject::Monitor(id));
    // Far right: the whole track, and nothing after it.
    assert_eq!(
        lines(&app, monitor),
        ["Shows the clip's own messages and what Particles and Control Surface send."]
    );
    // Far left: the clip's own messages, and every device after it named.
    let first = add(
        &mut app,
        track,
        NewDevice::Monitor,
        Some(ChainGap::Before(particles)),
    );
    assert_eq!(
        lines(&app, first),
        [
            "Shows the clip's own messages only.",
            "Particles and Control Surface sit after it and aren't shown."
        ]
    );
    // Other Monitors add nothing, so none is named; a renamed device goes by its name.
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::RenameDevice {
            device: target,
            name: "Lights".into()
        }),
    ));
    assert_eq!(
        lines(&app, monitor),
        ["Shows the clip's own messages and what Particles and Lights send."]
    );
    // On Main and an Output: the whole scope.
    let main = app.project().main.id;
    let on_main = add(&mut app, main, NewDevice::Monitor, None);
    assert_eq!(
        lines(&app, on_main),
        ["Shows every message sent, as it reaches this place."]
    );
    let out = app.project().outputs[0].id;
    let on_output = add(&mut app, out, NewDevice::Monitor, None);
    assert_eq!(
        lines(&app, on_output),
        ["Shows every message sent to this Output, as it reaches this place."]
    );
    assert!(lines(&app, particles).is_empty(), "not a Monitor's subject");
}

#[test]
fn a_monitors_info_says_what_acts_on_the_messages_before_and_after_it() {
    let (mut app, track, [particles, _, monitor]) = app();
    let lines = |app: &App, id| monitor_lines(app.project(), &Subject::Monitor(id));
    let sends = "Shows the clip's own messages and what Particles and Control Surface send.";
    // A Delivery sends nothing of its own, so it isn't among the devices that send.
    let delivery = add(&mut app, track, NewDevice::Delivery, None);
    assert_eq!(
        lines(&app, monitor),
        [sends, "Delivery acts on them after it."]
    );
    let edit = ProjectEdit::MoveDevice {
        device: delivery,
        before: Some(particles),
    };
    assert!(crate::edit_actions::run_edit(&mut app, Command::Edit(edit)));
    assert_eq!(
        lines(&app, monitor),
        [sends, "Delivery acts on them first."]
    );
    let main = app.project().main.id;
    add(&mut app, main, NewDevice::Delivery, None);
    let on_main = add(&mut app, main, NewDevice::Monitor, None);
    let all = "Shows every message sent, as it reaches this place.";
    assert_eq!(lines(&app, on_main), [all, "Delivery acts on them first."]);
}

#[test]
fn hovering_a_monitors_body_shows_what_it_shows_folded_or_open() {
    let (mut app, _, [.., monitor]) = app();
    for expanded in [true, false] {
        assert!(
            crate::edit_actions::run_edit(
                &mut app,
                Command::Edit(ProjectEdit::SetDeviceExpanded {
                    device: monitor,
                    expanded
                }),
            ) || !expanded
        );
        let device = app.project().device(monitor).unwrap().1;
        let mut element = monitor_face::view(&app, device, crate::control_focus::View::Track);
        let renderer = crate::grid::test_renderer();
        let mut tree = Tree::new(&element);
        let size = Size::new(detail::MONITOR_WIDTH, detail::DEVICE_BODY_HEIGHT);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        // Low in the body: under the strip, among the rows.
        let point = Point::new(size.width / 2.0, size.height - 20.0);
        let mut messages = vec![];
        element.as_widget_mut().update(
            &mut tree,
            &Event::Mouse(mouse::Event::CursorMoved { position: point }),
            Layout::new(&node),
            mouse::Cursor::Available(point),
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut Shell::new(&mut messages),
            &Rectangle::with_size(size),
        );
        assert!(
            messages.iter().any(|m| matches!(m,
                Message::Info(crate::info::Hover::Enter(_, crate::info::Id::MonitorShows, Some(Subject::Monitor(id))))
                if *id == monitor)),
            "expanded {expanded}"
        );
    }
}
