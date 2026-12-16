//! The path read-out: a composed OSC message drawn as flat text, with no field well, so it
//! reads as something sent rather than something to type. The address keeps the path fields'
//! inks (older Paths dim, the parent piece mid, its own piece bright), and the values follow
//! in their own inks. It takes no focus or input, only hover for the Info View.
//!
//! When the line runs short, whole leading Paths give way to a dim `...` first, as in a path
//! field, so the lane's own piece and its values stay readable; only then does the end cut
//! with an ellipsis. Any row can place it: the clip editor's Message row draws one, and the
//! end of the Envelopes chooser row draws another. A read-out that is its row's lowest-priority
//! element (`Short::GiveWay`) never cuts its end: below its shortest whole form it draws
//! nothing, as Live hides a whole element rather than clip it when space runs out.
use super::path_field::{Ownership, Para, Segment, measure, paragraph, shown_spans};
use super::{ControlKind, Interaction, Look, SizeRole, State, Theme};
use iced::advanced::text::Paragraph as _;
use iced::advanced::widget::Tree;
use iced::advanced::{Layout, Widget, layout, renderer};
use iced::{Color, Element, Length, Pixels, Rectangle, Renderer, Size, mouse};

/// How a value reads beside the address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ink {
    /// A value that is sent: bright, as the lane's own piece.
    Value,
    /// A name standing in for a value, or a value the line only reports: dim.
    Dim,
    /// The argument an envelope drives, named while no point gives it a value: automation red.
    Automation,
}

impl Ink {
    pub(crate) fn colour(self, theme: &Theme, enabled: bool) -> Color {
        match (self, enabled) {
            (Self::Value, true) => theme.control_foreground,
            (Self::Automation, true) => theme.automation_color,
            (Self::Automation, false) => theme.automation_disabled,
            (Self::Dim, _) | (Self::Value, false) => theme.text_disabled,
        }
    }
}

/// What a read-out does when the width it is given runs short of its shortest whole form
/// (`...`, the own piece, the values and the `+N`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Short {
    /// Cut the end with an ellipsis: the read-out holds its row (the Message row).
    Cut,
    /// Draw nothing: the read-out is its row's lowest-priority element and gives way whole
    /// (the end of the Envelopes chooser row).
    GiveWay,
}

/// A composed message to read, not type: the address as path segments, the values, and the
/// count of further destinations (`+1`, dim, at the end).
pub(crate) struct PathReadout<S> {
    pub address: Vec<Segment>,
    pub values: Vec<(String, Ink)>,
    pub more: usize,
    pub short: Short,
    /// What the read-out reports while the pointer rests on it; the panel chooses the type.
    pub subject: S,
}

impl<S> ControlKind for PathReadout<S> {
    /// Flat: no fill and no frame, only the ink of its text.
    fn look(&self, theme: &Theme, state: State, _: Interaction) -> Look {
        Look {
            fill: Color::TRANSPARENT,
            ink: if state.enabled {
                theme.control_foreground
            } else {
                theme.text_disabled
            },
            frame: Color::TRANSPARENT,
            accent: theme.chosen_default,
        }
    }

    fn role(&self) -> SizeRole {
        SizeRole::Fill
    }
}

/// One line of inked spans that fits the width it is given (see the module's note).
pub(crate) struct SpanLine {
    address: Vec<Segment>,
    /// The values and the `+N`, each with its leading space.
    tail: Vec<(String, Color)>,
    short: Short,
    size: Pixels,
    theme: Theme,
    enabled: bool,
    shown: Vec<(Para, Color)>,
}

/// The ellipsis a cut end takes.
const CUT: &str = "…";
/// The lead before the text, as a path field's text sits (its 1 px frame and 4 px lead), so nothing
/// shifts when a row swaps one for the other. Part of the line, so a line that gave way has none.
const INSET: f32 = 5.0;

