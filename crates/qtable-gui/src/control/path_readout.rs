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
//!
//! A read-out may also stand each value in a box of its own (`Boxed`), after the name of what
//! sends the message and the word `sends`, with what fills a value named before it in its box. Short
//! of room, that one gives up a note first (a shorter form of it before it goes), then the name, then
//! the front of the address; the boxes stay, and so does the word unless it is to go first (`Sends`).
//!
//! While the values change the line stands still: each value keeps the room it can need (`steady::Room`), an
//! address with a value in it the room of its widest, and what gives way is decided by those rooms and not by
//! what the values read now.
use super::measure::{Face, Para, shaped_kept};
use super::path_field::{Ownership, Segment, measure_kept, steady_spans};
use super::steady::{self, DECIMALS, LEAST_DECIMALS, Laid, Room};
use super::{ControlKind, Interaction, Look, SizeRole, State, Theme};
use iced::advanced::widget::Tree;
use iced::advanced::{Layout, Widget, layout, renderer};
use iced::{Color, Element, Length, Pixels, Point, Rectangle, Renderer, Size, mouse};

/// How a value reads beside the address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ink {
    /// A value that is sent: bright, as the lane's own piece.
    Value,
    /// A name standing in for a value, or a value the line only reports: dim.
    Dim,
    /// What a moving point fills, by name: bright, after a dot in the points' ink.
    Point,
    /// The argument an envelope drives, named while no point gives it a value: automation red.
    Automation,
}

impl Ink {
    pub(crate) fn colour(self, theme: &Theme, enabled: bool) -> Color {
        match (self, enabled) {
            (Self::Value | Self::Point, true) => theme.control_foreground,
            (Self::Automation, true) => theme.automation_ink,
            (Self::Automation, false) => theme.automation_disabled,
            (Self::Dim, _) | (Self::Value | Self::Point, false) => theme.text_disabled,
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

/// One value of the message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReadValue {
    pub text: String,
    pub ink: Ink,
    /// What fills the value, named before it in its box. A line without boxes leaves it out.
    pub from: Option<String>,
    /// The room it keeps while it changes.
    pub room: Room,
}

impl From<(String, Ink)> for ReadValue {
    fn from((text, ink): (String, Ink)) -> Self {
        Self {
            text,
            ink,
            from: None,
            room: Room::Own,
        }
    }
}

/// What a read-out with a box per value holds besides the message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Boxed {
    /// The name of what sends the message, before the address.
    pub name: Option<String>,
    /// Whether the word `sends` leads into the message, after any name: on the line at the foot of a
    /// device, which says what goes out and not what went (decided 2026-12-23).
    pub sends: Sends,
    /// Words after the values.
    pub note: Option<Note>,
    /// Whether the name outlasts the front of the address, down to its last part: a row's number, which
    /// takes little room.
    pub keeps_name: bool,
}

/// Whether the word `sends` stands in a line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Sends {
    #[default]
    Never,
    /// As long as any of the message does.
    Always,
    /// Until the line is short of room: it goes after the name, before any of the address.
    WithRoom,
}

/// Words after the values, or none of them where they don't fit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Note {
    /// Right after the last value, bright.
    Next(String),
    /// At the line's right end, in the ink of a parent, whole or else in its shorter form. The line then
    /// fills the width it is given.
    End {
        whole: String,
        short: String,
        /// Each as its numbers make it widest: one that doesn't fit then isn't shown at all.
        widest: [String; 2],
    },
}

#[cfg(test)]
impl Note {
    /// How it reads with room to spare.
    pub(crate) fn whole(self) -> String {
        match self {
            Self::Next(text) | Self::End { whole: text, .. } => text,
        }
    }
}

/// A composed message to read, not type: the address as path segments, the values, and the
/// count of further destinations (`+1`, dim, at the end).
pub(crate) struct PathReadout<S> {
    pub address: Vec<Segment>,
    pub values: Vec<ReadValue>,
    pub more: usize,
    /// What follows the values, dim and in no box: how many more lines a block has. Empty for none.
    pub lines: String,
    pub short: Short,
    /// A box per value, or None for flat text. Boxes hold their row (`Short::Cut`).
    pub boxed: Option<Boxed>,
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
    /// The values and the `+N`, each to stand a space after what is before it.
    tail: Vec<ReadValue>,
    short: Short,
    /// A box per value, with the values they hold; `tail` is then empty.
    boxed: Option<(Boxed, Vec<ReadValue>, Vec<String>)>,
    size: Pixels,
    theme: Theme,
    enabled: bool,
    /// Each text with its place from the line's left, and each box's place and width.
    shown: Vec<(Para, Color, f32)>,
    boxes: Vec<(f32, f32)>,
    /// Each dot's place.
    dots: Vec<f32>,
}

