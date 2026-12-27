//! A pad: a raised key that sends something once each time it is hit (decided 2026-12-23). It holds
//! no state, so it never takes the accent: it is lighter than the body it stands on, wears a burst,
//! and flashes white when its hit is taken. Its owner lays a name over it.
use super::canvas::Hosted;
use super::help;
use super::kinds::REFUSED_FRAME;
use super::widgets::{ControlMessage, Controls};
use super::{Control, ControlKind, Interaction, Look, SizeRole, State, Theme};
use crate::control::pixels::{Canvas, Frame};
use crate::control_focus::ControlKey;
use crate::style::detail;
use iced::widget::canvas::Path;
use iced::{Element, Point, Rectangle, Size};

/// What a listed pad's ground keeps on a device that is off.
const OFF_ALPHA: f32 = 0.4;

/// The side of the burst, the same on every pad with a name laid over it (decided 2026-12-27).
const BURST: f32 = 12.0;
/// From the burst to the pad's right edge, as far as the name is from its left.
const BURST_INSET: f32 = detail::CONTROL_GAP;
/// The width at a pad's right that its burst takes. A name laid over the pad ends before it.
pub(crate) const BURST_ROOM: f32 = BURST + BURST_INSET;
/// How far down a cell the middle of its title row is, where the burst stands.
const TITLE_MIDDLE: f32 = detail::DEVICE_CELL_EDGE + detail::DEVICE_CELL_STRIP / 2.0;

pub(crate) struct Pad {
    pub size: Size,
    pub shape: Shape,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Shape {
    /// A cell of its own, with the cell's corners. Its burst stands at the right of its title row. A name
    /// laid over it keeps `name_room` at the top, which Map Mode's colour leaves clear.
    Cell { name_room: f32 },
    /// Inside a cell: square. A name keeps `name_room` as on a cell, and the burst stands at the right of
    /// the name's line, whose middle is `name_middle` down.
    Wide { name_room: f32, name_middle: f32 },
    /// A row of a list (decided 2026-12-23), with its number in the first `number` of its width, the part
    /// Map Mode's colour covers. Its burst is smaller, at the right of its first line.
    Row { number: f32 },
    /// A row's number alone, while its text is there to type in. It has no burst.
    Cap,
}

/// The burst of a list's row, and what it keeps clear at the right.
const ROW_BURST: f32 = 9.0;
const ROW_BURST_INSET: f32 = 5.0;
/// The least height of a row with room for two lines.
pub(crate) const TALL_ROW: f32 = 28.0;
/// The width at a row's right that its burst takes, from what is written beside it.
pub(crate) const ROW_BURST_ROOM: f32 = ROW_BURST + ROW_BURST_INSET + 4.0;

/// How far down a row `height` tall its first line starts: two lines stand half way down a tall row, and
/// a lone one where the first of two would.
pub(crate) fn first_line(height: f32) -> f32 {
    let lines = if height >= TALL_ROW { 2.0 } else { 1.0 };
    (height - lines * detail::DEVICE_LABEL_ROW) / 2.0
}

impl Pad {
    /// A pad in a list, which stands close to others: raised by a light and a shadow, with no frame.
    fn listed(&self) -> bool {
        matches!(self.shape, Shape::Row { .. } | Shape::Cap)
    }

    fn burst(&self, bounds: Rectangle) -> Option<Rectangle> {
        let (side, inset, middle) = match self.shape {
            Shape::Cell { .. } => (BURST, BURST_INSET, TITLE_MIDDLE),
            Shape::Wide { name_middle, .. } => (BURST, BURST_INSET, name_middle),
            Shape::Row { .. } => {
                let middle = first_line(bounds.height) + detail::DEVICE_LABEL_ROW / 2.0;
                (ROW_BURST, ROW_BURST_INSET, middle)
            }
            Shape::Cap => return None,
        };
        let x = bounds.x + bounds.width - inset - side;
        let at = Point::new(x, bounds.y + middle - side / 2.0);
        Some(Rectangle::new(at, Size::new(side, side)))
    }

