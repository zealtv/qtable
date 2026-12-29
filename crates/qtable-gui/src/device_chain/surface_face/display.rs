//! The display at the top of the open editor: the selected entry's message as sent now, and under
//! each part of it where that part comes from (decided 2026-12-23). A click on a part selects it, and
//! what can be changed about it shows below. It is composed as the closed face's line is
//! (`message::of_entry`), then rewritten by whatever is being typed, before Return.
//!
//! The parts, in the order they are sent: each Path the entry inherits, the Target Path (its variables
//! apart, each a box), the entry's own path, then a box per argument. Too long, the message gives up the
//! front of its address first; the arguments stay. A value keeps the room it can need, so that none after it
//! moves while it changes (`steady::Room`).
use super::{Action, entry, entry_fields, selected, surface, view::msg};
use crate::app::App;
use crate::control::Theme;
use crate::control::measure::{self, Face};
use crate::control::path_field::Ownership;
use crate::control::path_readout::box_style;
use crate::control::steady::{Laid, Room, Steady};
use crate::drafts::{DefinitionField, DraftKey, SurfaceField};
use crate::info::{EntryRef, Help, Id, Subject};
use crate::messages::Message;
use crate::style::detail;
use iced::widget::{Space, column, container, mouse_area, row, text};
use iced::{Border, Color, Element, Length, Pixels};
use qtable_engine::model::{
    Control as FieldControl, DeviceId, FieldDef, FieldKey, JointControl, JointKind, SurfaceView,
    TrackId,
};
use std::borrow::Cow;

/// A part of an entry's message, as the display selects it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// A Path above the Surface's own, by its place: the Output's, a group's, the track's.
    Above(usize),
    /// A piece of the Target Path, by its place: the words between its variables, or one of them.
    Target(usize),
    /// The entry's own path.
    Own,
    Argument(FieldKey),
}

/// One part as the display reads it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Piece {
    pub(super) part: Part,
    /// What is sent.
    pub(super) text: String,
    /// The room a value keeps while it changes.
    pub(super) room: Room,
    /// Where it comes from.
    pub(super) caption: String,
    /// The control that gives it, drawn small before the caption.
    pub(super) control: Option<FieldControl>,
    /// The control over several arguments that takes this one.
    pub(super) joined: Option<Joined>,
    /// Its place in the address; None for an argument.
    ownership: Option<Ownership>,
    /// It is a value, in a box.
    boxed: bool,
}

/// An argument's part in a control over several: they stand as one over one caption.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Joined {
    pub(super) kind: JointKind,
    /// How many arguments after this one it takes.
    pub(super) after: usize,
    /// It is the first, whose `caption` is the caption of all.
    pub(super) first: bool,
    /// The room this part gives the caption, so that they have room for it together.
    share: f32,
}

/// The message of a device's selected entry, part by part.
pub(super) struct Shown {
    pub(super) pieces: Vec<Piece>,
    /// How many further addresses it goes to.
    more: usize,
}

/// The piece's text and the part it belongs to in a Target Path as typed: a variable's name, or the
/// words between two. A brace not yet closed is still words, since the path may be half typed.
fn split(path: &str) -> Vec<Result<&str, &str>> {
    let mut pieces = Vec::new();
    let mut rest = path;
    while let Some(open) = rest.find('{') {
        let Some(length) = rest[open..].find('}') else {
            break;
        };
        if open > 0 {
            pieces.push(Err(&rest[..open]));
        }
        pieces.push(Ok(&rest[open + 1..open + length]));
        rest = &rest[open + length + 1..];
    }
    if !rest.is_empty() {
        pieces.push(Err(rest));
    }
    pieces
}

