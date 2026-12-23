//! The pointer over a closed face, a Control Surface's or a Triggers device's: while it rests on an entry's or a variable's module, any part of
//! it, the line at the foot shows that one, and once it leaves, the one last touched again (decided
//! 2026-12-23). A Triggers row is a module like an entry's. Hovering selects nothing, sends nothing and is no touch.
//!
//! Each module of a closed face sits in a `Module`, which adds no widget of its own. It publishes only
//! when the module under the pointer changes, so a still pointer costs nothing. Two neighbours share
//! the gap between them: crossing it goes straight from one to the other. While a pointer button is
//! down nothing changes, so the line stays with a dragged control wherever the pointer goes.
use super::message::Touched;
use super::reorder::{inside, pass_through};
use super::{Action, surface};
use crate::app::App;
use crate::messages::Message;
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer, widget};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Vector};
use qtable_engine::model::DeviceId;
use widget::Tree;

/// The pointer came onto the module of `what`, or left it. A late leaving, after the pointer is on
/// another module, changes nothing.
pub(super) fn moved(app: &mut App, device: DeviceId, what: Touched, on: bool) {
    if crate::gesture_steps::pointer_down(app) {
        return;
    }
    let module = Some((device, what));
    if on {
        app.device_chain.hovered = module;
    } else if app.device_chain.hovered == module {
        app.device_chain.hovered = None;
    }
}

/// What the line at the foot of `device`'s face shows: the module under the pointer, else what was
/// touched last.
pub(in crate::device_chain) fn shown(app: &App, device: DeviceId) -> Option<&Touched> {
    let hovered = app.device_chain.hovered.as_ref();
    let hovered = hovered
        .filter(|(on, _)| *on == device)
        .map(|(_, what)| what);
    hovered.or_else(|| app.device_chain.touched.get(&device))
}

/// Forgets a module that has gone, or whose device opened: its widget can't say the pointer left.
pub(super) fn reconcile(app: &mut App) {
    let live = app.device_chain.hovered.as_ref().is_none_or(|(id, what)| {
        let device = app.project().device(*id).map(|(_, device)| device);
        let has = || match (device.and_then(|d| d.triggers()), what) {
            (Some(list), Touched::Entry(key)) => list.row(key).is_some(),
            (Some(_), Touched::Variable(_)) => false,
            (None, what) => surface(app, *id).is_some_and(|(_, surface)| match what {
                Touched::Entry(key) => super::entry(surface, key).is_some(),
                Touched::Variable(key) => surface.variable(key).is_some(),
            }),
        };
        device.is_some_and(|d| !d.expanded) && has()
    });
    if !live {
        app.device_chain.hovered = None;
    }
}

struct Module<'a> {
    content: Element<'a, Message>,
    device: DeviceId,
    what: Touched,
    /// The line shows this module because the pointer is on it.
    on: bool,
    /// The pointer is on some module, as far as the app knows.
    any: bool,
    /// A pointer button is down.
    held: bool,
    /// How far outside itself it reaches: half the gap to the next.
    reach: f32,
}

/// `content` as the module of `what` on the closed face of `device`, `gap` from its neighbours.
pub(in crate::device_chain) fn module<'a>(
    app: &App,
    content: Element<'a, Message>,
    device: DeviceId,
    what: Touched,
    gap: f32,
) -> Element<'a, Message> {
    let hovered = app.device_chain.hovered.as_ref();
    Element::new(Module {
        content,
        device,
        on: hovered.is_some_and(|(id, on)| *id == device && *on == what),
        what,
        any: hovered.is_some(),
        held: crate::gesture_steps::pointer_down(app),
        reach: gap / 2.0,
    })
}

impl Widget<Message, iced::Theme, Renderer> for Module<'_> {
    pass_through!();

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        // A redraw catches the face moving under a still pointer, as when the chain scrolls.
        let redraw = matches!(
            event,
            Event::Window(iced::window::Event::RedrawRequested(_))
        );
        let moved = matches!(
            event,
            Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft)
        );
        if self.held || !(redraw || moved) {
            return;
        }
        let reach = layout.bounds().expand(self.reach);
        let on = inside(cursor, reach, viewport).is_some();
        // On a redraw a module waits for the one before it to let go, so that no two can ever take
        // the line from each other frame after frame.
        if on == self.on || (on && redraw && self.any) {
            return;
        }
        let action = Action::Hover(self.device, self.what.clone(), on);
        shell.publish(super::view::msg(action));
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }
}
