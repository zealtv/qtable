//! The Mod tab as drawn: what it is about, the list, and under it the inspector.
use super::lines::{Key, Line, PITCH, Row};
use super::{Action, Subject, inspector, lines, msg};
use crate::app::App;
use crate::control::double_click::on_double_click_in;
use crate::control::measure::{Face, fit_ellipsis_kept, fit_middle, width_kept};
use crate::control::rule::{Axis, Level, rule};
use crate::control::{Button, SizeRole, Text as TextKind, Theme, Toggle, viewport};
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::lfo_face;
use crate::drafts::{Control, ControlId};
use crate::info::{Id, Subject as Told};
use crate::messages::Message;
use crate::modulation_names::stuck;
use crate::style::detail;
use iced::alignment::Vertical;
use iced::widget::{Space, column, container, mouse_area, responsive, row, scrollable, text};
use iced::{Color, Element, Length, Point, Rectangle, Size, mouse};
use qtable_engine::model::DeviceId;

/// Room the text keeps from the column's edge.
pub(super) const INSET: f32 = 6.0;
/// Room Hold and the filter keep from it.
const FIELD_INSET: f32 = 4.0;
const HOLD_WIDTH: f32 = 38.0;
/// The × beside it.
const LET_GO_WIDTH: f32 = 18.0;
/// The + of a row to add, at its right end, and the triangle beside it.
const PLUS_WIDTH: f32 = 14.0;
const TRIANGLE_WIDTH: f32 = 18.0;

pub(super) fn rows_id() -> iced::widget::Id {
    iced::widget::Id::new("sidebar-modulation-rows")
}

pub(in crate::sidebar) fn view(app: &App) -> Element<'_, Message> {
    let theme = app.theme;
    // Clear of the column's outline, which is drawn over its content.
    let frame = theme.pixels.line(detail::REGION_FRAME);
    let body = responsive(move |size| {
        let line = theme.pixels.line(1.0);
        let above = 3.0 * detail::MAPPING_STRIP_HEIGHT;
        let least = above + detail::MAPPING_LIST_MIN_ROWS * PITCH;
        let inspector =
            detail::MODULATION_INSPECTOR_HEIGHT.min((size.height - least - line).max(0.0));
        let room = (size.height - above - line - inspector).max(0.0);
        app.sidebar.modulation.room.set(room);
        let columns = Columns::within(size.width, &subject(app));
        column![
            title(app, size.width),
            filter(app),
            heads(app, columns),
            container(list(app, columns, room)).height(room).clip(true),
            rule(&theme, Axis::Horizontal, Level::Deep),
            inspector::view(app, inspector),
        ]
        .into()
    });
    container(body)
        .padding(iced::Padding::new(frame).top(0.0))
        .into()
}

/// What the lines shown are about, which `follow` keeps with the selection.
fn subject(app: &App) -> Subject {
    let asked = app.sidebar.modulation.asked.as_ref();
    asked.map_or(Subject::Everything, |asked| asked.subject.clone())
}

/// The list's columns in a row, between its insets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Columns {
    pub source: f32,
    pub control: f32,
    pub depth: f32,
}

impl Columns {
    /// Under a modulator every row is its own, so there is no Source. Under a control every row names that control,
    /// and what tells them apart is the source, which takes most of the room, and all of it in a column with too
    /// little for both. With every modulation listed both ends differ from row to row, and two LFOs are told apart
    /// by what follows their name: there the two share the room.
    pub(super) fn within(width: f32, subject: &Subject) -> Self {
        let depth = detail::MODULATION_DEPTH_WIDTH;
        let least = detail::MODULATION_SOURCE_WIDTH;
        let rest = (width - 2.0 * INSET - depth - least).max(0.0);
        let both = (width - 2.0 * INSET - depth).max(0.0);
        let narrow = both < 2.0 * least;
        let (source, control) = match subject {
            Subject::Control(_) if narrow => (both, 0.0),
            Subject::Modulator(_) => (0.0, both),
            Subject::Control(_) => (rest, least),
            Subject::Everything => {
                let half = (both / 2.0).floor();
                (half, both - half)
            }
        };
        Self {
            source,
            control,
            depth,
        }
    }
}

fn face() -> Face {
    Face::canvas(detail::TEXT_SIZE as f32)
}

