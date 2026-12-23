//! A pad: a raised key that sends something once each time it is hit (decided 2026-12-23). It holds
//! no state, so it never takes the accent: it is lighter than the body it stands on, wears a burst,
//! and flashes white when its hit is taken. Its owner lays a name over it.
use super::canvas::Hosted;
use super::help;
use super::widgets::{ControlMessage, Controls};
use super::{Control, ControlKind, Interaction, Look, SizeRole, State, Theme};
use crate::control_focus::ControlKey;
use iced::widget::canvas::{Canvas, Frame, Path};
use iced::{Element, Point, Rectangle, Size};

/// The side of the burst.
const BURST: f32 = 14.0;
/// Its side in the middle of a tall pad.
const LARGE_BURST: f32 = 22.0;
/// From the burst to the pad's edge.
const BURST_INSET: f32 = 7.0;
/// The width at a pad's right that its burst takes, from any name beside it.
pub(crate) const BURST_ROOM: f32 = BURST + 1.5 * BURST_INSET;

pub(crate) struct Pad {
    pub size: Size,
    pub shape: Shape,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Shape {
    /// A cell of its own, with the cell's corners. Its burst stands at the bottom right, or large in
    /// the middle where it is taller than wide. A name laid over it keeps `name_room` at the top, which
    /// Map Mode's colour leaves clear.
    Cell { name_room: f32 },
    /// Inside a cell: square, its burst half way down. A name keeps `name_room` as on a cell.
    Wide { name_room: f32 },
    /// A row of a list (decided 2026-12-23), with its number in the first `number` of its width, the part
    /// Map Mode's colour covers. Its burst is small, at the right: half way down, or at the foot of a
    /// row tall enough for two lines.
    Row { number: f32 },
    /// A row's number alone, while its text is there to type in. It has no burst.
    Cap,
}

/// The burst of a list's row, that of a tall one, and what each keeps clear at the right.
const ROW_BURST: f32 = 9.0;
const TALL_ROW_BURST: f32 = 11.0;
const ROW_BURST_INSET: f32 = 5.0;
/// The least height of a row with room for two lines.
pub(crate) const TALL_ROW: f32 = 28.0;
/// The width at a row's right that its burst takes, from what is written beside it.
pub(crate) const ROW_BURST_ROOM: f32 = ROW_BURST + ROW_BURST_INSET + 4.0;

impl Pad {
    /// A pad in a list, which stands close to others: raised by a light and a shadow, with no frame.
    fn listed(&self) -> bool {
        matches!(self.shape, Shape::Row { .. } | Shape::Cap)
    }

    fn burst(&self, bounds: Rectangle) -> Option<Rectangle> {
        let at_right = |side: f32, inset: f32, y: f32| {
            let x = bounds.x + bounds.width - inset - side;
            Some(Rectangle::new(Point::new(x, y), Size::new(side, side)))
        };
        let foot = |side: f32, inset: f32| bounds.y + bounds.height - inset - side;
        let middle = |side: f32| bounds.center_y() - side / 2.0;
        match self.shape {
            Shape::Cell { .. } if bounds.height > bounds.width => {
                let corner = bounds.center() - iced::Vector::new(LARGE_BURST, LARGE_BURST) * 0.5;
                Some(Rectangle::new(corner, Size::new(LARGE_BURST, LARGE_BURST)))
            }
            Shape::Cell { .. } => at_right(BURST, BURST_INSET, foot(BURST, BURST_INSET)),
            Shape::Wide { .. } => at_right(BURST, BURST_INSET, middle(BURST)),
            Shape::Row { .. } if bounds.height >= TALL_ROW => {
                let inset = ROW_BURST_INSET;
                at_right(TALL_ROW_BURST, inset, foot(TALL_ROW_BURST, inset))
            }
            Shape::Row { .. } => at_right(ROW_BURST, ROW_BURST_INSET, middle(ROW_BURST)),
            Shape::Cap => None,
        }
    }