/// A Target Path being typed, with the values its variables hold; None while none is.
pub(super) fn typed_target(app: &App, track: TrackId, surface: SurfaceView<'_>) -> Option<String> {
    let key = DraftKey::Surface(surface.id(), SurfaceField::Path);
    let typed = app.drafts.values.get(&key)?;
    let pieces = split(typed).into_iter().map(|piece| match piece {
        Ok(name) => match surface.variables().iter().find(|v| v.name == name) {
            Some(variable) => super::message::variable_value(app, track, surface.id(), variable)
                .text()
                .into_owned(),
            None => format!("{{{name}}}"),
        },
        Err(words) => words.to_owned(),
    });
    Some(pieces.collect())
}

/// The selected variable's name and the one being typed in its place; None while none is.
pub(super) fn typed_variable<'a>(
    app: &'a App,
    surface: SurfaceView<'a>,
) -> Option<(&'a str, &'a str)> {
    let key = DraftKey::Surface(surface.id(), SurfaceField::VariableName);
    let typed = app.drafts.values.get(&key)?;
    let variable = surface.variable(app.device_chain.variable.get(&surface.id())?)?;
    Some((&variable.name, typed))
}

/// The selected entry's message, with what is being typed in the editor in place of what it replaces.
pub(super) fn shown(app: &App, id: DeviceId) -> Option<Shown> {
    let key = selected(app, id)?;
    let (track, surface) = surface(app, id)?;
    let found = entry(surface, &key)?;
    let line = super::message::of_entry(app, track.id, surface, &key)?;
    let typed = |field| app.drafts.values.get(&DraftKey::Surface(id, field));
    let mut pieces = Vec::new();
    let mut push = |part, text: String, caption: String, ownership, room: Option<Room>| {
        let boxed = room.is_some();
        pieces.push(Piece {
            part,
            text,
            room: room.unwrap_or_default(),
            caption,
            control: None,
            joined: None,
            ownership: Some(ownership),
            boxed,
        });
    };
    // The Target Path is the last of the inherited ones, and all there is while the track reaches no
    // Output; an absolute entry inherits none.
    if !line.absolute {
        let prefix = (line.destinations.first()).and_then(|d| d.prefix.split_last());
        let above = prefix.map_or(&[][..], |(_, above)| above);
        for (at, segment) in above.iter().enumerate() {
            if !segment.path.is_empty() {
                let caption = segment.label.to_owned();
                push(
                    Part::Above(at),
                    segment.path.clone(),
                    caption,
                    segment.ownership,
                    None,
                );
            }
        }
        let path = typed(SurfaceField::Path).map_or(surface.path().as_str(), String::as_str);
        for (at, piece) in split(path).into_iter().enumerate() {
            let known = |name: &&str| surface.variables().iter().find(|v| v.name == **name);
            let (text, caption, room) = match &piece {
                Ok(name) => match known(name) {
                    Some(variable) => {
                        let value = super::message::variable_value(app, track.id, id, variable);
                        let room = Room::of_variable(&variable.values, None);
                        (value.text().into_owned(), format!("{{{name}}}"), Some(room))
                    }
                    None => (format!("{{{name}}}"), "Target".into(), None),
                },
                Err(words) => ((*words).to_owned(), "Target".into(), None),
            };
            push(Part::Target(at), text, caption, Ownership::Parent, room);
        }
    }
    let own = typed(SurfaceField::EntryPath).cloned();
    let own = own.unwrap_or_else(|| {
        line.piece
            .as_ref()
            .map_or(String::new(), |p| p.path.clone())
    });
    push(Part::Own, own, "own path".into(), Ownership::Own, None);
    let fields = entry_fields(&found).iter().enumerate();
    for ((at, field), argument) in fields.zip(&line.arguments) {
        let typed = |property| typed(SurfaceField::Definition(at, property));
        // A default being typed changes nothing here: every argument holds a value beside it.
        let text = argument.reads().into_owned();
        let caption = match (&field.variable, typed(DefinitionField::Name)) {
            (Some(variable), _) => format!("{{{variable}}}"),
            (None, Some(name)) if name.is_empty() => FieldDef::position_label(at),
            (None, Some(name)) => name.clone(),
            (None, None) => field.display_name(at).into_owned(),
        };
        pieces.push(Piece {
            part: Part::Argument(field.key.clone()),
            text,
            room: argument.room.clone(),
            caption,
            control: field.has_control().then_some(field.control),
            joined: None,
            ownership: None,
            boxed: true,
        });
    }
    join(&mut pieces, entry_fields(&found));
    Some(Shown {
        pieces,
        more: line.more(),
    })
}

