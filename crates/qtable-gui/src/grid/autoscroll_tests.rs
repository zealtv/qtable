//! Retained application widgets: real clipped viewports, redraws and scroll tasks.
use super::*;
use crate::{app::App, messages::Message};
use iced::advanced::{
    Layout as WidgetLayout, Shell, layout,
    widget::{Operation, Tree, operation::Outcome},
};
use iced::{Event, Point, Size, window};
use qtable_engine::{engine::Engine, model::Project};
use std::time::{Duration, Instant};

fn project() -> Project {
    let mut p = nested_header_tests::project();
    p.scenes.extend((9..=24).map(|id| Scene {
        id: SceneId(id),
        name: format!("Scene {id}"),
        follow_actions: Default::default(),
        tempo: None,
        time_signature: None,
    }));
    for t in &mut p.tracks {
        t.slots.resize_with(24, Default::default);
    }
    p.tracks.insert(0, Track::new(TrackId(90), "Drag me", 24));
    p.tracks
        .extend((9..=14).map(|id| Track::new(TrackId(id), format!("Track {id}"), 24)));
    p.validate().unwrap();
    p
}

struct Harness {
    app: App,
    tree: Tree,
    renderer: iced::Renderer,
    size: Size,
    now: Instant,
    cursor: mouse::Cursor,
    actions: Vec<Action>,
    y_offset: u32,
}
impl Harness {
    fn new(outputs: bool) -> Self {
        let mut app = App::new(Engine::new(project()).unwrap(), "120".into(), None);
        app.chrome.outputs_open = outputs;
        let tree = Tree::new(crate::view::view(&app).as_widget());
        Self {
            app,
            tree,
            renderer: if std::env::var_os("QTABLE_AUTOSCROLL_GPU").is_some() {
                use iced::advanced::renderer::Headless;
                iced::futures::executor::block_on(iced::Renderer::new(
                    iced::Font::default(),
                    iced::Pixels(crate::style::detail::TEXT_SIZE as f32),
                    Some("wgpu"),
                ))
                .expect("requested GPU renderer")
            } else {
                last_row_tests::renderer()
            },
            size: Size::new(900., 768.),
            now: Instant::now(),
            cursor: mouse::Cursor::Unavailable,
            actions: vec![],
            y_offset: 0,
        }
    }
    fn bounds(&mut self) -> (Rectangle, Rectangle, Rectangle) {
        let mut widget = crate::view::view(&self.app);
        self.tree.diff(widget.as_widget());
        let node = widget.as_widget_mut().layout(
            &mut self.tree,
            &self.renderer,
            &layout::Limits::new(Size::ZERO, self.size),
        );
        (
            last_row_tests::rows_layout(&node).bounds(),
            last_row_tests::tracks_layout(&node).bounds(),
            last_row_tests::main_layout(&node).bounds(),
        )
    }
    fn operate(&mut self, operation: &mut dyn Operation) {
        let mut widget = crate::view::view(&self.app);
        self.tree.diff(widget.as_widget());
        let node = widget.as_widget_mut().layout(
            &mut self.tree,
            &self.renderer,
            &layout::Limits::new(Size::ZERO, self.size),
        );
        widget.as_widget_mut().operate(
            &mut self.tree,
            WidgetLayout::new(&node),
            &self.renderer,
            operation,
        );
    }
    fn header_pixels(&mut self) -> Vec<u8> {
        let mut widget = crate::view::view(&self.app);
        self.tree.diff(widget.as_widget());
        let node = widget.as_widget_mut().layout(
            &mut self.tree,
            &self.renderer,
            &layout::Limits::new(Size::ZERO, self.size),
        );
        let header = last_row_tests::header_layout(&node).bounds();
        let rows = last_row_tests::rows_layout(&node).bounds();
        let expected = self
            .app
            .grid_layout
            .get(self.app.project(), self.app.project_revision())
            .header_h;
        assert_eq!(header.y, rows.y);
        assert_eq!(
            header.height, expected,
            "pinned title row must keep every nested band and title"
        );
        drop(widget);
        self.pixels(Rectangle {
            height: header.height - 2.,
            ..header
        })
    }
    /// The window as drawn, cropped to `area`.
    fn pixels(&mut self, area: Rectangle) -> Vec<u8> {
        use iced::advanced::{Renderer as _, renderer::Headless};
        let mut widget = crate::view::view(&self.app);
        self.tree.diff(widget.as_widget());
        let node = widget.as_widget_mut().layout(
            &mut self.tree,
            &self.renderer,
            &layout::Limits::new(Size::ZERO, self.size),
        );
        self.renderer.reset(Rectangle::with_size(self.size));
        widget.as_widget().draw(
            &self.tree,
            &mut self.renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            WidgetLayout::new(&node),
            mouse::Cursor::Unavailable,
            &Rectangle::with_size(self.size),
        );
        let pixels = self.renderer.screenshot(
            Size::new(self.size.width as u32, self.size.height as u32),
            1.,
            self.app.theme.desktop,
        );
        let stride = self.size.width as usize * 4;
        let mut crop = vec![];
        for y in area.y.ceil() as usize..(area.y + area.height).floor() as usize {
            crop.extend_from_slice(
                &pixels[y * stride + area.x.ceil() as usize * 4
                    ..y * stride + (area.x + area.width).floor() as usize * 4],
            );
        }
        crop
    }
    fn scroll_metrics(&mut self, target: &'static str, horizontal: bool) -> (f32, f32) {
        use iced::advanced::widget::operation::Scrollable;
        struct Query {
            target: &'static str,
            horizontal: bool,
            metrics: Option<(f32, f32)>,
        }
        impl Operation for Query {
            fn traverse(&mut self, visit: &mut dyn FnMut(&mut dyn Operation)) {
                visit(self);
            }
            fn scrollable(
                &mut self,
                id: Option<&iced::widget::Id>,
                bounds: Rectangle,
                content: Rectangle,
                translation: iced::Vector,
                _: &mut dyn Scrollable,
            ) {
                if id == Some(&iced::widget::Id::new(self.target)) {
                    self.metrics = Some(if self.horizontal {
                        (translation.x, (content.width - bounds.width).max(0.))
                    } else {
                        (translation.y, (content.height - bounds.height).max(0.))
                    });
                }
            }
        }
        let mut query = Query {
            target,
            horizontal,
            metrics: None,
        };
        self.operate(&mut query);
        query.metrics.expect("scrollable must exist")
    }
    fn assert_horizontal_alignment(&mut self) {
        use iced::advanced::widget::operation::Scrollable;
        struct Query(Vec<f32>);
        impl Operation for Query {
            fn traverse(&mut self, visit: &mut dyn FnMut(&mut dyn Operation)) {
                visit(self);
            }
            fn scrollable(
                &mut self,
                id: Option<&iced::widget::Id>,
                _: Rectangle,
                _: Rectangle,
                translation: iced::Vector,
                _: &mut dyn Scrollable,
            ) {
                if [
                    "session-clip-columns",
                    "session-header-columns",
                    "session-footer-columns",
                ]
                .iter()
                .any(|target| id == Some(&iced::widget::Id::new(target)))
                {
                    self.0.push(translation.x);
                }
            }
        }
        let mut query = Query(vec![]);
        self.operate(&mut query);
        assert_eq!(query.0.len(), 3);
        assert!(
            query
                .0
                .iter()
                .all(|&x| (x - self.app.grid_scroll_x as f32).abs() <= 1.),
            "header/slots/footer: {:?}",
            query.0
        );
    }
    fn task(&mut self, task: iced::Task<Message>) {
        use iced::futures::{FutureExt, StreamExt};
        let mut pending = vec![task];
        while let Some(task) = pending.pop() {
            let Some(mut stream) = iced_runtime::task::into_stream(task) else {
                continue;
            };
            while let Some(action) = stream
                .next()
                .now_or_never()
                .expect("grid widget task must be immediate")
            {
                match action {
                    iced_runtime::Action::Widget(mut op) => loop {
                        self.operate(op.as_mut());
                        match op.finish() {
                            Outcome::Chain(next) => op = next,
                            _ => break,
                        }
                    },
                    iced_runtime::Action::Output(message) => {
                        pending.push(crate::update::update(&mut self.app, message))
                    }
                    other => panic!("unexpected grid task: {other:?}"),
                }
            }
        }
    }
    fn send(&mut self, event: Event) -> window::RedrawRequest {
        let (messages, request) = {
            let mut widget = crate::view::view(&self.app);
            self.tree.diff(widget.as_widget());
            let node = widget.as_widget_mut().layout(
                &mut self.tree,
                &self.renderer,
                &layout::Limits::new(Size::ZERO, self.size),
            );
            let mut messages = vec![];
            let mut shell = Shell::new(&mut messages);
            widget.as_widget_mut().update(
                &mut self.tree,
                &event,
                WidgetLayout::new(&node),
                self.cursor,
                &self.renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &Rectangle::with_size(self.size),
            );
            let request = shell.redraw_request();
            (messages, request)
        };
        for message in messages {
            if let Message::Grid(action) = &message {
                if let Action::ScrollScenes { offset } | Action::DragScrollScenes { offset } =
                    action
                {
                    self.y_offset = *offset;
                }
                self.actions.push(action.clone());
            }
            let task = crate::update::update(&mut self.app, message);
            self.task(task);
        }
        request
    }
    fn redraw(&mut self) -> window::RedrawRequest {
        self.now += Duration::from_millis(16);
        self.send(Event::Window(window::Event::RedrawRequested(self.now)))
    }
    fn hold(&mut self, frames: usize) {
        for _ in 0..frames {
            self.redraw();
        }
    }
    /// Frames as far apart as one step of the scroll allows, to reach an end sooner.
    fn hold_long(&mut self, frames: usize) {
        for _ in 0..frames {
            self.now += Duration::from_millis(32);
            self.redraw();
        }
    }
    fn point(&mut self, at: Point) {
        self.cursor = mouse::Cursor::Available(at);
        self.send(Event::Mouse(mouse::Event::CursorMoved { position: at }));
    }
    fn press(&mut self, at: Point) {
        self.point(at);
        self.send(Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        )));
    }
    fn release(&mut self) {
        self.send(Event::Mouse(mouse::Event::ButtonReleased(
            mouse::Button::Left,
        )));
    }
    fn header_drag(&mut self) -> (Rectangle, Rectangle) {
        let (rows, tracks, _) = self.bounds();
        self.redraw();
        self.press(Point::new(tracks.x + 15., rows.y + 35.));
        self.point(Point::new(tracks.x + tracks.width - 8., rows.y + 35.));
        (rows, tracks)
    }
    fn scrolls(&self) -> usize {
        self.actions
            .iter()
            .filter(|a| {
                matches!(a, Action::ScrollColumns { offset, .. } if *offset > 0)
                    || matches!(a, Action::DragScrollScenes { .. })
            })
            .count()
    }
}

