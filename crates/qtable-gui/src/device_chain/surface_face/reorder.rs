//! Reordering on the expanded Surface's face (decided 2026-12-09): dragging an entry by its name
//! moves it among the entries of its kind (events among events, parameters among
//! parameters) under its heading, as one `DefinitionEdit::MoveEntry`. Every Surface sharing the
//! definition shows the new order, in one undo step. Collapsed, nothing drags.
//!
//! The gesture keeps the face's widget tree as it is. While the Surface is expanded each cell sits
//! in a `Slot` and the face in a `Region`, drag or no drag, and both only draw the drag over their
//! content: the landing line, the dragged cell dimmed, its name at the cursor. Rebuilding a
//! cell's subtree mid-gesture loses the gesture, as the face's controls showed on 2026-10-16.
//!
//! `Slot` and `Region` publish the messages they are given, so the Triggers face's rows reorder
//! with the same widgets and the same drag state.
use super::{Action, groups, surface};
use crate::app::App;
use crate::control::Theme;
use crate::messages::Message;
use crate::style::detail;
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer, widget};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Vector};
use qtable_engine::edit::DefinitionEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{DeviceId, EntryKey, SurfaceView};
use widget::Tree;

/// How far the pointer travels from the press before a press on a name becomes a drag,
/// as the chain's device drag does.
const THRESHOLD: f32 = 4.0;

/// An entry being dragged by its name.
#[derive(Debug, Clone)]
pub(crate) struct Drag {
    pub device: DeviceId,
    pub key: EntryKey,
    origin: Point,
    /// Past the threshold: until then a release is a click, which has already selected.
    pub moved: bool,
    /// Armed by a double click's second press: released without moving, it renames.
    rename: bool,
    /// Where it lands if released now.
    pub over: Option<Landing>,
}

impl Drag {
    /// A drag armed by a press at `origin`, not yet past the threshold.
    pub(in crate::device_chain) fn armed(device: DeviceId, key: EntryKey, origin: Point) -> Self {
        Self {
            device,
            key,
            origin,
            moved: false,
            rename: false,
            over: None,
        }
    }

    /// A drag already past the threshold, for a capture to hold.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) fn held(device: DeviceId, key: EntryKey) -> Self {
        Self {
            device,
            key,
            origin: Point::ORIGIN,
            moved: true,
            rename: false,
            over: None,
        }
    }
}

/// A landing place: beside another cell of the same kind and heading, before or after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Landing {
    pub beside: EntryKey,
    pub after: bool,
}

/// A press on a name: selects the entry, as a click always has, and arms a drag.
pub(super) fn grab(app: &mut App, id: DeviceId, key: EntryKey) {
    super::select_entry(app, id, key.clone());
    app.device_chain.entry_drag = Some(Drag::armed(id, key, app.cursor));
}

/// The pointer moved, anywhere in the window.
pub(crate) fn cursor(app: &mut App, cursor: Point) {
    if let Some(drag) = &mut app.device_chain.entry_drag {
        drag.moved |= cursor.distance(drag.origin) >= THRESHOLD;
    }
}

pub(in crate::device_chain) fn over(app: &mut App, landing: Option<Landing>) {
    if let Some(drag) = &mut app.device_chain.entry_drag {
        drag.over = landing;
    }
}

/// The release: one `MoveEntry`, when the drag has moved and its landing moves the entry.
pub(super) fn drop(app: &mut App) {
    if (app.device_chain.entry_drag.as_ref()).is_some_and(|drag| drag.rename && !drag.moved) {
        // A double click, for `released`.
        return;
    }
    let Some(drag) = app.device_chain.entry_drag.take() else {
        return;
    };
    let Some(landing) = drag.over.filter(|_| drag.moved) else {
        return;
    };
    let landings = surface(app, drag.device).and_then(|(_, t)| Landings::of(t, &drag.key));
    let Some(to) = landings.and_then(|landings| landings.destination(&landing)) else {
        return;
    };
    let edit = DefinitionEdit::MoveEntry {
        key: drag.key.clone(),
        to,
    };
    let Some(edit) = super::define(app, drag.device, edit) else {
        return;
    };
    // Made beside the Definition row, which already says "used by N Surfaces": quiet, like the
    // other edits there (decided 2026-12-09).
    if crate::edit_actions::run_edit_beside_definition(app, Command::Edit(edit), None).is_some() {
        super::collapsed::reset_face(app);
        app.control_focus.clear();
        // Face drafts are keyed by an entry's place in its list, which just changed.
        super::forget_fields(app, drag.device);
    }
}

