use super::*;
use crate::device_chain::monitor_face::{self, tests as fixture};
use iced::advanced::{Layout, Shell, layout, widget::Tree};
use iced::{Event, Rectangle, keyboard, mouse};
use std::time::Duration;

#[test]
fn full_particle_message_formats_all_192_typed_arguments() {
    let snapshot = Snapshot {
        at: Instant::now(),
        address: "/particles/update".into(),
        args: (0..192).map(|i| OscType::Float(i as f32 + 0.125)).collect(),
    };
    let open = Open {
        at: Point::ORIGIN,
        snapshot,
        time: "12:34:56.789".into(),
    };
    let text = contents(&open);
    let (mut app, _) = fixture::app();
    app.open_overlay(Overlay::MonitorMessage(open));
    let task = crate::update::update(&mut app, msg(Action::CopyInspection));
    use iced::futures::{FutureExt, StreamExt};
    let mut stream = iced_runtime::task::into_stream(task).expect("Copy produces a task");
    let action = stream
        .next()
        .now_or_never()
        .flatten()
        .expect("clipboard action");
    match action {
        iced_runtime::Action::Clipboard(iced_runtime::clipboard::Action::Write {
            contents,
            ..
        }) => assert_eq!(contents, text),
        other => panic!("unexpected copy action: {other:?}"),
    }
    assert!(text.starts_with("/particles/update\nTime 12:34:56.789\n192 arguments\n"));
    let values: Vec<_> = text.lines().skip(3).collect();
    assert_eq!(values.len(), 192);
    for (i, line) in values.iter().enumerate() {
        assert_eq!(*line, format!("{}  Float {}", i + 1, i as f32 + 0.125));
    }
}

#[test]
fn inspection_preserves_types_precision_strings_blobs_and_nested_values() {
    for (arg, expected) in [
        (OscType::Int(-3), "Int -3"),
        (OscType::Float(0.12345679), "Float 0.12345679"),
        (
            OscType::Double(0.123456789012345),
            "Double 0.123456789012345",
        ),
        (OscType::Long(i64::MAX), "Long 9223372036854775807"),
        (OscType::String("a\n\"b".into()), "String \"a\\n\\\"b\""),
        (OscType::Char('x'), "Char 'x'"),
        (OscType::Blob(vec![0, 0xab, 0xff]), "Blob 0x00ABFF"),
        (OscType::Bool(false), "Bool false"),
        (OscType::from((12, 34)), "Time seconds=12 fractional=34"),
        (OscType::Nil, "Nil"),
        (OscType::Inf, "Inf"),
        (
            OscType::Array([OscType::Int(1), OscType::Bool(true)].into_iter().collect()),
            "Array [Int 1, Bool true]",
        ),
    ] {
        assert_eq!(argument(&arg), expected);
    }
}

/// Deliver a real right press through the Monitor's widget tree, as a user would.
fn right_press(app: &App, id: qtable_engine::model::DeviceId) -> Vec<Message> {
    let device = app.project().device(id).unwrap().1;
    let mut view = monitor_face::view(app, device, crate::control_focus::View::Track);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&view);
    let size = Size::new(detail::MONITOR_WIDTH, detail::DEVICE_BODY_HEIGHT);
    let node =
        view.as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    let mut messages = Vec::new();
    view.as_widget_mut().update(
        &mut tree,
        &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        Layout::new(&node),
        mouse::Cursor::Available(Point::new(40.0, 40.0)),
        &renderer,
        &mut iced::advanced::clipboard::Null,
        &mut Shell::new(&mut messages),
        &Rectangle::with_size(size),
    );
    messages
}

