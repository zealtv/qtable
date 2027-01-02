//! Reports a child's actual clipped viewport in the same coordinates as its cursor.
use crate::control::pixels::Pixels;
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer, widget};
use iced::widget::Scrollable;
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};
use std::{cell::Cell, rc::Rc};
use widget::Tree;

pub(crate) type Viewport = Rc<Cell<Option<Rectangle>>>;

pub(crate) fn report<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    visible: Viewport,
) -> Element<'a, M> {
    Element::new(Reporter {
        content: content.into(),
        visible,
        paint: Paint::Plain,
    })
}

/// Keep a pinned region clear while its content scrolls underneath it. Layout
/// and content coordinates stay unchanged; only painting is clipped, and what the
/// content says of itself to a widget operation that heeds `Cut`.
pub(crate) fn clip_top<'a, M: 'a>(content: impl Into<Element<'a, M>>, top: f32) -> Element<'a, M> {
    Element::new(Reporter {
        content: content.into(),
        visible: Default::default(),
        paint: Paint::Below(top),
    })
}

/// Told to widget operations before the content it holds for: nothing of that shows outside the bounds
/// that come with it.
pub(crate) struct Cut;

struct Reporter<'a, M> {
    content: Element<'a, M>,
    visible: Viewport,
    paint: Paint,
}

/// What a `Reporter` does to its content's painting.
enum Paint {
    Plain,
    /// Nothing shows above this far down.
    Below(f32),
    /// Says where on the window the part in sight of a scrollable begins.
    Scrollable(Rc<Cell<Point>>),
    /// The content of that scrollable, moved to the nearest whole pixel.
    Scrolled(Rc<Cell<Point>>, Pixels),
}

/// `content` in the scrollable that `build` puts round it. iced scrolls by whole points, which between
/// whole scales are no whole number of pixels, and what is drawn on pixels would leave them.
pub(crate) fn scrolled<'a, M: 'a>(
    pixels: Pixels,
    content: impl Into<Element<'a, M>>,
    build: impl FnOnce(Element<'a, M>) -> Scrollable<'a, M>,
) -> Element<'a, M> {
    let seen = Rc::new(Cell::new(Point::ORIGIN));
    let reporter = |content, paint| {
        Element::new(Reporter {
            content,
            visible: Default::default(),
            paint,
        })
    };
    let content = reporter(content.into(), Paint::Scrolled(seen.clone(), pixels));
    reporter(build(content).into(), Paint::Scrollable(seen))
}

/// What is left of `bounds` without its first `top`.
fn below(bounds: Rectangle, top: f32) -> Rectangle {
    Rectangle {
        y: bounds.y + top,
        height: (bounds.height - top).max(0.),
        ..bounds
    }
}

impl<M> Widget<M, Theme, Renderer> for Reporter<'_, M> {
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
        operation: &mut dyn widget::Operation,
    ) {
        let mut content = |operation: &mut dyn widget::Operation| {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
        };
        if let Paint::Below(top) = self.paint {
            operation.custom(None, below(layout.bounds(), top), &mut Cut);
            operation.traverse(&mut content);
        } else {
            content(operation);
        }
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
        self.visible.set(Some(
            layout.bounds().intersection(viewport).unwrap_or_default(),
        ));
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
        use iced::advanced::Renderer as _;
        if let Paint::Scrolled(seen, pixels) = &self.paint {
            let by = viewport.position() - seen.get();
            let rest = by - Vector::new(pixels.edge(by.x), pixels.edge(by.y));
            if rest != Vector::ZERO {
                renderer.with_translation(rest, |renderer| {
                    self.content.as_widget().draw(
                        &tree.children[0],
                        renderer,
                        theme,
                        style,
                        layout,
                        cursor,
                        viewport,
                    );
                });
                return;
            }
        }
        if let Paint::Scrollable(seen) = &self.paint
            && let Some(shown) = layout.bounds().intersection(viewport)
        {
            seen.set(shown.position());
        }
        if let Paint::Below(top) = self.paint {
            if let Some(clip) = below(layout.bounds(), top).intersection(viewport) {
                renderer.with_layer(clip, |renderer| {
                    self.content.as_widget().draw(
                        &tree.children[0],
                        renderer,
                        theme,
                        style,
                        layout,
                        cursor,
                        &clip,
                    );
                });
            }
            return;
        }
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

/// The scroll offset that brings a row spanning `top` to `top + height` fully into a viewport
/// `room` tall now scrolled to `offset`, or `None` when it already shows: the row's top when it
/// sits above, its bottom edge at the viewport's when it sits below. The Session's scene rows
/// and the mapping list keep their selection in view with it.
pub(crate) fn reveal(top: f32, height: f32, offset: f32, room: f32) -> Option<f32> {
    let room = room.max(height);
    if top < offset {
        Some(top)
    } else if top + height > offset + room {
        Some(top + height - room)
    } else {
        None
    }
}

/// Reveal a horizontal content span with the least movement, reading the scrollable after
/// layout so resizing and newly expanded content are included. An oversized span shows its start.
pub(crate) fn reveal_horizontal<T>(
    target: widget::Id,
    left: f32,
    width: f32,
) -> impl widget::Operation<T> {
    scroll_horizontal(target, move |offset, room| {
        reveal(left, width, offset, room)
    })
}

/// As `reveal_horizontal`, but an oversized span shows its end.
pub(crate) fn reveal_end_horizontal<T>(
    target: widget::Id,
    left: f32,
    width: f32,
) -> impl widget::Operation<T> {
    scroll_horizontal(target, move |offset, room| {
        let shown = width.min(room);
        reveal(left + width - shown, shown, offset, room)
    })
}

/// Scrolls `target` across to where `to` says, given its offset and its room, both read after layout.
fn scroll_horizontal<T>(
    target: widget::Id,
    to: impl Fn(f32, f32) -> Option<f32> + Send,
) -> impl widget::Operation<T> {
    struct Scroll<F> {
        target: widget::Id,
        to: F,
    }
    impl<T, F: Fn(f32, f32) -> Option<f32> + Send> widget::Operation<T> for Scroll<F> {
        fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn widget::Operation<T>)) {
            children(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&widget::Id>,
            bounds: Rectangle,
            _: Rectangle,
            translation: Vector,
            state: &mut dyn widget::operation::Scrollable,
        ) {
            if id == Some(&self.target)
                && let Some(x) = (self.to)(translation.x, bounds.width)
            {
                state.scroll_to(iced::widget::scrollable::AbsoluteOffset {
                    x: Some(x),
                    y: None,
                });
            }
        }
    }
    Scroll { target, to }
}

