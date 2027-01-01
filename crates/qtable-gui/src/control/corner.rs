//! The two small marks at a control's corner, over whatever the control draws: Live's automation LED
//! (`automation_mark`), and beside it the **sine** of a control that a modulator moves (designed 2027-01-01). They
//! differ in shape as well as in colour, and a control can have both.
//!
//! The sine takes a click, on a small place about it: `on_sine`. It takes no other press from the control. One that
//! goes down there is kept until it says which it is: let go where it was made, it is the sine's; moved, it goes to
//! the control as if it had gone down there, and the control plays on from it. It is the control's that it was made
//! on, and goes with it: another may stand in its place before the hand lets go. A press that the layer over the window
//! takes first (`map_layer`: Map Mode, a Command-click for the Mod tab) never comes here.
//!
//! The tree is the same with a mark and without, so a canvas's drag or a text input outlives the marks' coming
//! and going.
use super::Theme;
use super::automation_mark::{MARK_INSET, MARK_SIZE, Mark};
use super::sine;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, layout, overlay, renderer};
use iced::{
    Border, Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Vector, alignment,
    mouse,
};
use qtable_engine::model::FieldRef;

/// Where the sine stands from the control's corner, clear of the LED. In a low box with no LED it is at the corner itself
/// (`ALONE`), which keeps it off the number there. On a dial whose band would run through it there, and after a name
/// written in the control, it stands further right.
pub(crate) const SINE: Rectangle = Rectangle {
    x: 7.0,
    y: 2.0,
    width: sine::SIZE.width,
    height: sine::SIZE.height,
};

/// How far from the left it stands in a box lower than `LOW` with no LED at that corner. A higher control has its number
/// below the sine, and a slider's line, which rests at its left end, would run through it here.
const ALONE: f32 = 2.0;
const LOW: f32 = 24.0;

/// The place that takes the sine's click, from the control's corner where the sine is at `SINE` or at `ALONE`: further
/// right it goes with it.
const HIT: Rectangle = Rectangle {
    x: 0.0,
    y: 0.0,
    width: 20.0,
    height: 11.0,
};
/// How far a press may stray and still be a click.
const STRAY: f32 = 3.0;

/// That something moves this control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sine {
    /// At least one modulator does while the set plays.
    Moving,
    /// Every one of them is off.
    Off,
}

impl Sine {
    /// Off, it is a mark like any other on the control, in the control's own ink.
    pub(crate) fn ink(self, theme: &Theme) -> Color {
        match self {
            Sine::Moving => theme.modulation,
            Sine::Off => theme.control_foreground,
        }
    }
}

/// What stands at a control's corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Marks {
    pub led: Option<Mark>,
    pub sine: Option<Sine>,
}

/// Where along a control's top its marks stand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    /// The corner of the LED.
    pub led: alignment::Horizontal,
    /// How far from the left the sine is, where that isn't the corner.
    pub sine: Option<f32>,
    /// Whether a number box that is being typed in stands there. The sine still shows, but a press is the text's.
    pub typing: bool,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            led: alignment::Horizontal::Left,
            sine: None,
            typing: false,
        }
    }
}

/// How far from the left the sine is at the corner of a control `height` high, with an `led` there or without.
pub(crate) fn at_corner(height: f32, led: bool) -> f32 {
    if led || height >= LOW { SINE.x } else { ALONE }
}

impl Place {
    /// Where a control at `bounds` takes the sine's click: inside it, or a drag from there would not be its own.
    pub(crate) fn hit(self, bounds: Rectangle) -> Rectangle {
        let along = self.sine.unwrap_or(SINE.x) - SINE.x;
        let most = (bounds.width - HIT.width).max(0.0);
        HIT + Vector::new(bounds.x + along.min(most), bounds.y)
    }
}

/// `content` with `marks` over it at `place`; a click on the sine says `on_sine`. `plays` says which control it is, by
/// the first argument it plays.
pub(crate) fn marked<'a, M: Clone + 'a>(
    place: Place,
    content: impl Into<Element<'a, M>>,
    marks: Marks,
    on_sine: Option<M>,
    plays: Option<&FieldRef>,
    theme: &Theme,
) -> Element<'a, M> {
    Element::new(Marked {
        content: content.into(),
        place,
        marks,
        on_sine,
        plays: plays.cloned(),
        theme: *theme,
    })
}

struct Marked<'a, M> {
    content: Element<'a, M>,
    place: Place,
    marks: Marks,
    on_sine: Option<M>,
    plays: Option<FieldRef>,
    theme: Theme,
}

