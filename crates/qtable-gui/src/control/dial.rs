//! A knob with its value: under it where there is height for a large one, else beside it. Vertical
//! dragging changes the held value without jumping.
use super::measure::{Face, fit_ellipsis_kept};
use super::moved::{self, Moves};
use super::{Control, ControlKind, Interaction, Look, SizeRole, State, Theme};
use crate::control::pixels::Frame;
use crate::control_focus::{ControlId, ControlKey};
use iced::widget::canvas::{self, Path, Program, Text};
use iced::{Point, Radians, Rectangle, Renderer, Size, keyboard, mouse};

/// The large knob, and the gap to the value under it.
const LARGE: f32 = 62.0;
const UNDER: f32 = 4.0;
/// The knob beside its value, where the height allows, and the gap between them.
const BESIDE: f32 = 36.0;
const GAP: f32 = 6.0;
/// The height a value takes.
pub(crate) const VALUE_HEIGHT: f32 = 16.0;
/// What a dial with its value under it takes.
pub(crate) const UNDER_HEIGHT: f32 = BESIDE - 1.0 + VALUE_HEIGHT;
/// The size of a dial that stands alone in its cell.
pub(crate) const SIZE: Size = Size::new(crate::style::detail::DEVICE_CONTROL_WIDTH, BESIDE);
const TRAVEL: f64 = 100.0;

/// `fraction` is the value's place in the range, and `value` its text.
#[derive(Default)]
pub(crate) struct Dial {
    pub fraction: f64,
    pub value: String,
    pub form: Form,
    /// The arc is dashed: the value is read only when something starts.
    pub dashed: bool,
    /// How modulators move it.
    pub moved: Option<Moves>,
}

/// How a dial stands in its bounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Form {
    /// As its bounds allow: a large knob over its value, or one beside it.
    #[default]
    Fit,
    /// A 36 px knob at the top, its value under it, for a row of dials.
    Under,
    /// A knob as tall as the bounds at their left, its value right after it.
    Beside,
}

/// How far from the left the sine of a dial `size` large stands where the band about its arc would run through it at the
/// corner: right of the arc. None where there is room at the corner.
pub(crate) fn sine_x(size: Size, form: Form) -> Option<f32> {
    use super::corner::SINE;
    let (knob, _) = parts(Rectangle::with_size(size), form);
    let center = knob.center();
    let up = center.y - SINE.y - SINE.height;
    let half = |reach: f32| (reach * reach - up * up).max(0.0).sqrt();
    let [band, dot] = moved::round(edge(knob));
    if SINE.x + SINE.width <= center.x - half(band) {
        None
    } else {
        // The narrowest has no room there, and it stands out past its edge.
        Some((center.x + half(dot) + 1.0).ceil())
    }
}

/// The outer edge of the arc of `knob`, from its middle.
fn edge(knob: Rectangle) -> f32 {
    knob.width / 2.0 - 2.0 + if knob.width >= LARGE { 1.5 } else { 1.0 }
}

impl Dial {
    /// A frame for the dial that fills `bounds`. What moves it shows round its arc, and a small knob is as
    /// large as its bounds.
    fn frame(&self, renderer: &Renderer, theme: &Theme, bounds: Rectangle) -> Frame {
        let past = self.moved.map_or(0.0, |_| moved::PAST);
        Frame::reaching(renderer, theme.pixels, bounds.size(), past)
    }

    /// The value as it stands in `room`: where a dial's neighbours are close, cut short with a sign that
    /// it is, since part of a number reads as another.
    fn shown(&self, room: f32) -> String {
        if self.form == Form::Fit {
            return self.value.clone();
        }
        let face = Face {
            font: crate::style::VALUE_FONT,
            ..Face::canvas(crate::style::detail::TEXT_SIZE as f32)
        };
        fit_ellipsis_kept(&self.value, room, face)
    }
}

