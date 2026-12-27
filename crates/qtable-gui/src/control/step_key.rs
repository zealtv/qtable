//! A key that takes a number one step down or up: `−` or `+` (decided 2026-12-23). It stands beside the
//! number it steps, which keeps the keyboard, so the key itself never takes focus.
use super::canvas::Hosted;
use super::widgets::{ControlMessage, Controls};
use super::{Control, ControlKind, Interaction, Look, SizeRole, State, Theme};
use crate::control::pixels::{Canvas, Frame};
use crate::control_focus::ControlKey;
use iced::widget::mouse_area;
use iced::{Element, Point, Rectangle, Size};

/// The length of the sign's bars.
const SIGN: f32 = 9.0;

pub(crate) struct StepKey {
    pub up: bool,
}

impl ControlKind for StepKey {
    /// Raised, as a pad is. At the last value, disabled, its sign dims; on an inactive owner it goes
    /// flat, and still steps.
    fn look(&self, theme: &Theme, state: State, interaction: Interaction) -> Look {
        let fill = if state.inactive {
            theme.detail_view_background
        } else {
            theme.pad_background
        };
        Look {
            fill,
            ink: if state.enabled {
                theme.control_foreground
            } else {
                theme.text_disabled
            },
            frame: if state.enabled && interaction != Interaction::Idle {
                theme.control_foreground
            } else {
                theme.control_contrast_frame
            },
            accent: if state.inactive {
                fill
            } else {
                theme.pad_light
            },
        }
    }

    fn role(&self) -> SizeRole {
        SizeRole::Fill
    }

    fn paint(&self, frame: &mut Frame, bounds: Rectangle, look: &Look) {
        let plate = frame.pixels().inside(bounds, 1.0);
        frame.fill_rectangle(bounds.position(), bounds.size(), look.frame);
        frame.fill_rectangle(plate.position(), plate.size(), look.fill);
        let light = Size::new(plate.width, 1.0);
        frame.fill_rectangle(plate.position(), light, look.accent);
        let center = bounds.center();
        let mut bar = |size: Size| {
            let corner = Point::new(
                (center.x - size.width / 2.0).round(),
                (center.y - size.height / 2.0).round(),
            );
            let bar = frame.pixels().mark(Rectangle::new(corner, size));
            frame.fill_rectangle(bar.position(), bar.size(), look.ink);
        };
        bar(Size::new(SIGN, 1.0));
        if self.up {
            bar(Size::new(1.0, SIGN));
        }
    }
}

impl<Key: ControlKey> Controls<'_, Key> {
    /// A step key: each press publishes `on_press`, one at the last value too, where its owner steps no
    /// further and only keeps the keyboard at the number. With none it takes no press, as while Map Mode
    /// picks.
    pub(crate) fn step_key<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<StepKey, Key>,
        on_press: Option<M>,
    ) -> Element<'e, M> {
        let (width, height) = (control.role.width(), control.role.height());
        let (help, enabled) = (control.identity.clone(), control.state.enabled);
        let at_the_end = on_press.clone().filter(|_| !enabled);
        let widget = Canvas::new(
            self.theme.pixels,
            Hosted {
                control,
                theme: self.theme,
                on_press,
                on_secondary: None,
            },
        )
        .width(width)
        .height(height.unwrap_or(crate::style::detail::CONTROL_HEIGHT));
        let widget = self.help(widget, help);
        match at_the_end {
            Some(message) => mouse_area(widget).on_press(message).into(),
            None => widget,
        }
    }
}
