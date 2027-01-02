//! The Triggers face as drawn: the heading, the rows (closed, each a pad; open, each a line to type in,
//! with its number the pad), and the foot.
use super::foot;
use super::mapped::{range_text, readout, sources};
use super::strip::{self, Rows, Ticks};
use super::{Action, destination, key, msg, scroll_id, selected, width};
use crate::app::App;
use crate::control::help::Help as _;
use crate::control::measure::{Face, width_kept};
use crate::control::pad::{self, Pad, Shape};
use crate::control::{Glyph, SizeRole, Text as TextKind, device_layout, menu};
use crate::control_focus::View;
use crate::device_chain::entry_menu;
use crate::device_chain::foot_line::Touched;
use crate::device_chain::hover;
use crate::device_chain::monitor_face::column_text;
use crate::device_chain::reorder::{self, SlotDrag};
use crate::drafts::{Control, ControlId, TriggersField};
use crate::info::{Id, Subject};
use crate::messages::Message;
use crate::style::detail;
use iced::alignment::Vertical;
use iced::widget::{Space, column, container, mouse_area, row, scrollable, stack, text};
use iced::{Color, Element, Length, Size};
use qtable_engine::model::{
    ControlRef, Device, DeviceId, EventRef, TrackId, TriggerRow, TriggersDevice,
};

/// The count in the heading.
fn count(rows: usize) -> String {
    match rows {
        1 => "1 TRIGGER".to_owned(),
        n => format!("{n} TRIGGERS"),
    }
}

pub(in crate::device_chain) fn view<'a>(
    app: &'a App,
    device: &'a Device,
    location: View,
) -> Element<'a, Message> {
    let (Some(list), Some((track, _))) = (device.triggers(), app.project().device(device.id))
    else {
        return Space::new().into();
    };
    let track = track.id;
    let on = crate::device_chain::shown_on(app, device);
    let rows = if device.expanded {
        open_rows(app, device, list, track, on, location)
    } else {
        pads(app, device, list, track, on, location)
    };
    let foot = if device.expanded {
        foot::typing(app, device, list, track, on, location)
    } else {
        // Lower than the open foot's fields: it stands on their lower edge.
        container(foot::line(app, device.id, location))
            .height(detail::TRIGGERS_FOOT_HEIGHT)
            .align_y(iced::alignment::Vertical::Bottom)
            .into()
    };
    let face = column![
        band(app, device, list, track),
        Space::new().height(detail::DEVICE_HEADING_GAP),
        rows,
        Space::new().height(detail::TRIGGERS_FOOT_GAP),
        foot,
    ];
    container(face)
        .padding(detail::DEVICE_BODY_INSET)
        .width(width(device))
        .height(Length::Fill)
        .into()
}

/// The heading: the count, and at the right what fires the rows, the notes a range over the list
/// reaches or that some row has a note or key of its own.
fn band<'a>(
    app: &'a App,
    device: &'a Device,
    list: &'a TriggersDevice,
    track: TrackId,
) -> Element<'a, Message> {
    let theme = app.theme;
    let project = app.project();
    let word = |label: String| device_layout::heading_text(theme, label);
    let title = word(count(list.entries.len()));
    let mut words = row![];
    if device.expanded {
        let before =
            detail::TRIGGERS_NUMBER_WIDTH + detail::TRIGGERS_NAME_WIDTH + 3.0 * detail::CONTROL_GAP;
        words = words.push(container(title).width(before));
        words = words.push(word("MESSAGE".to_owned()));
    } else {
        words = words.push(title);
    }
    let mapped = |row: &TriggerRow| !sources(project, track, &row.key, device.id).is_empty();
    let fired_by = range_text(project, track, device.id)
        .map(|range| range.to_uppercase())
        .or_else(|| (list.entries.iter().any(mapped)).then(|| "MAPPED".to_owned()));
    if let Some(fired_by) = fired_by {
        words = words
            .push(Space::new().width(Length::Fill))
            .push(word(fired_by))
            .push(Space::new().width(room_at_right(app, device, list) + detail::CONTROL_GAP));
    }
    let band = device_layout::heading_band(theme, words.width(Length::Fill));
    // In MIDI Map Mode the heading stands for the list as a whole: click it, press the pad for the
    // first row, and the notes above it fire the rows below. Keys have no range, so Key Map Mode
    // leaves it dark.
    let mut identity = crate::control::help::Identity::new(Id::TriggersList);
    identity.drives =
        (app.map_mode.mode == crate::map_mode::Mode::Midi).then_some(ControlRef::EventList {
            track,
            device: device.id,
        });
    crate::control::help::widget_with(band, identity, None, Message::Info)
}