/// Gives the arguments that one control takes its one caption, of all their names.
fn join(pieces: &mut [Piece], fields: &[FieldDef]) {
    let arguments = pieces.len().saturating_sub(fields.len());
    let pieces = &mut pieces[arguments..];
    for (first, joint) in JointControl::all(fields) {
        let Some(taken) = pieces.get_mut(joint.positions(first)) else {
            continue;
        };
        let names: Vec<_> = taken.iter().map(|piece| piece.caption.as_str()).collect();
        let caption = names.join(" ");
        let count = taken.len() as f32;
        let words = measure::width_kept(&caption, caption_face()) + PICTURE.width + PICTURE_GAP;
        let share = ((words - (count - 1.0) * BOX_GAP) / count).max(0.0);
        let last = taken.len() - 1;
        for (at, piece) in taken.iter_mut().enumerate() {
            piece.control = None;
            piece.caption = if at == 0 {
                caption.clone()
            } else {
                String::new()
            };
            piece.joined = Some(Joined {
                kind: joint.kind,
                after: last - at,
                first: at == 0,
                share,
            });
        }
    }
}

/// The part the editor shows: the chosen one, else the entry's first argument, else its own path.
pub(super) fn part(app: &App, id: DeviceId) -> Option<Part> {
    let key = selected(app, id)?;
    let found = entry(surface(app, id)?.1, &key)?;
    let fields = entry_fields(&found);
    let chosen = app.device_chain.part.get(&id);
    let lost = |part: &&Part| match part {
        Part::Argument(key) => fields.iter().all(|f| f.key != *key),
        _ => false,
    };
    Some(match chosen.filter(|part| !lost(part)) {
        Some(part) => part.clone(),
        None => (fields.first()).map_or(Part::Own, |f| Part::Argument(f.key.clone())),
    })
}

/// The variable whose value in the address is the part chosen in the editor.
pub(super) fn chosen_variable(
    app: &App,
    id: DeviceId,
) -> Option<qtable_engine::model::VariableKey> {
    let Part::Target(at) = part(app, id)? else {
        return None;
    };
    let surface = surface(app, id)?.1;
    let name = split(surface.path().as_str()).into_iter().nth(at)?.ok()?;
    let mut variables = surface.variables().iter();
    variables.find(|v| v.name == name).map(|v| v.key.clone())
}

/// Forgets a chosen piece of the address that the address no longer has.
pub(super) fn reconcile(app: &mut App) {
    let chosen = app.device_chain.part.iter();
    let lost: Vec<DeviceId> = chosen
        .filter(|(_, part)| matches!(part, Part::Above(_) | Part::Target(_)))
        .filter(|(id, part)| {
            shown(app, **id).is_none_or(|shown| shown.pieces.iter().all(|p| p.part != **part))
        })
        .map(|(id, _)| *id)
        .collect();
    for id in lost {
        app.device_chain.part.remove(&id);
    }
}

/// Left and Right: the part before or after the selected one, stopping at the ends. False where no
/// entry is open in the editor.
pub(in crate::device_chain) fn step(app: &mut App, delta: isize) -> bool {
    let Some((id, _)) = super::selected_of_device(app) else {
        return false;
    };
    let (Some(shown), Some(part)) = (shown(app, id), part(app, id)) else {
        return false;
    };
    let at = shown.pieces.iter().position(|p| p.part == part);
    let last = shown.pieces.len().saturating_sub(1);
    let next = at.unwrap_or(0).saturating_add_signed(delta).min(last);
    super::select_part(app, id, shown.pieces[next].part.clone());
    true
}

