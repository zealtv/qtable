use super::*;
use crate::selection::ColumnOwner;
use iced::advanced::{Layout, layout, renderer, widget::Tree};
use iced::keyboard::{Key, Modifiers, key::Named};
use qtable_engine::engine::Engine;

fn app() -> App {
    App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    )
}
fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}
fn press(app: &mut App) {
    send(
        app,
        Message::Browser(Action::Press(NewDevice::Surface.into())),
    );
}
fn draw<M>(
    mut element: Element<'_, M>,
    geometry: &Geometry,
    size: Size,
    at: Point,
    viewport: Rectangle,
) {
    geometry.borrow_mut().clear();
    let mut renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size))
        .move_to(at);
    element.as_widget().draw(
        &tree,
        &mut renderer,
        &iced::Theme::Dark,
        &renderer::Style::default(),
        Layout::new(&node),
        iced::mouse::Cursor::Unavailable,
        &viewport,
    );
}
/// The place under `cursor` for a device.
fn hit(geometry: &Geometry, cursor: Point) -> Option<DropTarget> {
    super::hit(geometry, &NewDevice::Surface.into(), cursor)
}
fn zone(app: &App, target: DropTarget) {
    app.browser.geometry.borrow_mut().insert(
        "test",
        vec![(
            Rectangle::new(Point::new(100.0, 100.0), Size::new(100.0, 100.0)),
            target,
        )],
    );
}
fn drag(app: &mut App, target: DropTarget) {
    app.cursor = Point::ORIGIN;
    press(app);
    zone(app, target);
    send(app, Message::CursorMoved(Point::new(120.0, 120.0)));
    assert!(app.device_drag.as_ref().unwrap().moved);
    assert_eq!(app.device_drag.as_ref().unwrap().over, Some(target));
    send(app, Message::Browser(Action::Release));
}

#[test]
fn double_click_loads_one_empty_surface_and_reveals_it() {
    let clock = crate::gesture_clock::test::Clock::new();
    let mut app = app();
    let track = app.project().tracks[0].id;
    send(
        &mut app,
        Message::Grid(crate::grid::Action::Select(track, 0)),
    );
    app.chrome.detail_open = false;
    let revision = app.project_revision();
    clock.advance(std::time::Duration::from_millis(100));
    press(&mut app);
    send(&mut app, Message::Browser(Action::Release));
    assert_eq!(app.project_revision(), revision);
    clock.advance(std::time::Duration::from_millis(100));
    press(&mut app);
    send(&mut app, Message::Browser(Action::Release));
    assert_eq!(app.project_revision(), revision + 1);
    let device = &app.project().track(track).unwrap().devices[0];
    assert_eq!(device.name, "Control Surface");
    // A fresh Surface: no entries, no Target Path and no values.
    let surface = device.surface_view(&app.project().definitions).unwrap();
    assert!(surface.events().is_empty() && surface.parameters().is_empty());
    assert!(surface.path().is_empty() && surface.instance.values.is_empty());
    assert_eq!(app.selection.devices, [device.id]);
    assert_eq!(app.selection.anchor, Some(track));
    assert_eq!(app.selection.inspector_tab, Tab::Track);
    assert!(app.chrome.detail_open);
    assert_eq!(app.focus, Focus::Detail);
}

#[test]
fn no_track_reports_notice_and_browser_keys_respect_text_focus() {
    let mut app = app();
    let revision = app.project_revision();
    send(&mut app, Message::SetFocus(Focus::Browser));
    assert!(app.chrome.browser_open);
    let key = |key, ignored| Message::KeyPressed {
        key: Key::Named(key),
        modifiers: Modifiers::NONE,
        repeat: false,
        ignored,
    };
    send(&mut app, key(Named::Enter, true));
    assert_eq!(app.project_revision(), revision);
    assert_eq!(
        app.status.message(),
        Some("Select a track to load a device")
    );
    let track = app.project().tracks[0].id;
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    send(&mut app, Message::SetFocus(Focus::Browser));
    app.browser.selected = None;
    send(&mut app, key(Named::ArrowDown, true));
    // The list opens on its first kind, the Surface, at the head of the Sources.
    assert_eq!(app.browser.selected, Some(Item::Device(NewDevice::Surface)));
    send(&mut app, key(Named::Enter, false));
    assert_eq!(app.project_revision(), revision);
    send(&mut app, key(Named::Enter, true));
    assert_eq!(app.project_revision(), revision + 1);
}

