//! Retained chain widgets: stationary held edges, translated drop targets and real edits.
use super::scroll_tests::{MONITOR, PARTICLES, SIZE, TRACK, app, offset, operate, run_task};
use super::*;
use iced::advanced::{
    Layout, Shell, layout, renderer,
    widget::{Operation, Tree, operation},
};
use iced::{Event, Rectangle, Renderer, Size, Vector, mouse, window};
use qtable_engine::model::NewDevice;
use std::time::{Duration, Instant};

struct Harness {
    app: App,
    tree: Tree,
    renderer: Renderer,
    now: Instant,
    at: Point,
}
impl Harness {
    fn new() -> Self {
        Self {
            app: app(),
            tree: Tree::empty(),
            renderer: crate::grid::test_renderer(),
            now: Instant::now(),
            at: Point::new(50.0, 10.0),
        }
    }
    fn send(&mut self, event: Event) {
        use iced::advanced::Renderer as _;
        let messages = {
            let mut element = view(
                &self.app,
                self.app.project().track(TRACK).unwrap(),
                View::Track,
            );
            self.tree.diff(&element);
            let node = element.as_widget_mut().layout(
                &mut self.tree,
                &self.renderer,
                &layout::Limits::new(Size::ZERO, SIZE),
            );
            let mut messages = vec![];
            let viewport = Rectangle::with_size(SIZE);
            let cursor = mouse::Cursor::Available(self.at);
            element.as_widget_mut().update(
                &mut self.tree,
                &event,
                Layout::new(&node),
                cursor,
                &self.renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Shell::new(&mut messages),
                &viewport,
            );
            // Browser release hit-tests the geometry refreshed by this draw, including scroll.
            self.renderer.reset(viewport);
            element.as_widget().draw(
                &self.tree,
                &mut self.renderer,
                &iced::Theme::Dark,
                &renderer::Style::default(),
                Layout::new(&node),
                cursor,
                &viewport,
            );
            messages
        };
        for message in messages {
            let task = crate::update::update(&mut self.app, message);
            run_task(&mut self.app, &mut self.tree, task);
        }
    }
    fn move_to(&mut self, at: Point) {
        self.at = at;
        let task = crate::update::update(&mut self.app, Message::CursorMoved(at));
        run_task(&mut self.app, &mut self.tree, task);
        self.send(Event::Mouse(mouse::Event::CursorMoved { position: at }));
    }
    fn hold(&mut self, frames: u32) {
        for _ in 0..frames {
            self.now += Duration::from_millis(16);
            self.send(Event::Window(window::Event::RedrawRequested(self.now)));
        }
    }
    fn scroll(&mut self, x: f32) {
        operate(
            &self.app,
            &mut self.tree,
            &mut operation::scrollable::scroll_to::<()>(
                iced::widget::Id::new(SCROLL),
                scrollable::AbsoluteOffset {
                    x: Some(x),
                    y: None,
                },
            ),
        );
    }
    fn offset(&mut self) -> f32 {
        offset(&self.app, &mut self.tree)
    }
    fn max(&mut self) -> f32 {
        struct Max(f32);
        impl Operation for Max {
            fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn Operation)) {
                children(self);
            }
            fn scrollable(
                &mut self,
                id: Option<&iced::widget::Id>,
                bounds: Rectangle,
                content: Rectangle,
                _: Vector,
                _: &mut dyn operation::Scrollable,
            ) {
                if id == Some(&iced::widget::Id::new(SCROLL)) {
                    self.0 = (content.width - bounds.width).max(0.0);
                }
            }
        }
        let mut query = Max(0.0);
        operate(&self.app, &mut self.tree, &mut query);
        query.0
    }
}

