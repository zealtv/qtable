//! The letters' own colours, by what the one who lends the text says of each line.
//!
//! iced colours a text from the first line that changed to the last in sight, and no line again until it or one
//! above it changes. Setting a line's colours shapes it anew, so what changes from frame to frame isn't done here
//! but in `draw`, over the letters.
use super::held::{FONT, Held};
use iced::advanced::text::editor::Editor as _;
use iced::advanced::text::highlighter::{Format, Highlighter};
use iced::{Color, Font, font};
use std::ops::Range;

/// The parts of one line that have a colour of their own, each with a kind: its place among the inks. It is told how
/// many bytes of white space every line of the text opens with.
pub(crate) type Colour = fn(&str, usize) -> Vec<(Range<usize>, u8)>;

/// How the letters of one kind look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ink {
    pub(crate) colour: Color,
    pub(crate) weight: font::Weight,
}

/// How far the colouring has got.
#[derive(Default)]
pub(super) struct Painter {
    colour: Option<Colour>,
    inks: Vec<Ink>,
    edge: usize,
    /// The first line not coloured yet.
    at: usize,
}

impl Painter {
    /// The ink whose letters the editor draws as `drawn`: it keeps a colour by its bytes.
    pub(super) fn ink(&self, drawn: [u8; 4]) -> Option<Color> {
        let mut inks = self.inks.iter().map(|ink| ink.colour);
        inks.find(|ink| ink.into_rgba8() == drawn)
    }
}

impl Highlighter for Painter {
    type Settings = ();
    type Highlight = u8;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, u8)>;

    fn new((): &()) -> Self {
        Self::default()
    }
    fn update(&mut self, (): &()) {}
    fn change_line(&mut self, line: usize) {
        self.at = self.at.min(line);
    }
    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        self.at += 1;
        let parts = self.colour.map(|colour| colour(line, self.edge));
        parts.unwrap_or_default().into_iter()
    }
    fn current_line(&self) -> usize {
        self.at
    }
}

impl Held {
    /// Colours the lines in sight that aren't yet. Other inks, as of another theme, and another `edge` colour them all
    /// again.
    pub(super) fn paint(&mut self, colour: Option<Colour>, edge: usize, inks: &[Ink]) {
        let painter = &mut self.painter;
        painter.colour = colour;
        if painter.inks != inks {
            painter.inks = inks.to_vec();
            painter.at = 0;
        }
        if painter.edge != edge {
            painter.edge = edge;
            painter.at = 0;
        }
        if colour.is_none() || painter.at >= self.in_sight().end {
            return;
        }
        self.editor.highlight(FONT, &mut self.painter, |kind| {
            let ink = inks.get(usize::from(*kind));
            Format {
                color: ink.map(|ink| ink.colour),
                font: ink.map(|ink| Font {
                    weight: ink.weight,
                    ..FONT
                }),
            }
        });
    }
}
