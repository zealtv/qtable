//! A horizontal slider with its value drawn over it, as Live's generic plug-in panel draws a
//! parameter. It publishes the position as a fraction of the range; the caller maps it.
use super::measure::{Face, fit_ellipsis_kept, width_kept};
use super::moved::Moves;
use super::{Control, ControlKind, Interaction, Look, SizeRole, State, Theme};
use crate::control::pixels::Frame;
use crate::control_focus::{ControlId, ControlKey};
use iced::widget::canvas::{self, Program, Text};
use iced::{Point, Rectangle, Renderer, Size, keyboard, mouse};

/// `fraction` is the value's place in the range; `label` is the text drawn over the bar.
#[derive(Default)]
pub(crate) struct Slider {
    pub fraction: f64,
    /// At the right: the value.
    pub label: String,
    /// At the left, for a slider with no label over it. It gives way to the value.
    pub name: String,
    /// How modulators move it.
    pub moved: Option<Moves>,
}

impl ControlKind for Slider {
    fn look(&self, theme: &Theme, state: State, _: Interaction) -> Look {
        Look {
            fill: theme.fader_well,
            ink: if state.enabled {
                theme.control_foreground
            } else {
                theme.text_disabled
            },
            frame: theme.fader_edge,
            // Slider Range Value, or its inactive twin for a device that is off. A control
            // that doesn't apply draws its bar one step above the body instead: the inactive
            // twin is the same grey as the disabled ink, which hid the label wherever the bar
            // ran under it (a full bar hid it altogether).
            accent: if !state.enabled {
                theme.surface_highlight
            } else if state.inactive {
                theme.value_arc_inactive
            } else {
                theme.value_bar
            },
        }
    }

    fn role(&self) -> SizeRole {
        SizeRole::Fixed {
            width: crate::style::detail::DEVICE_CONTROL_WIDTH,
            height: crate::style::detail::CONTROL_HEIGHT,
        }
    }

    fn paint(&self, frame: &mut Frame, bounds: Rectangle, look: &Look) {
        let corner = crate::style::detail::CORNER_CONTROL;
        frame.fill_rounded(bounds, corner, look.fill);
        let width = (bounds.width - 2.0).max(0.0) * self.fraction.clamp(0.0, 1.0) as f32;
        if width > 0.0 {
            frame.fill_rectangle(
                Point::new(bounds.x + 1.0, bounds.y + 1.0),
                Size::new(width, (bounds.height - 2.0).max(0.0)),
                look.accent,
            );
        }
        // Under the value, which stays readable as the line passes.
        if let Some(moved) = &self.moved {
            moved.paint_along(frame, bounds.shrink(1.0));
        }
        frame.outline_inner_half(bounds, corner, look.frame, 1.0);
        frame.fill_text(Text {
            content: self.label.clone(),
            position: Point::new(bounds.x + bounds.width - 4.0, bounds.center_y()),
            color: look.ink,
            size: (crate::style::detail::TEXT_SIZE as f32).into(),
            font: crate::style::VALUE_FONT,
            align_x: iced::alignment::Horizontal::Right.into(),
            align_y: iced::alignment::Vertical::Center,
            ..Text::default()
        });
        if self.name.is_empty() {
            return;
        }
        let face = Face::canvas(crate::style::detail::TEXT_SIZE as f32);
        let value = Face {
            font: crate::style::VALUE_FONT,
            ..face
        };
        let room = bounds.width - NAME_INSET - 4.0 - width_kept(&self.label, value) - 4.0;
        frame.fill_text(Text {
            content: fit_ellipsis_kept(&self.name, room, face),
            // Its letters stand lower in their line than the value's figures.
            position: Point::new(bounds.x + NAME_INSET, bounds.center_y() - 1.0),
            color: look.ink,
            size: (crate::style::detail::TEXT_SIZE as f32).into(),
            align_y: iced::alignment::Vertical::Center,
            ..Text::default()
        });
    }
}

/// Before a slider's name.
pub(crate) const NAME_INSET: f32 = 6.0;

/// Where a slider with this name in it has room after the name, for a mark.
pub(crate) fn after(name: &str) -> f32 {
    let face = Face::canvas(crate::style::detail::TEXT_SIZE as f32);
    (NAME_INSET + width_kept(name, face) + 4.0).ceil()
}

