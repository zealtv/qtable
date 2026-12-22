//! Momentary event trigger: an icon-only theme-coloured starburst. The event's title sits beside it.
//! With a label (a Triggers row's number), the label stands in for the starburst.
use super::{Button, ControlKind, Face, Interaction, Look, SizeRole, State, Theme};
use iced::widget::canvas::{Frame, Path};
use iced::{Point, Rectangle};

pub(crate) struct Bang {
    /// An inactive Surface keeps its controls editable, but dims their faces.
    pub active: bool,
    /// Text drawn instead of the starburst, at the right with the compact padding.
    pub label: Option<String>,
}

impl Bang {
    pub(crate) fn icon(active: bool) -> Self {
        Self {
            active,
            label: None,
        }
    }
}

impl ControlKind for Bang {
    fn look(&self, theme: &Theme, state: State, interaction: Interaction) -> Look {
        let mut look = Button {
            face: Face::Text(String::new()),
            latched: true,
        }
        .look(theme, state, interaction);
        if !self.active {
            look.ink = theme.text_disabled;
        }
        look
    }

    fn role(&self) -> SizeRole {
        SizeRole::Content
    }

    fn paint(&self, frame: &mut Frame, bounds: Rectangle, look: &Look) {
        frame.fill_rectangle(bounds.position(), bounds.size(), look.fill);
        if let Some(label) = &self.label {
            frame.fill_text(iced::widget::canvas::Text {
                content: label.clone(),
                position: Point::new(
                    bounds.x + bounds.width - crate::style::detail::DEVICE_CELL_PADDING,
                    bounds.center_y(),
                ),
                color: look.ink,
                size: iced::Pixels(crate::style::detail::COMPACT_TEXT_SIZE as f32),
                align_x: iced::widget::text::Alignment::Right,
                align_y: iced::alignment::Vertical::Center,
                ..iced::widget::canvas::Text::default()
            });
            return;
        }
        let size = 14.0_f32.min(bounds.width).min(bounds.height);
        let origin = Point::new(
            bounds.center_x() - size / 2.0,
            bounds.center_y() - size / 2.0,
        );
        let burst = |points: &[(f32, f32)]| {
            Path::new(|p| {
                for (index, &(x, y)) in points.iter().enumerate() {
                    let point = Point::new(origin.x + x * size, origin.y + y * size);
                    if index == 0 {
                        p.move_to(point);
                    } else {
                        p.line_to(point);
                    }
                }
                p.close();
            })
        };
        frame.fill(
            &burst(&[
                (0.08, 0.03),
                (0.40, 0.23),
                (0.55, 0.00),
                (0.62, 0.29),
                (0.94, 0.12),
                (0.77, 0.43),
                (1.00, 0.54),
                (0.73, 0.65),
                (0.90, 0.96),
                (0.58, 0.77),
                (0.42, 1.00),
                (0.36, 0.73),
                (0.03, 0.86),
                (0.23, 0.57),
                (0.00, 0.40),
                (0.29, 0.35),
            ]),
            look.ink,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Size;

    #[test]
    fn bang_paints_a_centred_icon_and_no_text() {
        let bang = Bang::icon(true);
        let look = bang.look(
            &super::super::LIVE_DARK,
            State::default(),
            Interaction::Idle,
        );
        let renderer = crate::grid::test_renderer();
        let mut frame = Frame::new(&renderer, Size::new(18.0, 18.0));
        bang.paint(
            &mut frame,
            Rectangle::with_size(Size::new(18.0, 18.0)),
            &look,
        );
        let geometry = format!("{:?}", frame.into_geometry());
        assert!(geometry.contains("text: []"), "{geometry}");
        // The first starburst point sits at 0.08, 0.03 of the 14 px icon, centred in 18 px.
        assert!(geometry.contains("M 3.12 2.42"), "{geometry}");
    }

    #[test]
    fn a_labelled_bang_paints_its_label_and_no_starburst() {
        let bang = Bang {
            active: true,
            label: Some("12".into()),
        };
        let look = bang.look(
            &super::super::LIVE_DARK,
            State::default(),
            Interaction::Idle,
        );
        let renderer = crate::grid::test_renderer();
        let mut frame = Frame::new(&renderer, Size::new(22.0, 14.0));
        bang.paint(
            &mut frame,
            Rectangle::with_size(Size::new(22.0, 14.0)),
            &look,
        );
        let geometry = format!("{:?}", frame.into_geometry());
        assert!(geometry.contains("\"12\""), "{geometry}");
        assert!(!geometry.contains("M 3.12"), "{geometry}");
    }

    #[test]
    fn a_remote_flash_uses_the_pointer_pressed_colours() {
        let bang = Bang::icon(true);
        let theme = &super::super::LIVE_DARK;
        let pressed = bang.look(theme, State::default(), Interaction::Pressed);
        let flash = bang.look(
            theme,
            State {
                lit: super::super::Lit::On,
                ..State::default()
            },
            Interaction::Idle,
        );
        assert_eq!(flash.fill, pressed.fill);
        assert_eq!(flash.ink, pressed.ink);
        assert_ne!(
            flash.fill,
            bang.look(theme, State::default(), Interaction::Idle).fill
        );
    }
}