/// The press just armed was a double click's second.
pub(super) fn rename_on_release(app: &mut App) {
    if let Some(drag) = &mut app.device_chain.entry_drag {
        drag.rename = true;
    }
}

/// The window's release, which ends every drag: the entry to rename, if a double click ends here.
pub(in crate::device_chain) fn released(app: &mut App) -> Option<(DeviceId, EntryKey)> {
    let drag = app.device_chain.entry_drag.take()?;
    (drag.rename && !drag.moved).then_some((drag.device, drag.key))
}

pub(crate) fn cancel(app: &mut App) {
    app.device_chain.entry_drag = None;
}

/// Drops a drag whose Surface folded or whose entry went (an undo mid-gesture, say). A Triggers
/// device's drag is its face's to keep or drop.
pub(super) fn reconcile(app: &mut App) {
    let Some(drag) = &app.device_chain.entry_drag else {
        return;
    };
    if app
        .project()
        .device(drag.device)
        .is_some_and(|(_, d)| d.triggers().is_some())
    {
        return;
    }
    let live = app
        .project()
        .device(drag.device)
        .is_some_and(|(_, d)| d.expanded)
        && surface(app, drag.device).is_some_and(|(_, t)| kind_keys(t, &drag.key).is_some());
    if !live {
        app.device_chain.entry_drag = None;
    }
}

/// The keys of the list `key` sits in (events or parameters), and whether that is parameters.
fn kind_keys<'a>(surface: SurfaceView<'a>, key: &EntryKey) -> Option<(Vec<&'a EntryKey>, bool)> {
    let events: Vec<_> = surface.events().iter().map(|e| &e.key).collect();
    if events.contains(&key) {
        return Some((events, false));
    }
    let parameters: Vec<_> = surface.parameters().iter().map(|p| &p.key).collect();
    parameters.contains(&key).then_some((parameters, true))
}

/// Where one entry may land: beside another of its kind under its heading. The groups are derived once,
/// for a view that asks about every cell.
pub(super) struct Landings<'a> {
    /// The entries of its kind, in the definition's order.
    keys: Vec<&'a EntryKey>,
    /// Its own place among them.
    from: usize,
    /// The places of those under its heading, its own among them.
    under: Vec<usize>,
}

impl<'a> Landings<'a> {
    /// None for an entry the Surface doesn't have.
    pub(super) fn of(surface: SurfaceView<'a>, dragged: &EntryKey) -> Option<Self> {
        let (keys, parameter) = kind_keys(surface, dragged)?;
        let from = keys.iter().position(|key| *key == dragged)?;
        let places = |heading: Vec<groups::Group>| -> Vec<usize> {
            let list = |group: groups::Group| {
                if parameter {
                    group.parameters
                } else {
                    group.events
                }
            };
            heading.into_iter().flat_map(list).collect()
        };
        let under = match groups::derive(surface).map(groups::joined) {
            Some(headings) => (headings.into_iter().map(places)).find(|at| at.contains(&from))?,
            None => (0..keys.len()).collect(),
        };
        Some(Self { keys, from, under })
    }

    /// The place of `beside`, where the entry may land beside it.
    fn place(&self, beside: &EntryKey) -> Option<usize> {
        let at = self.keys.iter().position(|key| *key == beside)?;
        (at != self.from && self.under.contains(&at)).then_some(at)
    }

    pub(super) fn accepts(&self, beside: &EntryKey) -> bool {
        self.place(beside).is_some()
    }

    /// The index in its kind's list that the entry moves to when it lands at `landing`, or None when
    /// the landing isn't allowed or leaves it where it is.
    pub(super) fn destination(&self, landing: &Landing) -> Option<usize> {
        let beside = self.place(&landing.beside)?;
        let before = if beside > self.from {
            beside - 1
        } else {
            beside
        };
        let to = before + usize::from(landing.after);
        (to != self.from).then_some(to)
    }
}

/// What a cell's `Slot` knows of a drag on its face.
#[derive(Clone, Debug, Default)]
pub(in crate::device_chain) struct SlotDrag {
    /// The drag may land beside this cell.
    pub accepts: bool,
    /// This is the dragged cell.
    pub dragged: bool,
    /// The drag lands beside this cell now, before (false) or after (true) it.
    pub line: Option<bool>,
    /// That landing moves the entry, so the line shows.
    pub moves: bool,
    /// The drag lands anywhere now.
    pub landing: bool,
}

/// What a face's `Slot`s and `Region` publish as a drag goes, and how far apart its items sit.
#[derive(Clone)]
pub(in crate::device_chain) struct Messages {
    /// Where the drag would land now.
    pub over: fn(Option<Landing>) -> Message,
    /// The release.
    pub drop: Message,
    pub cancel: Message,
    /// The gap between neighbouring items: the landing line sits in its middle.
    pub gap: f32,
}