/// A horizontal drag changes the held value relative to the press, without sending on
/// a click. Release (or window blur) publishes the final value only after movement.
pub(super) struct Hosted<F, G, Key: ControlKey> {
    pub control: Control<Slider, Key>,
    pub theme: Theme,
    pub focused: bool,
    pub shift: bool,
    pub on_change: F,
    pub on_release: G,
}

pub(super) struct Drag<Key> {
    id: Option<ControlId<Key>>,
    dragging: Option<Movement>,
    click: super::double_click::Presses,
    modifiers: keyboard::Modifiers,
    keyboard: super::adjustment::Keyboard,
}

impl<Key> Default for Drag<Key> {
    fn default() -> Self {
        Self {
            id: None,
            dragging: None,
            click: Default::default(),
            modifiers: keyboard::Modifiers::NONE,
            keyboard: Default::default(),
        }
    }
}

struct Movement {
    x: f32,
    width: f32,
    origin: f64,
    fraction: f64,
    changed: bool,
    initial: f64,
}

impl Movement {
    fn move_to(&mut self, x: f32, fine: bool) -> bool {
        if self.width <= 0.0 {
            return false;
        }
        let delta = f64::from((x - self.x) / self.width)
            * if fine {
                super::adjustment::FINE_FACTOR
            } else {
                1.0
            };
        self.x = x;
        self.origin = (self.origin + delta).clamp(0.0, 1.0);
        let fraction = if self.origin <= 0.0 || self.origin >= 1.0 {
            self.origin
        } else {
            (self.initial + ((self.origin - self.initial) * 1000.0).round() / 1000.0)
                .clamp(0.0, 1.0)
        };
        if self.fraction == fraction {
            return false;
        }
        self.fraction = fraction;
        self.changed = true;
        true
    }
}

impl<M, F: Fn(f64) -> M, G: Fn(f64) -> M, Key: ControlKey> Program<M> for Hosted<F, G, Key> {
    type State = Drag<Key>;

    fn update(
        &self,
        state: &mut Drag<Key>,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        if state.id != Some(self.control.id) {
            *state = Drag::default();
            state.id = Some(self.control.id);
        }
        if !self.control.state.enabled {
            state.dragging = None;
            state.keyboard = Default::default();
            return None;
        }
        if matches!(event, canvas::Event::Window(iced::window::Event::Unfocused)) {
            state.modifiers = keyboard::Modifiers::NONE;
            if let Some(drag) = state.dragging.take().filter(|drag| drag.changed) {
                return Some(canvas::Action::publish((self.on_release)(drag.fraction)));
            }
        }
        if let Some((adjustment, capture)) = state.keyboard.update(
            event,
            self.focused,
            state.dragging.is_some(),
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
                    state.dragging = None;
                    state.keyboard.give_way();
                    return Some(canvas::Action::publish((self.on_release)(default)).and_capture());
                }
                state.modifiers = if self.shift {
                    keyboard::Modifiers::SHIFT
                } else {
                    keyboard::Modifiers::NONE
                };
                let fraction = self.control.kind.fraction;
                state.dragging = Some(Movement {
                    x: position.x,
                    width: bounds.width,
                    origin: fraction,
                    fraction,
                    changed: false,
                    initial: fraction,
                });
                Some(canvas::Action::capture())
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) if state.dragging.is_some() => {
                // Scrollables translate the cursor, but leave the event's position in
                // window coordinates. Use the same coordinate system as the press, also
                // while the pointer is outside the scroll area's viewport.
                let position = cursor.land().position()?;
                let drag = state.dragging.as_mut()?;
                if !drag.move_to(position.x, state.modifiers.shift()) {
                    return Some(canvas::Action::capture());
                }
                state.keyboard.give_way();
                Some(canvas::Action::publish((self.on_change)(drag.fraction)).and_capture())
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.dragging.is_some() =>
            {
                let drag = state.dragging.take()?;
                Some(if drag.changed {
                    canvas::Action::publish((self.on_release)(drag.fraction)).and_capture()
                } else {
                    canvas::Action::capture()
                })
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Drag<Key>,
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, self.theme.pixels, bounds.size());
        let look = self.control.kind.look(
            &self.theme,
            self.control.state,
            super::canvas::interaction(cursor, bounds, state.dragging.is_some()),
        );
        self.control
            .kind
            .paint(&mut frame, Rectangle::with_size(bounds.size()), &look);
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests;