#[test]
fn drops_load_only_on_tracks_with_clips() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::CreateGroup {
            tracks: vec![track],
        }),
    );
    let group = app.project().group_tracks().next().unwrap().id;
    send(
        &mut app,
        Message::Outputs(crate::messages::OutputMessage::AddOutput),
    );
    let output = app.project().outputs[0].id;
    let main = app.project().main.id;
    drag(&mut app, DropTarget::Column(track));
    assert_eq!(app.selection.inspector_tab, Tab::Track);
    assert_eq!(app.selection.anchor, Some(track));
    for id in [group, output, main] {
        for target in [
            DropTarget::Column(id),
            DropTarget::Chain {
                track: id,
                before: None,
            },
        ] {
            let revision = app.project_revision();
            app.cursor = Point::ORIGIN;
            press(&mut app);
            zone(&app, target);
            send(&mut app, Message::CursorMoved(Point::new(120.0, 120.0)));
            assert!(app.device_drag.as_ref().unwrap().over.is_none());
            assert!(app.device_drag.as_ref().unwrap().refused.is_some());
            assert!(landing::landing(&app, &NewDevice::Surface.into(), target).is_err());
            send(&mut app, Message::Browser(Action::Release));
            assert_eq!(app.project_revision(), revision);
            assert!(app.project().track(id).unwrap().devices.is_empty());
        }
        send(
            &mut app,
            Message::Grid(crate::grid::Action::SelectColumn(
                if id == group {
                    ColumnOwner::Group(id)
                } else {
                    ColumnOwner::Track(id)
                },
                None,
            )),
        );
        let _ = update(&mut app, Action::Load);
        assert!(
            app.status
                .message()
                .unwrap()
                .contains("Control Surface needs a track with clips")
        );
    }
}

/// Hold a Surface from the Browser over `at`, with no zone under it, and let go.
fn drop_at(app: &mut App, at: Point) {
    app.cursor = Point::ORIGIN;
    press(app);
    send(app, Message::CursorMoved(at));
    assert!(app.device_drag.as_ref().unwrap().moved);
    send(app, Message::Browser(Action::Release));
}

#[test]
fn a_refused_drop_says_why_in_the_status_bar() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::CreateGroup {
            tracks: vec![track],
        }),
    );
    let group = app.project().group_tracks().next().unwrap().id;
    let revision = app.project_revision();
    app.cursor = Point::ORIGIN;
    press(&mut app);
    zone(&app, DropTarget::Column(group));
    send(&mut app, Message::CursorMoved(Point::new(120.0, 120.0)));
    send(&mut app, Message::Browser(Action::Release));
    assert_eq!(app.project_revision(), revision);
    assert_eq!(
        app.status.message(),
        Some("Control Surface needs a track with clips")
    );
    assert_eq!(app.status.severity(), crate::status::Severity::Error);
}

#[test]
fn letting_go_where_nothing_takes_a_drop_says_so_except_over_the_browser() {
    let mut app = app();
    let revision = app.project_revision();
    app.chrome.browser_open = true;
    let width = app.dividers.browser_width();
    // Back over the Browser: the drag just ends.
    drop_at(&mut app, Point::new(width / 2.0, 200.0));
    assert_eq!(app.status.message(), None);
    // Anywhere else with no zone: the drag says why while held, and the bar on release.
    app.cursor = Point::ORIGIN;
    press(&mut app);
    send(
        &mut app,
        Message::CursorMoved(Point::new(width + 50.0, 200.0)),
    );
    assert_eq!(
        app.device_drag.as_ref().unwrap().refused.as_deref(),
        Some("Drop on a track or its device chain")
    );
    send(&mut app, Message::Browser(Action::Release));
    assert_eq!(
        app.status.message(),
        Some("Drop on a track or its device chain")
    );
    assert_eq!(app.project_revision(), revision);
}

#[test]
fn chain_drop_inserts_at_marker_and_cancelled_or_short_drags_do_nothing() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    drag(&mut app, DropTarget::Column(track));
    let first = app.selection.devices[0];
    drag(
        &mut app,
        DropTarget::Chain {
            track,
            before: Some(first),
        },
    );
    let second = app.selection.devices[0];
    assert_eq!(
        app.project()
            .track(track)
            .unwrap()
            .devices
            .iter()
            .map(|d| d.id)
            .collect::<Vec<_>>(),
        [second, first]
    );
    let revision = app.project_revision();
    for cancel in [
        Message::CancelField,
        Message::CommitField,
        Message::ToggleRegion(crate::chrome::Region::Browser),
    ] {
        app.cursor = Point::ORIGIN;
        press(&mut app);
        send(&mut app, Message::CursorMoved(Point::new(120.0, 120.0)));
        send(&mut app, cancel);
        send(&mut app, Message::Browser(Action::Release));
        assert_eq!(app.project_revision(), revision);
        assert!(app.device_drag.is_none());
    }
    app.cursor = Point::ORIGIN;
    press(&mut app);
    zone(&app, DropTarget::Column(track));
    send(&mut app, Message::CursorMoved(Point::new(2.0, 0.0)));
    send(&mut app, Message::Browser(Action::Release));
    assert_eq!(app.project_revision(), revision);
    app.browser.last_press = None;
    press(&mut app);
    send(&mut app, Message::CursorMoved(Point::new(300.0, 300.0)));
    send(&mut app, Message::Browser(Action::Release));
    assert_eq!(app.project_revision(), revision);
}