fn words<'a>(words: String, ink: Color) -> text::Text<'a> {
    (text(words).size(detail::TEXT_SIZE).color(ink)).wrapping(text::Wrapping::None)
}

fn small<'a>(words: &str, room: f32, ink: Color) -> Element<'a, Message> {
    let size = detail::COMPACT_TEXT_SIZE;
    let words = fit_ellipsis_kept(words, room, Face::canvas(size as f32));
    text(words)
        .size(size)
        .color(ink)
        .wrapping(text::Wrapping::None)
        .into()
}

/// A name in the room there is, cut in the middle where it must be, since its end tells it from its neighbours.
/// Nothing where not a letter of it fits: a mark alone says less than none.
fn cut(name: &str, room: f32, face: Face) -> String {
    let cut = fit_middle(name, room, face);
    if cut == "\u{2026}" {
        return String::new();
    }
    cut
}

/// `LFO moves`, `Dimmer is moved by`: a long name is cut, and what it says of it only in a column with no room for
/// that and any of the name.
pub(super) fn titled(name: &str, says: &str, room: f32, face: Face) -> String {
    let whole = format!("{name}{says}");
    if width_kept(&whole, face) <= room {
        return whole;
    }
    match cut(name, room - width_kept(says, face), face) {
        name if name.is_empty() => fit_ellipsis_kept(&whole, room, face),
        name => format!("{name}{says}"),
    }
}

/// The room of the title beside the × and Hold in a column this wide.
pub(super) fn title_room(width: f32) -> f32 {
    width - 2.0 * INSET - LET_GO_WIDTH - 2.0 * detail::CONTROL_GAP - HOLD_WIDTH - FIELD_INSET
}

fn title(app: &App, width: f32) -> Element<'_, Message> {
    let subject = subject(app);
    let says = match subject {
        Subject::Modulator(_) => " moves",
        Subject::Control(_) => " is moved by",
        Subject::Everything => "Every modulation",
    };
    let face = Face {
        font: detail::HEADING_FONT,
        ..face()
    };
    let name = lines::called(app, &subject).unwrap_or_default();
    let title = titled(&name, says, title_room(width), face);
    let words = words(title, app.theme.control_foreground).font(detail::HEADING_FONT);
    let title = container(words)
        .padding([0.0, INSET])
        .width(Length::Fill)
        .height(detail::MAPPING_STRIP_HEIGHT)
        .align_y(Vertical::Center)
        .clip(true);
    let hold = Toggle {
        label: "Hold".into(),
    };
    let hold = Control::new(id("hold"), Id::ModulationHold, hold)
        .role(SizeRole::Fixed {
            width: HOLD_WIDTH,
            height: detail::COLUMN_TAB_HEIGHT,
        })
        .lit(app.sidebar.modulation.held.is_some());
    let hold = app.controls().toggle(hold, msg(Action::Hold));
    let cross = Button {
        face: crate::control::Face::Text("\u{d7}".into()),
        latched: false,
    };
    let let_go = Control::new(id("let-go"), Id::ModulationLetGo, cross)
        .role(SizeRole::Fixed {
            width: LET_GO_WIDTH,
            height: detail::COLUMN_TAB_HEIGHT,
        })
        .enabled(subject != Subject::Everything);
    let let_go = app.controls().button(let_go, msg(Action::LetGo));
    row![
        crate::info::help(title, Id::ModulationSubject),
        let_go,
        hold
    ]
    .spacing(detail::CONTROL_GAP)
    .padding(iced::Padding::ZERO.right(FIELD_INSET))
    .align_y(iced::Alignment::Center)
    .into()
}

pub(super) fn id(name: &'static str) -> ControlId {
    ControlId::action(View::Modulation, name, ControlOwner::Song)
}

fn filter(app: &App) -> Element<'_, Message> {
    let kind = TextKind {
        placeholder: "Filter".into(),
    };
    let height = detail::MAPPING_STRIP_HEIGHT;
    let field = app.controls().text(
        Control::new(id("filter"), Id::ModulationFilter, kind).role(SizeRole::Row { height }),
        &app.sidebar.modulation.filter,
        |text| msg(Action::Filter(text)),
        msg(Action::Nothing),
    );
    container(field).padding([0.0, FIELD_INSET]).into()
}

