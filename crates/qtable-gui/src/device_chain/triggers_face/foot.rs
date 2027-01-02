//! The foot of the Triggers face (decided 2026-12-23), as high closed as open, so opening moves no row.
//! Closed, it reads what the row under the pointer sends, else the row last fired by hand: `2 sends
//! /lx/blackout [1]`, the line a Control Surface has at its foot. A note, a key or a clip that fires a row
//! leaves it as it is. Open, it is where the device's Path and new rows are typed, always in view.
use super::{Action, key, list, msg, selected};
use crate::app::App;
use crate::control::help::Help as _;
use crate::control::path_field::Prefix;
use crate::control::path_readout::{Boxed, Sends};
use crate::control::{PathField, SizeRole, Text as TextKind, device_layout};
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::foot_line::{self, Touched};
use crate::device_chain::hover;
use crate::drafts::{Control, ControlId, TriggersField};
use crate::info::{Id, Subject};
use crate::inspector::message_line::{self, Line};
use crate::messages::{EditMessage, Message};
use crate::style::detail;
use iced::alignment::Vertical;
use iced::widget::{container, mouse_area, row, text};
use iced::{Element, Length};
use qtable_engine::engine::TrackSnapshot;
use qtable_engine::model::{
    Device, DeviceId, EventRef, Expression, MessageBlock, PathLevel, TrackId, TriggersDevice,
};

/// The message the closed device's foot reads, with its row's number; None before a row was pointed at or
/// fired by hand.
pub(super) fn shown(app: &App, device: DeviceId) -> Option<(Line, Boxed)> {
    let Touched::Entry(key) = hover::shown(app, device)? else {
        return None;
    };
    let (track, list, _) = list(app, device)?;
    let number = list.position(key)? + 1;
    let waits = waits_for_clip(app, track, &list.row(key)?.block);
    let key = key.clone();
    let event = EventRef { device, key };
    let automation = &app.snapshot.automation;
    let (line, sends) = message_line::of_row(app.project(), automation, track, &event)?;
    let boxed = Boxed {
        name: Some(number.to_string()),
        sends: if sends && !waits && crate::device_chain::goes_out(app, device) {
            Sends::Always
        } else {
            Sends::Never
        },
        note: None,
        keeps_name: true,
    };
    Some((line, boxed))
}

/// Whether the line the foot reads, the first message of `block`, reads the clip playing on the track while
/// none plays: a press sends nothing then.
fn waits_for_clip(app: &App, track: TrackId, block: &MessageBlock) -> bool {
    let snapshot = &app.snapshot;
    let playing = |at: &TrackSnapshot| at.id == track && at.playing_slot.is_some();
    let plays = snapshot.playing && snapshot.tracks.iter().any(playing);
    let line = block.first_message();
    !plays && line.is_some_and(|line| line.expressions().any(Expression::reads_clip))
}

pub(super) fn line<'a>(app: &'a App, device: DeviceId, location: View) -> Element<'a, Message> {
    let owner = ControlOwner::Device(device);
    let id = ControlId::action(location, "triggers-message", owner);
    foot_line::display(app, (id, Id::TriggersMessageLine), shown(app, device))
}

/// The foot of the open device, where it is typed in: its Path, and at the right a new row.
pub(super) fn typing<'a>(
    app: &'a App,
    device: &'a Device,
    list: &'a TriggersDevice,
    track: TrackId,
    on: bool,
    location: View,
) -> Element<'a, Message> {
    let draft = key(device.id, TriggersField::Path);
    let value = app
        .drafts
        .values
        .get(&draft)
        .cloned()
        .unwrap_or_else(|| list.path.as_str().to_owned());
    let path = app.controls().path(
        Control::new(
            ControlId::field(location, draft),
            Id::TriggersPath,
            PathField {
                placeholder: "",
                prefix: Prefix::of(app.project(), track, PathLevel::Under, false),
                absolute: None,
                subject: Subject::DevicePath(track, device.id),
                end_when_idle: false,
                flash: None,
            },
        )
        .role(SizeRole::Fixed {
            width: detail::TRIGGERS_PATH_WIDTH,
            height: detail::TRIGGERS_FOOT_HEIGHT,
        })
        .invalid(app.drafts.errors.contains_key(&draft)),
        &value,
        move |v| msg(Action::Draft(draft, v)),
        msg(Action::Submit(draft)),
        Message::Edit(EditMessage::FocusField(draft)),
        None,
    );
    let label = device_layout::title_text(app.theme, "Path".into(), on);
    row![label, path, new_row(app, device, on, location)]
        .spacing(detail::CONTROL_GAP)
        .align_y(Vertical::Center)
        .into()
}

/// Where a new row is typed. With a row selected it is a prompt with no frame, which a press turns into
/// the field, leaving the row.
fn new_row<'a>(app: &'a App, device: &'a Device, on: bool, location: View) -> Element<'a, Message> {
    const PROMPT: &str = "Type a message, Return";
    let id = device.id;
    if selected(app, id).is_some() {
        let prompt = text(PROMPT)
            .font(crate::style::VALUE_FONT)
            .size(detail::TEXT_SIZE)
            .color(app.theme.text_disabled);
        let prompt = container(prompt)
            .padding(iced::Padding::ZERO.left(detail::TRIGGERS_FIELD_LEAD))
            .width(Length::Fill)
            .center_y(detail::TRIGGERS_FOOT_HEIGHT);
        return mouse_area(prompt.info(Id::TriggersNew, Message::Info))
            .on_press(msg(Action::New(id)))
            .into();
    }
    let draft = key(id, TriggersField::Message);
    let value = app.drafts.values.get(&draft).cloned().unwrap_or_default();
    let kind = TextKind {
        placeholder: PROMPT.into(),
    };
    let control = Control::new(ControlId::field(location, draft), Id::TriggersNew, kind)
        .role(SizeRole::Row {
            height: detail::TRIGGERS_FOOT_HEIGHT,
        })
        .enabled(true)
        .inactive(!on)
        .invalid(app.drafts.errors.contains_key(&draft));
    let typed = move |v| msg(Action::Draft(draft, v));
    // A brace here may open a fill (`{1..8}`), so the list waits for a name's letters.
    let track = app.project().device(id).map(|(track, _)| track.id);
    let completing = crate::completion::of_new_row(app, track).map(|completing| {
        completing.asking(move |typed, caret| {
            msg(Action::Ask(crate::browser::reference::Asked {
                key: draft,
                text: typed.to_owned(),
                line: 0,
                caret,
                single: true,
            }))
        })
    });
    let submit = msg(Action::Submit(draft));
    let field = (app.controls()).text_completing(control, &value, typed, submit, completing);
    container(field).width(Length::Fill).into()
}