#[test]
fn stationary_header_hold_scrolls_beside_outputs_or_main_and_drop_matches_preview() {
    for outputs in [false, true] {
        let mut h = Harness::new(outputs);
        let (_, tracks) = h.header_drag();
        let revision = h.app.project_revision();
        h.hold(15);
        assert_eq!(h.app.grid_scroll_x, 0, "edge dwell");
        h.hold(100);
        assert!(
            h.app.grid_scroll_x > 200,
            "stationary hold must keep scrolling: {}",
            h.app.grid_scroll_x
        );
        assert_eq!(h.app.output_scroll_x, 0, "fixed Outputs did not scroll");
        h.assert_horizontal_alignment();
        assert_eq!(
            h.app.project_revision(),
            revision,
            "scrolling is not an edit"
        );
        let drag = h.app.header_gestures.tracks.get().unwrap();
        assert!((drag.cursor.x - (tracks.width - 8. + h.app.grid_scroll_x as f32)).abs() < 4.);
        let layout = h.app.grid_layout.get(h.app.project(), revision);
        let preview = header::drop_at(
            &h.app.project().tracks,
            &layout.columns,
            &layout.xs,
            drag.key,
            drag.cursor,
        )
        .unwrap();
        h.release();
        h.assert_horizontal_alignment();
        assert!(h.app.header_gestures.tracks.get().is_none());
        assert_eq!(
            h.actions
                .iter()
                .filter(|a| matches!(a, Action::PlaceTrack { .. }))
                .cloned()
                .collect::<Vec<_>>(),
            [Action::PlaceTrack {
                track: TrackId(90),
                before: preview.before,
                group: preview.group
            }]
        );
        assert_eq!(h.app.project_revision(), revision + 1);
        assert_eq!(h.app.project()[TrackId(90)].group, preview.group);
        h.app.project().validate().unwrap();
    }
}