impl Messages {
    /// The Surface face's: its cells sit a control gap apart.
    pub(super) fn surface() -> Self {
        Self {
            over: |landing| super::view::msg(Action::ReorderOver(landing)),
            drop: super::view::msg(Action::ReorderDrop),
            cancel: super::view::msg(Action::ReorderCancel),
            gap: detail::CONTROL_GAP,
        }
    }
}

/// Where a cell's neighbours in the order stand: over and under it, or else in the columns at its left
/// and right. The landing line shows on that side of the cell, and the pointer lands on the side it is
/// nearer to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::device_chain) struct Edges {
    /// The one before it stands over it.
    pub above: bool,
    /// The one after it stands under it.
    pub below: bool,
}

impl Edges {
    /// Rows in one column.
    pub(in crate::device_chain) const ROWS: Self = Self {
        above: true,
        below: true,
    };

    /// Whether a drop at `at` lands after the cell with these `bounds`.
    fn after(self, at: Point, bounds: Rectangle) -> bool {
        let across = (at.x - bounds.x) / bounds.width;
        let down = (at.y - bounds.y) / bounds.height;
        let before = if self.above { down } else { across };
        let after = if self.below { 1.0 - down } else { 1.0 - across };
        after <= before
    }

    /// The line `width` wide in the middle of the `gap` on the side a drop lands on.
    fn line(self, after: bool, bounds: Rectangle, gap: f32, width: f32) -> Rectangle {
        let far = if after { 1.0 } else { 0.0 };
        let out = (far * 2.0 - 1.0) * gap / 2.0 - width / 2.0;
        if (after && self.below) || (!after && self.above) {
            Rectangle {
                y: bounds.y + far * bounds.height + out,
                height: width,
                ..bounds
            }
        } else {
            Rectangle {
                x: bounds.x + far * bounds.width + out,
                width,
                ..bounds
            }
        }
    }
}

/// Each cell of an expanded face. Pass-through: it adds no widget of its own.
pub(in crate::device_chain) struct Slot<'a> {
    content: Element<'a, Message>,
    key: EntryKey,
    /// Present while an entry of this face is dragged past the threshold.
    drag: Option<SlotDrag>,
    edges: Edges,
    theme: Theme,
    messages: Messages,
}

pub(in crate::device_chain) fn slot<'a>(
    content: impl Into<Element<'a, Message>>,
    key: EntryKey,
    drag: Option<SlotDrag>,
    edges: Edges,
    theme: Theme,
    messages: Messages,
) -> Element<'a, Message> {
    Element::new(Slot {
        content: content.into(),
        key,
        drag,
        edges,
        theme,
        messages,
    })
}

/// The face of an expanded Surface. Pass-through: it ends the drag wherever the release is.
pub(in crate::device_chain) struct Region<'a> {
    content: Element<'a, Message>,
    /// While an entry of this face is dragged: its title, once past the threshold, and whether
    /// it lands anywhere now.
    drag: Option<(Option<String>, bool)>,
    theme: Theme,
    messages: Messages,
}

pub(in crate::device_chain) fn region<'a>(
    content: impl Into<Element<'a, Message>>,
    drag: Option<(Option<String>, bool)>,
    theme: Theme,
    messages: Messages,
) -> Element<'a, Message> {
    Element::new(Region {
        content: content.into(),
        drag,
        theme,
        messages,
    })
}

/// The pointer, when it is over `bounds` and inside the visible `viewport`.
pub(super) fn inside(
    cursor: mouse::Cursor,
    bounds: Rectangle,
    viewport: &Rectangle,
) -> Option<Point> {
    cursor
        .position()
        .filter(|p| bounds.contains(*p) && viewport.contains(*p))
}

/// A widget that is its `content` in every way but those it defines itself.
macro_rules! pass_through {
    () => {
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
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
        }
        fn overlay<'b>(
            &'b mut self,
            tree: &'b mut Tree,
            layout: Layout<'b>,
            renderer: &Renderer,
            viewport: &Rectangle,
            translation: Vector,
        ) -> Option<overlay::Element<'b, Message, iced::Theme, Renderer>> {
            self.content.as_widget_mut().overlay(
                &mut tree.children[0],
                layout,
                renderer,
                viewport,
                translation,
            )
        }
    };
}

pub(super) use pass_through;