    /// What Map Mode's colour covers: the pad but for the words on it.
    fn mapped(&self) -> Rectangle {
        let Size { width, height } = self.size;
        match self.shape {
            Shape::Cell { name_room } | Shape::Wide { name_room } => Rectangle::new(
                Point::new(0.0, name_room),
                Size::new(width, height - name_room),
            ),
            Shape::Row { number } => Rectangle::with_size(Size::new(number, height)),
            Shape::Cap => Rectangle::with_size(self.size),
        }
    }
}

impl ControlKind for Pad {
    /// Lit is the flash. A press looks like nothing by itself, so a hit that is refused doesn't
    /// read as taken, and a pad held down goes back to grey under its name. On an inactive device,
    /// where a hit sends nothing, the burst dims, and a pad in a list lies flat. Under the pointer a pad
    /// in a list lightens, for want of a frame to show it. One in a list whose last hit sent nothing has the
    /// alert outline a refused field has.
    fn look(&self, theme: &Theme, state: State, interaction: Interaction) -> Look {
        let hit = state.lit != super::Lit::Off;
        if self.listed() && state.invalid {
            let valid = State {
                invalid: false,
                ..state
            };
            return Look {
                frame: theme.alert,
                accent: theme.alert,
                ..self.look(theme, valid, interaction)
            };
        }
        if self.listed() && !hit {
            let faint = |colour: iced::Color| iced::Color { a: 0.4, ..colour };
            let off = state.inactive;
            let (fill, light) = match interaction {
                _ if off => (faint(theme.pad_background), faint(theme.pad_background)),
                Interaction::Hovered | Interaction::Pressed if state.enabled => {
                    (theme.pad_light, theme.control_selection_frame)
                }
                _ => (theme.pad_background, theme.pad_light),
            };
            return Look {
                fill,
                ink: if off || !state.enabled {
                    theme.text_disabled
                } else {
                    theme.pad_name
                },
                frame: if off {
                    faint(theme.control_contrast_frame)
                } else {
                    theme.control_contrast_frame
                },
                accent: light,
            };
        }
        Look {
            fill: if hit {
                theme.pad_hit
            } else {
                theme.pad_background
            },
            ink: if hit {
                theme.control_on_foreground
            } else if state.enabled && !state.inactive {
                theme.pad_name
            } else {
                theme.text_disabled
            },
            frame: if state.enabled && interaction != Interaction::Idle {
                theme.control_foreground
            } else {
                theme.control_contrast_frame
            },
            accent: if hit { theme.pad_hit } else { theme.pad_light },
        }
    }

    fn role(&self) -> SizeRole {
        SizeRole::Fixed {
            width: self.size.width,
            height: self.size.height,
        }
    }

