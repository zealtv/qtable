//! The marks that say which variables an entry takes: braces round their names, in the order of its
//! arguments (`{track scene}`), and a variable's own title, `{ track }` (decided 2026-12-23). They
//! know nothing about the cell they stand on, only the room it leaves them.
//!
//! A variable in the Target Path marks no entry, since it reaches every relative one; the line at the
//! foot and the editor show it.
use crate::app::App;
use crate::control::Theme;
use crate::control::device_layout::{marked_title, title_ink, title_text, variable_mark_ink};
use crate::control::measure::{ELLIPSIS, Face, width_kept};
use crate::style::detail;
use iced::widget::{Row, column, container, row, text};
use iced::{Color, Element, Length};
use qtable_engine::model::{Device, FieldDef, OscAddress, PathVariable, SurfaceView, VariableKey};

/// What a mark's ink keeps while it isn't lit.
const UNLIT_ALPHA: f32 = 0.65;

/// A name is never shortened below this many letters before its `…`.
const FEWEST_BEFORE_ELLIPSIS: usize = 3;

/// The height of a mark's own line under a name.
const MARK_LINE: f32 = 13.0;

/// The variables whose marks light, together with the braces of their own titles: the selected one, or
/// those the selected entry takes. Closed, where a title selects nothing, the line at the foot stands
/// for the selection: the variable it shows, or those that fill the message it shows.
pub(super) fn lit(app: &App, device: &Device, surface: SurfaceView<'_>) -> Vec<VariableKey> {
    let (entry, variable) = if device.expanded {
        (
            super::selected(app, device.id),
            super::selected_variable(app, device.id),
        )
    } else {
        match crate::device_chain::hover::shown(app, device.id) {
            Some(crate::device_chain::foot_line::Touched::Entry(key)) => (Some(key.clone()), None),
            Some(crate::device_chain::foot_line::Touched::Variable(key)) => {
                (None, Some(key.clone()))
            }
            None => (None, None),
        }
    };
    if let Some(variable) = variable {
        return vec![variable];
    }
    let Some(entry) = entry.and_then(|key| super::entry(surface, &key)) else {
        return Vec::new();
    };
    let path: &OscAddress = match &entry {
        super::Entry::Event(e) => &e.path,
        super::Entry::Parameter(p) => &p.path,
    };
    let taken = surface.entry_variables(path, super::entry_fields(&entry));
    taken.into_iter().map(|v| v.key.clone()).collect()
}

/// The variables the arguments `fields` take, each once, in the order of the arguments.
fn taken<'a>(surface: SurfaceView<'a>, fields: &[FieldDef]) -> Vec<&'a PathVariable> {
    let mut taken: Vec<&PathVariable> = Vec::new();
    for name in fields.iter().filter_map(|field| field.variable.as_ref()) {
        if taken.iter().all(|v| v.name != *name) {
            taken.extend(surface.variables().iter().find(|v| v.name == *name));
        }
    }
    taken
}

/// What a mark stands on, which decides its inks.
#[derive(Clone, Copy)]
pub(super) enum Ground {
    /// The face's own ground or a dark key, of a device that is on or off.
    Dark { enabled: bool },
    /// A key lit in the accent, whose own ink is this: the mark is that ink, thinned but for the
    /// names that are lit, since the selection's blue can't be read there.
    Lit(Color),
    /// A pad, whose name is brighter than a control's.
    Pad,
}

impl Ground {
    fn title(self, theme: Theme) -> Color {
        match self {
            Self::Dark { enabled } => title_ink(theme, enabled),
            Self::Lit(ink) => ink,
            Self::Pad => theme.pad_name,
        }
    }

    fn ink(self, theme: Theme, lit: bool) -> Color {
        match self {
            Self::Dark { enabled } => variable_mark_ink(theme, enabled, lit),
            Self::Pad => variable_mark_ink(theme, true, lit),
            Self::Lit(ink) if lit => ink,
            Self::Lit(ink) => crate::control::theme::faded(ink, UNLIT_ALPHA),
        }
    }
}

/// The name of an entry with the arguments `fields` and its mark, in `room`.
pub(super) struct Named<'a> {
    pub theme: Theme,
    pub ground: Ground,
    pub surface: SurfaceView<'a>,
    pub fields: &'a [FieldDef],
    pub lit: &'a [VariableKey],
    pub name: &'a str,
    pub room: f32,
}