/// One text of a line, and how it stands after the one before it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Piece {
    pub(crate) text: String,
    pub(crate) colour: Color,
    /// The room its text keeps.
    room: Room,
    /// What is left of that room, where the line cuts it.
    cut: Option<f32>,
    /// The gap before it.
    before: f32,
    /// The room it leaves after it: an address that reads wider with other values in it.
    after: f32,
    /// It is the first or the last text of a value's box.
    opens: bool,
    closes: bool,
    /// A dot in the points' ink stands before its text.
    dot: bool,
    /// It stands at the line's right end.
    at_end: bool,
}

impl Piece {
    fn new(text: impl Into<String>, colour: Color, before: f32) -> Self {
        Self {
            text: text.into(),
            colour,
            room: Room::Own,
            cut: None,
            before,
            after: 0.0,
            opens: false,
            closes: false,
            dot: false,
            at_end: false,
        }
    }

    /// The width it takes besides its text's own.
    fn around(&self) -> f32 {
        let edges = u8::from(self.opens) + u8::from(self.closes);
        self.before + self.after + f32::from(edges) * BOX_PADDING + self.dotted()
    }

    /// Its text in its room.
    fn laid(&self, size: Pixels) -> Laid {
        let face = Face::value(size);
        match self.cut {
            Some(width) => self.room.lay_cut(&self.text, width, face),
            None => self.room.lay(&self.text, face),
        }
    }

    /// The width it takes, all told.
    fn width(&self, size: Pixels) -> f32 {
        let text = match (&self.room, self.cut) {
            (Room::Own, _) => measure_kept(&self.text, size),
            (_, Some(width)) => width,
            _ => self.laid(size).width,
        };
        text + self.around()
    }

    /// The room its dot takes, before the text.
    fn dotted(&self) -> f32 {
        if self.dot { DOT + FROM_GAP } else { 0.0 }
    }
}

/// The ellipsis a cut end takes.
const CUT: &str = "…";
/// The lead before the text, as a path field's text sits (its 1 px frame and 4 px lead), so nothing
/// shifts when a row swaps one for the other. Part of the line, so a line that gave way has none.
const INSET: f32 = 5.0;
/// The word that leads into a message, dim.
const SENDS: &str = "sends";
/// Between the name, the address, the boxes and the note of a line with boxes.
const NAME_GAP: f32 = 8.0;
const BOX_GAP: f32 = 5.0;
/// Inside a box: at each end, and between what fills the value and the value.
const BOX_PADDING: f32 = 5.0;
const FROM_GAP: f32 = 4.0;
const BOX_HEIGHT: f32 = 14.0;
/// The dot of a value that a moving point fills.
const DOT: f32 = 4.0;

impl SpanLine {
    pub(crate) fn new<S>(kind: &PathReadout<S>, size: u32, theme: Theme, enabled: bool) -> Self {
        let more = (kind.more > 0).then(|| format!("+{}", kind.more));
        let lines = Some(kind.lines.clone()).filter(|lines| !lines.is_empty());
        let after: Vec<String> = lines.into_iter().chain(more).collect();
        let boxed = kind
            .boxed
            .clone()
            .map(|boxed| (boxed, kind.values.clone(), after.clone()));
        let mut tail = Vec::new();
        if boxed.is_none() {
            tail.clone_from(&kind.values);
            tail.extend(after.into_iter().map(|text| (text, Ink::Dim).into()));
        }
        Self {
            address: kind.address.clone(),
            tail,
            short: kind.short,
            boxed,
            size: Pixels(size as f32),
            theme,
            enabled,
            shown: Vec::new(),
            boxes: Vec::new(),
            dots: Vec::new(),
        }
    }

    /// The line's texts as they fit `budget`, with or without boxes.
    pub(crate) fn pieces(&self, budget: f32) -> Vec<Piece> {
        match &self.boxed {
            Some((boxed, values, after)) => self.boxed_pieces(boxed, values, after, budget),
            None => self.flat_pieces(budget),
        }
    }

