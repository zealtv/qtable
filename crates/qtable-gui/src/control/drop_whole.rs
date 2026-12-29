//! Hide what does not fit. When space runs short, whole lower-priority elements leave in a set
//! order rather than clip, overlap or scroll, and come back in reverse as room returns: Live's
//! general behaviour (a narrow window drops the envelope bar's Position and Length whole and the
//! Control Bar's right-hand items; a short window hides I/O, then Sends; a narrow track loses its
//! routing whole). Decided 2026-11-02; built for track widths and the bars 2026-12-17.
//!
//! One rule serves every case: [`keep`] drops groups in their order until what is left fits. A
//! short window's strip rows (`grid::band::fitting`), a narrow track's ladder (`grid::narrow`) and
//! each bar ([`Bar`]: the Control Bar, the Envelopes bar, the status bar) call it with their own
//! idea of "fits".
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};

/// `wanted`, less the groups of `order` (first to leave first) that must go before `fits` holds
/// for what is left. A group not in `order` never leaves. A pure function of what `fits` reads,
/// so more room brings groups back in the reverse order.
pub(crate) fn keep<K: Copy + PartialEq>(
    wanted: &[K],
    order: &[K],
    fits: impl Fn(&[K]) -> bool,
) -> Vec<K> {
    let mut shown = wanted.to_vec();
    for leaving in order {
        if fits(&shown) {
            break;
        }
        shown.retain(|group| group != leaving);
    }
    shown
}

/// One element of a [`Bar`].
struct Item<'a, M> {
    element: Element<'a, M, Theme, Renderer>,
    /// Its place in the order of leaving: lower leaves first, items of one rank leave together,
    /// and `None` never leaves.
    leaves: Option<u8>,
    /// A filling item takes the room the others leave, and counts this much while they fit.
    fill: Option<f32>,
    /// It gives up width once every group that can leave has left.
    yields: bool,
    /// The space before it, when not the bar's spacing.
    gap: Option<f32>,
}

/// A row of controls, laid out at their natural widths, that hides its lowest-ranked groups whole
/// when the room it is given can't hold them all. Filling items share what is left over.
/// A hidden item keeps its state, but draws nothing and takes no events, focus or overlay.
pub(crate) struct Bar<'a, M> {
    items: Vec<Item<'a, M>>,
    spacing: f32,
}

/// An empty bar whose items stand `spacing` apart.
pub(crate) fn bar<'a, M>(spacing: f32) -> Bar<'a, M> {
    Bar {
        items: Vec::new(),
        spacing,
    }
}

impl<'a, M: 'a> Bar<'a, M> {
    /// An item that never leaves.
    pub(crate) fn push(self, element: impl Into<Element<'a, M, Theme, Renderer>>) -> Self {
        self.item(element.into(), None, None)
    }

    /// An item that never leaves, and gives up width where even those that never leave don't fit:
    /// the last resort, for a chooser whose name can end in `…`. Several share what is missing.
    pub(crate) fn yielding(self, element: impl Into<Element<'a, M, Theme, Renderer>>) -> Self {
        let mut bar = self.push(element);
        if let Some(item) = bar.items.last_mut() {
            item.yields = true;
        }
        bar
    }

    /// An item that leaves with the others of its `rank`, after every lower rank.
    pub(crate) fn leaving(
        self,
        rank: u8,
        element: impl Into<Element<'a, M, Theme, Renderer>>,
    ) -> Self {
        self.item(element.into(), Some(rank), None)
    }

    /// An item that takes the room left over, counting `least` while the others are placed.
    pub(crate) fn fill(
        self,
        least: f32,
        element: impl Into<Element<'a, M, Theme, Renderer>>,
    ) -> Self {
        self.item(element.into(), None, Some(least))
    }

    /// The space before the last item pushed, in place of the bar's spacing.
    pub(crate) fn gap(mut self, gap: f32) -> Self {
        if let Some(item) = self.items.last_mut() {
            item.gap = Some(gap);
        }
        self
    }

    fn item(
        mut self,
        element: Element<'a, M, Theme, Renderer>,
        leaves: Option<u8>,
        fill: Option<f32>,
    ) -> Self {
        self.items.push(Item {
            element,
            leaves,
            fill,
            yields: false,
            gap: None,
        });
        self
    }

    fn gap_before(&self, index: usize) -> f32 {
        self.items[index].gap.unwrap_or(self.spacing)
    }
}

/// Which items the last layout showed.
#[derive(Default)]
struct Shown(Vec<bool>);

fn shown(tree: &Tree) -> &[bool] {
    &tree.state.downcast_ref::<Shown>().0
}