/// When `align_horizontal` moves the content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unless {
    /// Not while the whole span shows.
    Whole,
    /// Not while any of the span shows.
    Any,
}

/// The scroll offset that puts a span's left edge at the viewport's, or `None` where it stays.
fn align(left: f32, width: f32, offset: f32, room: f32, unless: Unless) -> Option<f32> {
    let (right, end) = (left + width, offset + room);
    let stays = match unless {
        Unless::Whole => left >= offset && right <= end,
        Unless::Any => right > offset && left < end,
    };
    (!stays).then_some(left)
}

/// Bring a horizontal content span's left edge to the viewport's, reading the scrollable after layout
/// as `reveal_horizontal` does.
pub(crate) fn align_horizontal<T>(
    target: widget::Id,
    left: f32,
    width: f32,
    unless: Unless,
) -> impl widget::Operation<T> {
    scroll_horizontal(target, move |offset, room| {
        align(left, width, offset, room, unless)
    })
}

/// Reveal a vertical content span with the least movement, as `reveal_horizontal` does across:
/// a list keeps the row its keyboard selection moved to in view.
pub(crate) fn reveal_vertical<T>(
    target: widget::Id,
    top: f32,
    height: f32,
) -> impl widget::Operation<T> {
    struct Reveal {
        target: widget::Id,
        top: f32,
        height: f32,
    }
    impl<T> widget::Operation<T> for Reveal {
        fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn widget::Operation<T>)) {
            children(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&widget::Id>,
            bounds: Rectangle,
            _: Rectangle,
            translation: Vector,
            state: &mut dyn widget::operation::Scrollable,
        ) {
            if id == Some(&self.target)
                && let Some(y) = reveal(self.top, self.height, translation.y, bounds.height)
            {
                state.scroll_to(iced::widget::scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(y),
                });
            }
        }
    }
    Reveal {
        target,
        top,
        height,
    }
}

/// As `reveal_vertical`, for a list whose rows aren't all of a height: it finds the container `row` in `target` first.
pub(crate) fn reveal_row<T: 'static>(
    target: widget::Id,
    row: widget::Id,
) -> impl widget::Operation<T> {
    struct Find {
        target: widget::Id,
        row: widget::Id,
        /// Where the list's content starts, and the row.
        content: f32,
        found: Option<Rectangle>,
    }
    impl<T: 'static> widget::Operation<T> for Find {
        fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn widget::Operation<T>)) {
            children(self);
        }
        fn container(&mut self, id: Option<&widget::Id>, bounds: Rectangle) {
            if id == Some(&self.row) {
                self.found = Some(bounds);
            }
        }
        fn scrollable(
            &mut self,
            id: Option<&widget::Id>,
            _: Rectangle,
            content: Rectangle,
            _: Vector,
            _: &mut dyn widget::operation::Scrollable,
        ) {
            if id == Some(&self.target) {
                self.content = content.y;
            }
        }
        fn finish(&self) -> widget::operation::Outcome<T> {
            self.found.map_or(widget::operation::Outcome::None, |row| {
                let top = row.y - self.content;
                let reveal = reveal_vertical(self.target.clone(), top, row.height);
                widget::operation::Outcome::Chain(Box::new(reveal))
            })
        }
    }
    Find {
        target,
        row,
        content: 0.0,
        found: None,
    }
}

#[cfg(test)]
mod align_tests {
    use super::{Unless, align};

    #[test]
    fn a_span_aligns_left_unless_it_shows_whole_or_at_all() {
        // A view 100 wide, scrolled to 50.
        let aligned = |left, width, unless| align(left, width, 50.0, 100.0, unless);
        assert_eq!(aligned(60.0, 90.0, Unless::Whole), None);
        assert_eq!(aligned(60.0, 91.0, Unless::Whole), Some(60.0));
        assert_eq!(aligned(40.0, 20.0, Unless::Whole), Some(40.0));
        assert_eq!(aligned(40.0, 20.0, Unless::Any), None);
        assert_eq!(aligned(30.0, 20.0, Unless::Any), Some(30.0));
        assert_eq!(aligned(150.0, 20.0, Unless::Any), Some(150.0));
    }
}