    /// The boxes and all that fits `budget` beside them. What is to outlast the front of the address (`sends`
    /// always, or a kept name) takes its room first, then the address, and then `sends`, the name and the note
    /// each stand only beside all before them. So the note goes first and the address's front last. Boxes that
    /// don't fit alone have their numbers rounded to fewer decimals, and are then cut at their end.
    fn boxed_pieces(
        &self,
        boxed: &Boxed,
        values: &[ReadValue],
        after: &[String],
        budget: f32,
    ) -> Vec<Piece> {
        let text = |s: &str| measure_kept(s, self.size);
        let width = |pieces: &[Piece]| -> f32 { pieces.iter().map(|p| p.width(self.size)).sum() };
        let ink = |ink: Ink| ink.colour(&self.theme, self.enabled);
        let whole = Ink::Value;
        let mut tail: Vec<Piece> = Vec::new();
        for value in values {
            let mut last = Piece::new(value.text.as_str(), ink(value.ink), BOX_GAP);
            if let Some(from) = &value.from {
                let colour = Ownership::Parent.ink(&self.theme, self.enabled);
                tail.push(Piece {
                    opens: true,
                    ..Piece::new(from.as_str(), colour, BOX_GAP)
                });
                last.before = FROM_GAP;
            } else {
                last.opens = true;
            }
            last.closes = true;
            last.room = value.room.clone();
            last.dot = value.ink == Ink::Point;
            tail.push(last);
        }
        let after = after.iter();
        tail.extend(after.map(|text| Piece::new(text.as_str(), ink(Ink::Dim), BOX_GAP)));
        let taken = if boxed.sends == Sends::Always {
            text(SENDS) + BOX_GAP
        } else {
            0.0
        };
        // Too short for every box: all the numbers give up decimals before a box is cut.
        for most in (LEAST_DECIMALS..DECIMALS).rev() {
            if width(&tail) + taken <= budget {
                break;
            }
            for piece in &mut tail {
                piece.room = piece.room.with_decimals(most);
            }
        }
        // Each text is measured once where all fits, since a line is laid out on every frame.
        let spans = |room: f32| self.address_pieces(&self.address, room);
        let mut head = spans(f32::INFINITY);
        let full = width(&head);
        let mut room = budget - width(&tail);

        // Each part with the room it takes and the gap after it.
        let part = |s: &str, ink: Color, gap: f32| (text(s) + gap, gap, Piece::new(s, ink, 0.0));
        let sends = (boxed.sends != Sends::Never).then(|| part(SENDS, ink(Ink::Dim), BOX_GAP));
        let name = (boxed.name.as_deref()).map(|name| part(name, ink(whole), NAME_GAP));
        let mut waiting = [sends, name];
        let mut stand = [None, None];
        if boxed.sends == Sends::Always {
            stand[0] = waiting[0].take();
            room -= stand[0].as_ref().map_or(0.0, |(width, ..)| *width);
        }
        if boxed.keeps_name {
            // `...` alone, or more than there is room for, tells less than the address without the name.
            let beside = |left: f32| full <= left || spans(left).len() > 1;
            stand[1] = waiting[1].take_if(|(width, ..)| beside(room - *width));
            room -= stand[1].as_ref().map_or(0.0, |(width, ..)| *width);
        }
        let fits = full <= room;
        if fits {
            room -= full;
        } else if room >= text("...") {
            head = spans(room);
        } else {
            head = Vec::new();
        }
        let mut all = fits;
        for (waiting, stand) in waiting.iter_mut().zip(&mut stand) {
            if let Some(part) = waiting.take_if(|(width, ..)| all && *width <= room) {
                room -= part.0;
                *stand = Some(part);
            }
            all &= waiting.is_none();
        }
        for (_, gap, piece) in stand.into_iter().flatten() {
            if let Some(first) = head.first_mut().or(tail.first_mut()) {
                first.before = gap;
            }
            head.insert(0, piece);
        }
        if all {
            let parent = Ownership::Parent.ink(&self.theme, self.enabled);
            let forms = match &boxed.note {
                Some(Note::Next(text)) => vec![Piece::new(text.as_str(), ink(whole), NAME_GAP)],
                Some(Note::End {
                    whole,
                    short,
                    widest: [widest, shortest],
                }) => [(whole, widest), (short, shortest)]
                    .map(|(form, widest)| Piece {
                        at_end: true,
                        room: Room::Widest(vec![widest.clone()]),
                        ..Piece::new(form.as_str(), parent, NAME_GAP)
                    })
                    .into(),
                None => Vec::new(),
            };
            let fits = |n: &Piece| n.width(self.size) <= room;
            tail.extend(forms.into_iter().find(fits));
        }
        let mut pieces = head;
        pieces.extend(tail);
        if let Some(first) = pieces.first_mut() {
            first.before = 0.0;
        }
        if fits {
            pieces
        } else {
            self.cut(pieces, budget)
        }
    }