fn cell<'a>(
    content: impl Into<Element<'a, Message>>,
    width: f32,
) -> container::Container<'a, Message> {
    container(content).width(width).clip(true)
}

fn heads(app: &App, columns: Columns) -> Element<'_, Message> {
    let theme = app.theme;
    let head = |label: &str, help| {
        crate::info::help(words(label.to_owned(), theme.control_foreground), help)
    };
    let depth = cell(head("Depth", Id::LfoDepth), columns.depth);
    let source =
        (columns.source > 0.0).then(|| cell(head("Source", Id::ModulationSource), columns.source));
    container(row![
        source,
        cell(head("Control", Id::ModulationControl), columns.control),
        depth.align_x(iced::Alignment::End),
    ])
    .padding([0.0, INSET])
    .width(Length::Fill)
    .height(detail::MAPPING_STRIP_HEIGHT)
    .align_y(Vertical::Center)
    .style(move |_| container::Style {
        background: Some(theme.device_title_background.into()),
        ..Default::default()
    })
    .into()
}

fn list(app: &App, columns: Columns, room: f32) -> Element<'_, Message> {
    let state = &app.sidebar.modulation;
    let held = &state.lines;
    let shown = held.within(state.place.offset, room);
    let above = held.top(shown.start);
    let below = held.height() - held.top(shown.end);
    let lines = held.all()[shown]
        .iter()
        .map(|held| line(app, held, columns));
    viewport::scrolled(
        app.theme.pixels,
        column![Space::new().height(above)]
            .extend(lines)
            .push(Space::new().height(below)),
        |shown| {
            scrollable(shown)
                .id(rows_id())
                .direction(scrollable::Direction::Vertical(detail::overlay_scrollbar()))
                .on_scroll(|viewport| msg(Action::Scrolled(viewport.absolute_offset().y)))
                .width(Length::Fill)
                .height(Length::Fill)
        },
    )
}

fn line<'a>(app: &'a App, line: &'a Line, columns: Columns) -> Element<'a, Message> {
    let theme = app.theme;
    let ink = theme.label_ink;
    let room = columns.source + columns.control + columns.depth;
    match line {
        Line::Heading(heading) => container(column![
            Space::new().height(2.0),
            rule(&theme, Axis::Horizontal, Level::Group),
            small(&heading.to_uppercase(), room, ink),
        ])
        .padding([0.0, INSET])
        .height(detail::MODULATION_HEADING_HEIGHT)
        .clip(true)
        .into(),
        Line::Under(under) => strip(&theme, under, room),
        Line::Note(note) => container(text(*note).size(detail::TEXT_SIZE).color(ink))
            .padding([2.0, INSET])
            .into(),
        Line::Row(held) => entry(app, held, columns),
    }
}

/// Whose controls follow, on a ground of its own from edge to edge: a row's would read as one more row.
fn strip<'a>(theme: &Theme, under: &str, room: f32) -> Element<'a, Message> {
    let face = Face {
        font: detail::HEADING_FONT,
        ..face()
    };
    let name = words(cut(under, room, face), theme.control_foreground).font(detail::HEADING_FONT);
    let ground = theme.surface_highlight;
    let strip = container(name)
        .padding([0.0, INSET])
        .width(Length::Fill)
        .height(detail::MODULATION_UNDER_HEIGHT)
        .align_y(Vertical::Center)
        .style(move |_| container::Style {
            background: Some(ground.into()),
            ..Default::default()
        });
    container(strip)
        .padding(iced::Padding::ZERO.top(lines::UNDER_ABOVE))
        .height(lines::UNDER_HEIGHT)
        .into()
}