    fn paint(&self, frame: &mut Frame, bounds: Rectangle, look: &Look) {
        if self.listed() {
            let line = |y: f32, height: f32, ink| {
                let at = Point::new(bounds.x, bounds.y + y);
                (at, Size::new(bounds.width, height), ink)
            };
            for (at, size, ink) in [
                line(0.0, 1.0, look.accent),
                line(1.0, bounds.height - 2.0, look.fill),
                line(bounds.height - 1.0, 1.0, look.frame),
            ] {
                frame.fill_rectangle(at, size, ink);
            }
            // The light above and the shadow below in one ink are an outline, which has sides too.
            if look.accent == look.frame {
                for x in [bounds.x, bounds.x + bounds.width - 1.0] {
                    let side = Size::new(1.0, bounds.height);
                    frame.fill_rectangle(Point::new(x, bounds.y), side, look.frame);
                }
            }
            if let Some(square) = self.burst(bounds) {
                burst(frame, square, look.ink);
            }
            return;
        }
        let radius = if matches!(self.shape, Shape::Cell { .. }) {
            super::LIVE_DARK.corner_cell
        } else {
            0.0
        };
        let plate = |inset: f32| {
            let bounds = bounds.shrink(inset);
            let radius = (radius - inset).max(0.0);
            Path::rounded_rectangle(bounds.position(), bounds.size(), radius.into())
        };
        frame.fill(&plate(0.0), look.frame);
        frame.fill(&plate(1.0), look.fill);
        // The light along its top edge, which raises it.
        let light = Point::new(bounds.x + 1.0 + radius, bounds.y + 1.0);
        let along = bounds.width - 2.0 * (1.0 + radius);
        frame.fill_rectangle(light, Size::new(along, 1.0), look.accent);
        if let Some(square) = self.burst(bounds) {
            burst(frame, square, look.ink);
        }
    }
}

/// The starburst that marks what sends when hit, filling `square`.
pub(crate) fn burst(frame: &mut Frame, square: Rectangle, ink: iced::Color) {
    const POINTS: [(f32, f32); 16] = [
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
    ];
    let path = Path::new(|p| {
        for (index, &(x, y)) in POINTS.iter().enumerate() {
            let point = Point::new(square.x + x * square.width, square.y + y * square.height);
            if index == 0 {
                p.move_to(point);
            } else {
                p.line_to(point);
            }
        }
        p.close();
    });
    frame.fill(&path, ink);
}

impl<Key: ControlKey> Controls<'_, Key> {
    /// A pad: a press, or Return while it has focus, sends `on_press` once. Without it the pad takes
    /// neither, as while Map Mode picks.
    pub(crate) fn pad<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Pad, Key>,
        on_press: Option<M>,
    ) -> Element<'e, M> {
        let (id, identity, state) = (control.id, control.identity.clone(), control.state);
        let (size, mapped) = (control.kind.size, control.kind.mapped());
        let widget = Canvas::new(Hosted {
            control,
            theme: self.theme,
            on_press: on_press.clone(),
            on_secondary: None,
        })
        .width(size.width)
        .height(size.height);
        let subject = self.subject.cloned();
        let widget = help::widget_declaring(widget, identity, subject, mapped, M::info);
        let (enabled, invalid) = (state.enabled, state.invalid);
        match on_press {
            Some(hit) => self.wrap_enter(id, state, widget, hit),
            None => self.focus.wrap(id, enabled, invalid, widget, M::focused),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{LIVE_DARK, Lit};

    fn pad() -> Pad {
        Pad {
            size: Size::new(118.0, 61.0),
            shape: Shape::Cell { name_room: 18.0 },
        }
    }

    #[test]
    fn a_pad_is_raised_and_only_a_hit_turns_it_white() {
        let t = LIVE_DARK;
        let look = |lit, interaction| {
            let state = State {
                lit,
                ..State::default()
            };
            pad().look(&t, state, interaction)
        };
        let idle = look(Lit::Off, Interaction::Idle);
        assert_eq!((idle.fill, idle.ink), (t.pad_background, t.pad_name));
        assert_ne!(idle.accent, idle.fill, "a light along its top");
        // Held down after its flash, it is grey again under its name.
        assert_eq!(look(Lit::Off, Interaction::Pressed).fill, idle.fill);
        let hit = look(Lit::On, Interaction::Idle);
        assert_eq!((hit.fill, hit.ink), (t.pad_hit, t.control_on_foreground));
    }

    #[test]
    fn the_burst_stands_in_the_corner_of_a_whole_cell_and_half_way_down_a_wide_pad() {
        let burst = |shape, height| {
            let size = Size::new(110.0, height);
            let burst = Pad { size, shape }.burst(Rectangle::with_size(size));
            burst.map(|square| square.center())
        };
        let cell = Shape::Cell { name_room: 18.0 };
        let wide = Shape::Wide { name_room: 15.0 };
        let row = Shape::Row { number: 22.0 };
        assert_eq!(burst(cell, 61.0), Some(Point::new(96.0, 47.0)));
        assert_eq!(burst(wide, 30.0), Some(Point::new(96.0, 15.0)));
        assert_eq!(
            burst(cell, 126.0),
            Some(Point::new(55.0, 63.0)),
            "a tall pad"
        );
        assert_eq!(burst(row, 15.0), Some(Point::new(100.5, 7.5)));
        assert_eq!(burst(row, 38.0), Some(Point::new(99.5, 27.5)), "two lines");
        assert_eq!(burst(Shape::Cap, 16.0), None);
    }

    #[test]
    fn a_pad_in_a_list_lightens_under_the_pointer_and_lies_flat_where_it_sends_nothing() {
        let t = LIVE_DARK;
        for shape in [Shape::Row { number: 22.0 }, Shape::Cap] {
            let size = Size::new(228.0, 15.0);
            let pad = Pad { size, shape };
            let look = |state, interaction| pad.look(&t, state, interaction);
            let on = State::default();
            let idle = look(on, Interaction::Idle);
            assert_eq!((idle.fill, idle.ink), (t.pad_background, t.pad_name));
            assert_ne!(look(on, Interaction::Hovered).fill, idle.fill);
            let off = State {
                inactive: true,
                ..on
            };
            let flat = look(off, Interaction::Idle);
            assert_eq!(flat.accent, flat.fill, "no light along its top");
            assert_eq!(flat.ink, t.text_disabled);
            assert_eq!(look(off, Interaction::Hovered).fill, flat.fill);
            let lit = State { lit: Lit::On, ..on };
            assert_eq!(look(lit, Interaction::Hovered).fill, t.pad_hit);
        }
    }
}
