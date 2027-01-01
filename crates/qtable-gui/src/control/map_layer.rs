//! Map Mode's layer over the window: it lays Live's blue over every control that declares what
//! it drives, keeps those controls from operating, and reports which one was clicked.
//!
//! The layer finds mappable controls the way every other client does, through the `Declared`
//! and `DeclaredRegions` markers that widget operations see (`control::help`); nothing is listed
//! by hand. While inactive it is a transparent pass-through, so turning Map Mode on or off
//! leaves the widget tree below it, with its scroll offsets and focus, untouched.
use super::Theme;
use super::help::{Declared, DeclaredNumbers, DeclaredOther, DeclaredRegions};
use super::viewport::Cut;
use iced::advanced::text::{self, Renderer as _};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, layout, overlay, renderer};
use iced::keyboard::{self, Modifiers};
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

/// What a press lands on. In Map Mode it is always a control, by the regions the layer draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Hit<'a> {
    Control(&'a ControlRef),
    /// A control that plays two numbers, off the number boxes of both: what those are called.
    Between([&'static str; 2]),
    /// A control that holds no number: what it is.
    Other(&'static str),
}

impl<'a> Hit<'a> {
    pub(crate) fn control(self) -> Option<&'a ControlRef> {
        match self {
            Self::Control(control) => Some(control),
            Self::Between(_) | Self::Other(_) => None,
        }
    }
}

/// `content` under Map Mode's layer. A press on a control for which `on_pick`, given what it hit and the modifier keys
/// held, has a message says that and does not reach it. Any other does what it does, and after that `on_press` says
/// what there is to say of the control.
///
/// Inactive, the layer draws nothing but a frame round each control of `framed` that shows and, with Command held (Ctrl
/// off the Mac), one round the control under the pointer where `adds` has an answer: whether a click there would add it.
/// Without `adds` the key costs nothing.
#[allow(clippy::too_many_arguments)]
pub(crate) fn map_layer<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    active: bool,
    theme: Theme,
    ink: Color,
    marks: HashMap<ControlRef, Mark>,
    framed: Vec<ControlRef>,
    adds: Option<Adds<'a>>,
    on_pick: impl Fn(Hit<'_>, Modifiers) -> Option<M> + 'a,
    on_press: impl Fn(ControlRef) -> Option<M> + 'a,
) -> Element<'a, M> {
    Element::new(Layer {
        content: content.into(),
        active,
        theme,
        ink,
        marks,
        framed,
        adds,
        on_pick: Box::new(on_pick),
        on_press: Box::new(on_press),
    })
}

/// Every mappable region of `operate`'s tree that shows on screen, as `look_for` has it.
#[cfg(test)]
pub(crate) fn collect(operate: impl FnOnce(&mut dyn Operation)) -> Vec<(Rectangle, ControlRef)> {
    look_for(None, operate).regions
}

/// The number boxes of the controls that play two numbers, in drawing order.
#[cfg(test)]
pub(crate) fn numbers(operate: impl FnOnce(&mut dyn Operation)) -> Vec<(Rectangle, ControlRef)> {
    let bodies = look_for(None, operate).bodies.into_iter();
    bodies.flat_map(|body| body.numbers.boxes).collect()
}

/// The controls that hold no number, and what each is.
#[cfg(test)]
pub(crate) fn others(operate: impl FnOnce(&mut dyn Operation)) -> Vec<(Rectangle, &'static str)> {
    look_for(None, operate).others
}

/// The frames the layer in `tree` has for the control under the pointer, and whether a click in each adds it.
#[cfg(test)]
pub(crate) fn pointed(tree: &Tree) -> Vec<(Rectangle, bool)> {
    if tree.tag == tree::Tag::of::<State>() {
        return tree.state.downcast_ref::<State>().pointed.clone();
    }
    tree.children.iter().flat_map(pointed).collect()
}

/// What the controls of `operate`'s tree declare that shows on screen, in drawing order: every one's, or that of those
/// in `only` where nothing else is asked for, since a large set shows a thousand, and noting each down takes longer than
/// passing it by. A region scrolled out of its scrollable's viewport is cut to what remains, or dropped, and so is one
/// that reaches past the canvas that declares it or under what is pinned over it: the blue ends where the drawing does.
fn look_for(only: Option<&[ControlRef]>, operate: impl FnOnce(&mut dyn Operation)) -> Found {
    let mut collector = Collector {
        only,
        ..Collector::default()
    };
    operate(&mut collector);
    collector.out
}

/// What the controls in the window declare, where it shows.
#[derive(Default)]
struct Found {
    regions: Vec<(Rectangle, ControlRef)>,
    /// The controls that declare several regions: where each shows, and which are its.
    parted: Vec<(Rectangle, std::ops::Range<usize>)>,
    bodies: Vec<Body>,
    others: Vec<(Rectangle, &'static str)>,
}

/// A control with a number box for each of two numbers.
struct Body {
    area: Rectangle,
    /// How many regions there were with its own, which are drawn under any later one.
    drawn: usize,
    numbers: DeclaredNumbers,
}

impl Found {
    /// The region under `at`. The last is the one drawn on top.
    fn region(&self, at: Point) -> Option<usize> {
        self.regions.iter().rposition(|(rect, _)| rect.contains(at))
    }

    /// The region beside `at`, which is on the line of a point that parts two regions of one control.
    fn beside(&self, at: Point) -> Option<usize> {
        let mut parted = self.parted.iter().rev();
        let (_, mut own) = parted.find(|(area, _)| area.contains(at))?.clone();
        own.find(|region| self.regions[*region].0.expand(PARTED).contains(at))
    }

    /// What a press at `at` lands on when it isn't for a controller.
    fn hit(&self, at: Point) -> Option<Hit<'_>> {
        self.under(at).map(|under| match under {
            Under::One(_, hit) => hit,
            Under::Off(numbers) => Hit::Between(numbers.names),
        })
    }

    fn under(&self, at: Point) -> Option<Under<'_>> {
        let region = self.region(at).or_else(|| self.beside(at));
        let mut bodies = self.bodies.iter().rev();
        let body = bodies
            .find(|body| body.area.contains(at) && region.is_none_or(|region| region < body.drawn));
        let Some(body) = body else {
            if let Some(region) = region {
                let (rect, drives) = &self.regions[region];
                return Some(Under::One(*rect, Hit::Control(drives)));
            }
            let mut others = self.others.iter();
            let (rect, what) = others.find(|(rect, _)| rect.contains(at))?;
            return Some(Under::One(*rect, Hit::Other(what)));
        };
        let mut boxes = body.numbers.boxes.iter();
        let number = boxes.find(|(place, _)| place.contains(at));
        Some(number.map_or(Under::Off(&body.numbers), |(place, drives)| {
            Under::One(*place, Hit::Control(drives))
        }))
    }

    /// The frames for a pointer at `at`, and whether a click in each `adds`. Off the number boxes of a control that has
    /// two, they are round those: that is where a click would.
    fn pointed(&self, at: Point, adds: &dyn Fn(Hit<'_>) -> Option<bool>) -> Vec<(Rectangle, bool)> {
        match self.under(at) {
            None => Vec::new(),
            Some(Under::One(rect, hit)) => adds(hit).map(|adds| (rect, adds)).into_iter().collect(),
            Some(Under::Off(numbers)) => (numbers.boxes.iter())
                .filter(|(_, drives)| adds(Hit::Control(drives)) == Some(true))
                .map(|(place, _)| (*place, true))
                .collect(),
        }
    }
}

/// What is under the pointer.
enum Under<'a> {
    One(Rectangle, Hit<'a>),
    /// A control that plays two numbers, off the number boxes of both.
    Off(&'a DeclaredNumbers),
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

#[derive(Default)]
struct Collector<'a> {
    /// The controls that are looked for, None for every one.
    only: Option<&'a [ControlRef]>,
    /// What comes next is scrolled out of sight, and so is all it holds.
    hidden: bool,
    out: Found,
    shown: Shown,
}

impl Collector<'_> {
    fn add(&mut self, rect: Rectangle, control: &ControlRef) {
        if self.only.is_some_and(|only| !only.contains(control)) {
            return;
        }
        if let Some(visible) = self.shown.visible(rect)
            && visible.width > 0.0
            && visible.height > 0.0
        {
            self.out.regions.push((visible, control.clone()));
        }
    }
}

impl Operation for Collector<'_> {
    /// A long chain of devices is mostly out of sight, and this runs at every redraw while a modulation is selected.
    fn container(&mut self, _: Option<&iced::advanced::widget::Id>, bounds: Rectangle) {
        let has_size = bounds.width > 0.0 && bounds.height > 0.0;
        self.hidden = has_size && self.shown.visible(bounds).is_none();
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        if std::mem::take(&mut self.hidden) {
            return;
        }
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
        self.hidden = false;
        self.shown.scrollable(bounds, translation);
    }

    fn custom(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        self.hidden = false;
        if let Some(declared) = state.downcast_ref::<Declared>() {
            self.add(bounds, &declared.0);
        } else if let Some(regions) = state.downcast_ref::<DeclaredRegions>() {
            let first = self.out.regions.len();
            for (rect, control) in &regions.0 {
                if let Some(drawn) = rect.intersection(&bounds) {
                    self.add(drawn, control);
                }
            }
            if let Some(area) = self.shown.visible(bounds) {
                let own = first..self.out.regions.len();
                self.out.parted.push((area, own));
            }
        } else if let Some(numbers) = state.downcast_ref::<DeclaredNumbers>() {
            let mut numbers = numbers.clone();
            numbers.boxes.retain_mut(|(place, _)| {
                let shows = self.shown.visible(*place);
                *place = shows.unwrap_or_default();
                shows.is_some()
            });
            if let Some(area) = self.shown.visible(bounds) {
                let drawn = self.out.regions.len();
                self.out.bodies.push(Body {
                    area,
                    drawn,
                    numbers,
                });
            }
        } else if let Some(other) = state.downcast_ref::<DeclaredOther>() {
            self.out
                .others
                .extend(self.shown.visible(bounds).map(|area| (area, other.0)));
        } else if state.is::<Cut>() {
            self.shown.cut(bounds);
        }
    }
}