#[test]
fn rendered_columns_clip_hit_testing_and_follow_scrolled_coordinates() {
    let app = app();
    let cols = crate::grid::layout::columns(app.project(), qtable_engine::model::Region::Tracks);
    let track = app.project().tracks[0].id;
    let content: Element<'_, Message> = Space::new().width(400).height(300).into();
    let geometry = app.browser.geometry.clone();
    let element = columns(
        content,
        "tracks",
        Some(geometry.clone()),
        &cols,
        &[20.0],
        None,
        app.theme,
    );
    let viewport = Rectangle::new(Point::new(50.0, 40.0), Size::new(70.0, 100.0));
    draw(
        element,
        &geometry,
        Size::new(400.0, 300.0),
        Point::new(-10.0, 20.0),
        viewport,
    );
    assert_eq!(
        hit(&geometry, Point::new(60.0, 60.0)),
        Some(DropTarget::Column(track))
    );
    assert_eq!(hit(&geometry, Point::new(30.0, 60.0)), None);
    assert_eq!(hit(&geometry, Point::new(60.0, 160.0)), None);
}

#[test]
fn rendered_empty_and_populated_chains_exclude_the_mixer() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    let geometry = app.browser.geometry.clone();
    for count in [0, 1] {
        if count == 1 {
            crate::edit_actions::run_edit(
                &mut app,
                Command::Edit(ProjectEdit::AddDevice {
                    track,
                    kind: NewDevice::Surface,
                    at: None,
                }),
            );
        }
        let element = crate::device_chain::view(
            &app,
            app.project().track(track).unwrap(),
            crate::control_focus::View::Track,
        );
        draw(
            element,
            &geometry,
            Size::new(900.0, 300.0),
            Point::ORIGIN,
            Rectangle::new(Point::ORIGIN, Size::new(900.0, 300.0)),
        );
        let before = app
            .project()
            .track(track)
            .unwrap()
            .devices
            .first()
            .map(|d| d.id);
        assert_eq!(
            hit(&geometry, Point::new(20.0, 50.0)),
            Some(DropTarget::Chain { track, before })
        );
        if count == 1 {
            assert_eq!(
                hit(&geometry, Point::new(4.0 + 700.0, 50.0)),
                Some(DropTarget::Chain {
                    track,
                    before: None
                })
            );
        }
    }
}

#[test]
fn a_chain_drop_far_right_of_the_last_device_appends_and_a_left_half_inserts_before() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    for _ in 0..2 {
        crate::edit_actions::run_edit(
            &mut app,
            Command::Edit(ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Surface,
                at: None,
            }),
        );
    }
    let devices: Vec<_> = app
        .project()
        .track(track)
        .unwrap()
        .devices
        .iter()
        .map(|d| d.id)
        .collect();
    let geometry = app.browser.geometry.clone();
    let element = crate::device_chain::view(
        &app,
        app.project().track(track).unwrap(),
        crate::control_focus::View::Track,
    );
    draw(
        element,
        &geometry,
        Size::new(2400.0, 300.0),
        Point::ORIGIN,
        Rectangle::new(Point::ORIGIN, Size::new(2400.0, 300.0)),
    );
    let chain = |before| Some(DropTarget::Chain { track, before });
    // Left half of the first device: before it.
    assert_eq!(
        hit(&geometry, Point::new(20.0, 50.0)),
        chain(Some(devices[0]))
    );
    // Right of the last device, well past its midpoint: the end of the chain.
    let definitions = &app.project().definitions;
    let content: f32 = app
        .project()
        .track(track)
        .unwrap()
        .devices
        .iter()
        .map(|d| crate::device_chain::width(d, definitions) + crate::style::detail::CHAIN_GAP)
        .sum();
    assert!(content + 100.0 < 2300.0, "the test chain must leave room");
    for x in [content + 20.0, content + 100.0, 2300.0] {
        assert_eq!(hit(&geometry, Point::new(x, 50.0)), chain(None), "x = {x}");
    }
}

/// Drag `kind` from the Browser onto `target` and let go.
fn drag_kind(app: &mut App, kind: NewDevice, target: DropTarget) {
    app.cursor = Point::ORIGIN;
    app.browser.last_press = None;
    send(app, Message::Browser(Action::Press(kind.into())));
    zone(app, target);
    send(app, Message::CursorMoved(Point::new(120.0, 120.0)));
    assert_eq!(app.device_drag.as_ref().unwrap().over, Some(target));
    send(app, Message::Browser(Action::Release));
}

