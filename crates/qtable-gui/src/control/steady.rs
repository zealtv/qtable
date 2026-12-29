//! Values that change while they are read: the room one keeps in its line, so that nothing after it moves,
//! and its digits in columns, so that they don't move inside it either. The value font's digits differ in
//! width (a 1 is little more than half a 0), so each takes the width of the widest.
//!
//! The room comes from what the value can be, its range, its type and how it is written, and never from the
//! texts seen so far, which would still jump at the first longer one. A number stands with its point in one
//! place, so `9.50` and `10.25` share their columns; whole numbers stand at the right of their room.
//!
//! A number with no range, or one too wide to leave room for, has `NO_RANGE`. A longer one gives up decimals to
//! stay in its room, and only a whole number longer than that takes more: it is never written wrong to hold
//! still. A text that nothing lists keeps its own width, as it changes only when someone types it.
use super::measure::{self, ELLIPSIS, Face, Para};
use iced::advanced::text::Paragraph as _;
use iced::advanced::widget::Tree;
use iced::advanced::{Layout, Widget, layout, renderer};
use iced::{Color, Element, Length, Rectangle, Renderer, Size, mouse};
use qtable_engine::model::{
    Control, EnumOption, FieldDef, FieldType, OscArgument, ParameterSpec, Rgba, ValuePart,
    VariableValues, canonical_argument,
};

/// The room a value keeps while it changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Room {
    /// Its text's own width, set as any text: a value that only typing changes.
    #[default]
    Own,
    /// A number's: a sign or none, and the digits before and after its point.
    Number {
        signed: bool,
        whole: usize,
        decimals: usize,
    },
    /// As wide as the widest of these.
    Widest(Vec<String>),
}

/// The most decimals a control writes (`ValueFormat::Float`).
pub(crate) const DECIMALS: usize = 4;
/// The fewest it writes, which a line short of room goes down to.
pub(crate) const LEAST_DECIMALS: usize = 2;
/// The digits before the point of a Float that has no range, and those of an Int.
const NO_RANGE: [usize; 2] = [3, 5];
/// A range whose ends have more digits than this says nothing about what the value will be.
const MOST_DIGITS: usize = 7;

impl Room {
    /// A number's from `min` to `max`, with up to `decimals`.
    pub(crate) fn number([min, max]: [f64; 2], decimals: usize) -> Self {
        // Rounded as it is written: 9.99996 is written 10.00.
        let digits = |end: f64| {
            let text = format!("{:.decimals$}", end.abs());
            text.split('.').next().map_or(1, str::len)
        };
        let whole = digits(min).max(digits(max));
        if whole > MOST_DIGITS {
            return Self::unranged(decimals);
        }
        Self::Number {
            signed: min < 0.0,
            whole,
            decimals,
        }
    }

    fn unranged(decimals: usize) -> Self {
        Self::Number {
            signed: true,
            whole: NO_RANGE[usize::from(decimals == 0)],
            decimals,
        }
    }

    /// What `field` sends, as a line writes it.
    pub(crate) fn of_field(field: &FieldDef) -> Self {
        let alpha = field.conversion().alpha;
        Self::sent(
            field.value_type,
            field.control,
            &field.spec(),
            &field.options,
            alpha,
        )
    }

    /// What an argument of these sends, as a line writes it.
    pub(crate) fn sent(
        value_type: FieldType,
        control: Control,
        spec: &ParameterSpec,
        options: &[EnumOption],
        alpha: bool,
    ) -> Self {
        let of = |argument: &OscArgument| canonical_argument(argument);
        match control {
            Control::Text => Self::Own,
            Control::Enum => Self::Widest(options.iter().map(|o| of(&o.value)).collect()),
            Control::Toggle => Self::Widest(match value_type {
                FieldType::Bool => vec!["true".into(), "false".into()],
                FieldType::Float => vec!["0.0".into()],
                _ => vec!["0".into()],
            }),
            Control::Colour => {
                let hex = Rgba::BLACK.hex(alpha);
                Self::Widest(vec![match value_type {
                    FieldType::String => of(&OscArgument::String(hex)),
                    _ => hex,
                }])
            }
            Control::Slider | Control::Dial | Control::NumberBox => {
                let decimals = if value_type == FieldType::Int {
                    0
                } else {
                    DECIMALS
                };
                Self::number([spec.min, spec.max], decimals)
            }
        }
    }

    /// A value that nothing bounds, by the type of the one it has now: what an expression gives.
    pub(crate) fn unbounded(value: &OscArgument) -> Self {
        match value {
            OscArgument::Float(_) => Self::unranged(DECIMALS),
            OscArgument::Int(_) => Self::unranged(0),
            OscArgument::Bool(_) => Self::Widest(vec!["true".into(), "false".into()]),
            OscArgument::Colour(_) => Self::Widest(vec![Rgba::BLACK.to_string()]),
            OscArgument::String(_) => Self::Own,
        }
    }

