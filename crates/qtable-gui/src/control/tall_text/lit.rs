//! Parts of the text lit from outside, changed as often as the window is drawn.
//!
//! A part is lit without touching the text: a wash goes under its letters with the other quads, and where the
//! letters change colour they are hidden, in a second layer, under a piece of the very ground they stand on, and
//! drawn again there. So nothing is coloured, shaped or laid out anew but the few letters as they first light,
//! and with nothing lit there is no second layer. Drawn alone, the letters land on the same pixels (tried on both
//! renderers, 2027-01-01).
use super::draw::Look;
use super::held::FONT;
use crate::control::theme::blend;
use crate::style::detail::{TALL_TEXT_ROW, TALL_TEXT_SIZE};
use iced::advanced::Renderer as _;
use iced::advanced::graphics;
use iced::advanced::graphics::text::cosmic_text::{LayoutLine as Row, fontdb};
use iced::advanced::text::{self, Renderer as _};
use iced::{Color, Font, Pixels, Point, Rectangle, Renderer, Size, alignment, font};
use std::ops::Range;

/// A face this heavy or heavier is the semibold one: a machine's monospace may have only a bold.
const HEAVY: u16 = 600;

/// A part of a line, lit.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Lit {
    pub(crate) line: usize,
    pub(crate) bytes: Range<usize>,
    /// What lies under the letters, as strong as it is to be.
    pub(crate) wash: Option<Color>,
    /// What the letters turn to. Without one they keep their own colours.
    pub(crate) ink: Option<Color>,
    /// How far they have turned to it, from 0 to 1.
    pub(crate) level: f32,
}

/// Letters next to each other that look alike.
struct Run {
    bytes: Range<usize>,
    /// Their direction: one right to left where this is odd.
    level: u8,
    x: f32,
    right: f32,
    /// How far under the middle of a row of its own it would stand.
    rise: f32,
    face: fontdb::ID,
    font: Font,
    colour: Color,
}