fn kinds(app: &App, track: TrackId) -> Vec<&'static str> {
    app.project()
        .track(track)
        .unwrap()
        .devices
        .iter()
        .map(|d| d.kind.default_name())
        .collect()
}

#[test]
fn a_chain_drop_lands_in_its_gap_and_a_header_drop_where_its_role_lands() {
    // Any gap takes any device (decided 2026-12-21): the end gap past a Monitor is the end, and a
    // Monitor may go ahead of a Surface. A drop on the header picks no gap: a source then lands
    // after the last source.
    let mut app = app();
    let track = app.project().tracks[0].id;
    drag_kind(&mut app, NewDevice::Surface, DropTarget::Column(track));
    drag_kind(&mut app, NewDevice::Monitor, DropTarget::Column(track));
    assert_eq!(kinds(&app, track), ["Control Surface", "Monitor"]);
    drag_kind(&mut app, NewDevice::Particles, DropTarget::Column(track));
    assert_eq!(
        kinds(&app, track),
        ["Control Surface", "Particles", "Monitor"]
    );
    let end = DropTarget::Chain {
        track,
        before: None,
    };
    drag_kind(&mut app, NewDevice::Triggers, end);
    assert_eq!(
        kinds(&app, track),
        ["Control Surface", "Particles", "Monitor", "Triggers"]
    );
    let first = app.project().track(track).unwrap().devices[0].id;
    drag_kind(
        &mut app,
        NewDevice::Monitor,
        DropTarget::Chain {
            track,
            before: Some(first),
        },
    );
    assert_eq!(
        kinds(&app, track),
        [
            "Monitor",
            "Control Surface",
            "Particles",
            "Monitor",
            "Triggers"
        ]
    );
    app.project().validate().unwrap();
}

#[test]
fn a_rendered_chain_offers_every_gap_to_every_kind() {
    // A Monitor dragged over the Surface's left half goes before it, where the category rule
    // moved it past the Surface.
    let mut app = app();
    let track = app.project().tracks[0].id;
    drag_kind(&mut app, NewDevice::Surface, DropTarget::Column(track));
    drag_kind(&mut app, NewDevice::Monitor, DropTarget::Column(track));
    let target = app.project().track(track).unwrap().devices[0].id;
    app.cursor = Point::ORIGIN;
    app.browser.last_press = None;
    send(
        &mut app,
        Message::Browser(Action::Press(NewDevice::Monitor.into())),
    );
    send(&mut app, Message::CursorMoved(Point::new(120.0, 120.0)));
    assert!(app.device_drag.as_ref().unwrap().moved);
    let geometry = app.browser.geometry.clone();
    let element = crate::device_chain::view(
        &app,
        app.project().track(track).unwrap(),
        crate::control_focus::View::Track,
    );
    draw(
        element,
        &geometry,
        Size::new(1600.0, 300.0),
        Point::ORIGIN,
        Rectangle::new(Point::ORIGIN, Size::new(1600.0, 300.0)),
    );
    assert_eq!(
        hit(&geometry, Point::new(20.0, 50.0)),
        Some(DropTarget::Chain {
            track,
            before: Some(target)
        })
    );
}

#[test]
fn window_geometry_registers_all_regions_and_drops_hidden_columns() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    send(
        &mut app,
        Message::Outputs(crate::messages::OutputMessage::AddOutput),
    );
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::CreateGroup {
            tracks: vec![track],
        }),
    );
    let group = app.project().group_tracks().next().unwrap().id;
    let output = app.project().outputs[0].id;
    let main = app.project().main.id;
    let geometry = app.browser.geometry.clone();
    let size = Size::new(1100.0, 900.0);
    let viewport = Rectangle::new(Point::ORIGIN, size);
    draw(
        crate::view::view(&app),
        &geometry,
        size,
        Point::ORIGIN,
        viewport,
    );
    let targets = || {
        geometry
            .borrow()
            .values()
            .flatten()
            .map(|(_, t)| *t)
            .collect::<Vec<_>>()
    };
    for id in [track, group, output, main] {
        assert!(targets().contains(&DropTarget::Column(id)));
    }
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetGroupFolded {
            group,
            folded: true,
        }),
    );
    app.chrome.outputs_open = false;
    draw(
        crate::view::view(&app),
        &geometry,
        size,
        Point::ORIGIN,
        viewport,
    );
    assert!(!targets().contains(&DropTarget::Column(track)));
    assert!(!targets().contains(&DropTarget::Column(output)));
    assert!(targets().contains(&DropTarget::Column(group)));
    assert!(targets().contains(&DropTarget::Column(main)));
}