/// Where a dial in `bounds` has its knob, a square, and its value.
pub(crate) fn parts(bounds: Rectangle, form: Form) -> (Rectangle, Rectangle) {
    let tall = LARGE + UNDER + VALUE_HEIGHT;
    let square = |x, y, side| Rectangle::new(Point::new(x, y), Size::new(side, side));
    match form {
        Form::Fit => {}
        Form::Under => {
            let knob = square(bounds.center_x() - BESIDE / 2.0, bounds.y, BESIDE);
            // The arc is open at its foot, so the value stands close.
            let value = Rectangle {
                y: bounds.y + BESIDE - 1.0,
                height: VALUE_HEIGHT,
                ..bounds
            };
            return (knob, value);
        }
        Form::Beside => {
            let knob = square(bounds.x, bounds.y, bounds.height);
            let x = knob.x + knob.width + GAP / 2.0;
            let value = Rectangle {
                x,
                y: bounds.center_y() - VALUE_HEIGHT / 2.0,
                width: bounds.x + bounds.width - x,
                height: VALUE_HEIGHT,
            };
            return (knob, value);
        }
    }
    if bounds.height >= tall {
        let top = bounds.y + ((bounds.height - tall) / 2.0).floor();
        let knob = square(bounds.center_x() - LARGE / 2.0, top, LARGE);
        let value = Rectangle {
            y: top + LARGE + UNDER,
            height: VALUE_HEIGHT,
            ..bounds
        };
        return (knob, value);
    }
    let side = bounds.height.min(BESIDE);
    // Alone in a cell, the knob and a value of usual length stand about the middle.
    let (aside, gap) = if side < BESIDE {
        (0.0, GAP / 2.0)
    } else {
        (((bounds.width - 2.0 * side) / 3.0).max(0.0).floor(), GAP)
    };
    let left = bounds.x + aside;
    let knob = square(left, bounds.y + (bounds.height - side) / 2.0, side);
    let x = left + side + gap;
    let value = Rectangle {
        x,
        y: bounds.center_y() - VALUE_HEIGHT / 2.0,
        width: bounds.x + bounds.width - x,
        height: VALUE_HEIGHT,
    };
    (knob, value)
}

impl ControlKind for Dial {
    fn look(&self, theme: &Theme, state: State, _: Interaction) -> Look {
        Look {
            fill: theme.control_background,
            ink: if state.enabled {
                theme.control_foreground
            } else {
                theme.text_disabled
            },
            frame: theme.fader_edge,
            // Control On Variant, or its inactive twin for a device that is off or a control
            // that doesn't apply.
            accent: if state.enabled && !state.inactive {
                theme.value_arc
            } else {
                theme.value_arc_inactive
            },
        }
    }

    fn role(&self) -> SizeRole {
        SizeRole::Fixed {
            width: SIZE.width,
            height: SIZE.height,
        }
    }

    fn paint(&self, frame: &mut Frame, bounds: Rectangle, look: &Look) {
        let (knob, value) = parts(bounds, self.form);
        let large = knob.width >= LARGE;
        let stroke = |ink| {
            let width = if large { 3.0 } else { 2.0 };
            canvas::Stroke::default().with_color(ink).with_width(width)
        };
        let radius = knob.width / 2.0 - 2.0;
        let center = knob.center();
        let start = 135.0_f32.to_radians();
        let sweep = 270.0_f32.to_radians();
        let place = |fraction: f64| start + sweep * fraction.clamp(0.0, 1.0) as f32;
        let angle = place(self.fraction);
        let arc = |end| {
            Path::new(|p| {
                p.arc(canvas::path::Arc {
                    center,
                    radius,
                    start_angle: Radians(start),
                    end_angle: Radians(end),
                });
            })
        };
        frame.stroke(&arc(start + sweep), stroke(look.frame));
        if self.fraction > 0.0 {
            let mut accent = stroke(look.accent);
            if self.dashed {
                accent.line_dash = canvas::LineDash {
                    segments: &[2.5, 2.0],
                    offset: 0,
                };
            }
            frame.stroke(&arc(angle), accent);
        }
        if let Some(moved) = &self.moved {
            moved.paint_round(frame, center, edge(knob), place);
        }
        let reach = |share: f32| {
            let along = radius * share;
            Point::new(
                center.x + along * angle.cos(),
                center.y + along * angle.sin(),
            )
        };
        // The pointer keeps clear of the middle of a large knob.
        let from = if large { 0.45 } else { 0.0 };
        frame.stroke(&Path::line(reach(from), reach(0.8)), stroke(look.ink));
        let (x, align) = if self.form == Form::Under || value.y > knob.y + knob.height {
            (value.center_x(), iced::alignment::Horizontal::Center)
        } else if self.form == Form::Fit && bounds.height < BESIDE {
            // In a row of controls the values line up with the numbers of the others.
            let right = value.x + value.width - 3.0;
            (right, iced::alignment::Horizontal::Right)
        } else {
            (value.x, iced::alignment::Horizontal::Left)
        };
        // A clip region retains the canvas's coordinates.
        let shown = self.shown(value.width);
        frame.with_clip(value, |frame| {
            frame.fill_text(Text {
                content: shown,
                position: Point::new(x, value.center_y()),
                color: look.ink,
                size: (crate::style::detail::TEXT_SIZE as f32).into(),
                font: crate::style::VALUE_FONT,
                align_x: align.into(),
                align_y: iced::alignment::Vertical::Center,
                ..Text::default()
            })
        });
    }
}