impl Look<'_> {
    /// The lit parts that show, and where: one may be in several places.
    fn lit(&self) -> impl Iterator<Item = (&Lit, Rectangle)> {
        let sight = self.held.in_sight();
        let here = (self.lit.iter()).filter(move |lit| sight.contains(&lit.line));
        here.flat_map(move |lit| {
            let places = self.held.stretches(lit.line, &lit.bytes).into_iter();
            places.filter_map(move |at| {
                let part = self.page.part(self.held, lit.line, at.start, at.end)?;
                Some((lit, self.whole(part)))
            })
        })
    }

    pub(super) fn wash(&self, quads: &mut Vec<(Rectangle, Color)>) {
        quads.extend(self.lit().filter_map(|(lit, area)| Some((area, lit.wash?))));
    }

    /// Draws the letters that have turned to another ink over the page, `quads` being all that lies under them.
    pub(super) fn light(&self, renderer: &mut Renderer, quads: &[(Rectangle, Color)]) {
        let mut turned: Vec<_> = self
            .lit()
            .filter_map(|(lit, area)| Some((lit, area, lit.ink.filter(|_| lit.level > 0.0)?)))
            .collect();
        if turned.is_empty() {
            return;
        }
        let (view, corner) = (self.page.view, self.page.corner);
        renderer.with_layer(view, |renderer| {
            for (_, area, _) in &turned {
                let under = quads.iter().filter_map(|(quad, colour)| {
                    let part = quad.intersection(area)?;
                    Some((part, *colour))
                });
                for (part, colour) in under {
                    super::draw::quad(renderer, part, colour);
                }
            }
            // A part in several places is one part still, and its letters are drawn once.
            turned.dedup_by(|(a, ..), (b, ..)| std::ptr::eq(*a, *b));
            for (lit, _, ink) in turned {
                let line = self.held.line(lit.line);
                for run in self.runs(lit) {
                    let letters = text::Text {
                        content: line[run.bytes].to_owned(),
                        // No wider than it is: letters that run right to left stand flush with the right.
                        bounds: Size::new(run.right - run.x, TALL_TEXT_ROW),
                        size: Pixels(TALL_TEXT_SIZE),
                        line_height: text::LineHeight::Absolute(Pixels(TALL_TEXT_ROW)),
                        font: run.font,
                        align_x: text::Alignment::Left,
                        align_y: alignment::Vertical::Top,
                        shaping: text::Shaping::Advanced,
                        wrapping: text::Wrapping::None,
                    };
                    let at = Point::new(corner.x + run.x, self.top(lit.line, run.rise));
                    let colour = blend(run.colour, ink, lit.level);
                    renderer.fill_text(letters, at, colour, view);
                }
            }
        });
    }

    /// Where to draw letters alone that stand in `line`, `alone` being their own `Run::rise`. A row stands as its tallest
    /// faces ask, which may not be theirs, as beside Hebrew or an emoji; and both renderers round the page's top down
    /// and then how far under it the letters stand, so this is counted in their pixels.
    fn top(&self, line: usize, alone: f32) -> f32 {
        let scale = self.theme.pixels.scale();
        let middle = TALL_TEXT_ROW / 2.0;
        let together = self.held.row(line).map_or(alone, rise);
        let stands = ((self.held.y_of(line) + middle + together) * scale).round();
        let pixel =
            (self.page.corner.y * scale).trunc() + stands - ((middle + alone) * scale).round();
        // A little past it, or the sum could fall just short and be rounded to the one before.
        (pixel + 0.25_f32.copysign(pixel)) / scale
    }

    /// The letters of `lit`, cut where their colour or their face changes. The face is the one each was shaped in,
    /// which isn't always the one asked for: cosmic-text 0.15 shapes a word of plain letters in the face of its
    /// first, and takes `x   /` for one word.
    ///
    /// Letters come as they are seen, from left to right, so those of a right-to-left word come last byte first. A
    /// run is of one direction, or it would be laid out in another order when drawn alone.
    fn runs(&self, lit: &Lit) -> Vec<Run> {
        let mut runs: Vec<Run> = vec![];
        let Some(row) = self.held.row(lit.line) else {
            return runs;
        };
        let mut fonts = graphics::text::font_system()
            .write()
            .expect("the fonts are never left half written");
        let fonts = fonts.raw();
        let row_rise = rise(row);
        let here = |start, end| start >= lit.bytes.start && end <= lit.bytes.end;
        for glyph in row
            .glyphs
            .iter()
            .filter(|glyph| here(glyph.start, glyph.end))
        {
            let face = fonts.db().face(glyph.font_id);
            let font = Font {
                weight: if face.is_some_and(|face| face.weight.0 >= HEAVY) {
                    font::Weight::Semibold
                } else {
                    font::Weight::Normal
                },
                ..FONT
            };
            let own = glyph.color_opt.and_then(|own| {
                let drawn = [own.r(), own.g(), own.b(), own.a()];
                self.held.painter.ink(drawn)
            });
            let colour = own.unwrap_or(self.theme.control_foreground);
            let level = glyph.level.number();
            let goes_on = |last: &Run| {
                let bytes = &last.bytes;
                let next = if glyph.level.is_rtl() {
                    glyph.end == bytes.start
                } else {
                    glyph.start == bytes.end
                };
                // Or one more mark on the same letter.
                let same = bytes.start <= glyph.start && glyph.end <= bytes.end;
                (next || same)
                    && (last.level, last.face, last.colour) == (level, glyph.font_id, colour)
            };
            match runs.last_mut().filter(|last| goes_on(last)) {
                Some(last) => {
                    last.right = last.right.max(glyph.x + glyph.w);
                    last.bytes.start = last.bytes.start.min(glyph.start);
                    last.bytes.end = last.bytes.end.max(glyph.end);
                }
                None => {
                    let face = fonts.get_font(glyph.font_id, glyph.font_weight);
                    let rise = face.map_or(row_rise, |face| {
                        let face = face.metrics();
                        let (up, down) = (face.ascent, -face.descent);
                        let size = glyph.font_size / face.units_per_em as f32;
                        (up * size - down * size) / 2.0
                    });
                    runs.push(Run {
                        bytes: glyph.start..glyph.end,
                        level,
                        x: glyph.x,
                        right: glyph.x + glyph.w,
                        rise,
                        face: glyph.font_id,
                        font,
                        colour,
                    });
                }
            }
        }
        runs
    }
}

/// How far under the row's middle its letters stand.
fn rise(row: &Row) -> f32 {
    (row.max_ascent - row.max_descent) / 2.0
}