#[test]
fn header_hold_clamps_both_ends_and_cancels_outside_fixed_region_or_viewport() {
    let mut h = Harness::new(true);
    let (rows, tracks) = h.header_drag();
    h.hold(700);
    let end = h.app.grid_scroll_x;
    assert!(end > 500);
    let (offset, max) = h.scroll_metrics("session-header-columns", true);
    assert!((offset - max).abs() <= 1., "{offset} != {max}");
    let count = h.scrolls();
    h.hold(20);
    assert_eq!(h.app.grid_scroll_x, end);
    assert_eq!(h.scrolls(), count, "endpoint stops requesting scrolls");
    h.point(Point::new(tracks.x + 8., rows.y + 35.));
    h.hold(700);
    assert_eq!(h.app.grid_scroll_x, 0);
    let revision = h.app.project_revision();
    h.point(Point::new(tracks.x + tracks.width + 20., rows.y + 35.));
    h.hold(30);
    assert!(!h.app.header_gestures.tracks.get().unwrap().inside);
    h.release();
    assert_eq!(h.app.project_revision(), revision);
    assert!(
        !h.actions
            .iter()
            .any(|a| matches!(a, Action::PlaceTrack { .. }))
    );
}

#[test]
fn header_scroll_cancellation_and_resize_never_use_stale_hover() {
    for cancel in 0..6 {
        let mut h = Harness::new(true);
        let (rows, tracks) = h.header_drag();
        h.hold(40);
        assert!(h.app.grid_scroll_x > 0);
        let revision = h.app.project_revision();
        match cancel {
            0 => {
                h.send(Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                    modified_key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                    physical_key: iced::keyboard::key::Physical::Unidentified(
                        iced::keyboard::key::NativeCode::Unidentified,
                    ),
                    location: iced::keyboard::Location::Standard,
                    modifiers: Default::default(),
                    text: None,
                    repeat: false,
                }));
            }
            1 => {
                h.send(Event::Mouse(mouse::Event::ButtonPressed(
                    mouse::Button::Right,
                )));
            }
            2 => {
                h.send(Event::Window(window::Event::Unfocused));
            }
            3 => {
                h.cursor = mouse::Cursor::Unavailable;
                h.redraw();
            }
            4 => {
                let _ = crate::update::update(
                    &mut h.app,
                    Message::Grid(Action::ToggleGroup(TrackId(3))),
                );
                h.redraw();
            }
            5 => {
                h.size.width -= 240.;
                h.redraw();
            }
            _ => unreachable!(),
        }
        let before_release = h.app.project_revision();
        h.release();
        assert_eq!(
            h.app.project_revision(),
            before_release,
            "cancel={cancel}, start={revision}, rows={rows:?}, tracks={tracks:?}"
        );
        h.hold(10);
        assert!(h.app.header_gestures.tracks.get().is_none());
        assert!(
            !h.actions
                .iter()
                .any(|a| matches!(a, Action::PlaceTrack { .. }))
        );
    }
}

