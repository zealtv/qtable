//! The Delivery as drawn: the face, and left of it, while the device is open, the rail and the panel. Everything
//! stands at its place in the tables below.
use super::{Action, delivery_of, msg, reference, send_all_event};
use crate::app::App;
use crate::control::help::Help as _;
use crate::control::pad::{Pad, Shape};
use crate::control::pick_field::{self, On, PickField};
use crate::control::rule::{Axis, Level, rule};
use crate::control::toggle_key::NamedKey;
use crate::control::{self, Dropdown, Number, SizeRole, Toggle, device_layout};
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::placed::Placed;
use crate::drafts::{Control, ControlId, DeliveryField, DraftKey};
use crate::info::{EntryRef, Id, Subject};
use crate::messages::{EditMessage, Message};
use crate::modulation_marks;
use crate::parameter_gesture;
use crate::style::detail;
use iced::alignment::Vertical;
use iced::widget::{Space, container, row, stack, text};
use iced::{Color, Element, Rectangle, Size};
use qtable_engine::model::{
    ControlRef, DeliveryDevice, DeliveryHits, DeliveryParameter as P, Device, EntryKey, FieldKey,
    TrackId,
};
use qtable_engine::sent::Flow;
use std::borrow::Cow;

const fn at(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle {
        x,
        y,
        width,
        height,
    }
}

const INSET: f32 = detail::DEVICE_BODY_INSET;
const LABEL: f32 = detail::DEVICE_LABEL_ROW;
const FIELD: f32 = detail::CONTROL_HEIGHT;
const NUMBER: f32 = detail::DEVICE_NUMBER_WIDTH;
const HEIGHT: f32 = detail::DEVICE_BODY_HEIGHT;

// ---- the face
/// The device's width, closed.
pub(super) const FACE: f32 = 126.0;
const ACROSS: f32 = FACE - 2.0 * INSET;
const CHANGES_ONLY: Rectangle = at(INSET, 4.0, ACROSS, 44.0);
const RESEND: Rectangle = at(INSET, 52.0, ACROSS, 44.0);
pub(super) const SEND_ALL: Rectangle = at(INSET, 100.0, ACROSS, 41.0);
pub(super) const FOOT: Rectangle = at(
    INSET,
    HEIGHT - INSET - device_layout::FOOT_HEIGHT,
    ACROSS,
    device_layout::FOOT_HEIGHT,
);
/// The room for a name on the pad, and how far in it starts, as on a Surface's.
const PAD_NAME: f32 = detail::DEVICE_CELL_STRIP;
const PAD_LEFT: f32 = detail::DEVICE_CELL_PADDING + detail::DEVICE_CELL_EDGE;
/// How far in the foot's words start.
pub(super) const FOOT_LEFT: f32 = 6.0;

// ---- the rail and the panel
/// Their width, with the rule against the face.
pub(super) const EDITOR: f32 = 368.0;
const RULES: [f32; 2] = [126.0, 367.0];
const RAIL: f32 = 8.0;
const MESSAGES: Rectangle = at(RAIL, 6.0, 110.0, pick_field::HEIGHT);
const HITS: [Rectangle; 2] = [at(RAIL, 88.0, 110.0, LABEL), at(RAIL, 104.0, 110.0, FIELD)];
const PANEL: f32 = 131.0;
const HEADING: Rectangle = at(PANEL, INSET, 114.0, device_layout::HEADING_HEIGHT);
const KEY_ARGUMENTS: [Rectangle; 2] = [
    at(PANEL, 25.0, 114.0, LABEL),
    at(PANEL, 41.0, NUMBER, FIELD),
];
const PASS_AGAIN: [Rectangle; 3] = [
    at(PANEL, 66.0, 114.0, LABEL),
    at(PANEL, 82.0, 44.0, FIELD),
    at(PANEL + 48.0, 82.0, NUMBER, FIELD),
];
const AGAIN: f32 = 253.0;
const RESEND_HEADING: Rectangle = at(AGAIN, INSET, 110.0, device_layout::HEADING_HEIGHT);
const SENT: [Rectangle; 2] = [
    at(AGAIN, 25.0, 110.0, LABEL),
    at(AGAIN, 41.0, NUMBER, FIELD),
];
const GAP: [Rectangle; 2] = [
    at(AGAIN, 66.0, 110.0, LABEL),
    at(AGAIN, 82.0, NUMBER, FIELD),
];

