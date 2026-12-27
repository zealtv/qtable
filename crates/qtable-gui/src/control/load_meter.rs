//! Five fixed segments for comparing output load; a readout never claims focus.
use super::{ControlKind, Interaction, Look, SizeRole, State, Theme};
use crate::control::pixels::Frame;
use iced::{Rectangle, Size};

pub(crate) struct LoadMeter {
    pub fraction: f64,
    pub deferring: bool,
}

impl LoadMeter {
    fn segments(&self) -> usize {
        (self.fraction.clamp(0.0, 1.0) * 5.0).ceil() as usize
    }
}

impl ControlKind for LoadMeter {
    fn look(&self, theme: &Theme, state: State, _: Interaction) -> Look {
        Look {
            fill: theme.load_well,
            ink: theme.control_foreground,
            frame: theme.control_contrast_frame,
            accent: if !state.enabled {
                theme.text_disabled
            } else if self.deferring {
                theme.notice_ink
            } else {
                theme.control_foreground
            },
        }
    }

    fn role(&self) -> SizeRole {
        SizeRole::Fixed {
            width: 29.0,
            height: 14.0,
        }
    }

    fn paint(&self, frame: &mut Frame, bounds: Rectangle, look: &Look) {
        for index in 0..5 {
            let at = iced::Point::new(bounds.x + index as f32 * 6.0, bounds.y + 3.0);
            let segment = Rectangle::new(at, Size::new(5.0, 8.0));
            let segment = frame.pixels().cell(segment, Size::new(1.0, 0.0));
            frame.fill_rectangle(
                segment.position(),
                segment.size(),
                if index < self.segments() {
                    look.accent
                } else {
                    look.fill
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_clamp_and_only_current_deferring_takes_the_one_deferring_colour() {
        let mut meter = LoadMeter {
            fraction: 0.0,
            deferring: false,
        };
        assert_eq!(meter.segments(), 0);
        meter.fraction = 0.01;
        assert_eq!(meter.segments(), 1);
        meter.fraction = 0.4;
        assert_eq!(meter.segments(), 2);
        meter.fraction = 1.5;
        assert_eq!(meter.segments(), 5);
        let look = |meter: &LoadMeter| {
            meter.look(
                &super::super::LIVE_DARK,
                State::default(),
                Interaction::Idle,
            )
        };
        assert_eq!(
            look(&meter).accent,
            super::super::LIVE_DARK.control_foreground
        );
        meter.deferring = true;
        assert_eq!(look(&meter).accent, super::super::LIVE_DARK.deferring());
        // The colour the meter's fault cell uses too (`Theme::deferring`): the status notice's
        // yellow, which neither the sending ink nor the dropped mark's red-orange resembles.
        assert_eq!(
            super::super::LIVE_DARK.deferring(),
            super::super::LIVE_DARK.search_indication
        );
    }

    /// A cell at rest is nearer the strip than a lit one, so an idle Output doesn't look busy.
    #[test]
    fn a_cell_at_rest_is_the_quiet_one_in_both_themes() {
        for theme in [super::super::LIVE_DARK, super::super::LIVE_LIGHT] {
            let meter = LoadMeter {
                fraction: 0.0,
                deferring: false,
            };
            let look = meter.look(&theme, State::default(), Interaction::Idle);
            let level = |colour: iced::Color| colour.into_rgba8()[0];
            let step = |colour| level(colour).abs_diff(level(theme.strip_background));
            assert!(step(look.fill) * 3 < step(look.accent), "{look:?}");
        }
    }
}