#[test]
fn no_track_double_click_and_project_replacement_cannot_load_a_stale_drag() {
    let clock = crate::gesture_clock::test::Clock::new();
    let mut app = app();
    let revision = app.project_revision();
    clock.advance(std::time::Duration::from_millis(100));
    press(&mut app);
    send(&mut app, Message::Browser(Action::Release));
    clock.advance(std::time::Duration::from_millis(100));
    press(&mut app);
    assert_eq!(
        app.status.message(),
        Some("Select a track to load a device")
    );
    assert_eq!(app.project_revision(), revision);
    let track = app.project().tracks[0].id;
    zone(&app, DropTarget::Column(track));
    clock.advance(std::time::Duration::from_millis(100));
    press(&mut app);
    send(&mut app, Message::CursorMoved(Point::new(120.0, 120.0)));
    app.reset_for_project();
    send(&mut app, Message::Browser(Action::Release));
    assert_eq!(app.project_revision(), revision);
    assert!(app.device_drag.is_none());
    assert!(app.browser.geometry.borrow().is_empty());
}

#[test]
fn list_groups_kinds_by_role_one_divider_each() {
    // The Surface, Triggers and Particles send (Sources); Remap, Delivery and the Monitor are Processors, and
    // the LFO is a Modulator: three roles, Sources first, each keeping `NewDevice::ALL`'s order, so the Surface leads. Each
    // arrival took one line in `NewDevice::ALL` and no edit in the view.
    let real = groups(NewDevice::ALL.iter().map(|&item| (role(item), item)));
    assert_eq!(
        real,
        [
            (
                DeviceRole::Source,
                vec![
                    NewDevice::Surface,
                    NewDevice::Triggers,
                    NewDevice::Particles
                ]
            ),
            (
                DeviceRole::Processor,
                vec![NewDevice::Remap, NewDevice::Delivery, NewDevice::Monitor]
            ),
            (DeviceRole::Modulator, vec![NewDevice::Lfo]),
        ]
    );
    assert_eq!(
        real.iter().map(|(role, _)| role.name()).collect::<Vec<_>>(),
        ["Sources", "Processors", "Modulators"]
    );
    assert_eq!(
        real.iter()
            .flat_map(|(_, kinds)| kinds)
            .copied()
            .collect::<Vec<_>>(),
        [
            NewDevice::Surface,
            NewDevice::Triggers,
            NewDevice::Particles,
            NewDevice::Remap,
            NewDevice::Delivery,
            NewDevice::Monitor,
            NewDevice::Lfo
        ]
    );
    // Kinds in two roles, given out of order, give two groups in `DeviceRole::ALL`'s order, each
    // keeping its members' order.
    let two = groups([
        (DeviceRole::Processor, NewDevice::Surface),
        (DeviceRole::Source, NewDevice::Surface),
        (DeviceRole::Processor, NewDevice::Surface),
    ]);
    assert_eq!(
        two.iter()
            .map(|(c, items)| (*c, items.len()))
            .collect::<Vec<_>>(),
        [(DeviceRole::Source, 1), (DeviceRole::Processor, 2)]
    );
    assert!(groups([]).is_empty());
}

#[test]
fn arrow_keys_step_through_the_flat_list_and_stop_at_its_ends() {
    let mut app = app();
    send(&mut app, Message::SetFocus(Focus::Browser));
    let key = |key| Message::KeyPressed {
        key: Key::Named(key),
        modifiers: Modifiers::NONE,
        repeat: false,
        ignored: true,
    };
    app.browser.selected = None;
    send(&mut app, key(Named::ArrowUp));
    assert_eq!(app.browser.selected, Some(Item::Device(NewDevice::Surface)));
    send(&mut app, key(Named::ArrowUp));
    assert_eq!(
        app.browser.selected,
        Some(Item::Device(NewDevice::Surface)),
        "stops at the top"
    );
    send(&mut app, key(Named::ArrowDown));
    assert_eq!(
        app.browser.selected,
        Some(Item::Device(NewDevice::Triggers))
    );
    send(&mut app, key(Named::ArrowDown));
    assert_eq!(
        app.browser.selected,
        Some(Item::Device(NewDevice::Particles))
    );
    send(&mut app, key(Named::ArrowDown));
    assert_eq!(app.browser.selected, Some(Item::Device(NewDevice::Remap)));
    send(&mut app, key(Named::ArrowDown));
    let delivery = Some(Item::Device(NewDevice::Delivery));
    assert_eq!(app.browser.selected, delivery);
    send(&mut app, key(Named::ArrowDown));
    let monitor = Some(Item::Device(NewDevice::Monitor));
    assert_eq!(app.browser.selected, monitor);
    send(&mut app, key(Named::ArrowDown));
    let lfo = Some(Item::Device(NewDevice::Lfo));
    assert_eq!(app.browser.selected, lfo);
    // The shipped scripts' folder.
    send(&mut app, key(Named::ArrowDown));
    let last = app.browser.selected.clone();
    assert!(matches!(last, Some(Item::ScriptFolder(_))), "{last:?}");
    // The Reference's two.
    send(&mut app, key(Named::ArrowDown));
    send(&mut app, key(Named::ArrowDown));
    let last = app.browser.selected.clone();
    assert!(matches!(last, Some(Item::Reference(_))), "{last:?}");
    send(&mut app, key(Named::ArrowDown));
    assert_eq!(app.browser.selected, last, "stops at the bottom");
    for _ in 0..3 {
        send(&mut app, key(Named::ArrowUp));
    }
    assert_eq!(app.browser.selected, lfo);
}