impl SpanLine {
    pub(crate) fn new<S>(kind: &PathReadout<S>, size: u32, theme: Theme, enabled: bool) -> Self {
        let mut tail: Vec<(String, Color)> = kind
            .values
            .iter()
            .map(|(value, ink)| (format!(" {value}"), ink.colour(&theme, enabled)))
            .collect();
        if kind.more > 0 {
            tail.push((format!(" +{}", kind.more), Ink::Dim.colour(&theme, enabled)));
        }
        Self {
            address: kind.address.clone(),
            tail,
            short: kind.short,
            size: Pixels(size as f32),
            theme,
            enabled,
            shown: Vec::new(),
        }
    }

    /// The spans as they fit `budget`: the whole line; else the leading Paths shortened from
    /// the left; else `...` for them and the rest cut at its end, or nothing at all when the
    /// read-out gives way.
    pub(crate) fn spans(&self, budget: f32) -> Vec<(String, Color)> {
        let width = |s: &str| measure(s, self.size);
        let ink = |ownership: Ownership| ownership.ink(&self.theme, self.enabled);
        // The lane's own piece and what follows it are kept whole as long as they can be.
        let split = self
            .address
            .iter()
            .position(|s| s.ownership == Ownership::Own)
            .unwrap_or(self.address.len());
        let (paths, own) = self.address.split_at(split);
        let rest: Vec<(String, Color)> = own
            .iter()
            .map(|s| (s.path.clone(), ink(s.ownership)))
            .chain(self.tail.iter().cloned())
            .collect();
        let rest_width: f32 = rest.iter().map(|(s, _)| width(s)).sum();
        let dots = width("...");
        let least = rest_width + if paths.is_empty() { 0.0 } else { dots };
        if self.short == Short::GiveWay && budget < least {
            return Vec::new();
        }
        let paths: Vec<(String, Color)> = if paths.is_empty() {
            Vec::new()
        } else if budget - rest_width >= dots {
            shown_spans(paths, budget - rest_width, self.size)
                .into_iter()
                .map(|(text, ownership)| (text, ink(ownership)))
                .collect()
        } else if budget >= dots {
            vec![("...".to_owned(), ink(Ownership::Inherited))]
        } else {
            Vec::new()
        };
        let mut left = budget - paths.iter().map(|(s, _)| width(s)).sum::<f32>();
        let mut spans = paths;
        for (text, colour) in rest {
            let w = width(&text);
            if w <= left {
                left -= w;
                spans.push((text, colour));
                continue;
            }
            // Cut this span where it and the ellipsis still fit, and stop.
            let mut cut = text;
            while !cut.is_empty() && width(&format!("{cut}{CUT}")) > left {
                cut.pop();
            }
            if width(&format!("{cut}{CUT}")) <= left {
                spans.push((format!("{cut}{CUT}"), colour));
            }
            break;
        }
        spans
    }
}

impl<M> Widget<M, iced::Theme, Renderer> for SpanLine {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.shown = self
            .spans(limits.max().width - INSET)
            .into_iter()
            .filter(|(text, _)| !text.is_empty())
            .map(|(text, colour)| (paragraph(&text, self.size, Size::INFINITE), colour))
            .collect();
        let text: f32 = self.shown.iter().map(|(p, _)| p.min_bounds().width).sum();
        // A line that gave way has no width at all, inset included, so it leaves nothing to hover.
        let width = if self.shown.is_empty() {
            0.0
        } else {
            INSET + text
        };
        let height = iced::widget::text::LineHeight::default()
            .to_absolute(self.size)
            .0;
        layout::Node::new(Size::new(width.ceil().min(limits.max().width), height))
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::text::Renderer as _;
        let bounds = layout.bounds();
        let mut x = bounds.x + INSET;
        for (paragraph, colour) in &self.shown {
            let anchor = Rectangle { x, ..bounds }.anchor(
                paragraph.min_bounds(),
                paragraph.align_x(),
                iced::alignment::Vertical::Center,
            );
            renderer.fill_paragraph(paragraph, anchor, *colour, *viewport);
            x += paragraph.min_bounds().width;
        }
    }
}

impl<'a, M: 'a> From<SpanLine> for Element<'a, M> {
    fn from(widget: SpanLine) -> Self {
        Element::new(widget)
    }
}

#[cfg(test)]
mod tests;
