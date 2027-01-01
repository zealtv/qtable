//! Held-edge horizontal scrolling for a drag over an existing scrollable.
//! The caller supplies the drag's window position; widget operations read and change the
//! actual scrollable state, so wheel input, resizing and endpoint clamping remain authoritative.
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer, widget};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};
use std::{
    cell::Cell,
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};
use widget::{Operation, Tree, operation, tree};

/// The actual content translation, also available to drop-region hit testing.
pub(crate) type Offset = Rc<Cell<Vector>>;

const FRAME: Duration = Duration::from_millis(16);
const MAX_STEP_TIME: Duration = Duration::from_millis(50);
const SPEED: f32 = 600.0;

/// A bounded step, with speed increasing linearly across the edge zone. `None` means the
/// pointer is outside the zone or the content has reached the requested end.
fn step(at: f32, range: Range<f32>, offset: f32, max: f32, elapsed: Duration) -> Option<f32> {
    let zone = crate::style::DRAG_SCROLL_ZONE.min((range.end - range.start) / 3.0);
    if zone <= 0.0 || at < range.start || at > range.end {
        return None;
    }
    let speed = if at < range.start + zone {
        -(range.start + zone - at) / zone
    } else if at > range.end - zone {
        (at - (range.end - zone)) / zone
    } else {
        return None;
    };
    let max = max.max(0.0);
    let offset = offset.clamp(0.0, max);
    if (speed < 0.0 && offset <= 0.0) || (speed > 0.0 && offset >= max) {
        return None;
    }
    Some((offset + speed * SPEED * elapsed.min(MAX_STEP_TIME).as_secs_f32()).clamp(0.0, max))
}

/// `content`, holding the scrollable `id`, which scrolls while `dragging` is held at one of its sides for
/// longer than `wait`.
pub(crate) fn horizontal<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    id: widget::Id,
    dragging: Option<Point>,
    wait: Duration,
    offset: Offset,
) -> Element<'a, M> {
    Element::new(DragScroll {
        content: content.into(),
        id,
        dragging,
        wait,
        offset,
    })
}

struct DragScroll<'a, M> {
    content: Element<'a, M>,
    id: widget::Id,
    dragging: Option<Point>,
    /// How long the pointer is held in the edge zone before it scrolls.
    wait: Duration,
    offset: Offset,
}

impl<M> DragScroll<'_, M> {
    fn geometry(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
    ) -> Option<(Rectangle, Vector, f32)> {
        let mut geometry = Geometry {
            id: &self.id,
            found: None,
        };
        self.content.as_widget_mut().operate(
            &mut tree.children[0],
            layout,
            renderer,
            &mut geometry,
        );
        self.offset
            .set(geometry.found.map_or(Vector::ZERO, |(_, offset, _)| offset));
        geometry.found
    }
}

#[derive(Default)]
struct State {
    /// The last step, or while the pointer waits at an edge, when that wait ends.
    last: Option<Instant>,
}

struct Geometry<'a> {
    id: &'a widget::Id,
    found: Option<(Rectangle, Vector, f32)>,
}
impl Operation for Geometry<'_> {
    /// Not into the scrollable once it is found: this runs after every operation, and one `DragScroll` in another would
    /// have a grid of clips gone through once more for each of them.
    fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn Operation)) {
        if self.found.is_none() {
            children(self);
        }
    }
    fn scrollable(
        &mut self,
        id: Option<&widget::Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        _: &mut dyn operation::Scrollable,
    ) {
        if id == Some(self.id) {
            self.found = Some((bounds, translation, (content.width - bounds.width).max(0.0)));
        }
    }
}