pub(in crate::device_chain) fn width(device: &Device) -> f32 {
    if device.expanded { EDITOR + FACE } else { FACE }
}

pub(in crate::device_chain) fn view<'a>(
    app: &'a App,
    device: &'a Device,
    location: View,
) -> Element<'a, Message> {
    let Some((track, delivery)) = delivery_of(app.project(), device.id) else {
        return Space::new().into();
    };
    let shown = Shown {
        app,
        device,
        delivery,
        track,
        location,
        on: crate::device_chain::shown_on(app, device),
    };
    if device.expanded {
        row![shown.editor(), shown.face()].into()
    } else {
        shown.face()
    }
}

/// What the foot line says. A device that is off lets everything pass and counts nothing.
pub(super) fn foot(on: bool, flow: Option<Flow>) -> String {
    match flow {
        _ if !on => "Off: everything passes".into(),
        None => "Nothing has passed".into(),
        Some(Flow { came_in, went_out }) => format!("{came_in} in · {went_out} out"),
    }
}

/// What the Changes Only key says under its name.
pub(super) fn does(changes_only: bool, again: Option<f64>) -> Cow<'static, str> {
    match again {
        _ if !changes_only => "repeats pass".into(),
        None => "no repeat passes".into(),
        Some(after) => {
            let after = format!("{after:.2}");
            let after = after.trim_end_matches('0').trim_end_matches('.');
            format!("again after {after} s").into()
        }
    }
}

/// What the Resend key says under its name.
pub(super) fn resends(sent: f64, gap: f64) -> String {
    format!("\u{d7}{sent:.0}, {gap:.0} ms apart")
}

/// The device a face shows, and where.
#[derive(Clone, Copy)]
struct Shown<'a> {
    app: &'a App,
    device: &'a Device,
    delivery: &'a DeliveryDevice,
    track: TrackId,
    location: View,
    on: bool,
}

#[derive(Clone, PartialEq)]
struct Choice(DeliveryHits);
impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.label())
    }
}

/// Words on one line, `height` high.
fn words<'a>(
    words: impl text::IntoFragment<'a>,
    height: f32,
    ink: Color,
) -> container::Container<'a, Message> {
    let words = text(words).size(detail::TEXT_SIZE).color(ink);
    container(words.wrapping(text::Wrapping::None))
        .height(height)
        .align_y(Vertical::Center)
        .clip(true)
}

const fn fixed(place: Rectangle) -> SizeRole {
    SizeRole::Fixed {
        width: place.width,
        height: place.height,
    }
}

impl<'a> Shown<'a> {
    fn value(&self, parameter: P) -> f64 {
        let own = (self.track, self.delivery);
        super::shown(self.app, own, self.device.id, parameter)
    }

    fn is_on(&self, parameter: P) -> bool {
        self.value(parameter) != 0.0
    }

    fn key(&self, parameter: P) -> DraftKey {
        DraftKey::Delivery(self.device.id, DeliveryField::Parameter(parameter))
    }

    fn drives(&self, parameter: P) -> Option<ControlRef> {
        let field = reference(self.track, self.device.id, parameter);
        Some(ControlRef::Argument(field))
    }

    fn subject(&self, parameter: P) -> Subject {
        let entry = EntryKey(parameter.key().into());
        let entry = EntryRef::surface(true, self.track, self.device.id, &entry);
        Subject::SurfaceField(entry, FieldKey(super::VALUE.into()))
    }

    // ---- the face