impl Named<'_> {
    /// On a line above the controls: the mark at the right. The name keeps its room while the shortest mark fits
    /// beside it; past that the name is cut, and the mark stays whole.
    pub(super) fn on_line<'e, M: 'e>(&self) -> Element<'e, M> {
        self.line(detail::DEVICE_CELL_STRIP, self.mark(self.beside()))
    }

    /// On a key, its line `height` tall: the mark at the right where it fits whole, else on
    /// a second line under the name, with all the room to itself.
    pub(super) fn on_key<'e, M: 'e>(&self, height: f32) -> Element<'e, M> {
        if !self.takes_two_lines() {
            return self.line(height, self.mark(self.beside()));
        }
        let mark = self.mark(self.room);
        let mark = mark.map(|mark| container(mark).height(MARK_LINE));
        column![self.line(height, None)].push(mark).into()
    }

    /// On a pad, whose burst follows the room: as on a key, but a name too long ends in a `…` clear of the
    /// burst. A mark on the second line has `below`, which on a high pad reaches under the burst.
    pub(super) fn on_pad<'e, M: 'e>(&self, height: f32, below: f32) -> Element<'e, M> {
        let face = Face::canvas(detail::TEXT_SIZE as f32);
        let most = self.room - detail::DEVICE_CELL_PADDING;
        let name = cut(self.name, |shown| width_kept(shown, face) <= most);
        let shown = Named {
            name: &name,
            ..*self
        };
        // Beside the whole name, or under it on a line of its own.
        let (beside, under) = if self.takes_two_lines() {
            (None, self.mark(below))
        } else {
            (self.mark(self.beside()), None)
        };
        let line = container(shown.line(height, beside)).width(self.room);
        let under = under.map(|mark| container(mark).height(MARK_LINE));
        column![line].push(under).into()
    }

    /// The height `on_key` and `on_pad` add under the name's line: that of a mark on a line of its own.
    pub(super) fn below_the_name(&self) -> f32 {
        if self.takes_two_lines() {
            MARK_LINE
        } else {
            0.0
        }
    }

    /// Whether `on_key` and `on_pad` set the mark on a line of its own.
    fn takes_two_lines(&self) -> bool {
        let names: Vec<&str> = self.taken().iter().map(|v| v.name.as_str()).collect();
        !names.is_empty() && mark_width(&format!("{{{}}}", names.join(" "))) > self.beside()
    }

    fn line<'e, M: 'e>(&self, height: f32, mark: Option<Row<'e, M>>) -> Element<'e, M> {
        let mark = mark.map(|mark| {
            let sides = iced::Padding::ZERO.horizontal(detail::DEVICE_CELL_PADDING);
            container(mark).padding(sides).into()
        });
        let ink = self.ground.title(self.theme);
        marked_title(ink, self.name.to_owned(), height, mark)
    }

    /// The room beside the whole name.
    fn beside(&self) -> f32 {
        let name = width_kept(self.name, Face::canvas(detail::TEXT_SIZE as f32));
        self.room - name.ceil() - 2.0 * detail::DEVICE_CELL_PADDING
    }

    fn taken(&self) -> Vec<&PathVariable> {
        taken(self.surface, self.fields)
    }

    /// The mark, shortened to `room`; None where no argument takes a variable.
    fn mark<'e, M: 'e>(&self, room: f32) -> Option<Row<'e, M>> {
        let taken = self.taken();
        if taken.is_empty() {
            return None;
        }
        let names: Vec<&str> = taken.iter().map(|v| v.name.as_str()).collect();
        let all = self.surface.variables().iter();
        let all: Vec<&str> = all.map(|v| v.name.as_str()).collect();
        let shown = shorten(&names, &all, |mark| mark_width(mark) <= room);
        let piece = |words: String, ink: Color| {
            text(words)
                .size(detail::VARIABLE_MARK_SIZE)
                .color(ink)
                .wrapping(text::Wrapping::None)
        };
        let brace = self.ground.ink(self.theme, false);
        let mut mark = row![piece("{".into(), brace)];
        for (index, (name, variable)) in shown.into_iter().zip(taken).enumerate() {
            let ink = self
                .ground
                .ink(self.theme, self.lit.contains(&variable.key));
            let gap = if index > 0 { " " } else { "" };
            mark = mark.push(piece(format!("{gap}{name}"), ink));
        }
        Some(mark.push(piece("}".into(), brace)))
    }
}

fn mark_width(mark: &str) -> f32 {
    width_kept(mark, Face::canvas(detail::VARIABLE_MARK_SIZE as f32))
}