impl<M> Widget<M, Theme, Renderer> for DragScroll<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
        self.geometry(tree, layout, renderer);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        if let Some(point) = self.dragging {
            if let Event::Window(iced::window::Event::RedrawRequested(now)) = event {
                let last = tree.state.downcast_ref::<State>().last;
                let geometry = self.geometry(tree, layout, renderer);
                let next = geometry.and_then(|(bounds, offset, max)| {
                    let visible = bounds.intersection(viewport)?;
                    if !visible.contains(point) {
                        return None;
                    }
                    let elapsed = now.saturating_duration_since(last.unwrap_or(*now));
                    step(
                        point.x,
                        visible.x..visible.x + visible.width,
                        offset.x,
                        max,
                        elapsed,
                    )
                });
                tree.state.downcast_mut::<State>().last =
                    next.map(|_| last.map_or(*now + self.wait, |last| last.max(*now)));
                if let Some(x) = next {
                    let mut scroll = operation::scrollable::scroll_to::<()>(
                        self.id.clone(),
                        iced::widget::scrollable::AbsoluteOffset {
                            x: Some(x),
                            y: None,
                        },
                    );
                    self.content.as_widget_mut().operate(
                        &mut tree.children[0],
                        layout,
                        renderer,
                        &mut scroll,
                    );
                    // Iced rounds/clamps its translation, which can stop short of our geometric
                    // maximum. Bootstrap once at zero elapsed time, then continue only while the
                    // actual scrollable moves, including when a drag is held at a fractional end.
                    let moved = self
                        .geometry(tree, layout, renderer)
                        .map(|(_, offset, _)| offset)
                        != geometry.map(|(_, offset, _)| offset);
                    if last.is_none_or(|last| *now < last) || moved {
                        shell.request_redraw_at(*now + FRAME);
                    }
                }
            } else if matches!(event, Event::Mouse(mouse::Event::CursorMoved { .. })) {
                shell.request_redraw();
            }
        } else {
            tree.state.downcast_mut::<State>().last = None;
        }
        // Supply the drag's window position before the scrollable transforms it into content
        // coordinates. Its children can refresh a drop under a stationary pointer on redraw.
        let cursor = if matches!(
            event,
            Event::Window(iced::window::Event::RedrawRequested(_))
        ) {
            self.dragging
                .map(mouse::Cursor::Available)
                .unwrap_or(cursor)
        } else {
            cursor
        };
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
        self.geometry(tree, layout, renderer);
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
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let cursor = self
            .dragging
            .map(mouse::Cursor::Available)
            .unwrap_or(cursor);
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
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edge_steps_accelerate_toward_both_edges_and_stop_at_endpoints() {
        let frame = Duration::from_millis(16);
        let right = step(300.0, 100.0..300.0, 50.0, 100.0, frame).unwrap();
        let slower = step(276.0, 100.0..300.0, 50.0, 100.0, frame).unwrap();
        assert!(right > slower && slower > 50.0);
        assert_eq!(
            step(100.0, 100.0..300.0, 50.0, 100.0, frame),
            Some(100.0 - right)
        );
        assert_eq!(step(300.0, 100.0..300.0, 99.0, 100.0, frame), Some(100.0));
        assert_eq!(step(100.0, 100.0..300.0, 1.0, 100.0, frame), Some(0.0));
        assert_eq!(step(300.0, 100.0..300.0, 100.0, 100.0, frame), None);
        assert_eq!(step(100.0, 100.0..300.0, 0.0, 100.0, frame), None);
        assert_eq!(step(200.0, 100.0..300.0, 50.0, 100.0, frame), None);
        assert_eq!(step(301.0, 100.0..300.0, 50.0, 100.0, frame), None);
        assert_eq!(step(100.0, 100.0..100.0, 50.0, 100.0, frame), None);
        assert_eq!(
            step(300.0, 100.0..300.0, 50.0, 100.0, Duration::from_secs(30)),
            Some(80.0)
        );
    }
}

#[cfg(test)]
mod endpoint_tests {
    use super::*;
    use iced::{
        widget::{Space, scrollable},
        window,
    };