#[test]
fn scrolling_under_a_stationary_scene_press_does_not_start_a_drag() {
    let mut h = Harness::new(true);
    let (rows, _, main) = h.bounds();
    let header_h = h
        .app
        .grid_layout
        .get(h.app.project(), h.app.project_revision())
        .header_h;
    h.redraw();
    // No pointer movement occurs between this press and release. A wheel or
    // trackpad scroll changes content coordinates, not the physical gesture.
    h.press(Point::new(
        main.x + main.width - 10.,
        rows.y + header_h + (CELL_H + GAP) + 10.,
    ));
    let revision = h.app.project_revision();
    h.send(Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Lines { x: 0., y: -5. },
    }));
    h.redraw();
    assert!(h.y_offset > 0, "the rows must actually scroll");
    h.release();
    assert!(
        !h.actions
            .iter()
            .any(|a| matches!(a, Action::MoveScenes { .. })),
        "scrolling without a pointer move must not move scenes: {:?}",
        h.actions
    );
    assert_eq!(h.app.project_revision(), revision);
}

#[test]
fn scrolling_under_a_stationary_track_press_does_not_start_a_drag() {
    let mut h = Harness::new(true);
    let (rows, tracks, _) = h.bounds();
    h.redraw();
    h.press(Point::new(tracks.x + 15., rows.y + 35.));
    let revision = h.app.project_revision();
    h.send(Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Lines { x: -5., y: 0. },
    }));
    h.redraw();
    assert!(h.app.grid_scroll_x > 0, "the columns must actually scroll");
    h.release();
    assert!(
        !h.actions
            .iter()
            .any(|a| matches!(a, Action::PlaceTrack { .. } | Action::PlaceTracks { .. })),
        "scrolling without a pointer move must not move tracks: {:?}",
        h.actions
    );
    assert_eq!(h.app.project_revision(), revision);
}

#[test]
fn scrolling_under_a_stationary_clip_press_does_not_start_a_drag() {
    let mut h = Harness::new(true);
    // Put one clip in the first visible column, above the later scroll destination.
    let mut project = h.app.project().clone();
    project.tracks[0].slots[1].clip = Some(
        Clip::new(
            qtable_engine::model::ClipId(900),
            "Clip",
            qtable_engine::model::BeatTime(3840),
            project.tracks[0].colour,
        )
        .unwrap(),
    );
    h.app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    let (rows, tracks, _) = h.bounds();
    let header_h = h
        .app
        .grid_layout
        .get(h.app.project(), h.app.project_revision())
        .header_h;
    h.redraw();
    h.press(Point::new(
        tracks.x + 60.,
        rows.y + header_h + CELL_H + GAP + 10.,
    ));
    let revision = h.app.project_revision();
    h.send(Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Lines { x: 0., y: -5. },
    }));
    h.redraw();
    assert!(h.y_offset > 0, "the rows must actually scroll");
    h.release();
    assert!(
        !h.actions
            .iter()
            .any(|a| matches!(a, Action::DropClip { .. } | Action::DropClips { .. })),
        "scrolling without a pointer move must not move clips: {:?}",
        h.actions
    );
    assert_eq!(h.app.project_revision(), revision);
}

#[test]
fn stationary_scene_hold_moves_selected_block_after_scroll_and_clamps_endpoints() {
    let mut h = Harness::new(true);
    let (rows, _, main) = h.bounds();
    let header_h = h
        .app
        .grid_layout
        .get(h.app.project(), h.app.project_revision())
        .header_h;
    h.app.selection.scenes.single(SceneId(2));
    h.app.selection.scenes.members.push(SceneId(3));
    h.app.selection.scene = Some(SceneId(2));
    h.redraw();
    h.press(Point::new(
        main.x + main.width - 10.,
        rows.y + header_h + (CELL_H + GAP) + 10.,
    ));
    h.point(Point::new(
        main.x + main.width - 10.,
        rows.y + rows.height - 8.,
    ));
    let revision = h.app.project_revision();
    h.hold(90);
    assert!(
        h.y_offset > 150,
        "stationary scene hold must scroll: {}",
        h.y_offset
    );
    assert_eq!(h.app.project_revision(), revision);
    let expected = ((rows.height - 8. + h.y_offset as f32 - header_h + (CELL_H + GAP) / 2.)
        / (CELL_H + GAP))
        .floor()
        .min(24.) as usize;
    h.release();
    assert_eq!(
        h.actions
            .iter()
            .filter(|a| matches!(a, Action::MoveScenes { .. }))
            .cloned()
            .collect::<Vec<_>>(),
        [Action::MoveScenes {
            scenes: vec![SceneId(2), SceneId(3)],
            boundary: expected
        }]
    );
    assert_eq!(h.app.project_revision(), revision + 1);
    assert_eq!(h.app.project().scenes[expected - 2].id, SceneId(2));
    assert_eq!(h.app.project().scenes[expected - 1].id, SceneId(3));
}