#[test]
fn right_click_in_both_views_grabs_the_drawn_message_and_survives_refresh_and_clear() {
    use qtable_engine::model::MonitorView;
    for mode in [MonitorView::Table, MonitorView::Log] {
        let (mut app, id) = fixture::app();
        fixture::act(&mut app, Action::View(id, mode));
        let now = Instant::now();
        let (sent, _) = fixture::message("/held", now, None);
        let wall = app.engine.sent_wall_time(now);
        let expected_time = clock_text(wall, local_offset(wall));
        app.monitors.entry(id).feed = fixture::feed(
            vec![fixture::row("/held", sent.args.clone(), now, now)],
            vec![(sent, wall)],
            now,
        );
        app.cursor = Point::new(40.0, 40.0);
        let clicked = app.cursor;
        let messages = right_press(&app, id);
        assert_eq!(messages.len(), 1, "{mode:?}: {messages:?}");
        // A tick can run before the published action is delivered. Its index/address must
        // never be looked up again in this newer feed.
        app.monitors.entry(id).feed = fixture::feed(vec![], vec![], now + Duration::from_secs(1));
        for message in messages {
            fixture::send(&mut app, message);
        }
        let Some(Overlay::MonitorMessage(open)) = app.overlay.clone() else {
            panic!("right press must inspect");
        };
        assert_eq!(
            open.at, clicked,
            "anchor to the clicked row's pointer position"
        );
        assert_eq!(open.snapshot.address, "/held");
        assert_eq!(
            open.snapshot.args,
            vec![OscType::Float(0.5), OscType::Int(3)]
        );
        assert_eq!(open.time, expected_time);
        fixture::act(&mut app, Action::Clear(id));
        fixture::send(&mut app, Message::Tick);
        assert_eq!(app.overlay, Some(Overlay::MonitorMessage(open)));
        assert!(
            !fixture::settings(&app, id).paused,
            "inspection leaves live traffic running"
        );
        let taken = crate::menu_keys::keyboard(
            &mut app,
            &keyboard::Key::Named(keyboard::key::Named::Escape),
            keyboard::Modifiers::default(),
            false,
            true,
        );
        assert!(taken.is_some());
        assert!(app.overlay.is_none());
    }
}

#[test]
fn inspector_fits_its_text_and_stays_beside_a_monitor_click_near_window_edges() {
    let window = Size::new(1024.0, 768.0);
    let mut open = Open {
        at: Point::new(790.0, 650.0),
        snapshot: Snapshot {
            at: Instant::now(),
            address: "/stage/pt".into(),
            args: (0..193).map(|i| OscType::Float(i as f32 + 0.125)).collect(),
        },
        time: "12:34:56.789".into(),
    };
    let size = panel_size(crate::control::pixels::Pixels::UNFITTED, &open, window);
    assert!(
        size.width > 100.0 && size.width < 250.0,
        "compact numeric message: {size:?}"
    );
    let at = Anchor::point(open.at).place(size, window);
    assert_eq!(at.x, open.at.x, "room to open at the Monitor, to its right");
    assert_eq!(at.y + size.height, open.at.y, "flip above the clicked row");
    open.at.x = 1015.0;
    let at = Anchor::point(open.at).place(size, window);
    assert!(
        at.x > 700.0,
        "stay by the Monitor rather than at the window's far left"
    );
    assert_eq!(at.x + size.width, open.at.x);
    assert!(at.y >= 0.0 && at.y + size.height <= window.height);

    open.snapshot.address = "/a/longer/address/that/needs/more/space/for/inspection".into();
    assert!(
        panel_size(crate::control::pixels::Pixels::UNFITTED, &open, window).width > size.width,
        "address determines the width too"
    );
    open.snapshot.args = vec![OscType::String("long ".repeat(200))];
    assert_eq!(
        panel_size(crate::control::pixels::Pixels::UNFITTED, &open, window).width,
        detail::MESSAGE_POPUP_MAX_WIDTH
    );
    let small = Size::new(140.0, 250.0);
    let bounded = panel_size(crate::control::pixels::Pixels::UNFITTED, &open, small);
    assert!(bounded.width <= small.width && bounded.height <= small.height);
}