/// Where a press on the sine's place went down, and on which control, while it is neither a click nor the control's.
#[derive(Default)]
struct Kept(Option<(Point, FieldRef)>);

impl<M> Marked<'_, M> {
    /// Each mark that shows on a control at `bounds`, with its ink and its corner.
    fn drawn(&self, bounds: Rectangle) -> impl Iterator<Item = (Rectangle, Color, f32)> {
        let pixels = self.theme.pixels;
        let led = self.marks.led.map(|led| {
            let x = match self.place.led {
                alignment::Horizontal::Left => MARK_INSET,
                alignment::Horizontal::Center => (bounds.width - MARK_SIZE) / 2.0,
                alignment::Horizontal::Right => bounds.width - MARK_INSET - MARK_SIZE,
            };
            let at = Point::new(bounds.x + x, bounds.y + MARK_INSET);
            let area = Rectangle::new(at, Size::new(MARK_SIZE, MARK_SIZE));
            (area, led.ink(&self.theme), MARK_SIZE / 2.0)
        });
        let sine = self.marks.sine.into_iter().flat_map(move |held| {
            let led = self.marks.led.is_some() && self.place.led == alignment::Horizontal::Left;
            let x = self
                .place
                .sine
                .unwrap_or_else(|| at_corner(bounds.height, led));
            let at = Point::new(bounds.x + x, bounds.y + SINE.y);
            let ink = held.ink(&self.theme);
            sine::drawn(pixels, at).map(move |area| (area, ink, 0.0))
        });
        led.into_iter().chain(sine)
    }
}

impl<M: Clone> Widget<M, iced::Theme, Renderer> for Marked<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Kept>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Kept::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        let Kept(kept) = tree.state.downcast_mut();
        kept.take_if(|(_, on)| self.plays.as_ref() != Some(on));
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
        let content = self.content.as_widget_mut();
        content.layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout, renderer, operation);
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
        const PRESS: mouse::Event = mouse::Event::ButtonPressed(mouse::Button::Left);
        const RELEASE: mouse::Event = mouse::Event::ButtonReleased(mouse::Button::Left);
        let Kept(kept) = tree.state.downcast_mut();
        let mut to_content = |event: &Event, cursor, shell: &mut Shell<'_, M>| {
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
        };
        match (event, kept.as_ref().map(|(at, _)| *at)) {
            (Event::Mouse(PRESS), _) => {
                let on = self.on_sine.is_some() && !shell.is_event_captured();
                let hit = self.place.hit(layout.bounds());
                let at = cursor.position().filter(|at| hit.contains(*at));
                let at = at.filter(|at| on && viewport.contains(*at));
                *kept = at.zip(self.plays.clone());
                if kept.is_some() {
                    shell.capture_event();
                    return;
                }
            }
            (Event::Mouse(RELEASE), Some(_)) => {
                *kept = None;
                // The modulator may have gone meanwhile, and the sine with it. The control never had the press.
                if let Some(on_sine) = &self.on_sine {
                    shell.publish(on_sine.clone());
                    shell.capture_event();
                }
                return;
            }
            (Event::Mouse(mouse::Event::CursorMoved { .. }), Some(at)) => {
                let strays = |now: Point| now.distance(at) >= STRAY;
                if cursor.position().is_none_or(strays) {
                    *kept = None;
                    to_content(&Event::Mouse(PRESS), mouse::Cursor::Available(at), shell);
                }
            }
            (Event::Window(iced::window::Event::Unfocused), _) => *kept = None,
            _ => {}
        }
        to_content(event, cursor, shell);
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let on_sine = |at: Point| self.place.hit(layout.bounds()).contains(at);
        if self.on_sine.is_some() && cursor.position().is_some_and(on_sine) {
            return mouse::Interaction::Pointer;
        }
        let content = self.content.as_widget();
        content.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        let content = self.content.as_widget();
        content.draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        if self.marks == Marks::default() {
            return;
        }
        // A layer of their own, or the text and the drawings of the control would lie over them.
        renderer.with_layer(*viewport, |renderer| {
            for (bounds, ink, corner) in self.drawn(layout.bounds()) {
                let border = Border {
                    radius: corner.into(),
                    ..Border::default()
                };
                let quad = renderer::Quad {
                    bounds,
                    border,
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(quad, ink);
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
        let content = self.content.as_widget_mut();
        content.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests;