#[test]
fn scene_hold_clamps_both_ends_and_cancellation_or_viewport_exit_drops_nothing() {
    for cancel in 0..7 {
        let mut h = Harness::new(true);
        let (rows, _, main) = h.bounds();
        let header_h = h
            .app
            .grid_layout
            .get(h.app.project(), h.app.project_revision())
            .header_h;
        h.redraw();
        h.press(Point::new(
            main.x + main.width - 10.,
            rows.y + header_h + 10.,
        ));
        h.point(Point::new(
            main.x + main.width - 10.,
            rows.y + rows.height - 8.,
        ));
        h.hold(220);
        let end = h.y_offset;
        assert!(end > 150);
        let (offset, max) = h.scroll_metrics(view::SCENE_ROWS, false);
        assert!((offset - max).abs() <= 1., "{offset} != {max}");
        let count = h.scrolls();
        h.hold(20);
        assert_eq!(h.y_offset, end);
        assert_eq!(h.scrolls(), count);
        if cancel == 0 {
            h.point(Point::new(main.x + 40., rows.y + header_h + 8.));
            h.hold(220);
            assert_eq!(h.y_offset, 0);
            // A stationary point beyond the bottom must neither scroll nor drop.
            h.point(Point::new(main.x + 40., rows.y + rows.height + 20.));
        } else if cancel == 1 {
            h.send(Event::Window(window::Event::Unfocused));
        } else if cancel == 2 {
            h.send(Event::Mouse(mouse::Event::ButtonPressed(
                mouse::Button::Right,
            )));
        } else if cancel == 3 {
            h.cursor = mouse::Cursor::Unavailable;
        } else if cancel == 4 {
            let _ =
                crate::update::update(&mut h.app, Message::Grid(Action::ToggleGroup(TrackId(3))));
        } else if cancel == 5 {
            // The viewport exit: the window shrinks until the held point lies below the scene
            // rows. A fixed shrink can't say that, because the short-window ladder hides strip
            // rows on the way and hiding one can grow the scene rows (at 768 pt every row fits;
            // 120 pt less hides some and gives the scenes more room). So shrink in steps and
            // check where the point ends up.
            let held = rows.y + rows.height - 8.;
            loop {
                let (now, _, _) = h.bounds();
                if now.y + now.height <= held {
                    break;
                }
                h.size.height -= 20.;
                assert!(
                    h.size.height > 200.,
                    "the scene rows never left the held point"
                );
            }
        } else {
            h.send(Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                modified_key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                physical_key: iced::keyboard::key::Physical::Code(
                    iced::keyboard::key::Code::Escape,
                ),
                location: iced::keyboard::Location::Standard,
                modifiers: Default::default(),
                text: None,
                repeat: false,
            }));
        }
        let revision = h.app.project_revision();
        h.hold(20);
        h.release();
        assert_eq!(h.app.project_revision(), revision, "scene cancel={cancel}");
        assert!(
            !h.actions
                .iter()
                .any(|a| matches!(a, Action::MoveScenes { .. }))
        );
    }
}

#[test]
#[ignore = "writes the native autoscroll fixture into QTABLE_AUTOSCROLL_EVIDENCE_DIR"]
fn write_native_autoscroll_fixture() {
    let directory = std::path::PathBuf::from(
        std::env::var_os("QTABLE_AUTOSCROLL_EVIDENCE_DIR").expect("artifact directory"),
    );
    std::fs::create_dir_all(&directory).unwrap();
    qtable_engine::file::save(directory.join("autoscroll.ron"), &project()).unwrap();
}

#[test]
fn scene_scroll_keeps_complete_pinned_titles_and_body_origin() {
    let mut h = Harness::new(true);
    let _ = crate::update::update(&mut h.app, Message::Grid(Action::SelectScene(SceneId(2))));
    let (rows, _, main) = h.bounds();
    let header_h = h
        .app
        .grid_layout
        .get(h.app.project(), h.app.project_revision())
        .header_h;
    h.redraw();
    h.press(Point::new(
        main.x + main.width - 10.,
        rows.y + header_h + 10.,
    ));
    h.point(Point::new(
        main.x + main.width - 10.,
        rows.y + rows.height - 8.,
    ));
    let before = h.header_pixels();
    for frame in 0..90 {
        h.redraw();
        let pixels = h.header_pixels();
        assert!(
            before == pixels,
            "header changed on native-style redraw {frame}, offset={}",
            h.y_offset
        );
    }
    assert!(h.y_offset > 150);
    let after = h.header_pixels();
    assert!(
        before == after,
        "vertical scrolling must not cover the pinned title text"
    );
    for offset in [185., 189., 190.] {
        h.task(scroll_scenes(offset));
        let after = h.header_pixels();
        assert!(before == after, "title row changed at offset {offset}");
    }
    h.send(Event::Window(window::Event::Unfocused));
    h.actions.clear();
    h.press(Point::new(
        main.x + main.width - 10.,
        rows.y + header_h + 10.,
    ));
    assert!(
        h.actions.contains(&Action::ClickScene(SceneId(10))),
        "first visible scene row uses the pinned header origin"
    );
    h.release();
    h.actions.clear();
    let (_, tracks, _) = h.bounds();
    h.press(Point::new(tracks.x + 15., rows.y + header_h - 4.));
    assert!(
        h.actions
            .contains(&Action::PressHeader(Box::new(Action::SelectTrack(
                TrackId(90),
                false
            )))),
        "title hit area stays pinned"
    );
    h.release();
}