/// The field Return puts the caret in: the entry's Path, or the argument's Name. A part that comes
/// from somewhere else has none here.
pub(in crate::device_chain) fn first_field(app: &App) -> Option<DraftKey> {
    let (id, key) = super::selected_of_device(app)?;
    let field = match part(app, id)? {
        Part::Own => SurfaceField::EntryPath,
        Part::Argument(field) => {
            let found = entry(surface(app, id)?.1, &key)?;
            let at = entry_fields(&found).iter().position(|f| f.key == field)?;
            SurfaceField::Definition(at, DefinitionField::Name)
        }
        Part::Above(_) | Part::Target(_) => return None,
    };
    Some(DraftKey::Surface(id, field))
}

/// The display's height: `sends` over `from`, and the padding round them.
pub(super) const HEIGHT: f32 =
    2.0 * PADDING + VALUE_HEIGHT + 2.0 * RULE_GAP + RULE + CAPTION_HEIGHT;
pub(super) const PADDING: f32 = detail::CONTROL_GAP;
const VALUE_HEIGHT: f32 = 18.0;
const CAPTION_HEIGHT: f32 = 13.0;
/// The rule between a part and its caption.
const RULE: f32 = 1.0;
const RULE_GAP: f32 = 1.0;
/// The column of `sends` and `from`.
pub(super) const LEAD: f32 = 34.0;
/// Between two pieces of the address, and between two boxes.
const PIECE_GAP: f32 = detail::LABEL_GAP;
const BOX_GAP: f32 = 5.0;
/// Inside a part's frame at each end; the address's pieces need only the frame's own pixel.
const BOX_PADDING: f32 = 5.0;
const PIECE_PADDING: f32 = 2.0;
/// The small picture of a control, and the space after it.
const PICTURE: iced::Size = iced::Size::new(10.0, 7.0);
const PICTURE_GAP: f32 = 3.0;
const DOTS: &str = "…";

const CAPTION_SIZE: u32 = detail::COMPACT_TEXT_SIZE;

fn value_face() -> Face {
    Face::value(Pixels(detail::TEXT_SIZE as f32))
}

fn caption_face() -> Face {
    Face::canvas(CAPTION_SIZE as f32)
}

/// A part as it fits: its texts, and the width of its column.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Column {
    pub(super) piece: Piece,
    pub(super) width: f32,
    /// It stands for the front of the address, which didn't fit.
    pub(super) dots: bool,
    /// It is narrower than what it holds can need.
    pub(super) cut: bool,
}

impl Column {
    /// What it sends, laid out in its room.
    pub(super) fn laid(&self) -> Laid {
        let Piece { text, room, .. } = &self.piece;
        if self.cut {
            let left = self.width - 2.0 * self.piece.padding();
            room.lay_cut(text, left, value_face())
        } else {
            room.lay(text, value_face())
        }
    }
}

impl Piece {
    fn padding(&self) -> f32 {
        if self.boxed {
            BOX_PADDING
        } else {
            PIECE_PADDING
        }
    }

    fn picture(&self) -> f32 {
        self.control.map_or(0.0, |_| PICTURE.width + PICTURE_GAP)
    }

    fn width(&self) -> f32 {
        let sent = self.room.lay(&self.text, value_face()).width + 2.0 * self.padding();
        if let Some(joined) = self.joined {
            return sent.max(joined.share).ceil();
        }
        let caption = measure::width_kept(&self.caption, caption_face()) + self.picture();
        sent.max(caption).ceil()
    }

    /// The space after it.
    pub(super) fn gap(&self) -> f32 {
        if self.ownership.is_some() && self.part != Part::Own {
            PIECE_GAP
        } else {
            BOX_GAP
        }
    }