/// Whether a Command-click on what it is given would add it, None where the key is for something else.
pub(crate) type Adds<'a> = Box<dyn Fn(Hit<'_>) -> Option<bool> + 'a>;

/// What a press on a control says instead of reaching it, if anything.
type OnPick<'a, M> = Box<dyn Fn(Hit<'_>, Modifiers) -> Option<M> + 'a>;

struct Layer<'a, M> {
    content: Element<'a, M>,
    active: bool,
    theme: Theme,
    ink: Color,
    marks: HashMap<ControlRef, Mark>,
    framed: Vec<ControlRef>,
    adds: Option<Adds<'a>>,
    on_pick: OnPick<'a, M>,
    on_press: Box<dyn Fn(ControlRef) -> Option<M> + 'a>,
}

#[derive(Default)]
struct State {
    found: Found,
    /// Kept here, as the events come: a key and a press in one batch reach the layer before the app hears of
    /// either.
    modifiers: Modifiers,
    /// The frames for the control under the pointer while Command is held.
    pointed: Vec<(Rectangle, bool)>,
}

impl<'a, M> Layer<'a, M> {
    /// Looks at the window again: for every control, or for the framed ones alone.
    fn refresh(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, every: bool) {
        let Self {
            content, framed, ..
        } = self;
        let only = (!every).then_some(framed.as_slice());
        let found = look_for(only, |operation| {
            content
                .as_widget_mut()
                .operate(&mut tree.children[0], layout, renderer, operation);
        });
        tree.state.downcast_mut::<State>().found = found;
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
        let modifiers = match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => Some(*modifiers),
            // The key is let go in another window, which says nothing here.
            Event::Window(iced::window::Event::Unfocused) => Some(Modifiers::NONE),
            _ => None,
        };
        if let Some(modifiers) = modifiers {
            tree.state.downcast_mut::<State>().modifiers = modifiers;
        }
        let points = self.adds.is_some()
            && !self.active
            && tree.state.downcast_ref::<State>().modifiers.command();
        let press = matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        );
        let redraw = matches!(
            event,
            Event::Window(iced::window::Event::RedrawRequested(_))
        );
        let at = cursor.position().filter(|at| viewport.contains(*at));
        let draws = self.active || !self.framed.is_empty();
        let looks = points && (redraw || modifiers.is_some());
        if press && at.is_some() || draws && (redraw || press) || looks {
            let every = self.active || press || points;
            self.refresh(tree, layout, renderer, every);
        }
        let moved = matches!(event, Event::Mouse(_));
        // Any redraw, as what the key was for may have gone.
        if redraw || points && moved || modifiers.is_some() {
            let state = tree.state.downcast_mut::<State>();
            let under = at.filter(|_| points);
            let adds = self.adds.as_deref().zip(under);
            let now = adds.map(|(adds, at)| state.found.pointed(at, adds));
            let now = now.unwrap_or_default();
            if now != state.pointed {
                state.pointed = now;
                shell.request_redraw();
            }
        }
        let State {
            found, modifiers, ..
        } = tree.state.downcast_ref::<State>();
        let at = at.filter(|_| press);
        let hit = at.and_then(|at| Some(found.regions[found.region(at)?].1.clone()));
        let lands = if self.active {
            hit.as_ref().map(Hit::Control)
        } else {
            at.and_then(|at| found.hit(at))
        };
        let picked = lands.and_then(|hit| (self.on_pick)(hit, *modifiers));
        if let Some(message) = picked {
            shell.publish(message);
            shell.capture_event();
            return;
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
        if let Some(message) = hit.and_then(&self.on_press) {
            shell.publish(message);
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
        if self.active
            && let Some(position) = cursor.position()
            && tree
                .state
                .downcast_ref::<State>()
                .found
                .region(position)
                .is_some()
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
        let State { found, pointed, .. } = tree.state.downcast_ref::<State>();
        let regions = &found.regions;
        if !self.active {
            let frames = frames(regions, &self.framed);
            if !frames.is_empty() || !pointed.is_empty() {
                let theme = &self.theme;
                renderer.with_layer(*viewport, |renderer| {
                    for rect in frames {
                        frame(renderer, theme, rect, theme.control_selection_frame);
                    }
                    for (rect, adds) in pointed {
                        if *adds {
                            frame(renderer, theme, *rect, theme.modulation);
                        } else {
                            barred(renderer, theme, *rect);
                        }
                    }
                });
            }
            return;
        }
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

/// The parts of one control, such as a pad's halves, stand a point from each other: nearer than this they are one.
const PARTED: f32 = 1.5;

/// Where the controls of `framed` show. The parts of one get one frame, and a control that shows in two places two.
fn frames(regions: &[(Rectangle, ControlRef)], framed: &[ControlRef]) -> Vec<Rectangle> {
    let mut frames: Vec<Rectangle> = Vec::new();
    let of_it = |(_, control): &&(Rectangle, ControlRef)| framed.contains(control);
    for (rect, _) in regions.iter().filter(of_it) {
        let touches = |held: &&mut Rectangle| held.expand(PARTED).intersects(rect);
        match frames.iter_mut().find(touches) {
            Some(held) => *held = held.union(rect),
            None => frames.push(*rect),
        }
    }
    frames
}

/// A frame just outside `rect`, so that it hides nothing of the control.
fn frame(renderer: &mut Renderer, theme: &Theme, rect: Rectangle, ink: Color) {
    let border = Border {
        color: ink,
        width: theme.pixels.line(SELECTED_FRAME),
        radius: crate::style::detail::CORNER_CONTROL.into(),
    };
    let bounds = theme.pixels.area(rect.expand(border.width));
    let quad = renderer::Quad {
        bounds,
        border,
        ..Default::default()
    };
    renderer.fill_quad(quad, Color::TRANSPARENT);
}

/// A grey frame with a bar through it: a click adds nothing here.
fn barred(renderer: &mut Renderer, theme: &Theme, rect: Rectangle) {
    let ink = theme.control_selection_frame;
    frame(renderer, theme, rect, ink);
    let height = theme.pixels.line(SELECTED_FRAME);
    let bar = Rectangle {
        y: rect.center_y() - height / 2.0,
        height,
        ..rect
    };
    let quad = renderer::Quad {
        bounds: theme.pixels.area(bar),
        ..Default::default()
    };
    renderer.fill_quad(quad, ink);
}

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