/// Every text widget in `element`, laid out by the test renderer, as the widget reports it to
/// an `Operation`.
pub(super) fn rendered_texts(element: Element<'_, Message>) -> Vec<String> {
    rendered_texts_at(element, Size::new(300.0, 600.0))
}

/// The texts `element` draws laid out in `size` (a bar drops what doesn't fit its width).
pub(crate) fn rendered_texts_at(element: Element<'_, Message>, size: Size) -> Vec<String> {
    let placed = placed_texts(element, size).into_iter();
    placed.map(|(text, _)| text).collect()
}

/// The same, each with where it stands.
pub(super) fn placed_texts(
    mut element: Element<'_, Message>,
    size: Size,
) -> Vec<(String, Rectangle)> {
    use iced::advanced::widget::Operation;
    struct Texts(Vec<(String, Rectangle)>);
    impl Operation for Texts {
        fn text(&mut self, _: Option<&iced::widget::Id>, bounds: Rectangle, text: &str) {
            self.0.push((text.to_owned(), bounds));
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
        &layout::Limits::new(Size::ZERO, size),
    );
    let mut texts = Texts(Vec::new());
    element
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut texts);
    texts.0
}

#[test]
fn rendered_list_has_no_sidebar_or_name_header() {
    let app = app();
    let texts = rendered_texts(sidebar::view(&app));
    assert!(texts.iter().any(|t| t == "Browser"));
    assert!(texts.iter().any(|t| t == "Sources"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "Targets"), "{texts:?}");
    assert!(
        texts.iter().any(|t| t.ends_with("Control Surface")),
        "{texts:?}"
    );
    // The Monitor brings its own role's divider, with no edit to the view.
    assert!(texts.iter().any(|t| t == "Processors"), "{texts:?}");
    assert!(texts.iter().any(|t| t.ends_with("Monitor")), "{texts:?}");
    assert!(
        !texts.iter().any(|t| t == "Library" || t == "Name"),
        "{texts:?}"
    );
}

/// Where the track columns are scrolled to, in px.
#[derive(Default)]
struct ColumnsAt(Option<f32>, Rectangle);
impl iced::advanced::widget::Operation for ColumnsAt {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
        operate(self);
    }
    fn scrollable(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: Rectangle,
        _content: Rectangle,
        translation: iced::Vector,
        _state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if id == Some(&iced::widget::Id::new("session-clip-columns")) {
            (self.0, self.1) = (Some(translation.x), bounds);
        }
    }
}

fn operate_window(app: &App, tree: &mut Tree, op: &mut dyn iced::advanced::widget::Operation) {
    let renderer = crate::grid::test_renderer();
    let mut window = crate::view::view(app);
    tree.diff(&window);
    let limits = layout::Limits::new(Size::ZERO, Size::new(1100.0, 900.0));
    let node = window.as_widget_mut().layout(tree, &renderer, &limits);
    window
        .as_widget_mut()
        .operate(tree, Layout::new(&node), &renderer, op);
}

/// More tracks than the window shows.
fn wide_app() -> App {
    let mut app = app();
    for _ in 0..20 {
        assert!(crate::edit_actions::run_edit(
            &mut app,
            Command::Edit(ProjectEdit::AddTrack {
                name: "More".into()
            })
        ));
    }
    app
}

#[test]
fn a_drag_from_the_browser_leaves_the_grid_where_it_was_scrolled() {
    let mut app = wide_app();
    let at = |app: &App, tree: &mut Tree| {
        let mut found = ColumnsAt::default();
        operate_window(app, tree, &mut found);
        found.0
    };
    let mut tree = Tree::empty();
    let x = Some(300.0);
    operate_window(
        &app,
        &mut tree,
        &mut iced::advanced::widget::operation::scrollable::scroll_to::<()>(
            iced::widget::Id::new("session-clip-columns"),
            iced::widget::scrollable::AbsoluteOffset { x, y: None },
        ),
    );
    assert_eq!(at(&app, &mut tree), x, "the fixture scrolls");
    app.cursor = Point::ORIGIN;
    press(&mut app);
    assert_eq!(at(&app, &mut tree), x, "pressed");
    send(&mut app, Message::CursorMoved(Point::new(10.0, 0.0)));
    assert!(app.device_drag.as_ref().unwrap().moved);
    assert_eq!(at(&app, &mut tree), x, "dragging");
    send(&mut app, Message::Browser(Action::Cancel));
    assert_eq!(at(&app, &mut tree), x, "let go");
}