    /// Cut to `width`: a value at its end, the entry's own path at its front.
    fn cut(mut self, width: f32) -> Self {
        let room = width - 2.0 * self.padding();
        // A value that keeps a room is cut in it as it is laid out (`Column::laid`).
        if self.part == Part::Own {
            self.text = measure::fit_ellipsis_start(&self.text, room, value_face());
        } else if self.room == Room::Own {
            self.text = measure::fit_ellipsis(&self.text, room, value_face());
        }
        if self.joined.is_some() {
            // The caption stands under all of them, and is cut there.
            return self;
        }
        let caption = measure::width_kept(&self.caption, caption_face());
        if caption + self.picture() > width {
            // The name says more than the picture.
            self.control = None;
            self.caption = measure::fit_ellipsis(&self.caption, width, caption_face());
        }
        self
    }
}

/// The parts as they fit `budget`. The address goes from its front, piece by piece, behind a `…` that
/// stands for the last piece gone; then the front of the entry's own path; and only when the arguments
/// don't fit beside that, the widest of them, evenly.
pub(super) fn fit(pieces: Vec<Piece>, budget: f32) -> Vec<Column> {
    let mut columns: Vec<Column> = (pieces.into_iter())
        .map(|piece| Column {
            width: piece.width(),
            piece,
            dots: false,
            cut: false,
        })
        .collect();
    let total = |columns: &[Column]| -> f32 {
        let gaps: f32 = columns.iter().map(|c| c.piece.gap()).sum();
        let last = columns.last().map_or(0.0, |c| c.piece.gap());
        columns.iter().map(|c| c.width).sum::<f32>() + gaps - last
    };
    let dots = |mut piece: Piece| {
        piece.text = DOTS.into();
        piece.caption = String::new();
        piece.boxed = false;
        piece.room = Room::Own;
        Column {
            width: piece.width(),
            piece,
            dots: true,
            cut: false,
        }
    };
    let own = |columns: &[Column]| columns.iter().position(|c| c.piece.part == Part::Own);
    while total(&columns) > budget && own(&columns) > Some(usize::from(columns[0].dots)) {
        if columns[0].dots {
            columns.remove(0);
        }
        columns[0] = dots(columns[0].piece.clone());
    }
    let over = total(&columns) - budget;
    if over <= 0.0 {
        return columns;
    }
    let own = own(&columns).unwrap_or(0);
    let least = measure::width_kept(&columns[own].piece.caption, caption_face()).ceil();
    let kept = (columns[own].width - over).max(least.min(columns[own].width));
    columns[own].width = kept;
    columns[own].piece = columns[own].piece.clone().cut(kept);
    let over = total(&columns) - budget;
    let arguments = own + 1..columns.len();
    if over > 0.0 && !arguments.is_empty() {
        let widths: Vec<f32> = columns[arguments.clone()].iter().map(|c| c.width).collect();
        let room = widths.iter().sum::<f32>() - over;
        let most = measure::level(&widths, room);
        for column in &mut columns[arguments] {
            if column.width > most {
                column.width = most;
                column.cut = true;
                column.piece = column.piece.clone().cut(most);
            }
        }
    }
    columns
}

/// The parts of `shown` as they stand on a display `width` wide.
pub(super) fn columns(shown: Shown, width: f32) -> Vec<Column> {
    let more = format!("+{}", shown.more);
    let tail = if shown.more > 0 {
        BOX_GAP + measure::width_kept(&more, caption_face()).ceil()
    } else {
        0.0
    };
    let budget = width - LEAD - 2.0 * f32::from(detail::PANEL_INSET) - tail;
    fit(shown.pieces, budget)
}