/// The Dial on its own canvas: a vertical drag moves the held value relative to where it
/// started. `on_change` carries each step and `on_release` the final value once.
pub(super) struct Hosted<F, G, Key: ControlKey> {
    pub control: Control<Dial, Key>,
    pub theme: Theme,
    pub focused: bool,
    pub shift: bool,
    pub on_change: F,
    pub on_release: G,
}

pub(super) struct Gesture<Key> {
    id: Option<ControlId<Key>>,
    drag: Option<Drag>,
    click: super::double_click::Presses,
    modifiers: keyboard::Modifiers,
    keyboard: super::adjustment::Keyboard,
}

impl<Key> Default for Gesture<Key> {
    fn default() -> Self {
        Self {
            id: None,
            drag: None,
            click: Default::default(),
            modifiers: keyboard::Modifiers::NONE,
            keyboard: Default::default(),
        }
    }
}

struct Drag {
    y: f32,
    fraction: f64,
}

impl Drag {
    fn move_to(&mut self, y: f32, fine: bool) -> bool {
        let fraction = (self.fraction
            + f64::from(self.y - y) / TRAVEL
                * if fine {
                    super::adjustment::FINE_FACTOR
                } else {
                    1.0
                })
        .clamp(0.0, 1.0);
        self.y = y;
        if self.fraction == fraction {
            return false;
        }
        self.fraction = fraction;
        true
    }
}

impl<M, F: Fn(f64) -> M, G: Fn(f64) -> M, Key: ControlKey> Program<M> for Hosted<F, G, Key> {
    type State = Gesture<Key>;

    fn update(
        &self,
        state: &mut Gesture<Key>,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        if state.id != Some(self.control.id) {
            *state = Gesture::default();
            state.id = Some(self.control.id);
        }
        if !self.control.state.enabled {
            state.drag = None;
            state.keyboard = Default::default();
            return None;
        }
        if matches!(event, canvas::Event::Window(iced::window::Event::Unfocused)) {
            state.modifiers = keyboard::Modifiers::NONE;
            if let Some(drag) = state.drag.take() {
                // It ends also where it hasn't moved, on what a held arrow did.
                state.keyboard.give_way();
                return Some(canvas::Action::publish((self.on_release)(drag.fraction)));
            }
        }
        if let Some((adjustment, capture)) = state.keyboard.update(
            event,
            self.focused,
            state.drag.is_some(),
            self.control.kind.fraction,
            self.control.nudge.unwrap_or(super::Nudge::NORMALIZED),
        ) {
            return Some(adjustment.action(&self.on_change, &self.on_release, capture));
        }
        match event {
            canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
                None
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(bounds) =>
            {
                let position = cursor.position()?;
                if let Some(default) = self.control.default
                    && state.click.register(position)
                {
                    state.drag = None;
                    state.keyboard.give_way();
                    return Some(canvas::Action::publish((self.on_release)(default)).and_capture());
                }
                state.modifiers = if self.shift {
                    keyboard::Modifiers::SHIFT
                } else {
                    keyboard::Modifiers::NONE
                };
                state.drag = Some(Drag {
                    y: position.y,
                    fraction: self.control.kind.fraction,
                });
                Some(canvas::Action::capture())
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                // Scrollables translate the cursor into content coordinates while the
                // event retains window coordinates. Match the frame used at press.
                let position = cursor.land().position()?;
                let drag = state.drag.as_mut()?;
                if !drag.move_to(position.y, state.modifiers.shift()) {
                    return Some(canvas::Action::capture());
                }
                state.keyboard.give_way();
                Some(canvas::Action::publish((self.on_change)(drag.fraction)).and_capture())
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let drag = state.drag.take()?;
                Some(canvas::Action::publish((self.on_release)(drag.fraction)).and_capture())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Gesture<Key>,
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = self.control.kind.frame(renderer, &self.theme, bounds);
        let look = self.control.kind.look(
            &self.theme,
            self.control.state,
            super::canvas::interaction(cursor, bounds, state.drag.is_some()),
        );
        self.control
            .kind
            .paint(&mut frame, Rectangle::with_size(bounds.size()), &look);
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests;