/// How the rows stand in the list, open or closed.
pub(super) fn rows_of(app: &App, device: &Device, list: &TriggersDevice) -> Rows {
    let count = list.entries.len();
    if !device.expanded {
        let gap = detail::DEVICE_ROW_GAP;
        return Rows {
            count,
            pitch: pad_height(count) + gap,
            gap,
            chosen: None,
        };
    }
    let chosen = selected(app, device.id).and_then(|key| {
        let at = list.position(&key)?;
        let lines = lines_shown(app, device.id, &list.entries[at], true);
        Some((at, row_height(lines) - row_height(1)))
    });
    Rows {
        count,
        pitch: detail::TRIGGERS_ROW_HEIGHT + detail::TRIGGERS_ROW_GAP,
        gap: detail::TRIGGERS_ROW_GAP,
        chosen,
    }
}

/// The width the strip takes at the right of the list, where its rows need one.
fn room_at_right(app: &App, device: &Device, list: &TriggersDevice) -> f32 {
    if rows_of(app, device, list).height() > detail::TRIGGERS_LIST_HEIGHT {
        detail::TRIGGERS_SCROLL_ROOM
    } else {
        0.0
    }
}

/// The lines of the list, scrolling where they are more than fit, with the strip at their right then.
fn scrolled<'a>(
    app: &'a App,
    (device, list, on): (&'a Device, &'a TriggersDevice, bool),
    lines: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let rows = rows_of(app, device, list);
    let room_at_right = room_at_right(app, device, list);
    let lines = column(lines)
        .spacing(rows.gap)
        .padding(iced::Padding::ZERO.right(room_at_right));
    let lines = crate::control::viewport::scrolled(app.theme.pixels, lines, |shown| {
        scrollable(shown)
            .id(scroll_id(device.id))
            .direction(scrollable::Direction::Vertical(strip::scrollbar()))
            .style(strip::style(app.theme))
            .width(Length::Fill)
            .height(detail::TRIGGERS_LIST_HEIGHT)
    });
    // One tree whether it scrolls or not, so a list keeps its place as rows come and go.
    let ticks =
        (room_at_right > 0.0).then(|| strip::over(Ticks::of(app, (device.id, list, on), rows)));
    stack![lines, ticks].into()
}

/// How high each of `rows` pads stands: a short list fills the height, and a long one scrolls.
pub(super) fn pad_height(rows: usize) -> f32 {
    let rows = rows.max(1) as f32;
    let gaps = (rows - 1.0) * detail::DEVICE_ROW_GAP;
    ((detail::TRIGGERS_LIST_HEIGHT - gaps) / rows)
        .floor()
        .clamp(detail::TRIGGERS_PAD_HEIGHT, detail::TRIGGERS_PAD_MOST)
}

/// What an empty list says, in the middle of its place.
fn hint<'a>(app: &App, lines: [&'static str; 2]) -> Element<'a, Message> {
    let line = |line| {
        text(line)
            .size(detail::TEXT_SIZE)
            .color(app.theme.label_ink)
    };
    container(column(lines.map(|l| line(l).into())).align_x(iced::Alignment::Center))
        .center_x(Length::Fill)
        .center_y(detail::TRIGGERS_LIST_HEIGHT)
        .into()
}