/// The display `width` wide, with the selected part lit.
pub(super) fn view<'a>(app: &'a App, id: DeviceId, width: f32) -> Element<'a, Message> {
    let theme = app.theme;
    let caption = |words: Cow<'static, str>, ink: Color| {
        text(words)
            .size(CAPTION_SIZE)
            .color(ink)
            .wrapping(text::Wrapping::None)
    };
    let lead = |words: &'static str, height: f32| {
        container(caption(words.into(), theme.label_ink))
            .width(LEAD)
            .height(height)
            .align_y(iced::alignment::Vertical::Center)
    };
    let mut parts = row![column![
        lead("sends", VALUE_HEIGHT),
        Space::new().height(2.0 * RULE_GAP + RULE),
        lead("from", CAPTION_HEIGHT),
    ]];
    let shown = shown(app, id);
    let on = part(app, id);
    if let (Some(shown), Some(key)) = (shown, selected(app, id)) {
        let subject = surface(app, id).map(|(track, surface)| {
            let parameter = surface.event(&key).is_none();
            Subject::SurfaceEntry(EntryRef::surface(parameter, track.id, id, &key))
        });
        let all: Vec<Part> = shown.pieces.iter().map(|p| p.part.clone()).collect();
        let more = (shown.more > 0).then(|| format!("+{}", shown.more));
        let mut columns = columns(shown, width).into_iter();
        while let Some(column) = columns.next() {
            // The `…` stands for every piece up to its own, so it lights for any of them.
            let place = |part: &Part| all.iter().position(|p| p == part);
            let is_lit = |column: &Column| {
                on.as_ref().is_some_and(|on| {
                    *on == column.piece.part || column.dots && place(on) < place(&column.piece.part)
                })
            };
            if let Some(joined) = column.piece.joined {
                let after = columns.by_ref().take(joined.after);
                let taken: Vec<_> = std::iter::once(column).chain(after).collect();
                let lit: Vec<_> = taken.iter().map(is_lit).collect();
                let group = joint(theme, id, joined.kind, taken, &lit, subject.as_ref());
                parts = parts.push(group).push(Space::new().width(BOX_GAP));
                continue;
            }
            let lit = is_lit(&column);
            let gap = column.piece.gap();
            let press = msg(Action::SelectPart(id, column.piece.part.clone()));
            let help = help(&column.piece);
            let drawn = mouse_area(draw(theme, column, lit)).on_press(press);
            let drawn = match &subject {
                Some(subject) => drawn.info_about(help, subject.clone(), Message::Info),
                None => drawn.into(),
            };
            parts = parts.push(drawn).push(Space::new().width(gap));
        }
        if let Some(more) = more {
            let more = container(caption(more.into(), theme.label_ink));
            let more = more.height(VALUE_HEIGHT);
            parts = parts.push(more.align_y(iced::alignment::Vertical::Center));
        }
    }
    container(parts)
        .width(width)
        .height(HEIGHT)
        .padding([PADDING, f32::from(detail::PANEL_INSET)])
        .clip(true)
        .style(move |_| container::Style {
            background: Some(theme.field_background.into()),
            border: Border {
                radius: crate::style::detail::CORNER_CELL.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

/// What the Info View says about a part, by where it comes from.
fn help(piece: &Piece) -> Id {
    match piece.part {
        Part::Above(_) if piece.caption == "Output" => Id::SurfacePartOutput,
        Part::Above(_) => Id::SurfacePartAbove,
        Part::Target(_) => Id::SurfacePartTarget,
        Part::Own => Id::SurfaceEntryPath,
        Part::Argument(_) => Id::SurfacePartArgument,
    }
}

/// The arguments of one control, a box each to select one by, over one rule and one caption.
fn joint<'a>(
    theme: Theme,
    id: DeviceId,
    kind: JointKind,
    taken: Vec<Column>,
    lit: &[bool],
    subject: Option<&Subject>,
) -> Element<'a, Message> {
    let gaps = taken.len().saturating_sub(1) as f32 * BOX_GAP;
    let width = taken.iter().map(|column| column.width).sum::<f32>() + gaps;
    let caption = taken[0].piece.caption.clone();
    let press = msg(Action::SelectPart(id, taken[0].piece.part.clone()));
    let help = help(&taken[0].piece);
    let mut boxes = row![].spacing(BOX_GAP);
    for (column, lit) in taken.into_iter().zip(lit) {
        let press = msg(Action::SelectPart(id, column.piece.part.clone()));
        let sent = container(sent(theme, &column, *lit)).width(column.width);
        boxes = boxes.push(mouse_area(sent.clip(true)).on_press(press));
    }
    let picture_room = PICTURE.width + PICTURE_GAP;
    let caption = measure::fit_ellipsis(&caption, width - picture_room, caption_face());
    let any = lit.contains(&true);
    let picture = |ink| joint_picture(kind, theme.pixels, ink);
    let from = mouse_area(from(theme, caption, Some(&picture), any)).on_press(press);
    let drawn = column![boxes, Space::new().height(RULE_GAP), from].width(width);
    match subject {
        Some(subject) => drawn.info_about(help, subject.clone(), Message::Info),
        None => drawn.into(),
    }
}

/// One part: what is sent, a rule, and where it comes from.
fn draw<'a>(theme: Theme, column: Column, lit: bool) -> Element<'a, Message> {
    let sent = sent(theme, &column, lit);
    let Column { piece, width, .. } = column;
    let drawn = piece.control;
    let picture = drawn.map(|control| move |ink| picture(control, theme.pixels, ink));
    let picture = picture
        .as_ref()
        .map(|p| p as &dyn Fn(Color) -> Element<'a, Message>);
    let from = from(theme, piece.caption, picture, lit);
    column![sent, Space::new().height(RULE_GAP), from]
        .width(width)
        .clip(true)
        .into()
}

/// What a part sends, in its box where it is a value.
fn sent<'a>(theme: Theme, column: &Column, lit: bool) -> Element<'a, Message> {
    let piece = &column.piece;
    let ink = (piece.ownership).map_or(theme.control_foreground, |o| o.ink(&theme, true));
    let boxed = piece.boxed;
    let padding = piece.padding();
    container(Element::from(Steady::new(column.laid(), value_face(), ink)))
        .height(VALUE_HEIGHT)
        .padding(iced::Padding::ZERO.horizontal(padding))
        .align_y(iced::alignment::Vertical::Center)
        .style(move |_| {
            let style = if boxed {
                box_style(&theme)
            } else {
                container::Style::default()
            };
            if lit {
                theme.selected_value(style)
            } else {
                style
            }
        })
        .into()
}

/// The rule under what is sent, and the caption with the picture of the control before it.
fn from<'a>(
    theme: Theme,
    caption: String,
    picture: Option<&dyn Fn(Color) -> Element<'a, Message>>,
    lit: bool,
) -> Element<'a, Message> {
    let ink = if lit {
        theme.selection_ink
    } else {
        theme.control_foreground
    };
    let mut from = row![].spacing(PICTURE_GAP).align_y(iced::Alignment::Center);
    from = from.push(picture.map(|picture| picture(ink)));
    let from = from.push(
        text(caption)
            .size(CAPTION_SIZE)
            .color(ink)
            .wrapping(text::Wrapping::None),
    );
    let rule = container(Space::new().width(Length::Fill).height(RULE))
        .style(move |_| container::Style::default().background(theme.text_disabled));
    column![
        rule,
        Space::new().height(RULE_GAP),
        container(from)
            .height(CAPTION_HEIGHT)
            .align_y(iced::alignment::Vertical::Center),
    ]
    .into()
}