/// Held at a side of the tracks, a drag scrolls them after a wait, there and back; elsewhere it doesn't.
#[test]
fn a_drag_from_the_browser_scrolls_the_grid_at_its_sides() {
    use std::time::{Duration, Instant};
    let mut app = wide_app();
    let mut tree = Tree::empty();
    let start = Instant::now();
    let frame = |app: &App, tree: &mut Tree, ms: u64| {
        let renderer = crate::grid::test_renderer();
        let size = Size::new(1100.0, 900.0);
        let mut window = crate::view::view(app);
        tree.diff(&window);
        let limits = layout::Limits::new(Size::ZERO, size);
        let node = window.as_widget_mut().layout(tree, &renderer, &limits);
        let mut messages = vec![];
        window.as_widget_mut().update(
            tree,
            &iced::Event::Window(iced::window::Event::RedrawRequested(
                start + Duration::from_millis(ms),
            )),
            Layout::new(&node),
            iced::mouse::Cursor::Unavailable,
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut iced::advanced::Shell::new(&mut messages),
            &Rectangle::with_size(size),
        );
        let mut found = ColumnsAt::default();
        operate_window(app, tree, &mut found);
        (found.0.unwrap(), found.1)
    };
    let (_, bounds) = frame(&app, &mut tree, 0);
    let y = bounds.y + 60.0;
    let hold = |app: &mut App, x: f32| send(app, Message::CursorMoved(Point::new(x, y)));
    app.cursor = Point::ORIGIN;
    press(&mut app);
    hold(&mut app, bounds.center_x());
    for ms in (0..1000).step_by(16) {
        assert_eq!(frame(&app, &mut tree, ms).0, 0.0, "not at a side");
    }
    hold(&mut app, bounds.x + bounds.width - 2.0);
    for ms in (1000..1240).step_by(16) {
        assert_eq!(frame(&app, &mut tree, ms).0, 0.0, "waiting, {ms}");
    }
    let mut at = 0.0;
    for ms in (1240..2000).step_by(16) {
        at = frame(&app, &mut tree, ms).0;
    }
    assert!(at > 100.0, "scrolled to {at}");
    hold(&mut app, bounds.x + 2.0);
    for ms in (2000..6000).step_by(16) {
        at = frame(&app, &mut tree, ms).0;
    }
    assert_eq!(at, 0.0, "and back to the start");
}

/// Draw the whole window, as a frame does.
fn draw_window(app: &App) {
    draw_scrolled(app, &[]);
}

/// The same, with each of these scrollables first scrolled to its x and y.
fn draw_scrolled(app: &App, scrolls: &[(&'static str, f32, f32)]) {
    let mut tree = Tree::empty();
    let renderer = &mut crate::grid::test_renderer();
    let size = Size::new(1100.0, 900.0);
    let mut window = crate::view::view(app);
    tree.diff(&window);
    let node =
        window
            .as_widget_mut()
            .layout(&mut tree, renderer, &layout::Limits::new(Size::ZERO, size));
    for &(id, x, y) in scrolls {
        let mut scroll = iced::advanced::widget::operation::scrollable::scroll_to::<()>(
            iced::widget::Id::new(id),
            iced::widget::scrollable::AbsoluteOffset {
                x: Some(x),
                y: Some(y),
            },
        );
        window
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), renderer, &mut scroll);
    }
    window.as_widget().draw(
        &tree,
        renderer,
        &iced::Theme::Light,
        &iced::advanced::renderer::Style {
            text_color: iced::Color::BLACK,
        },
        Layout::new(&node),
        iced::mouse::Cursor::Unavailable,
        &Rectangle::with_size(size),
    );
}

/// The Outputs' columns, their headings, the blank beside them and their foot all take an app.
#[test]
fn the_whole_outputs_part_of_the_grid_takes_an_app() {
    let app = app();
    draw_window(&app);
    let geometry = app.browser.geometry.borrow();
    for key in ["outputs", "outputs-header", "outputs-foot"] {
        let zones = &geometry[key];
        assert!(
            zones
                .iter()
                .any(|(zone, target)| *target == DropTarget::Outputs && zone.width > 0.0),
            "{key}: {zones:?}"
        );
    }
}