    /// `segments` as they fit `room`, with what they would take more at their widest after the last.
    fn address_pieces(&self, segments: &[Segment], room: f32) -> Vec<Piece> {
        let (spans, widest) = steady_spans(segments, room, self.size);
        let ink = |ownership: Ownership| ownership.ink(&self.theme, self.enabled);
        let mut pieces: Vec<Piece> = (spans.into_iter())
            .map(|(text, ownership)| Piece::new(text, ink(ownership), 0.0))
            .collect();
        let now: f32 = pieces.iter().map(|p| p.width(self.size)).sum();
        if let Some(last) = pieces.last_mut() {
            last.after = (widest - now).max(0.0);
        }
        pieces
    }

    /// `pieces` as far as they fit `budget`, the last one cut with an ellipsis.
    fn cut(&self, pieces: Vec<Piece>, budget: f32) -> Vec<Piece> {
        let text = |s: &str| measure_kept(s, self.size);
        let mut left = budget;
        let mut shown = Vec::new();
        for mut piece in pieces {
            let width = piece.width(self.size);
            if width <= left {
                left -= width;
                shown.push(piece);
                continue;
            }
            // Cut here, closing the box it stands in.
            let boxed = piece.opens || shown.last().is_some_and(|p: &Piece| p.opens && !p.closes);
            piece.closes = boxed;
            piece.after = 0.0;
            let mut room = left - piece.around();
            if !boxed && room < text(CUT) {
                // The ellipsis may stand in the gap.
                room += piece.before;
                piece.before = 0.0;
            }
            if piece.room != Room::Own && room >= text(CUT) {
                piece.cut = Some(room);
                shown.push(piece);
                break;
            }
            // The longest start that fits, or none at all beside the ellipsis, by bisection.
            let ends = piece.text.char_indices().map(|(at, c)| at + c.len_utf8());
            let ends: Vec<usize> = std::iter::once(0).chain(ends).collect();
            let fits = |end: &usize| text(&format!("{}{CUT}", &piece.text[..*end])) <= room;
            let fit = ends.partition_point(fits);
            if let Some(last) = fit.checked_sub(1) {
                piece.text.truncate(ends[last]);
                piece.text.push_str(CUT);
                shown.push(piece);
            } else if let Some(open) = shown.last_mut().filter(|p| p.opens && !p.closes) {
                // What fills the value stood alone in the box: it goes too.
                debug_assert!(boxed && !open.text.is_empty());
                shown.pop();
            }
            break;
        }
        shown
    }

    /// The line without boxes as it fits `budget`: whole; else the leading Paths shortened from
    /// the left; else `...` for them and the rest cut at its end, or nothing at all when the
    /// read-out gives way.
    fn flat_pieces(&self, budget: f32) -> Vec<Piece> {
        let ink = |ownership: Ownership| ownership.ink(&self.theme, self.enabled);
        // The lane's own piece and what follows it are kept whole as long as they can be.
        let split = self
            .address
            .iter()
            .position(|s| s.ownership == Ownership::Own)
            .unwrap_or(self.address.len());
        let (paths, own) = self.address.split_at(split);
        let space = measure_kept(" ", self.size);
        let value = |value: &ReadValue| Piece {
            room: value.room.clone(),
            ..Piece::new(
                value.text.as_str(),
                value.ink.colour(&self.theme, self.enabled),
                space,
            )
        };
        let rest: Vec<Piece> = own
            .iter()
            .map(|s| Piece::new(s.path.as_str(), ink(s.ownership), 0.0))
            .chain(self.tail.iter().map(value))
            .collect();
        let rest_width: f32 = rest.iter().map(|p| p.width(self.size)).sum();
        let dots = measure_kept("...", self.size);
        let least = rest_width + if paths.is_empty() { 0.0 } else { dots };
        if self.short == Short::GiveWay && budget < least {
            return Vec::new();
        }
        let mut pieces = if paths.is_empty() {
            Vec::new()
        } else if budget - rest_width >= dots {
            self.address_pieces(paths, budget - rest_width)
        } else if budget >= dots {
            vec![Piece::new("...", ink(Ownership::Inherited), 0.0)]
        } else {
            Vec::new()
        };
        pieces.extend(rest);
        self.cut(pieces, budget)
    }

    /// The texts of `flat_pieces`, each value after its space.
    #[cfg(test)]
    pub(crate) fn spans(&self, budget: f32) -> Vec<(String, Color)> {
        let text = |piece: Piece| {
            let space = if piece.before > 0.0 { " " } else { "" };
            (format!("{space}{}", piece.text), piece.colour)
        };
        self.flat_pieces(budget).into_iter().map(text).collect()
    }
}

/// Where each box stands and how wide it is, then where each text outside them does, dots included.
#[cfg(test)]
#[derive(Clone, Debug)]
pub(crate) struct Places {
    pub boxes: Vec<(f32, f32)>,
    pub texts: Vec<f32>,
}