/// Closed, each row is a pad: all of it fires.
fn pads<'a>(
    app: &'a App,
    device: &'a Device,
    list: &'a TriggersDevice,
    track: TrackId,
    on: bool,
    location: View,
) -> Element<'a, Message> {
    if list.entries.is_empty() {
        return hint(app, ["No triggers yet.", "Open the device to type some."]);
    }
    let room_at_right = room_at_right(app, device, list);
    let size = Size::new(
        detail::TRIGGERS_WIDTH - room_at_right,
        pad_height(list.entries.len()),
    );
    let lines = list.entries.iter().enumerate().map(|(index, row)| {
        let this = Row {
            app,
            id: device.id,
            track,
            index,
            row,
            on,
            location,
        };
        let shape = Shape::Row {
            number: detail::TRIGGERS_NUMBER_WIDTH,
        };
        let pad = stack![this.pad(size, shape), this.words(size)];
        let pad = entry_menu::on(app, pad.into(), this.menu());
        let touched = Touched::Entry(row.key.clone());
        hover::module(app, pad, device.id, touched, detail::DEVICE_ROW_GAP)
    });
    scrolled(app, (device, list, on), lines.collect())
}

/// A row of the list, and where it stands.
struct Row<'a> {
    app: &'a App,
    id: DeviceId,
    track: TrackId,
    index: usize,
    row: &'a TriggerRow,
    /// The device is on.
    on: bool,
    location: View,
}

impl<'a> Row<'a> {
    fn event(&self) -> EventRef {
        EventRef {
            device: self.id,
            key: self.row.key.clone(),
        }
    }

    fn subject(&self) -> Subject {
        Subject::Trigger(self.track, self.event())
    }

    fn menu(&self) -> Message {
        msg(Action::Menu(self.id, self.row.key.clone()))
    }

    fn lit(&self) -> bool {
        let now = std::time::Instant::now();
        // A hit on a device that is off sends nothing, so it doesn't read as taken.
        self.on && (self.app.event_feedback).lit(self.track, &self.event(), now)
    }

    /// The pad that fires the row. While Map Mode picks, it fires nothing.
    fn pad(&self, size: Size, shape: Shape) -> Element<'a, Message> {
        let id = ControlId::field_action(
            self.location,
            key(self.id, TriggersField::Fire(self.index)),
            "fire",
        );
        let drives = ControlRef::Event {
            track: self.track,
            event: self.event(),
        };
        let pad = Control::new(id, Id::TriggersFire, Pad { size, shape })
            .drives(drives)
            .inactive(!self.on)
            .lit(self.lit())
            .invalid((self.app.event_feedback).failed(&self.event()));
        let fire = msg(Action::Fire(self.id, self.row.key.clone()));
        let fire = (!self.app.map_mode.on).then_some(fire);
        (self.app.controls()).about(&self.subject()).pad(pad, fire)
    }

    /// The first ink of what is written on the pad, and the quieter one.
    fn inks(&self) -> (Color, Color) {
        let theme = self.app.theme;
        if self.lit() {
            (theme.pad_hit_ink, theme.pad_hit_ink)
        } else if self.on {
            (theme.pad_name, theme.control_foreground)
        } else {
            (theme.text_disabled, theme.text_disabled)
        }
    }

    /// The number, ending where every number ends.
    fn number(&self, ink: Color) -> Element<'a, Message> {
        let number = (self.index + 1).to_string();
        let end = Length::Fixed(detail::TRIGGERS_NUMBER_END);
        column_text(number, ink, end, true)
    }

    /// The note or key mapped to the row.
    fn note(&self) -> String {
        sources(self.app.project(), self.track, &self.row.key, self.id)
            .first()
            .map(readout)
            .unwrap_or_default()
    }

    /// The square of a row that fires when the track stops, beside its note.
    fn stop_mark(&self, ink: Color) -> Option<Element<'a, Message>> {
        let size = detail::TRIGGERS_STOP_MARK;
        let mark = || menu::glyph_view(self.app.theme.pixels, Glyph::Stop, size, ink);
        (self.row.on_stop).then(|| container(mark()).width(detail::TRIGGERS_STOP_ROOM).into())
    }

    fn stop_room(&self) -> f32 {
        if self.row.on_stop {
            detail::TRIGGERS_STOP_ROOM
        } else {
            0.0
        }
    }

    /// What is written on a closed row's pad: the number, the name or else the message, and the note. A
    /// tall pad has the message of a named row on a second line.
    fn words(&self, size: Size) -> Element<'a, Message> {
        let (ink, quiet) = self.inks();
        let gap = detail::TRIGGERS_NUMBER_WIDTH - detail::TRIGGERS_NUMBER_END + detail::CONTROL_GAP;
        let note = self.note();
        let note_width = width_kept(&note, Face::canvas(detail::TEXT_SIZE as f32)).ceil();
        let room = size.width - detail::TRIGGERS_NUMBER_END - gap - pad::ROW_BURST_ROOM;
        let beside_note = room - note_width - self.stop_room() - detail::CONTROL_GAP;
        let named = !self.row.name.is_empty();
        let first = if named {
            let name = Length::Fixed(beside_note);
            column_text(self.row.name.clone(), ink, name, false)
        } else {
            message(self.row, ink, quiet, beside_note)
        };
        let first = row![
            self.number(quiet),
            Space::new().width(gap),
            container(first).width(beside_note + detail::CONTROL_GAP),
            self.stop_mark(ink),
            column_text(note, ink, Length::Fixed(note_width), false),
        ]
        .align_y(Vertical::Center);
        let tall = size.height >= pad::TALL_ROW;
        if !tall {
            return container(first)
                .height(size.height)
                .align_y(Vertical::Center)
                .into();
        }
        let mut lines = column![first];
        if named {
            let second = message(self.row, quiet, quiet, room);
            let before = Space::new().width(detail::TRIGGERS_NUMBER_END + gap);
            lines = lines.push(row![before, second]);
        }
        // Both lines of a tall pad, or the one, from the same place at its top.
        container(lines)
            .padding(iced::Padding::ZERO.top(pad::first_line(size.height)))
            .into()
    }
}

