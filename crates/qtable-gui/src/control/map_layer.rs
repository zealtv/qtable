//! Map Mode's layer over the window: it lays Live's blue over every control that declares what
//! it drives, keeps those controls from operating, and reports which one was clicked.
//!
//! The layer finds mappable controls the way every other client does, through the `Declared`
//! and `DeclaredRegions` markers that widget operations see (`control::help`); nothing is listed
//! by hand. While inactive it is a transparent pass-through, so turning Map Mode on or off
//! leaves the widget tree below it, with its scroll offsets and focus, untouched.
use super::Theme;
use super::help::{Declared, DeclaredRegions};
use super::viewport::Cut;
use iced::advanced::text::{self, Renderer as _};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, layout, overlay, renderer};
use iced::{
    Border, Color, Element, Event, Length, Pixels, Point, Rectangle, Renderer, Size, Vector, mouse,
};
use qtable_engine::model::ControlRef;
use std::collections::HashMap;

/// How the layer draws one control: the source it is mapped to, if any, and whether it is the
/// control waiting for a controller message.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Mark {
    /// Which part of a control this is, where one control takes a controller for each of several.
    pub name: &'static str,
    /// It lies over a colour a user picked, which would tint a lighter layer.
    pub over_colour: bool,
    pub label: Option<String>,
    pub selected: bool,
}

/// `content` under Map Mode's layer. Inactive, it only passes everything through.
pub(crate) fn map_layer<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    active: bool,
    theme: Theme,
    ink: Color,
    marks: HashMap<ControlRef, Mark>,
    on_pick: impl Fn(ControlRef) -> M + 'a,
) -> Element<'a, M> {
    Element::new(Layer {
        content: content.into(),
        active,
        theme,
        ink,
        marks,
        on_pick: Box::new(on_pick),
    })
}

/// Every mappable region of `operate`'s tree that shows on screen, in drawing order. A region
/// scrolled out of its scrollable's viewport is cut to what remains, or dropped, and so is one that
/// reaches past the canvas that declares it or under what is pinned over it: the blue ends where the
/// drawing does.
pub(crate) fn collect(operate: impl FnOnce(&mut dyn Operation)) -> Vec<(Rectangle, ControlRef)> {
    let mut found = Vec::new();
    let mut collector = Collector {
        out: &mut found,
        shown: Shown::default(),
    };
    operate(&mut collector);
    found
}

struct Frame {
    clip: Rectangle,
    shift: Vector,
}

/// Where an operation's bounds show in the window: each scrollable it is inside moves and cuts them, and
/// each `Cut` cuts them.
#[derive(Default)]
pub(super) struct Shown {
    frames: Vec<Frame>,
    pending: Option<Frame>,
}

impl Shown {
    fn shift(&self) -> Vector {
        self.frames.last().map_or(Vector::ZERO, |frame| frame.shift)
    }

    /// What shows of `rect`, None when it is scrolled out of view.
    pub(super) fn visible(&self, rect: Rectangle) -> Option<Rectangle> {
        self.frames
            .iter()
            .try_fold(rect + self.shift(), |visible, frame| {
                visible.intersection(&frame.clip)
            })
    }

    /// A scrollable, whose content the next `enter` goes into.
    pub(super) fn scrollable(&mut self, bounds: Rectangle, translation: Vector) {
        let shift = self.shift();
        self.pending = Some(Frame {
            clip: bounds + shift,
            shift: shift - translation,
        });
    }

    /// A `Cut`, for what the next `enter` goes into.
    fn cut(&mut self, bounds: Rectangle) {
        let shift = self.shift();
        self.pending = Some(Frame {
            clip: bounds + shift,
            shift,
        });
    }

    /// Goes into a widget's children; `leave` takes what this returns.
    pub(super) fn enter(&mut self) -> bool {
        let frame = self.pending.take();
        let scrolled = frame.is_some();
        self.frames.extend(frame);
        scrolled
    }

    pub(super) fn leave(&mut self, scrolled: bool) {
        if scrolled {
            self.frames.pop();
        }
    }
}

struct Collector<'r> {
    out: &'r mut Vec<(Rectangle, ControlRef)>,
    shown: Shown,
}

impl Collector<'_> {
    fn add(&mut self, rect: Rectangle, control: ControlRef) {
        if let Some(visible) = self.shown.visible(rect)
            && visible.width > 0.0
            && visible.height > 0.0
        {
            self.out.push((visible, control));
        }
    }
}