/// The same parts in the same places, to a hundredth of a pixel.
#[cfg(test)]
impl PartialEq for Places {
    fn eq(&self, other: &Self) -> bool {
        let near = |(a, b): (&f32, &f32)| (a - b).abs() < 0.01;
        let ends = |places: &Self| -> Vec<f32> {
            places.boxes.iter().flat_map(|(x, w)| [*x, *w]).collect()
        };
        self.boxes.len() == other.boxes.len()
            && self.texts.len() == other.texts.len()
            && ends(self).iter().zip(&ends(other)).all(near)
            && self.texts.iter().zip(&other.texts).all(near)
    }
}

#[cfg(test)]
impl SpanLine {
    /// The places of the line laid out `width` wide.
    pub(crate) fn places(&mut self, width: f32) -> Places {
        let limits = layout::Limits::new(Size::ZERO, Size::new(width, 20.0));
        // A line measures its own texts; one renderer does for the many widths of a test.
        thread_local!(static RENDERER: Renderer = crate::grid::test_renderer());
        let widget: &mut dyn Widget<(), iced::Theme, Renderer> = self;
        RENDERER.with(|renderer| widget.layout(&mut Tree::empty(), renderer, &limits));
        let boxed = |x: &f32| {
            let mut boxes = self.boxes.iter();
            boxes.any(|(at, width)| (*at..at + width).contains(x))
        };
        let texts = self.shown.iter().map(|(_, _, x)| *x);
        let outside = texts.chain(self.dots.iter().copied());
        Places {
            boxes: self.boxes.clone(),
            texts: outside.filter(|x| !boxed(x)).collect(),
        }
    }
}

impl<M> Widget<M, iced::Theme, Renderer> for SpanLine {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.shown.clear();
        self.boxes.clear();
        self.dots.clear();
        let mut text = 0.0;
        let mut opened = 0.0;
        let budget = limits.max().width - INSET;
        let face = Face::value(self.size);
        for piece in self.pieces(budget) {
            text += piece.before;
            if piece.opens {
                opened = text;
                text += BOX_PADDING;
            }
            if piece.dot {
                self.dots.push(INSET + text);
                text += piece.dotted();
            }
            if !piece.text.is_empty() {
                let mut laid = piece.laid(self.size);
                if piece.at_end {
                    // Only whether it fits goes by its widest: it stands against the line's end as it reads.
                    laid = Room::Widest(Vec::new()).lay(&piece.text, face);
                    text = text.max(budget - laid.width);
                }
                for (content, x) in &laid.texts {
                    let paragraph = shaped_kept(content, face);
                    self.shown.push((paragraph, piece.colour, INSET + text + x));
                }
                text += laid.width;
            }
            text += piece.after;
            if piece.closes {
                text += BOX_PADDING;
                self.boxes.push((INSET + opened, text - opened));
            }
        }
        // A line that gave way has no width at all, inset included, so it leaves nothing to hover.
        let width = if self.shown.is_empty() {
            0.0
        } else {
            INSET + text
        };
        let height = if self.boxed.is_some() {
            BOX_HEIGHT
        } else {
            iced::widget::text::LineHeight::default()
                .to_absolute(self.size)
                .0
        };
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
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        for (x, width) in &self.boxes {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: bounds.x + x,
                        width: *width,
                        ..bounds
                    },
                    border: box_border(&self.theme),
                    ..Default::default()
                },
                self.theme.value_box,
            );
        }
        for x in &self.dots {
            let at = Point::new(bounds.x + x, (bounds.center_y() - DOT / 2.0).round());
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(at, Size::new(DOT, DOT)),
                    ..Default::default()
                },
                self.theme.value_ink,
            );
        }
        for (paragraph, colour, x) in &self.shown {
            steady::draw(paragraph, *x, *colour, renderer, bounds, viewport);
        }
    }
}

fn box_border(theme: &Theme) -> iced::Border {
    iced::Border {
        color: theme.control_contrast_frame,
        width: theme.pixels.line(1.0),
        radius: crate::style::detail::CORNER_CONTROL.into(),
    }
}

/// The look of a value's box, for a message drawn part by part (the Surface editor's display).
pub(crate) fn box_style(theme: &Theme) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(theme.value_box.into()),
        border: box_border(theme),
        ..Default::default()
    }
}

impl<'a, M: 'a> From<SpanLine> for Element<'a, M> {
    fn from(widget: SpanLine) -> Self {
        Element::new(widget)
    }
}

#[cfg(test)]
mod tests;