/// The harness with three clips: scenes 1 and 2 of the first clip track, "Drag me", and scene 2 of
/// the second.
fn with_clips() -> Harness {
    let mut h = Harness::new(true);
    let mut project = h.app.project().clone();
    for (track, slot, id) in [(0, 0, 900), (0, 1, 901), (1, 1, 902)] {
        let track = clip_track(&project, track);
        let colour = project.track(track).unwrap().colour;
        let length = qtable_engine::model::BeatTime(3840);
        let clip = Clip::new(
            qtable_engine::model::ClipId(id),
            format!("{id}"),
            length,
            colour,
        );
        project.track_mut(track).unwrap().slots[slot].clip = Some(clip.unwrap());
    }
    h.app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    h.redraw();
    h
}

/// The `n`-th clip track shown, from the left.
fn clip_track(project: &Project, n: usize) -> TrackId {
    super::layout::columns(project, qtable_engine::model::Region::Tracks)
        .iter()
        .filter_map(|column| column.track())
        .nth(n)
        .map(|index| project.tracks[index].id)
        .unwrap()
}

impl Harness {
    /// The slots' part of the window: the track columns, under the pinned header row.
    fn slots(&mut self) -> Rectangle {
        let (rows, tracks, _) = self.bounds();
        let header_h = self
            .app
            .grid_layout
            .get(self.app.project(), self.app.project_revision())
            .header_h;
        Rectangle::new(
            Point::new(tracks.x, rows.y + header_h),
            Size::new(tracks.width, rows.height - header_h),
        )
    }
    /// How far the columns and the rows are scrolled, each with the furthest it goes.
    fn scrolled(&mut self) -> [(f32, f32); 2] {
        [
            self.scroll_metrics("session-clip-columns", true),
            self.scroll_metrics(view::SCENE_ROWS, false),
        ]
    }
    /// The slot under window point `at`, by the layout and the scroll offsets on screen.
    fn slot_at(&mut self, at: Point) -> Selection {
        let slots = self.slots();
        let [(x, _), (y, _)] = self.scrolled();
        let project = self.app.project();
        let columns = super::layout::columns(project, qtable_engine::model::Region::Tracks);
        let xs = super::layout::x_positions(&columns);
        let (_, column) = column_at(&columns, &xs, at.x - slots.x + x).unwrap();
        Selection {
            track: project.tracks[column.track().unwrap()].id,
            slot: ((at.y - slots.y + y) / (CELL_H + GAP)).floor() as usize,
        }
    }
    /// Press the clip in `scene` of "Drag me" and take the pointer to `to`.
    fn clip_drag(&mut self, scene: usize, to: Point) {
        let slots = self.slots();
        let y = slots.y + scene as f32 * (CELL_H + GAP) + 10.;
        self.press(Point::new(slots.x + 60., y));
        self.point(to);
    }
    fn drops(&self) -> Vec<Action> {
        let drop = |a: &&Action| {
            matches!(
                a,
                Action::DropClip { .. } | Action::DropClips { .. } | Action::DropBlock { .. }
            )
        };
        self.actions.iter().filter(drop).cloned().collect()
    }
}

#[test]
fn a_clip_held_at_an_edge_scrolls_both_ways_and_stops_at_the_ends() {
    let mut h = with_clips();
    let slots = h.slots();
    let revision = h.app.project_revision();
    // A corner: the bottom scrolls the scenes and the right side the tracks, together.
    let corner = Point::new(slots.x + slots.width - 8., slots.y + slots.height - 8.);
    h.clip_drag(0, corner);
    h.hold(10);
    assert_eq!(h.scrolled().map(|(at, _)| at), [0., 0.], "it waits first");
    h.hold(30);
    let part = h.scrolled();
    assert!(
        part.iter().all(|(at, max)| *at > 20. && at < max),
        "{part:?}"
    );
    h.assert_horizontal_alignment();
    h.hold_long(150);
    let end = h.scrolled();
    assert!(
        end.iter().all(|(at, max)| (at - max).abs() <= 1.),
        "{end:?}"
    );
    let asked = |h: &Harness| {
        let scroll = |a: &&Action| matches!(a, Action::DragScrollClips { .. });
        h.actions.iter().filter(scroll).count()
    };
    let count = asked(&h);
    h.hold(20);
    assert_eq!(asked(&h), count, "nothing more to ask for");
    // The top left corner, where the scenes and tracks scroll home.
    h.point(Point::new(slots.x + 8., slots.y + 8.));
    h.hold_long(150);
    assert_eq!(h.scrolled().map(|(at, _)| at.round()), [0., 0.]);
    assert_eq!(h.app.project_revision(), revision, "a scroll moves no clip");
}