    #[test]
    fn a_drag_held_at_the_rounded_end_stops_requesting_redraws_and_can_reverse() {
        let renderer = crate::grid::test_renderer();
        let size = Size::new(100.0, 40.0);
        let id = widget::Id::new("fractional-end");
        let offset = Offset::default();
        let mut tree = Tree::empty();
        let start = Instant::now();
        // The geometric maximum is 100.25, while iced reports a rounded translation of 100.
        let mut frame = |index: u32, x: f32| {
            let mut element = horizontal::<()>(
                scrollable(Space::new().width(200.25).height(20))
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::default(),
                    ))
                    .id(id.clone())
                    .width(size.width)
                    .height(size.height),
                id.clone(),
                Some(Point::new(x, 10.0)),
                Duration::ZERO,
                offset.clone(),
            );
            tree.diff(&element);
            let node = element.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, size),
            );
            let mut messages = vec![];
            let mut shell = Shell::new(&mut messages);
            element.as_widget_mut().update(
                &mut tree,
                &Event::Window(window::Event::RedrawRequested(start + FRAME * index)),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &Rectangle::with_size(size),
            );
            shell.redraw_request()
        };
        assert_ne!(
            frame(0, 99.0),
            window::RedrawRequest::Wait,
            "bootstrap the held edge"
        );
        for index in 1..30 {
            frame(index, 99.0);
        }
        assert_eq!(offset.get().x, 100.0);
        assert_eq!(frame(30, 99.0), window::RedrawRequest::Wait);
        assert_eq!(frame(31, 99.0), window::RedrawRequest::Wait);
        assert_ne!(frame(32, 1.0), window::RedrawRequest::Wait);
        assert!(offset.get().x < 100.0, "a new direction resumes scrolling");
    }

    /// Counts how often an operation reaches it.
    struct Counted(Rc<Cell<usize>>);

    impl Widget<(), Theme, Renderer> for Counted {
        fn size(&self) -> Size<Length> {
            Size::new(Length::Fixed(200.0), Length::Fixed(20.0))
        }
        fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
            layout::Node::new(Size::new(200.0, 20.0))
        }
        fn operate(&mut self, _: &mut Tree, _: Layout<'_>, _: &Renderer, _: &mut dyn Operation) {
            self.0.set(self.0.get() + 1);
        }
        fn draw(
            &self,
            _: &Tree,
            _: &mut Renderer,
            _: &Theme,
            _: &renderer::Style,
            _: Layout<'_>,
            _: mouse::Cursor,
            _: &Rectangle,
        ) {
        }
    }

    /// The grid stands in several of these, and the frames of the Mod tab ask it at every redraw.
    #[test]
    fn an_operation_goes_once_through_what_scrolls() {
        let renderer = crate::grid::test_renderer();
        let size = Size::new(100.0, 40.0);
        let (id, reached) = (widget::Id::new("once"), Rc::new(Cell::new(0)));
        let direction = scrollable::Direction::Horizontal(scrollable::Scrollbar::default());
        let content = scrollable(Element::new(Counted(reached.clone())))
            .direction(direction)
            .id(id.clone())
            .width(size.width)
            .height(size.height);
        let offsets = [Offset::default(), Offset::default()];
        let mut element: Element<'_, ()> = content.into();
        for offset in &offsets {
            element = horizontal(element, id.clone(), None, Duration::ZERO, offset.clone());
        }
        let mut tree = Tree::new(&element);
        let limits = layout::Limits::new(Size::ZERO, size);
        let node = element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        let to = iced::widget::scrollable::AbsoluteOffset {
            x: Some(40.0),
            y: None,
        };
        let mut scroll = operation::scrollable::scroll_to::<()>(id, to);
        let layout = Layout::new(&node);
        (element.as_widget_mut()).operate(&mut tree, layout, &renderer, &mut scroll);
        assert_eq!(reached.get(), 1);
        for offset in offsets {
            assert_eq!(offset.get().x, 40.0, "and each knows where it stands");
        }
    }
}