    fn face(self) -> Element<'a, Message> {
        let mut face = Placed::new(Size::new(FACE, HEIGHT));
        face.push(CHANGES_ONLY, self.changes_only());
        face.push(RESEND, self.resend());
        face.push(SEND_ALL, self.send_all());
        face.push(FOOT, self.foot());
        face.into()
    }

    fn changes_only(&self) -> Element<'a, Message> {
        let on = self.is_on(P::ChangesOnly);
        let again = self.is_on(P::PassAgainOn);
        let named = NamedKey {
            name: "Changes Only",
            does: does(on, again.then(|| self.value(P::PassAgain))),
        };
        self.named_key(P::ChangesOnly, Id::DeliveryChangesOnly, named)
    }

    fn resend(&self) -> Element<'a, Message> {
        let named = NamedKey {
            name: "Resend",
            does: resends(self.value(P::Sent), self.value(P::Gap)).into(),
        };
        self.named_key(P::Resend, Id::DeliveryResend, named)
    }

    fn named_key(&self, parameter: P, help: Id, named: NamedKey) -> Element<'a, Message> {
        let subject = self.subject(parameter);
        let id = ControlId::field(self.location, self.key(parameter));
        let named = Control::new(id, help, named)
            .drives_when(self.drives(parameter))
            .role(fixed(CHANGES_ONLY))
            .inactive(!self.on)
            .lit(self.is_on(parameter));
        let press = msg(self.flip(parameter));
        let key = (self.app.controls().about(&subject)).named_key(named, press);
        parameter_gesture::menu(self.app, key, &subject)
    }

    fn flip(&self, parameter: P) -> Action {
        let other = if self.is_on(parameter) { 0.0 } else { 1.0 };
        Action::Set(self.device.id, parameter, other)
    }

    fn send_all(&self) -> Element<'a, Message> {
        let (app, device) = (self.app, self.device.id);
        let owner = ControlOwner::Device(device);
        let id = ControlId::action(self.location, "delivery-send-all", owner);
        let now = std::time::Instant::now();
        let event = send_all_event(device);
        // A press on a device that is off sends nothing, so it doesn't read as taken.
        let lit = self.on && app.event_feedback.lit(self.track, &event, now);
        let shape = Shape::Cell {
            name_room: PAD_NAME,
        };
        let size = SEND_ALL.size();
        let track = self.track;
        let pad = Control::new(id, Id::DeliverySendAll, Pad { size, shape })
            .drives(ControlRef::SendAll { track, device })
            .inactive(!self.on)
            .lit(lit);
        let press = (!app.map_mode.on).then(|| msg(Action::SendAll(device)));
        let ink = match (lit, self.on) {
            (true, _) => app.theme.pad_hit_ink,
            (false, true) => app.theme.pad_name,
            (false, false) => app.theme.text_disabled,
        };
        let name = words("Send All", PAD_NAME, ink);
        let name = container(name).padding(iced::Padding::ZERO.top(1.0).left(PAD_LEFT));
        stack![app.controls().pad(pad, press), name].into()
    }

    fn foot(&self) -> Element<'a, Message> {
        let theme = self.app.theme;
        let flow = self.app.device_chain.delivery.flow(self.device.id);
        let ink = if self.on && flow.is_some() {
            theme.control_foreground
        } else {
            theme.label_ink
        };
        let says = words(foot(self.on, flow), FOOT.height, ink);
        let says = container(says)
            .padding(iced::Padding::ZERO.left(FOOT_LEFT))
            .info(Id::DeliveryFlow, Message::Info);
        device_layout::foot(theme, says)
    }

    // ---- the rail and the panel

    fn editor(self) -> Element<'a, Message> {
        let theme = self.app.theme;
        let mut editor = Placed::new(Size::new(EDITOR, HEIGHT));
        let label = |label: &'static str| words(label, LABEL, theme.control_foreground);
        editor.push(MESSAGES, self.messages());
        editor.push(HITS[0], label("Hits"));
        editor.push(HITS[1], self.hits());
        let heading = device_layout::heading(theme, "CHANGES ONLY", HEADING.width);
        editor.push(HEADING, heading);
        editor.push(KEY_ARGUMENTS[0], label("Key Arguments"));
        editor.push(KEY_ARGUMENTS[1], self.key_arguments());
        editor.push(PASS_AGAIN[0], label("Pass Again"));
        editor.push(PASS_AGAIN[1], self.pass_again_on());
        let time = self.time(P::PassAgain, P::PassAgainOn, Id::DeliveryPassAgain);
        editor.push(PASS_AGAIN[2], time);
        let heading = device_layout::heading(theme, "RESEND", RESEND_HEADING.width);
        editor.push(RESEND_HEADING, heading);
        editor.push(SENT[0], label("Sent"));
        let sent = self.time(P::Sent, P::Resend, Id::DeliverySent);
        editor.push(SENT[1], sent);
        editor.push(GAP[0], label("Gap"));
        editor.push(GAP[1], self.time(P::Gap, P::Resend, Id::DeliveryGap));
        for x in RULES {
            editor.push(
                at(x, 0.0, 1.0, HEIGHT),
                rule(&theme, Axis::Vertical, Level::Deep),
            );
        }
        editor.into()
    }

    fn messages(&self) -> Element<'a, Message> {
        let app = self.app;
        let device = self.device.id;
        let key = DraftKey::Delivery(device, DeliveryField::Messages);
        let path = app.drafts.values.get(&key);
        let path = path.unwrap_or(&self.delivery.messages);
        let state = &app.device_chain.delivery;
        app.controls().pick_field(
            ControlId::field(self.location, key),
            Id::DeliveryMessages,
            PickField {
                path,
                invalid: app.drafts.errors.contains_key(&key),
                enabled: true,
                passing: state.passing(device),
                picked: state.picked(device, path),
                width: MESSAGES.width,
            },
            On {
                typed: move |text| msg(Action::Draft(key, text)),
                chosen: move |address| msg(Action::Choose(device, address)),
                submit: msg(Action::Submit(key)),
                focus: Message::Edit(EditMessage::FocusField(key)),
            },
        )
    }

    fn hits(&self) -> Element<'a, Message> {
        let device = self.device.id;
        let owner = ControlOwner::Device(device);
        let id = ControlId::action(self.location, "delivery-hits", owner);
        self.app.controls().dropdown(
            Control::new(id, Id::DeliveryHits, Dropdown)
                .role(SizeRole::Fill)
                .inactive(!self.on),
            DeliveryHits::ALL.map(Choice).to_vec(),
            Some(Choice(self.delivery.hits)),
            move |hits| msg(Action::Hits(device, hits.0)),
        )
    }

    /// A number box, `stored` in it until it is typed at. `reset` is what a double-click sends.
    fn number(
        &self,
        key: DraftKey,
        (help, stored): (Id, String),
        (nudge, drives): (control::Nudge, Option<ControlRef>),
        (dim, reset): (bool, Option<Message>),
        controls: crate::drafts::Controls<'_>,
    ) -> Element<'a, Message> {
        let app = self.app;
        let mut number = Number::new("");
        number.dim = dim;
        if let DraftKey::Delivery(_, DeliveryField::Parameter(parameter)) = key {
            number.around = match parameter {
                P::Sent => ["\u{d7}", ""],
                P::Gap => ["", " ms"],
                _ => ["", " s"],
            };
            let target = reference(self.track, self.device.id, parameter);
            let hand = self.value(parameter);
            number.moved = modulation_marks::moves(app, Some(&target), &parameter.spec(), hand);
        }
        let number = Control::new(ControlId::field(self.location, key), help, number)
            .drives_when(drives)
            .nudge(nudge)
            .role(SizeRole::Fill)
            .inactive(!self.on)
            .invalid(app.drafts.errors.contains_key(&key));
        let value = app.drafts.values.get(&key).cloned().unwrap_or(stored);
        let typed = move |text| msg(Action::Draft(key, text));
        controls.number(number, &value, typed, msg(Action::Submit(key)), reset)
    }

    fn key_arguments(&self) -> Element<'a, Message> {
        let most = f64::from(DeliveryDevice::MAX_KEY_ARGUMENTS);
        self.number(
            DraftKey::Delivery(self.device.id, DeliveryField::KeyArguments),
            (
                Id::DeliveryKeyArguments,
                self.delivery.key_arguments.to_string(),
            ),
            (control::Nudge::integer(0.0, most), None),
            (false, None),
            self.app.controls(),
        )
    }

    fn pass_again_on(&self) -> Element<'a, Message> {
        let on = self.is_on(P::PassAgainOn);
        let subject = self.subject(P::PassAgainOn);
        let id = ControlId::field(self.location, self.key(P::PassAgainOn));
        let label = if on { "On" } else { "Off" }.to_owned();
        let toggle = Control::new(id, Id::DeliveryPassAgain, Toggle { label })
            .drives_when(self.drives(P::PassAgainOn))
            .role(fixed(PASS_AGAIN[1]))
            .inactive(!self.on)
            .lit(on);
        let press = msg(self.flip(P::PassAgainOn));
        let toggle = (self.app.controls().about(&subject)).toggle(toggle, press);
        parameter_gesture::menu(self.app, toggle, &subject)
    }

    /// The number box of a parameter that has an effect while `switch` is on, and is dim otherwise.
    fn time(&self, parameter: P, switch: P, help: Id) -> Element<'a, Message> {
        let spec = parameter.spec();
        let subject = self.subject(parameter);
        let reset = msg(Action::Set(self.device.id, parameter, spec.default));
        let number = self.number(
            self.key(parameter),
            (help, spec.format(self.value(parameter))),
            (control::Nudge::from_spec(&spec), self.drives(parameter)),
            (!self.is_on(switch), Some(reset)),
            self.app.controls().about(&subject),
        );
        parameter_gesture::menu(self.app, number, &subject)
    }
}