/// The pointer often moves several times between two draws, and the window is built again after each:
/// the drag still knows what it is over, and a drop then lands.
#[test]
fn a_drag_knows_what_it_is_over_between_two_draws() {
    let mut app = app();
    draw_window(&app);
    let (zone, target) = app.browser.geometry.borrow()["tracks"][0];
    app.cursor = Point::ORIGIN;
    press(&mut app);
    for step in 0..4 {
        let at = Point::new(zone.center_x() + step as f32, zone.center_y());
        send(&mut app, Message::CursorMoved(at));
        let drag = app.device_drag.as_ref().unwrap();
        assert_eq!((drag.over, &drag.refused), (Some(target), &None), "{step}");
        let _built_and_not_drawn = crate::view::view(&app);
    }
    let revision = app.project_revision();
    send(&mut app, Message::Browser(Action::Release));
    assert_ne!(app.project_revision(), revision, "the device landed");
}

/// What the window stops showing takes no drop once it has been drawn without it.
#[test]
fn a_part_no_longer_shown_takes_no_drop() {
    let mut app = app();
    draw_window(&app);
    let shown = |app: &App| app.browser.geometry.borrow().contains_key("chain");
    app.browser
        .geometry
        .borrow_mut()
        .insert("chain", Vec::new());
    assert!(shown(&app));
    app.chrome.outputs_open = false;
    draw_window(&app);
    assert!(!shown(&app));
}

/// With the grid scrolled along and down, a drop lands on the column under the pointer, not on the one
/// that was there before it scrolled.
#[test]
fn a_drop_on_a_scrolled_grid_lands_on_the_column_shown() {
    let mut app = wide_app();
    for _ in 0..40 {
        assert!(crate::edit_actions::run_edit(
            &mut app,
            Command::Edit(ProjectEdit::AddScene {
                at: 0,
                name: String::new()
            })
        ));
    }
    draw_window(&app);
    let zones = |app: &App, key: &str| app.browser.geometry.borrow()[key].clone();
    let (first, body) = (zones(&app, "tracks")[0], zones(&app, "tracks")[1]);
    let (head, main) = (zones(&app, "tracks-header")[0], zones(&app, "main")[0]);
    let pitch = body.0.x - first.0.x;
    let top = Point::new(first.0.x + 10.0, head.0.y + head.0.height + 5.0);
    let title = Point::new(first.0.x + 10.0, head.0.center_y());
    let over = |app: &App, at| hit(&app.browser.geometry, at);
    let track = |app: &App, n: usize| Some(DropTarget::Column(app.project().tracks[n].id));
    assert_eq!(
        (over(&app, top), over(&app, title)),
        (track(&app, 0), track(&app, 0))
    );

    let along = 3.0 * pitch;
    draw_scrolled(
        &app,
        &[
            ("session-clip-columns", along, 0.0),
            ("session-header-columns", along, 0.0),
            (crate::grid::SCENE_ROWS, 0.0, 400.0),
        ],
    );
    assert_eq!(over(&app, top), track(&app, 3), "scrolled along and down");
    assert_eq!(over(&app, title), track(&app, 3), "its title");
    let on_main = Point::new(main.0.center_x(), top.y);
    assert_eq!(over(&app, on_main), Some(main.1), "Main, scrolled down");
}

fn chain(app: &App, track: TrackId) -> Vec<NewDevice> {
    let kinds = |device: &qtable_engine::model::Device| {
        // A second LFO has a number after its name.
        let held = |kind: &&NewDevice| kind.name() == device.kind.default_name();
        *NewDevice::ALL.iter().find(held).unwrap()
    };
    let track = app.project().track(track).unwrap();
    track.devices.iter().map(kinds).collect()
}

#[test]
fn a_modulator_lands_after_the_selected_device_and_else_at_the_end() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    for kind in [NewDevice::Surface, NewDevice::Monitor] {
        let _ = load_chosen(&mut app, &Item::Device(kind));
    }
    let first = app.project().track(track).unwrap().devices[0].id;
    app.selection.devices = vec![first];
    let _ = load_chosen(&mut app, &Item::Device(NewDevice::Lfo));
    use NewDevice::{Delivery, Lfo, Monitor, Surface};
    assert_eq!(chain(&app, track), [Surface, Lfo, Monitor]);
    // Any other kind goes to the end, whatever is selected.
    app.selection.devices = vec![first];
    let _ = load_chosen(&mut app, &Item::Device(Delivery));
    assert_eq!(chain(&app, track), [Surface, Lfo, Monitor, Delivery]);
    app.selection.devices.clear();
    let _ = load_chosen(&mut app, &Item::Device(Lfo));
    assert_eq!(chain(&app, track), [Surface, Lfo, Monitor, Delivery, Lfo]);
}

#[test]
fn a_track_made_for_a_modulator_is_named_as_any_new_track() {
    let mut app = app();
    let next = crate::edit_actions::next_track_name(&app);
    let _ = load(&mut app, &Item::Device(NewDevice::Lfo), DropTarget::Empty);
    let made = app.project().clip_tracks().last().unwrap();
    assert_eq!(made.name, next);
    assert_eq!(made.devices.len(), 1);
}