impl Operation for Collector<'_> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let scrolled = self.shown.enter();
        operate(self);
        self.shown.leave(scrolled);
    }

    fn scrollable(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        self.shown.scrollable(bounds, translation);
    }

    fn custom(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        if let Some(declared) = state.downcast_ref::<Declared>() {
            self.add(bounds, declared.0.clone());
        } else if let Some(regions) = state.downcast_ref::<DeclaredRegions>() {
            for (rect, control) in &regions.0 {
                if let Some(drawn) = rect.intersection(&bounds) {
                    self.add(drawn, control.clone());
                }
            }
        } else if state.is::<Cut>() {
            self.shown.cut(bounds);
        }
    }
}

struct Layer<'a, M> {
    content: Element<'a, M>,
    active: bool,
    theme: Theme,
    ink: Color,
    marks: HashMap<ControlRef, Mark>,
    on_pick: Box<dyn Fn(ControlRef) -> M + 'a>,
}

#[derive(Default)]
struct State {
    regions: Vec<(Rectangle, ControlRef)>,
}

impl<'a, M> Layer<'a, M> {
    fn refresh(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer) {
        let regions = collect(|operation| {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
        });
        tree.state.downcast_mut::<State>().regions = regions;
    }
}

impl<M> Widget<M, iced::Theme, Renderer> for Layer<'_, M> {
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
        if self.active {
            let redraw = matches!(
                event,
                Event::Window(iced::window::Event::RedrawRequested(_))
                    | Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            );
            if redraw {
                self.refresh(tree, layout, renderer);
            }
            if matches!(
                event,
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            ) && let Some(position) = cursor.position()
                && viewport.contains(position)
            {
                // The last region is the one drawn on top.
                let hit = tree
                    .state
                    .downcast_ref::<State>()
                    .regions
                    .iter()
                    .rev()
                    .find(|(rect, _)| rect.contains(position))
                    .map(|(_, control)| control.clone());
                if let Some(control) = hit {
                    shell.publish((self.on_pick)(control));
                    shell.capture_event();
                    return;
                }
            }
        }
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
        if self.active
            && let Some(position) = cursor.position()
            && tree
                .state
                .downcast_ref::<State>()
                .regions
                .iter()
                .any(|(rect, _)| rect.contains(position))
        {
            return mouse::Interaction::Pointer;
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
        if !self.active {
            return;
        }
        let regions = &tree.state.downcast_ref::<State>().regions;
        renderer.with_layer(*viewport, |renderer| {
            for (rect, control) in regions {
                let mark = self.marks.get(control);
                paint(renderer, &self.theme, self.ink, *rect, mark);
            }
        });
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, iced::Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

/// Alpha of the blue over a control nothing maps yet, and over one that is mapped or a picked colour.
const MAPPABLE_ALPHA: f32 = 0.45;
const MAPPED_ALPHA: f32 = 0.85;
const LABEL_SIZE: f32 = 9.0;
const SELECTED_FRAME: f32 = 2.0;

/// What a cell `height` high says: its name over its source, or both on one line where two don't fit.
fn written(name: &str, label: &str, height: f32) -> String {
    let between = match (name, label) {
        ("", _) | (_, "") => "",
        _ if height < LABEL_SIZE * 2.0 => "  ",
        _ => "\n",
    };
    format!("{name}{between}{label}")
}

fn paint(renderer: &mut Renderer, theme: &Theme, ink: Color, rect: Rectangle, mark: Option<&Mark>) {
    let mapped = mark.is_some_and(|mark| mark.label.is_some());
    let selected = mark.is_some_and(|mark| mark.selected);
    let over_colour = mark.is_some_and(|mark| mark.over_colour);
    let strength = if mapped || over_colour {
        MAPPED_ALPHA
    } else {
        MAPPABLE_ALPHA
    };
    let blue = super::theme::faded(ink, strength);
    renderer.fill_quad(
        renderer::Quad {
            bounds: rect,
            border: Border {
                color: theme.control_selection_frame,
                width: if selected {
                    theme.pixels.line(SELECTED_FRAME)
                } else {
                    0.0
                },
                radius: crate::style::detail::CORNER_CONTROL.into(),
            },
            ..Default::default()
        },
        blue,
    );
    let lines = mark.map(|mark| (mark.name, mark.label.as_deref().unwrap_or_default()));
    if let Some((name, label)) =
        lines.filter(|(name, label)| !(name.is_empty() && label.is_empty()))
    {
        let label_ink = if ink == theme.learn_key {
            theme.key_label
        } else {
            theme.map_label
        };
        renderer.fill_text(
            text::Text {
                content: written(name, label, rect.height),
                bounds: rect.size(),
                size: Pixels(LABEL_SIZE),
                line_height: text::LineHeight::default(),
                font: iced::Font::default(),
                align_x: text::Alignment::Center,
                align_y: iced::alignment::Vertical::Center,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
            },
            Point::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0),
            label_ink,
            rect,
        );
    }
}

#[cfg(test)]
mod tests;