/// The row's message in `room`: its first line, and in the `quiet` ink how many more it has.
fn message<'a>(row: &TriggerRow, ink: Color, quiet: Color, room: f32) -> Element<'a, Message> {
    let (shown, more) = crate::block_lines::compact(&row.block);
    let more = crate::block_lines::more_lines(more);
    if more.is_empty() {
        return column_text(shown, ink, Length::Fixed(room), false);
    }
    let gap = 2.0 * detail::CONTROL_GAP;
    let taken = width_kept(&more, Face::canvas(detail::COMPACT_TEXT_SIZE as f32)).ceil() + gap;
    let own = width_kept(&shown, Face::canvas(detail::TEXT_SIZE as f32)).ceil();
    let more = text(more)
        .size(detail::COMPACT_TEXT_SIZE)
        .color(quiet)
        .wrapping(text::Wrapping::None);
    row![
        column_text(shown, ink, Length::Fixed(own.min(room - taken)), false),
        more
    ]
    .spacing(gap)
    .align_y(Vertical::Center)
    .into()
}

/// Open, the rows to select, type in and drag.
fn open_rows<'a>(
    app: &'a App,
    device: &'a Device,
    list: &'a TriggersDevice,
    track: TrackId,
    on: bool,
    location: View,
) -> Element<'a, Message> {
    if list.entries.is_empty() {
        let how = "/cue/go 1 adds one. /{0..48}/id adds 49. Paste a list to add a row a line.";
        let lines = ["Type a message below and press Return to add a row.", how];
        return hint(app, lines);
    }
    let chosen = selected(app, device.id);
    let drag = app
        .device_chain
        .entry_drag
        .as_ref()
        .filter(|drag| drag.device == device.id && drag.moved);
    let mut dragged_title = None;
    let room_at_right = room_at_right(app, device, list);
    let lines: Vec<Element<'a, Message>> = list
        .entries
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let this = Row {
                app,
                id: device.id,
                track,
                index,
                row,
                on,
                location,
            };
            let line = this.open_line(chosen.as_ref() == Some(&row.key), room_at_right);
            let line = entry_menu::on(app, line, this.menu());
            let slot = drag.map(|drag| {
                if drag.key == row.key {
                    dragged_title = Some(row_label(row));
                }
                let at = drag.over.as_ref().filter(|l| l.beside == row.key);
                SlotDrag {
                    accepts: drag.key != row.key,
                    dragged: drag.key == row.key,
                    line: at.map(|l| l.after),
                    moves: at.is_some_and(|l| destination(list, &drag.key, l).is_some()),
                    landing: drag.over.is_some(),
                }
            });
            reorder::slot(
                line,
                row.key.clone(),
                slot,
                reorder::Edges::ROWS,
                app.theme,
                messages(),
            )
        })
        .collect();
    let body = scrolled(app, (device, list, on), lines);
    let region = app
        .device_chain
        .entry_drag
        .as_ref()
        .filter(|drag| drag.device == device.id)
        .map(|drag| (dragged_title.filter(|_| drag.moved), drag.over.is_some()));
    reorder::region(body, region, app.theme, messages())
}