    /// A path variable's value: as an argument of `sent_as` writes it, or bare.
    pub(crate) fn of_variable(values: &VariableValues, sent_as: Option<FieldType>) -> Self {
        let longest = |part: &ValuePart| match part {
            ValuePart::Range(first, last) => first.max(last).to_string(),
            ValuePart::Name(name) => name.clone(),
        };
        let texts: Vec<String> = values.parts().iter().map(longest).collect();
        let number = |text: &String| text.bytes().all(|b| b.is_ascii_digit());
        if sent_as != Some(FieldType::String) && texts.iter().all(number) {
            return Self::Number {
                signed: false,
                whole: texts.iter().map(String::len).max().unwrap_or(1),
                decimals: usize::from(sent_as == Some(FieldType::Float)),
            };
        }
        let written = |text| match sent_as {
            Some(FieldType::String) => canonical_argument(&OscArgument::String(text)),
            _ => text,
        };
        Self::Widest(texts.into_iter().map(written).collect())
    }

    /// This room with no more than `most` decimals in it.
    pub(crate) fn with_decimals(&self, most: usize) -> Self {
        match self {
            Self::Number {
                signed,
                whole,
                decimals,
            } => Self::Number {
                signed: *signed,
                whole: *whole,
                decimals: (*decimals).min(most),
            },
            _ => self.clone(),
        }
    }

    /// The room before the point, and in all.
    fn widths(&self, face: Face) -> (f32, f32) {
        match self {
            Self::Own => (0.0, 0.0),
            Self::Number {
                signed,
                whole,
                decimals,
            } => {
                let digit = widest(DIGITS, face);
                let sign = if *signed { width("-", face) } else { 0.0 };
                let before = sign + *whole as f32 * digit;
                let point = if *decimals > 0 { width(".", face) } else { 0.0 };
                (before, before + point + *decimals as f32 * digit)
            }
            Self::Widest(texts) => {
                let all = texts.iter().map(|text| across(text, face));
                (0.0, all.fold(0.0, f32::max))
            }
        }
    }

    /// `text` in this room.
    pub(crate) fn lay(&self, text: &str, face: Face) -> Laid {
        if *self == Self::Own {
            return Laid {
                texts: vec![(text.to_owned(), 0.0)],
                width: width(text, face),
            };
        }
        let text = self.written(text);
        let (before, all) = self.widths(face);
        let lead = match self {
            Self::Number { .. } => {
                let whole = text.split('.').next().unwrap_or(&text);
                (before - across(whole, face)).max(0.0)
            }
            _ => 0.0,
        };
        let (texts, end) = columns(&text, lead, face);
        Laid {
            texts,
            width: end.max(all),
        }
    }

    /// `text` in what is left of its room, `width`: whole where it stands inside it, else cut with an ellipsis.
    pub(crate) fn lay_cut(&self, text: &str, width: f32, face: Face) -> Laid {
        let mut laid = self.lay(text, face);
        laid.width = width;
        let end = |(text, x): &(String, f32)| x + self::width(text, face);
        if laid.texts.last().is_none_or(|last| end(last) <= width) {
            return laid;
        }
        let dots = ELLIPSIS.to_string();
        let most = (width - self::width(&dots, face)).max(0.0);
        let kept = laid.texts.iter().take_while(|text| end(text) <= most);
        let kept = kept.count();
        laid.texts.truncate(kept);
        let x = laid.texts.last().map_or(0.0, end);
        laid.texts.push((dots, x));
        laid
    }

    /// `text` as this room has it: a number with more decimals than it has room for is rounded to fit, with no
    /// zeros past the second, as the controls write it.
    fn written(&self, text: &str) -> String {
        let Self::Number {
            whole, decimals, ..
        } = self
        else {
            return text.to_owned();
        };
        let (before, after) = text.split_once('.').unwrap_or((text, ""));
        let digits = before.trim_start_matches('-').len();
        let most = (*decimals).min((whole + decimals).saturating_sub(digits));
        let short = after.len() <= most && !text.contains('e');
        match text.parse::<f64>() {
            Ok(value) if *decimals > 0 && !short && value.is_finite() => {
                if most >= 2 {
                    qtable_engine::model::format_float(value, Some(most))
                } else {
                    format!("{value:.most$}")
                }
            }
            _ => text.to_owned(),
        }
    }
}

/// A text laid out in its room: what to draw at which place, and how wide the room is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Laid {
    pub(crate) texts: Vec<(String, f32)>,
    pub(crate) width: f32,
}