/// A variable's own title on a line `strip` wide: its name in braces that light with its marks.
pub(super) fn title<'a, M: 'a>(
    theme: Theme,
    enabled: bool,
    name: &str,
    lit: bool,
    strip: f32,
) -> Element<'a, M> {
    let face = Face::canvas(detail::TEXT_SIZE as f32);
    let room = strip - width_kept("{  }", face).ceil() - detail::DEVICE_CELL_PADDING;
    let name = cut(name, |shown| width_kept(shown, face) <= room);
    let brace = |words: &str| {
        text(words.to_owned())
            .size(detail::TEXT_SIZE)
            .color(variable_mark_ink(theme, enabled, lit))
            .wrapping(text::Wrapping::None)
    };
    let name = title_text(theme, name, enabled)
        .color(title_ink(theme, enabled))
        .wrapping(text::Wrapping::None);
    container(row![brace("{ "), name, brace(" }")])
        .width(Length::Fill)
        .height(detail::DEVICE_CELL_STRIP)
        .align_y(iced::alignment::Vertical::Center)
        .clip(true)
        .into()
}

/// The words of a mark as they fit: `names` whole; else every name cut to the same number of letters
/// and a `…`, down to three; else each to the fewest letters that tell `all` the Surface's variables
/// apart, whether that fits or not.
fn shorten(names: &[&str], all: &[&str], fits: impl Fn(&str) -> bool) -> Vec<String> {
    let whole: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
    let holds = |names: &[String]| fits(&format!("{{{}}}", names.join(" ")));
    if holds(&whole) {
        return whole;
    }
    let longest = names.iter().map(|name| name.chars().count()).max();
    for letters in (FEWEST_BEFORE_ELLIPSIS..longest.unwrap_or(0)).rev() {
        let shorter: Vec<String> = names.iter().map(|name| at_most(name, letters)).collect();
        if shorter != whole && holds(&shorter) {
            return shorter;
        }
    }
    names.iter().map(|name| fewest(name, all)).collect()
}

/// `name` in its first `letters` and a `…`, or whole where the `…` would stand for one letter alone.
fn at_most(name: &str, letters: usize) -> String {
    if name.chars().count() <= letters + 1 {
        return name.to_owned();
    }
    let kept = name.chars().take(letters);
    kept.chain([ELLIPSIS]).collect()
}

/// The fewest first letters of `name` that begin no other of `all`; the whole of a name that another
/// one begins with.
fn fewest(name: &str, all: &[&str]) -> String {
    let ends = name.char_indices().map(|(at, c)| at + c.len_utf8());
    let alone = |start: &str| all.iter().all(|v| *v == name || !v.starts_with(start));
    let mut starts = ends.map(|end| &name[..end]);
    starts.find(|start| alone(start)).unwrap_or(name).to_owned()
}

/// `name`, or as much of it as `fits` with a `…`.
fn cut(name: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(name) {
        return name.to_owned();
    }
    let letters = name.chars().count();
    let shorter = (1..letters).rev().map(|n| {
        let kept = name.chars().take(n);
        kept.chain([ELLIPSIS]).collect::<String>()
    });
    let mut shorter = shorter.skip_while(|shown| !fits(shown));
    shorter.next().unwrap_or_else(|| ELLIPSIS.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mark in `room` letters, as if every letter were as wide.
    fn mark(names: &[&str], all: &[&str], room: usize) -> String {
        let names = shorten(names, all, |mark| mark.chars().count() <= room);
        format!("{{{}}}", names.join(" "))
    }

    #[test]
    fn names_shorten_to_one_length_then_to_the_fewest_letters_that_tell_them_apart() {
        let all = ["instrument", "articulation"];
        let shown = [25, 23, 17, 15, 13, 11, 10].map(|room| mark(&all, &all, room));
        assert_eq!(
            shown,
            [
                "{instrument articulation}",
                "{instrument articulat…}",
                "{instru… articu…}",
                "{instr… artic…}",
                "{inst… arti…}",
                "{ins… art…}",
                "{i a}",
            ]
            .map(str::to_owned)
        );
        // A short name stays whole beside a long one.
        assert_eq!(mark(&["track", "instrument"], &all, 13), "{track inst…}");
    }

    #[test]
    fn the_fewest_letters_are_counted_against_every_variable_of_the_surface() {
        let all = ["track", "tempo", "trim", "scene", "scenes"];
        let shown = all.map(|name| mark(&[name], &all, 0));
        assert_eq!(shown, ["{tra}", "{te}", "{tri}", "{scene}", "{scenes}"]);
        assert_eq!(mark(&["track", "scenes"], &["track", "scenes"], 0), "{t s}");
        // A letter of several bytes counts as one.
        assert_eq!(mark(&["été"], &["été", "eau"], 0), "{é}");
    }
}