    /// What Map Mode's colour covers: the pad but for the words on it.
    fn mapped(&self) -> Rectangle {
        let Size { width, height } = self.size;
        match self.shape {
            Shape::Cell { name_room } | Shape::Wide { name_room, .. } => Rectangle::new(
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
                frame: theme.alert_ink,
                accent: theme.alert_ink,
                ..self.look(theme, valid, interaction)
            };
        }
        if self.listed() && !hit {
            let faint = |colour| super::theme::faded(colour, OFF_ALPHA);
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
                theme.pad_hit_ink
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
            let pixels = frame.pixels();
            // The light above and the shadow below in one ink are an outline, which has sides too.
            let outlined = look.accent == look.frame;
            let edge = pixels.line(if outlined { REFUSED_FRAME } else { 1.0 });
            let whole = pixels.area(bounds);
            let line = |y: f32, height: f32, ink| {
                let at = Point::new(whole.x, whole.y + y);
                (at, Size::new(whole.width, height), ink)
            };
            for (at, size, ink) in [
                line(0.0, edge, look.accent),
                line(edge, whole.height - 2.0 * edge, look.fill),
                line(whole.height - edge, edge, look.frame),
            ] {
                frame.fill_rectangle(at, size, ink);
            }
            if outlined {
                for x in [whole.x, whole.x + whole.width - edge] {
                    let side = Size::new(edge, whole.height);
                    frame.fill_rectangle(Point::new(x, whole.y), side, look.frame);
                }
            }
            if let Some(square) = self.burst(bounds) {
                burst(frame, square, look.ink);
            }
            return;
        }
        let radius = if matches!(self.shape, Shape::Cell { .. }) {
            detail::CORNER_CELL
        } else {
            0.0
        };
        frame.fill_rounded(bounds, radius, look.frame);
        let plate = frame.pixels().inside(bounds, 1.0);
        frame.fill_rounded(plate, (radius - 1.0).max(0.0), look.fill);
        // The light along its top edge, which raises it.
        let light = Point::new(plate.x + radius, plate.y);
        let along = plate.width - 2.0 * radius;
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
        let widget = Canvas::new(
            self.theme.pixels,
            Hosted {
                control,
                theme: self.theme,
                on_press: on_press.clone(),
                on_secondary: None,
            },
        )
        .width(size.width)
        .height(size.height);
        let subject = self.subject.cloned();
        let widget = help::widget_declaring(widget, identity, subject, mapped, M::info);
        let (enabled, invalid) = (state.enabled, state.invalid);
        match on_press {
            Some(hit) => self.wrap_enter(id, state, widget, hit),
            None => self
                .outlines()
                .wrap(id, enabled, invalid, widget, M::focused),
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
    fn the_burst_stands_at_the_right_of_the_names_line_at_one_size() {
        // Its middle, from the pad's right edge and its top.
        let burst = |shape, width, height, side| {
            let size = Size::new(width, height);
            let square = Pad { size, shape }.burst(Rectangle::new(Point::new(40.0, 20.0), size))?;
            assert_eq!(square.size(), Size::new(side, side));
            let middle = square.center();
            Some((40.0 + width - middle.x, middle.y - 20.0))
        };
        let cell = Shape::Cell { name_room: 18.0 };
        for (width, height) in [(118.0, 61.0), (118.0, 126.0), (126.0, 126.0)] {
            assert_eq!(burst(cell, width, height, 12.0), Some((10.0, 10.0)));
        }
        let wide = |name_middle| Shape::Wide {
            name_room: 18.0,
            name_middle,
        };
        assert_eq!(burst(wide(10.0), 110.0, 95.0, 12.0), Some((10.0, 10.0)));
        assert_eq!(burst(wide(15.0), 110.0, 30.0, 12.0), Some((10.0, 15.0)));
        let row = Shape::Row { number: 22.0 };
        assert_eq!(burst(row, 228.0, 15.0, 9.0), Some((9.5, 7.5)));
        assert_eq!(burst(row, 228.0, 38.0, 9.0), Some((9.5, 12.0)), "two lines");
        assert_eq!(burst(Shape::Cap, 22.0, 16.0, 9.0), None);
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

    #[test]
    fn what_is_written_on_a_pad_turns_with_its_flash_in_both_themes() {
        let size = Size::new(60.0, 22.0);
        for theme in [LIVE_DARK, super::super::LIVE_LIGHT] {
            for shape in [Shape::Row { number: 22.0 }, Shape::Cap] {
                let lit = State {
                    lit: Lit::On,
                    ..State::default()
                };
                let look = Pad { size, shape }.look(&theme, lit, Interaction::Idle);
                assert_eq!((look.fill, look.ink), (theme.pad_hit, theme.pad_hit_ink));
            }
        }
    }
}