/// A joint control in `PICTURE`'s room: a pad with its handle, a colour's bar over its chips, or a span's
/// bar on the line of its range.
fn joint_picture<'a>(
    kind: JointKind,
    pixels: crate::control::pixels::Pixels,
    ink: Color,
) -> Element<'a, Message> {
    let block = move |width: f32, height: f32| {
        container(Space::new().width(width).height(height))
            .style(move |_| container::Style::default().background(ink))
    };
    if let JointKind::Colour(_) = kind {
        let chips = row![block(2.0, 2.0), block(2.0, 2.0), block(2.0, 2.0)].spacing(2.0);
        return column![block(PICTURE.width, 4.0), chips]
            .spacing(1.0)
            .into();
    }
    if kind == JointKind::Span {
        let (end, line) = (3.0, pixels.line(1.0));
        let bar = block(PICTURE.width - 2.0 * end, 4.0);
        return row![block(end, line), bar, block(end, line)]
            .align_y(iced::Alignment::Center)
            .into();
    }
    let handle = container(Space::new().width(2.0).height(2.0))
        .style(move |_| container::Style::default().background(ink));
    let handle = container(handle).padding(iced::Padding::ZERO.left(4.0).top(1.0));
    container(handle)
        .width(PICTURE.width)
        .height(PICTURE.height)
        .padding(pixels.line(1.0))
        .style(move |_| container::Style {
            border: Border {
                color: ink,
                width: pixels.line(1.0),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

/// A control in `PICTURE`'s room: a slider part filled, a dial with its hand, a number at the right of
/// its box, a toggle's lamp, an Enum's arrow and a text's first letters.
fn picture<'a>(
    control: FieldControl,
    pixels: crate::control::pixels::Pixels,
    ink: Color,
) -> Element<'a, Message> {
    let iced::Size { width, height } = PICTURE;
    if control == FieldControl::Enum {
        return container(crate::control::arrow::alone(pixels, ink))
            .center_x(width)
            .into();
    }
    let dial = control == FieldControl::Dial;
    let radius = if dial { height / 2.0 } else { 0.0 };
    let width = if dial || control == FieldControl::Toggle {
        height
    } else {
        width
    };
    // The filled part inside the frame: from its left, how far, and how wide.
    let edge = pixels.line(1.0);
    let inside = width - 2.0 * edge;
    let (from, wide) = match control {
        FieldControl::Slider => (0.0, inside / 2.0),
        FieldControl::Dial => ((inside - edge) / 2.0, edge),
        FieldControl::NumberBox => (inside - 3.0, 2.0),
        FieldControl::Text => (1.0, 2.0),
        FieldControl::Toggle | FieldControl::Enum | FieldControl::Colour => (0.0, inside),
    };
    let tall = (height - 2.0 * edge) / if dial { 2.0 } else { 1.0 };
    let mark = container(Space::new().width(wide).height(tall))
        .style(move |_| container::Style::default().background(ink));
    container(row![Space::new().width(from), mark])
        .width(width)
        .height(height)
        .padding(edge)
        .style(move |_| container::Style {
            border: Border {
                color: ink,
                width: pixels.line(1.0),
                radius: radius.into(),
            },
            ..Default::default()
        })
        .into()
}

/// What a part of the address that isn't the entry's own says about itself, in a sentence: where it
/// comes from and where to change it.
pub(super) fn about(surface: SurfaceView<'_>, shown: &Shown, part: &Part) -> Option<String> {
    let piece = shown.pieces.iter().find(|p| p.part == *part)?;
    let Piece { text, caption, .. } = piece;
    Some(match part {
        Part::Above(_) if caption == "Output" => format!(
            "{text} comes from the Path of the Output this track sends to. Change it on the Output; \
             every message sent there follows."
        ),
        Part::Above(_) => {
            let owner = if caption == "Group" {
                "the group this track is in"
            } else {
                "this track"
            };
            format!(
                "{text} comes from the Path of {owner}. Change it there; every message sent \
                 through it follows."
            )
        }
        Part::Target(_) if piece.boxed => {
            let name = caption.trim_matches(['{', '}']);
            let kind = surface.variables().iter().find(|v| v.name == name)?;
            format!(
                "{text} is what the variable {caption} holds now, of {}. Its braces stand in the \
                 Target Path, at the left; its number is on the face. Delete takes them out of the path \
                 and keeps the variable.",
                kind.values.text()
            )
        }
        Part::Target(_) => format!(
            "{text} is from this Surface's Target Path, at the left. It goes in front of every path \
             here that isn't Absolute."
        ),
        Part::Own | Part::Argument(_) => return None,
    })
}