#[test]
fn a_clip_drops_on_the_slot_scrolled_under_the_pointer_and_option_copies_it() {
    let copy_key = if cfg!(target_os = "windows") {
        iced::keyboard::Modifiers::CTRL
    } else {
        iced::keyboard::Modifiers::ALT
    };
    for copy in [false, true] {
        let mut h = with_clips();
        let slots = h.slots();
        let revision = h.app.project_revision();
        let corner = Point::new(slots.x + slots.width - 8., slots.y + slots.height - 8.);
        h.clip_drag(0, corner);
        h.hold(20);
        if copy {
            h.send(Event::Keyboard(iced::keyboard::Event::ModifiersChanged(
                copy_key,
            )));
        }
        h.hold(60);
        let at = h.scrolled();
        assert!(at.iter().all(|(at, _)| *at > 100.), "{at:?}");
        // Off the corner: the scroll stops, on a slot that was off screen at the press.
        let rest = Point::new(slots.x + slots.width / 2., slots.y + slots.height / 2.);
        h.point(rest);
        let to = h.slot_at(rest);
        let from = Selection {
            track: TrackId(90),
            slot: 0,
        };
        h.release();
        assert_eq!(h.drops(), [Action::DropClip { from, to, copy }]);
        assert_eq!(h.app.project_revision(), revision + 1);
        assert!(h.app.project().clip(to.track, to.slot).is_some());
        assert_eq!(h.app.project().clip(from.track, 0).is_some(), copy);
        // Let go at rest, nothing scrolls, and the wheel has the columns again.
        let after = h.scrolled();
        h.hold(20);
        assert_eq!(h.scrolled(), after);
        let region = qtable_engine::model::Region::Tracks;
        assert!(h.app.header_gestures.accepts_scroll(region, 7));
    }
}

#[test]
fn a_block_of_clips_scrolls_and_lands_whole() {
    let mut h = with_clips();
    let second = clip_track(h.app.project(), 1);
    let slot = |track, slot| Selection { track, slot };
    let members = [slot(TrackId(90), 0), slot(TrackId(90), 1), slot(second, 1)];
    let click = |h: &mut Harness, at: Selection, range| {
        let action = Action::ClickClip {
            track: at.track,
            slot: at.slot,
            range,
        };
        let _ = crate::update::update(&mut h.app, Message::Grid(action));
    };
    click(&mut h, members[0], false);
    click(&mut h, members[2], true);
    let slots = h.slots();
    let below = Point::new(slots.x + 60., slots.y + slots.height - 8.);
    h.clip_drag(0, below);
    h.hold(80);
    assert!(h.scrolled()[1].0 > 100., "{:?}", h.scrolled());
    let down = h.slot_at(below).slot;
    h.release();
    let moves = members.map(|from| (from, slot(from.track, from.slot + down)));
    let [
        Action::DropBlock {
            moves: made, copy, ..
        },
    ] = &h.drops()[..]
    else {
        panic!("one block drop: {:?}", h.drops());
    };
    assert_eq!((&made[..], *copy), (&moves[..], false));
    for (from, to) in moves {
        assert!(h.app.project().clip(from.track, from.slot).is_none());
        assert!(h.app.project().clip(to.track, to.slot).is_some());
    }
}