/// A blank as wide as a digit's column, to fill a number up at its front.
pub(crate) const BLANK: char = '\u{2007}';

const DIGITS: &str = "0123456789";
const HEX: &str = "0123456789ABCDEF";

fn width(text: &str, face: Face) -> f32 {
    measure::width_kept(text, face)
}

/// The width of the widest character of `set`.
fn widest(set: &str, face: Face) -> f32 {
    let mut buffer = [0; 4];
    let widths = set.chars().map(|c| width(c.encode_utf8(&mut buffer), face));
    widths.fold(0.0, f32::max)
}

/// The characters of `text` that take a column each: its digits, and the letters of a colour's hex.
fn in_columns(text: &str) -> &'static str {
    if text.trim_start_matches('"').starts_with('#') {
        HEX
    } else {
        DIGITS
    }
}

/// `text` from `x`, each of its digits in the middle of a column and what stands between them as it is. With
/// it, where it ends.
fn columns(text: &str, mut x: f32, face: Face) -> (Vec<(String, f32)>, f32) {
    let set = in_columns(text);
    let column = widest(set, face);
    let mut texts: Vec<(String, f32)> = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        if first == BLANK {
            x += column;
            rest = &rest[first.len_utf8()..];
            continue;
        }
        let next = if set.contains(first) {
            first.len_utf8()
        } else {
            rest.find(|c| c == BLANK || set.contains(c))
                .unwrap_or(rest.len())
        };
        let (piece, after) = rest.split_at(next);
        let own = width(piece, face);
        let taken = if set.contains(first) { column } else { own };
        texts.push((piece.to_owned(), x + (taken - own) / 2.0));
        x += taken;
        rest = after;
    }
    (texts, x)
}

/// The width of `text` with its digits in columns.
pub(crate) fn across(text: &str, face: Face) -> f32 {
    columns(text, 0.0, face).1
}

/// The longest text `room` has a place for, where it is one of a list or a whole number; for an address that a
/// value stands in, whose text isn't set in columns.
pub(crate) fn longest(room: &Room, face: Face) -> Option<String> {
    let digit = DIGITS
        .chars()
        .max_by(|a, b| width(&a.to_string(), face).total_cmp(&width(&b.to_string(), face)))?;
    // Every digit as the widest one, so no other value of as many digits is wider.
    let wide = |text: &str| -> String {
        let widen = |c: char| if c.is_ascii_digit() { digit } else { c };
        text.chars().map(widen).collect()
    };
    match room {
        Room::Number {
            signed,
            whole,
            decimals: 0,
        } => {
            let sign = if *signed { "-" } else { "" };
            Some(sign.to_owned() + &digit.to_string().repeat(*whole))
        }
        Room::Widest(texts) => {
            let texts = texts.iter().map(|text| wide(text));
            texts.max_by(|a, b| width(a, face).total_cmp(&width(b, face)))
        }
        _ => None,
    }
}

/// A value alone, in its room: where it stands in no line of its own (`SpanLine`).
pub(crate) struct Steady {
    laid: Laid,
    face: Face,
    ink: Color,
    shown: Vec<(Para, f32)>,
}

impl Steady {
    pub(crate) fn new(laid: Laid, face: Face, ink: Color) -> Self {
        Self {
            laid,
            face,
            ink,
            shown: Vec::new(),
        }
    }
}

impl<M> Widget<M, iced::Theme, Renderer> for Steady {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let shaped = |(text, x): &(String, f32)| (measure::shaped_kept(text, self.face), *x);
        self.shown = self.laid.texts.iter().map(shaped).collect();
        let height = iced::widget::text::LineHeight::default().to_absolute(self.face.size);
        let size = Size::new(self.laid.width, height.0);
        layout::Node::new(limits.resolve(Length::Shrink, Length::Shrink, size))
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
        for (paragraph, x) in &self.shown {
            draw(paragraph, *x, self.ink, renderer, layout.bounds(), viewport);
        }
    }
}

/// `paragraph` at `x` from the left of `bounds`, in the middle of their height.
pub(crate) fn draw(
    paragraph: &Para,
    x: f32,
    ink: Color,
    renderer: &mut Renderer,
    bounds: Rectangle,
    viewport: &Rectangle,
) {
    use iced::advanced::text::Renderer as _;
    let x = bounds.x + x;
    let anchor = Rectangle { x, ..bounds }.anchor(
        paragraph.min_bounds(),
        paragraph.align_x(),
        iced::alignment::Vertical::Center,
    );
    renderer.fill_paragraph(paragraph, anchor, ink, *viewport);
}

impl<'a, M: 'a> From<Steady> for Element<'a, M> {
    fn from(widget: Steady) -> Self {
        Element::new(widget)
    }
}

#[cfg(test)]
mod tests;