/// What stands at a row's right end, and the ink of the rest.
fn end<'a>(app: &'a App, held: &'a Row, selected: bool) -> (Element<'a, Message>, Color) {
    let theme = app.theme;
    let chosen = |ink: Color| {
        if selected {
            theme.control_on_foreground
        } else {
            ink
        }
    };
    if let Key::Join(device, id) = held.key {
        let found = app.project().device(device);
        let row = found.and_then(|(_, device)| {
            let mut rows = device.kind.modulation().iter();
            Some((device, rows.find(|row| row.id == id)?))
        });
        let Some((held, row)) = row else {
            return (Space::new().into(), chosen(theme.text_disabled));
        };
        let on = crate::device_chain::shown_on(app, held);
        let moves = on && row.on && stuck(app.project(), row).is_none();
        let ink = chosen(if moves {
            theme.control_foreground
        } else {
            theme.text_disabled
        });
        let depth = crate::modulation_names::depth(row, lfo_face::depth(app, device, id));
        let depth = fit_ellipsis_kept(&depth, detail::MODULATION_DEPTH_WIDTH, face());
        return (words(depth, ink).into(), ink);
    }
    let plus = cell(words("+".into(), chosen(theme.modulation)), PLUS_WIDTH);
    let plus = plus.align_x(iced::Alignment::End);
    let ink = chosen(theme.label_ink);
    let Key::All { of, .. } = held.key else {
        return (plus.into(), ink);
    };
    let end = row![triangle(app, of, ink), plus].align_y(iced::Alignment::Center);
    (end.into(), ink)
}

fn triangle<'a>(app: &App, of: DeviceId, ink: Color) -> Element<'a, Message> {
    let open = app.sidebar.modulation.opened.contains(&of);
    let triangle = words(if open { "\u{25bc}" } else { "\u{25b6}" }.into(), ink);
    let triangle = container(triangle.size(detail::COMPACT_TEXT_SIZE))
        .center_x(TRIANGLE_WIDTH)
        .center_y(detail::INLINE_ROW_HEIGHT);
    mouse_area(triangle)
        .on_press(msg(Action::Open(of, !open)))
        .interaction(mouse::Interaction::Pointer)
        .into()
}

fn entry<'a>(app: &'a App, held: &'a Row, columns: Columns) -> Element<'a, Message> {
    let theme: Theme = app.theme;
    let selected = app.sidebar.modulation.row.as_ref() == Some(&held.key);
    let (end, ink) = end(app, held, selected);
    // A name's end tells it from its neighbours, so a long one is cut in the middle.
    let clear = |room: f32| room - detail::CONTROL_GAP;
    let indent = f32::from(held.indent) * detail::MODULATION_INDENT;
    let source = words(cut(&held.source, clear(columns.source), face()), ink);
    let control = cut(&held.control, clear(columns.control - indent), face());
    let control = container(words(control, ink)).padding(iced::Padding::ZERO.left(indent));
    let depth = cell(end, columns.depth).align_x(iced::Alignment::End);
    let content = row![
        cell(source, columns.source),
        cell(control, columns.control),
        depth
    ]
    .align_y(iced::Alignment::Center);
    let content = container(content)
        .padding([0.0, INSET])
        .width(Length::Fill)
        .height(detail::INLINE_ROW_HEIGHT)
        .align_y(Vertical::Center)
        .style(move |_| container::Style {
            background: selected.then_some(theme.selection_background.into()),
            ..Default::default()
        });
    let line = mouse_area(content).on_press(msg(Action::Select(held.key.clone())));
    // The triangle opens and shuts, however fast it is clicked.
    let width = columns.source + columns.control + columns.depth + 2.0 * INSET;
    let end = INSET + PLUS_WIDTH;
    let part = |x: f32, width: f32| {
        let size = Size::new(width, detail::INLINE_ROW_HEIGHT);
        Rectangle::new(Point::new(x, 0.0), size)
    };
    let parts = match held.key {
        // One click has gone to its control.
        Key::Join(..) => Vec::new(),
        Key::All { .. } => vec![
            part(0.0, width - end - TRIANGLE_WIDTH),
            part(width - end, end),
        ],
        Key::Add { .. } | Key::New(_) => vec![part(0.0, width)],
    };
    let on_twice = |part| (part, msg(Action::on_return(&held.key)));
    let line = on_double_click_in(line, parts.into_iter().map(on_twice).collect());
    let help = match held.key {
        Key::Join(..) => Id::ModulationRow,
        Key::All { .. } => Id::ModulationAddAll,
        Key::Add { .. } | Key::New(_) => Id::ModulationAdd,
    };
    let told = vec![held.whole.clone(), format!("From {}", held.source)];
    let line = crate::info::region_about(
        line,
        move |_, _| Some((help, Some(Told::Sent(told.clone())))),
        Message::Info,
    );
    column![line, Space::new().height(PITCH - detail::INLINE_ROW_HEIGHT)].into()
}