#[test]
fn a_clip_drag_let_go_of_or_out_of_the_slots_stops_scrolling_and_drops_nothing() {
    let mut wrong = vec![];
    for cancel in ["escape", "right", "unfocused", "gone", "strip", "edit"] {
        let mut h = with_clips();
        let slots = h.slots();
        h.clip_drag(
            0,
            Point::new(slots.x + slots.width - 8., slots.y + slots.height - 8.),
        );
        h.hold(40);
        assert!(h.scrolled().iter().all(|(at, _)| *at > 20.), "scrolling");
        match cancel {
            "escape" => {
                let key = iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape);
                h.send(Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key: key.clone(),
                    modified_key: key,
                    physical_key: iced::keyboard::key::Physical::Code(
                        iced::keyboard::key::Code::Escape,
                    ),
                    location: iced::keyboard::Location::Standard,
                    modifiers: Default::default(),
                    text: None,
                    repeat: false,
                }));
            }
            "right" => {
                let right = mouse::Button::Right;
                h.send(Event::Mouse(mouse::Event::ButtonPressed(right)));
            }
            "unfocused" => {
                h.send(Event::Window(window::Event::Unfocused));
            }
            "gone" => h.cursor = mouse::Cursor::Unavailable,
            // Past the slots' bottom at the right edge, over the strip.
            "strip" => h.point(Point::new(
                slots.x + slots.width - 8.,
                slots.y + slots.height + 20.,
            )),
            // The dragged clip is deleted under the drag.
            _ => {
                let from = Selection {
                    track: TrackId(90),
                    slot: 0,
                };
                let edit = qtable_engine::edit::ProjectEdit::DeleteClip {
                    track: from.track,
                    slot: from.slot,
                };
                h.app
                    .engine
                    .execute(qtable_engine::engine::Command::Edit(edit))
                    .unwrap();
            }
        }
        h.redraw();
        let revision = h.app.project_revision();
        let at = h.scrolled();
        h.hold(40);
        if h.scrolled() != at {
            wrong.push((cancel, "scrolled on"));
        }
        h.release();
        if !h.drops().is_empty() || h.app.project_revision() != revision {
            wrong.push((cancel, "dropped"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// How many pixels in the slots have the drop outline's colour.
fn outlined(h: &mut Harness) -> usize {
    let slots = h.slots();
    let bright = crate::control::LIVE_DARK.selection_background.into_rgba8();
    h.pixels(slots)
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[..3] == bright[..3])
        .count()
}

/// Clips held past a side of the tracks at each of `rights`, and past the left after each.
fn held_past_the_sides(block: bool, rights: &[(&'static str, f32)]) {
    let mut wrong = vec![];
    let mut h = with_clips();
    // Selected before the outline's colour is counted, as the selection wears it too.
    for (slot, range) in [(0, false), (1, true)].into_iter().take(1 + block as usize) {
        let track = TrackId(90);
        let click = Action::ClickClip { track, slot, range };
        let _ = crate::update::update(&mut h.app, Message::Grid(click));
    }
    let slots = h.slots();
    let right = slots.x + slots.width;
    let revision = h.app.project_revision();
    let plain = outlined(&mut h);
    // Further down the clip's own track, which has room for the block too.
    let row = slots.y + slots.height / 2.;
    let inside = Point::new(slots.x + 60., row);
    h.clip_drag(0, inside);
    for (at, past) in rights {
        h.point(inside);
        assert!(outlined(&mut h) > plain, "the outline shows over a slot");
        h.point(Point::new(right + past, row));
        if outlined(&mut h) != plain {
            wrong.push((*at, "outline"));
        }
        h.hold(10);
        assert_eq!(h.scrolled()[0].0, 0., "it waits first");
        h.hold(30);
        h.assert_horizontal_alignment();
        // Into the edge zone, and the scroll goes on with no second wait.
        let out = h.scrolled()[0].0;
        h.point(Point::new(right - 8., row));
        h.hold(5);
        if out < 20. || h.scrolled()[0].0 <= out {
            wrong.push((*at, "still"));
        }
        // Past the left side, over the Browser.
        h.point(Point::new(slots.x - 20., row));
        h.hold_long(25);
        if h.scrolled()[0].0.round() != 0. {
            wrong.push((*at, "still, back to the left"));
        }
        assert_eq!(h.scrolled()[1].0, 0., "the scenes stay");
    }
    h.point(Point::new(right + 20., row));
    h.redraw();
    h.release();
    if !h.drops().is_empty() || h.app.project_revision() != revision {
        wrong.push(("outputs", "dropped"));
    }
    h.hold_long(20);
    assert_eq!(h.scrolled()[0].0, 0., "let go, nothing scrolls");
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn a_clip_held_past_a_side_of_the_tracks_scrolls_on_and_shows_no_slot() {
    // Over the Outputs, Main, and past the window's own side, where a held pointer still reports.
    held_past_the_sides(false, &[("outputs", 20.), ("main", 210.), ("window", 400.)]);
}

#[test]
fn a_block_of_clips_held_past_a_side_of_the_tracks_scrolls_on_and_shows_no_slot() {
    held_past_the_sides(true, &[("outputs", 20.)]);
}

#[test]
fn a_clip_held_past_the_side_scrolls_to_the_end_and_stops() {
    let mut h = with_clips();
    let slots = h.slots();
    let row = slots.y + slots.height / 2.;
    h.clip_drag(0, Point::new(slots.x + slots.width + 20., row));
    h.hold_long(150);
    let (end, max) = h.scrolled()[0];
    assert!((end - max).abs() <= 1., "{end} of {max}");
    let asked = h.actions.len();
    h.hold(10);
    assert_eq!(h.actions.len(), asked, "nothing more to ask for");
}

#[test]
fn a_clip_brought_back_from_past_the_side_drops_on_the_slot_under_the_pointer() {
    let mut h = with_clips();
    let slots = h.slots();
    let row = slots.y + slots.height / 2.;
    h.clip_drag(0, Point::new(slots.x + slots.width + 20., row));
    h.hold(60);
    assert!(h.scrolled()[0].0 > 60., "{:?}", h.scrolled());
    let rest = Point::new(slots.x + slots.width / 2., row);
    h.point(rest);
    let to = h.slot_at(rest);
    let from = Selection {
        track: TrackId(90),
        slot: 0,
    };
    h.release();
    let copy = false;
    assert_eq!(h.drops(), [Action::DropClip { from, to, copy }]);
}