impl<M> Widget<M, Theme, Renderer> for Bar<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Shown>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Shown::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.items
            .iter()
            .map(|item| Tree::new(&item.element))
            .collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(
            &self
                .items
                .iter()
                .map(|item| &item.element)
                .collect::<Vec<_>>(),
        );
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let room = limits.max().width;
        let height = limits.max().height;
        // Each item at its own width, whatever the room: the order decides what leaves, not a
        // squeeze. An item that would fill unbounded room is held to the bar's.
        let natural = layout::Limits::new(Size::ZERO, Size::new(f32::INFINITY, height));
        let bounded = layout::Limits::new(Size::ZERO, Size::new(room, height));
        let mut nodes: Vec<Option<layout::Node>> = Vec::with_capacity(self.items.len());
        for (item, state) in self.items.iter_mut().zip(&mut tree.children) {
            nodes.push(item.fill.is_none().then(|| {
                let node = item
                    .element
                    .as_widget_mut()
                    .layout(state, renderer, &natural);
                if node.size().width.is_finite() {
                    node
                } else {
                    item.element
                        .as_widget_mut()
                        .layout(state, renderer, &bounded)
                }
            }));
        }
        let width = |index: usize| {
            self.items[index]
                .fill
                .or_else(|| nodes[index].as_ref().map(|node| node.size().width))
                .unwrap_or_default()
        };
        let total = |show: &dyn Fn(usize) -> bool| {
            let mut sum = 0.0;
            let mut first = true;
            for index in (0..self.items.len()).filter(|&i| show(i)) {
                if !first {
                    sum += self.gap_before(index);
                }
                first = false;
                sum += width(index);
            }
            sum
        };
        let mut ranks: Vec<u8> = self.items.iter().filter_map(|item| item.leaves).collect();
        ranks.sort_unstable();
        ranks.dedup();
        let leaves = |index: usize| self.items[index].leaves;
        let kept = keep(&ranks, &ranks, |kept| {
            total(&|i| leaves(i).is_none_or(|rank| kept.contains(&rank))) <= room
        });
        let show: Vec<bool> = (0..self.items.len())
            .map(|i| leaves(i).is_none_or(|rank| kept.contains(&rank)))
            .collect();
        // Fillers share what the fixed items leave; their own least counted only while placing.
        let fillers = (0..self.items.len())
            .filter(|&i| show[i] && self.items[i].fill.is_some())
            .count();
        let fixed = total(&|i| show[i] && self.items[i].fill.is_none())
            + (0..self.items.len())
                .filter(|&i| show[i] && self.items[i].fill.is_some())
                .map(|i| self.gap_before(i))
                .sum::<f32>();
        let share = if fillers == 0 {
            0.0
        } else {
            ((room - fixed) / fillers as f32).max(0.0)
        };
        let missing = total(&|i| show[i] && self.items[i].fill.is_none()) - room;
        let give: f32 = (0..self.items.len())
            .filter(|&i| self.items[i].yields)
            .map(&width)
            .sum();
        if missing > 0.0 && give > 0.0 {
            let kept = (1.0 - missing / give).max(0.0);
            let items = self.items.iter_mut().zip(&mut tree.children);
            for ((item, state), node) in items.zip(&mut nodes) {
                if let Some(node) = node.as_mut().filter(|_| item.yields) {
                    let less = Size::new((node.size().width * kept).floor(), height);
                    let limits = layout::Limits::new(Size::ZERO, less);
                    *node = item
                        .element
                        .as_widget_mut()
                        .layout(state, renderer, &limits);
                }
            }
        }
        for (index, (item, state)) in self.items.iter_mut().zip(&mut tree.children).enumerate() {
            if show[index] && item.fill.is_some() {
                nodes[index] = Some(item.element.as_widget_mut().layout(
                    state,
                    renderer,
                    &layout::Limits::new(Size::ZERO, Size::new(share, height)),
                ));
            }
        }
        let row_height = (0..self.items.len())
            .filter(|&i| show[i])
            .filter_map(|i| nodes[i].as_ref().map(|node| node.size().height))
            .fold(0.0_f32, f32::max);
        let mut x = 0.0;
        let mut first = true;
        let mut children = Vec::with_capacity(self.items.len());
        for (index, node) in nodes.into_iter().enumerate() {
            let node = node.unwrap_or_else(|| layout::Node::new(Size::ZERO));
            if !show[index] {
                children.push(layout::Node::new(Size::ZERO));
                continue;
            }
            if !first {
                x += self.gap_before(index);
            }
            first = false;
            let size = node.size();
            let advance = if self.items[index].fill.is_some() {
                share
            } else {
                size.width
            };
            children.push(node.move_to(Point::new(x, (row_height - size.height) / 2.0)));
            x += advance;
        }
        tree.state = tree::State::new(Shown(show));
        layout::Node::with_children(
            limits.resolve(Length::Fill, Length::Shrink, Size::new(x, row_height)),
            children,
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
        let shown = shown(tree);
        for (index, ((item, state), layout)) in self
            .items
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .enumerate()
        {
            if shown.get(index).copied().unwrap_or(true) {
                item.element
                    .as_widget()
                    .draw(state, renderer, theme, style, layout, cursor, viewport);
            }
        }
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let shown = shown(tree).to_vec();
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for (index, ((item, state), layout)) in self
                .items
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
                .enumerate()
            {
                if shown.get(index).copied().unwrap_or(true) {
                    item.element
                        .as_widget_mut()
                        .operate(state, layout, renderer, operation);
                }
            }
        });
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
        let shown = shown(tree).to_vec();
        for (index, ((item, state), layout)) in self
            .items
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .enumerate()
        {
            if shown.get(index).copied().unwrap_or(true) {
                item.element.as_widget_mut().update(
                    state, event, layout, cursor, renderer, clipboard, shell, viewport,
                );
            }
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
        let shown = shown(tree);
        self.items
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .enumerate()
            .filter(|(index, _)| shown.get(*index).copied().unwrap_or(true))
            .map(|(_, ((item, state), layout))| {
                item.element
                    .as_widget()
                    .mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        let shown = shown(tree).to_vec();
        let overlays: Vec<_> = self
            .items
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .enumerate()
            .filter(|(index, _)| shown.get(*index).copied().unwrap_or(true))
            .filter_map(|(_, ((item, state), layout))| {
                item.element
                    .as_widget_mut()
                    .overlay(state, layout, renderer, viewport, translation)
            })
            .collect();
        (!overlays.is_empty()).then(|| overlay::Group::with_children(overlays).overlay())
    }
}

impl<'a, M: 'a> From<Bar<'a, M>> for Element<'a, M, Theme, Renderer> {
    fn from(bar: Bar<'a, M>) -> Self {
        Element::new(bar)
    }
}

#[cfg(test)]
mod tests;