#[test]
fn stationary_reorder_scrolls_to_both_ends_and_drops_at_the_translated_target() {
    let mut h = Harness::new();
    crate::edit_actions::run_edit(
        &mut h.app,
        Command::Edit(ProjectEdit::AddDevice {
            track: TRACK,
            kind: NewDevice::Monitor,
            at: None,
        }),
    );
    let last = h.app.project().track(TRACK).unwrap().devices[2].id;
    // The first Monitor's title, right of Particles, comes under the pointer.
    let particles = h.app.project().device(PARTICLES).unwrap().1;
    let past = super::width(particles, &h.app.project().definitions);
    h.scroll(past - 485.0);
    h.move_to(Point::new(530.0, 10.0));
    h.send(Event::Mouse(mouse::Event::ButtonPressed(
        mouse::Button::Left,
    )));
    assert_eq!(
        h.app.device_chain.drag.as_ref().map(|d| d.device),
        Some(MONITOR)
    );
    h.move_to(Point::new(SIZE.width - 5.0, 10.0));
    h.hold(240);
    assert_eq!(h.offset(), h.max());
    assert_eq!(
        h.app.device_chain.drag.as_ref().unwrap().over,
        Some(ChainGap::End)
    );
    h.move_to(Point::new(5.0, 10.0));
    h.hold(240);
    assert_eq!(h.offset(), 0.0);
    h.hold(20);
    assert_eq!(h.offset(), 0.0);
    h.move_to(Point::new(SIZE.width - 5.0, 10.0));
    h.hold(240);
    assert_eq!(h.offset(), h.max());
    // The final insertion marker must be visible inside the content edge, rather than
    // sitting one inter-device gap beyond the scrollable's maximum offset.
    use iced::advanced::renderer::Headless;
    let pixels = h.renderer.screenshot(
        Size::new(SIZE.width as u32, SIZE.height as u32),
        1.0,
        h.app.theme.desktop,
    );
    let x = (SIZE.width - detail::CHAIN_INSET - 2.0) as usize;
    let pixel = (80 * SIZE.width as usize + x) * 4;
    assert_eq!(
        &pixels[pixel..pixel + 4],
        &crate::control::LIVE_DARK.selection_background.into_rgba8()
    );
    let revision = h.app.project_revision();
    h.send(Event::Mouse(mouse::Event::ButtonReleased(
        mouse::Button::Left,
    )));
    let ids: Vec<_> = h
        .app
        .project()
        .track(TRACK)
        .unwrap()
        .devices
        .iter()
        .map(|d| d.id)
        .collect();
    assert_eq!(ids, vec![PARTICLES, last, MONITOR]);
    assert_eq!(h.app.project_revision(), revision + 1);
    assert!(h.app.device_chain.drag.is_none());
    let stopped = h.offset();
    h.hold(20);
    assert_eq!(h.offset(), stopped);
}

#[test]
fn a_browser_monitor_drag_scrolls_and_releases_at_the_new_chain_end() {
    let mut h = Harness::new();
    let _ = crate::update::update(
        &mut h.app,
        Message::Browser(crate::browser::Action::Press(NewDevice::Monitor.into())),
    );
    h.move_to(Point::new(SIZE.width - 5.0, 30.0));
    // No later pointer move: redraws must scroll and refresh the release geometry.
    h.hold(240);
    assert_eq!(h.offset(), h.max());
    let revision = h.app.project_revision();
    let task = crate::update::update(
        &mut h.app,
        Message::Browser(crate::browser::Action::Release),
    );
    run_task(&mut h.app, &mut h.tree, task);
    let devices = &h.app.project().track(TRACK).unwrap().devices;
    assert_eq!(devices.len(), 3);
    assert_eq!(devices[0].id, PARTICLES);
    assert_eq!(devices[1].id, MONITOR);
    assert!(matches!(
        devices[2].kind,
        qtable_engine::model::DeviceKind::Monitor(_)
    ));
    assert_eq!(h.app.project_revision(), revision + 1);
}

#[test]
fn leaving_the_chain_stops_scrolling_and_an_outside_release_adds_nothing() {
    let mut h = Harness::new();
    let _ = crate::update::update(
        &mut h.app,
        Message::Browser(crate::browser::Action::Press(NewDevice::Monitor.into())),
    );
    h.move_to(Point::new(SIZE.width - 5.0, 30.0));
    h.hold(20);
    let stopped = h.offset();
    assert!(stopped > 0.0);
    h.move_to(Point::new(SIZE.width + 20.0, 30.0));
    h.hold(20);
    assert_eq!(h.offset(), stopped);
    let revision = h.app.project_revision();
    let task = crate::update::update(
        &mut h.app,
        Message::Browser(crate::browser::Action::Release),
    );
    run_task(&mut h.app, &mut h.tree, task);
    assert_eq!(h.app.project_revision(), revision);
    assert_eq!(h.app.project().track(TRACK).unwrap().devices.len(), 2);
}