fn messages() -> reorder::Messages {
    reorder::Messages {
        over: |landing| msg(Action::ReorderOver(landing)),
        drop: msg(Action::ReorderDrop),
        cancel: msg(Action::ReorderCancel),
        gap: detail::TRIGGERS_ROW_GAP,
    }
}

impl<'a> Row<'a> {
    /// An open device's row: its number, the pad that fires it, then its name and message, typed in
    /// place when it is the selected row, and the note or key mapped to it. The strip takes `room_at_right`.
    fn open_line(&self, chosen: bool, room_at_right: f32) -> Element<'a, Message> {
        let (app, id, row) = (self.app, self.id, self.row);
        let theme = app.theme;
        let height = detail::TRIGGERS_ROW_HEIGHT;
        let subject = self.subject();
        let (ink, _) = self.inks();
        let cap = Size::new(detail::TRIGGERS_NUMBER_WIDTH, height);
        let number = container(self.number(ink)).center_y(height);
        let fire = stack![self.pad(cap, Shape::Cap), number];
        let ink = if self.on {
            theme.control_foreground
        } else {
            theme.text_disabled
        };
        let end = detail::TRIGGERS_NOTE_WIDTH - detail::CONTROL_GAP;
        let note = column_text(self.note(), ink, Length::Fixed(end), true);
        let middle: Element<'a, Message> = if chosen {
            let name = field(
                app,
                id,
                TriggersField::Name,
                &row.name,
                self.location,
                &subject,
            );
            row![
                name.width(detail::TRIGGERS_NAME_WIDTH),
                container(message_stack(app, id, row, self.location, &subject)).width(Length::Fill),
            ]
            .spacing(detail::CONTROL_GAP)
            .into()
        } else {
            let name = Length::Fixed(detail::TRIGGERS_NAME_WIDTH);
            let room = detail::TRIGGERS_EXPANDED_WIDTH
                - room_at_right
                - detail::TRIGGERS_NUMBER_WIDTH
                - detail::TRIGGERS_NAME_WIDTH
                - detail::TRIGGERS_NOTE_WIDTH
                - self.stop_room()
                - 2.0 * detail::CONTROL_GAP;
            let words = row![
                column_text(row.name.clone(), ink, name, false),
                message(row, ink, ink, room),
            ]
            .spacing(detail::CONTROL_GAP);
            let words = container(words).width(Length::Fill).center_y(height);
            let words = words.info_about(Id::TriggersRow, subject.clone(), Message::Info);
            mouse_area(words)
                .on_press(msg(Action::Grab(id, row.key.clone())))
                .into()
        };
        // The selected row grows a line for each further line of its block; the number and the
        // note stay by its first.
        row![
            fire,
            Space::new().width(detail::CONTROL_GAP),
            container(middle).width(Length::Fill),
            self.stop_mark(ink)
                .map(|mark| container(mark).center_y(height)),
            container(note).center_y(height),
            Space::new().width(detail::CONTROL_GAP),
        ]
        .align_y(iced::Alignment::Start)
        .height(row_height(lines_shown(app, id, row, chosen)))
        .into()
    }
}

/// How many lines row `row` shows: the selected row its stack's, every other row one.
pub(super) fn lines_shown(app: &App, id: DeviceId, row: &TriggerRow, chosen: bool) -> usize {
    if !chosen {
        return 1;
    }
    crate::block_lines::lines(&stack_text(app, id, row)).len()
}

/// An open row's height for `lines` lines.
pub(super) fn row_height(lines: usize) -> f32 {
    let lines = lines.max(1) as f32;
    lines * detail::TRIGGERS_ROW_HEIGHT + (lines - 1.0) * detail::BLOCK_LINE_GAP
}