impl Widget<Message, iced::Theme, Renderer> for Slot<'_> {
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
        let Some(drag) = &self.drag else {
            return;
        };
        if !matches!(
            event,
            Event::Mouse(mouse::Event::CursorMoved { .. })
                | Event::Window(iced::window::Event::RedrawRequested(_))
        ) {
            return;
        }
        let bounds = layout.bounds();
        let Some(point) = inside(cursor, bounds, viewport) else {
            return;
        };
        let after = self.edges.after(point, bounds);
        if drag.accepts {
            if drag.line != Some(after) {
                shell.publish((self.messages.over)(Some(Landing {
                    beside: self.key.clone(),
                    after,
                })));
            }
        } else if drag.landing {
            shell.publish((self.messages.over)(None));
        }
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
        let Some(drag) = &self.drag else {
            return;
        };
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        // A layer of its own, so the veil covers the cell's text and canvas controls too: within
        // one layer iced draws quads beneath them.
        renderer.with_layer(*viewport, |renderer| {
            self.draw_drag(renderer, drag, bounds, viewport)
        });
    }
}

/// How much of the body lies over a cell while it is dragged.
const VEIL_ALPHA: f32 = 0.55;

impl Slot<'_> {
    fn draw_drag(
        &self,
        renderer: &mut Renderer,
        drag: &SlotDrag,
        bounds: Rectangle,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        if drag.dragged {
            // The cell stays where it is, dimmed, until the drop moves it.
            let ground = self.theme.detail_view_background;
            let veil = crate::control::theme::faded(ground, VEIL_ALPHA);
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    ..Default::default()
                },
                veil,
            );
        }
        if let Some(after) = drag.line.filter(|_| drag.moves) {
            // As wide as the track drop line.
            let width = self.theme.pixels.line(detail::TRACK_DROP_LINE);
            let line = (self.edges).line(after, bounds, self.messages.gap, width);
            if let Some(line) = line.intersection(viewport) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: line,
                        ..Default::default()
                    },
                    // Orange, decided 2026-12-09 in the reorder mockup (Live's chosen-default ink).
                    self.theme.chosen_default,
                );
            }
        }
    }
}

impl Widget<Message, iced::Theme, Renderer> for Region<'_> {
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
        let Some((_, landing)) = self.drag else {
            return;
        };
        match event {
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                shell.publish(self.messages.drop.clone());
            }
            Event::Window(iced::window::Event::Unfocused) => {
                shell.publish(self.messages.cancel.clone());
            }
            // Off the face, a release lands nowhere. Only the pointer's own moves count: a redraw
            // while the chain edge-scrolls leaves the pointer where it was.
            Event::Mouse(mouse::Event::CursorMoved { .. })
                if landing && inside(cursor, layout.bounds(), viewport).is_none() =>
            {
                shell.publish((self.messages.over)(None));
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if matches!(self.drag, Some((Some(_), _))) {
            return mouse::Interaction::Grabbing;
        }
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
        let (Some((Some(title), _)), Some(at)) = (&self.drag, cursor.position()) else {
            return;
        };
        draw_tag(renderer, &self.theme, title, at);
    }
}

/// The dragged entry's title in a small box beside the pointer (the reorder mockup, accepted 2026-12-09).
fn draw_tag(renderer: &mut Renderer, theme: &Theme, title: &str, at: Point) {
    use iced::advanced::Renderer as _;
    use iced::advanced::text::{self, Renderer as _};
    let padding = detail::DEVICE_CELL_PADDING;
    // An estimate of the title's width: the box only frames it, and the text is clipped to it.
    let width = (title.chars().count() as f32 * detail::TEXT_SIZE as f32 * 0.6 + 2.0 * padding)
        .clamp(detail::DEVICE_CELL_STRIP * 2.0, detail::DEVICE_CELL_WIDTH);
    let tag = Rectangle {
        x: at.x + padding,
        y: at.y + padding,
        width,
        height: detail::DEVICE_CELL_STRIP,
    };
    renderer.with_layer(tag.expand(1.0), |renderer| {
        renderer.fill_quad(
            renderer::Quad {
                bounds: tag,
                border: iced::Border {
                    color: theme.control_contrast_frame,
                    width: theme.pixels.line(1.0),
                    radius: crate::style::detail::CORNER_CELL.into(),
                },
                ..Default::default()
            },
            theme.device_title_background,
        );
        renderer.fill_text(
            text::Text {
                content: title.to_owned(),
                bounds: Size::new(tag.width - 2.0 * padding, tag.height),
                size: iced::Pixels(detail::TEXT_SIZE as f32),
                line_height: text::LineHeight::default(),
                font: iced::Font::default(),
                align_x: text::Alignment::Left,
                align_y: iced::alignment::Vertical::Center,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
            },
            Point::new(tag.x + padding, tag.center_y()),
            theme.control_foreground,
            tag,
        );
    });
}