/// The selected row's message stack text: its draft, else its block's lines.
fn stack_text(app: &App, id: DeviceId, row: &TriggerRow) -> String {
    app.drafts
        .values
        .get(&key(id, TriggersField::Message))
        .cloned()
        .unwrap_or_else(|| crate::block_lines::text(&row.block))
}

/// The selected row's message, typed in place as a stack of line fields (`block_lines`): one
/// field for one line, a line each for a block, the field one control round them all.
fn message_stack<'a>(
    app: &'a App,
    id: DeviceId,
    row: &TriggerRow,
    location: View,
    subject: &Subject,
) -> Element<'a, Message> {
    let draft = key(id, TriggersField::Message);
    let value = stack_text(app, id, row);
    let error = app.drafts.errors.get(&draft).map(String::as_str);
    let controls = crate::control::widgets::Controls::new(app.theme, &app.control_focus);
    let track = app.project().device(id).map(|(track, _)| track.id);
    let lines = crate::block_lines::lines(&value);
    let stacked = lines.len() > 1;
    let control_id = ControlId::field(location, draft);
    let faces = lines
        .iter()
        .enumerate()
        .map(|(at, line)| {
            let whole = value.clone();
            // The block with this line as it is typed.
            let block = move |typed: &str| crate::block_lines::replaced(&whole, at, typed);
            let (keyed, asked) = (block.clone(), block.clone());
            let line_subject = if stacked {
                Subject::BlockLine(Box::new(subject.clone()), at)
            } else {
                subject.clone()
            };
            controls.about(&line_subject).text_line(
                Control::new(
                    control_id,
                    Id::TriggersMessage,
                    TextKind {
                        placeholder: if at == 0 { "/path" } else { "" }.into(),
                    },
                )
                .role(SizeRole::Row {
                    height: detail::TRIGGERS_ROW_HEIGHT,
                })
                .input_id(Some(crate::block_lines::input_id(draft, at)))
                .invalid(crate::block_lines::refuses(error, at)),
                line,
                move |typed| msg(Action::Draft(draft, block(&typed))),
                msg(Action::Submit(draft)),
                move |typed: &str| {
                    crate::block_lines::keys(&keyed(typed), at, move |text, line| {
                        msg(Action::Lines(draft, text, line))
                    })
                },
                crate::completion::of_app(app, track).map(|completing| {
                    completing.asking(move |typed, caret| {
                        msg(Action::Ask(crate::browser::reference::Asked {
                            key: draft,
                            text: asked(typed),
                            line: at,
                            caret,
                            single: false,
                        }))
                    })
                }),
            )
        })
        .collect();
    controls.stack(control_id, true, error.is_some(), faces)
}

/// A field typed in place: its draft, else `stored`.
fn field<'a>(
    app: &'a App,
    id: DeviceId,
    field: TriggersField,
    stored: &str,
    location: View,
    subject: &Subject,
) -> container::Container<'a, Message> {
    let draft = key(id, field);
    let value = app
        .drafts
        .values
        .get(&draft)
        .cloned()
        .unwrap_or_else(|| stored.to_owned());
    let (help, placeholder) = match field {
        TriggersField::Name => (Id::TriggersName, "Name"),
        _ => (Id::TriggersMessage, "/path"),
    };
    let input = crate::control::widgets::Controls::new(app.theme, &app.control_focus)
        .about(subject)
        .text(
            Control::new(
                ControlId::field(location, draft),
                help,
                TextKind {
                    placeholder: placeholder.into(),
                },
            )
            .role(SizeRole::Row {
                height: detail::TRIGGERS_ROW_HEIGHT,
            })
            .invalid(app.drafts.errors.contains_key(&draft)),
            &value,
            move |v| msg(Action::Draft(draft, v)),
            msg(Action::Submit(draft)),
        );
    container(input)
}

/// What a row reads where it has one line of room: its name, else its message, a block's
/// first line that isn't a comment and the count of the others (`/cue/go 1  +2`).
pub(super) fn row_label(row: &TriggerRow) -> String {
    if row.name.is_empty() {
        crate::block_lines::compact_text(&row.block)
    } else {
        row.name.clone()
    }
}
