//! The selected hit's argument values and its Chance, beneath the timeline.
//! There is no position field: a hit's position is where it sits on the grid. Argument types
//! and Absolute belong to the event's definition on its device (the design for Surface devices).
//! Every kind of hit has a Chance, as Live's notes do, so a message hit's row holds it too.
use super::{ArgKind, Message, field_key};
use crate::control::argument_text;
use crate::control::{Dropdown, Nudge, Number, SizeRole, State, Text, TimeField, Toggle};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{ClipField, Control, ControlId, Controls, DraftKey};
use crate::info::{Help, Id};
use crate::style::{self, detail};
use iced::widget::text;
use iced::{Element, Length};
use qtable_engine::model::{
    ArgumentRef, Breakpoint, Clip, Event, FieldDef, HitRef, HitValues, OscArgument, Project,
    TrackId, Way,
};
use std::collections::HashMap;

/// Draft text and errors for the clip's fields, keyed as the inspector keys them.
pub(super) struct Fields<'a> {
    pub(super) track: TrackId,
    pub(super) slot: usize,
    pub(super) drafts: &'a HashMap<DraftKey, String>,
    pub(super) errors: &'a HashMap<DraftKey, String>,
    pub(super) controls: Controls<'a>,
    /// What the engine publishes of the Surfaces' controls.
    pub(super) automation: &'a [qtable_engine::scheduler::AutomationValue],
}
impl Fields<'_> {
    fn value(&self, field: ClipField, model: String) -> String {
        self.drafts
            .get(&field_key(self.track, self.slot, field))
            .cloned()
            .unwrap_or(model)
    }
    fn input(
        &self,
        field: ClipField,
        value: &str,
        (role, help): (SizeRole, Id),
        on_submit: Message,
    ) -> Element<'static, Message> {
        let key = field_key(self.track, self.slot, field);
        let error = crate::drafts::field_error(self.drafts, self.errors, key, Ok(()));
        self.controls.text(
            Control::new(
                ControlId::field(View::Clip, key),
                help,
                Text {
                    placeholder: "".into(),
                },
            )
            .role(role)
            .invalid(error.is_some()),
            value,
            move |s| Message::Draft(key, s),
            on_submit,
        )
    }
}

pub(super) fn view(
    project: &Project,
    clip: &Clip,
    fields: &Fields,
    (lane, selected, envelope, point): (
        Option<usize>,
        Option<usize>,
        Option<ArgumentRef>,
        Option<usize>,
    ),
) -> Element<'static, Message> {
    if let Some(target) = envelope {
        return detail::panel(
            fields.controls.theme(),
            envelope_row(project, clip, fields, (&target, point)),
        )
        .into();
    }
    let lanes = clip.lane_refs();
    let hit = selected
        .and_then(|i| clip.events.get(i).map(|e| (i, e)))
        .filter(|(_, e)| match e.definition.event() {
            Some(r) => lane.and_then(|l| lanes.get(l)) == Some(r),
            // A message hit has no Surface lane to agree with.
            None => lane.is_none(),
        });
    hit.map_or_else(
        || iced::widget::Space::new().into(),
        |(index, event)| match event.definition {
            HitRef::Message(_) => message_hit(fields, index, event),
            HitRef::Event(_) => hit_panel(project, fields, index, event),
        },
    )
}

/// A message hit holds no values of its own: its lane's message says what it sends, so its row
/// offers its Chance and Remove hit.
fn message_hit(fields: &Fields, index: usize, event: &Event) -> Element<'static, Message> {
    detail::panel(
        fields.controls.theme(),
        iced::widget::row![chance(fields, index, event), remove_hit(fields, index)]
            .spacing(detail::CONTROL_GAP)
            .width(Length::Fill)
            .align_y(iced::alignment::Vertical::Bottom),
    )
    .into()
}

/// The hit's Chance: how likely it is to fire each time its turn comes, a whole percentage, as
/// Live's per-note chance reads. Arrow keys step it as the follow action's percentages step.
fn chance(fields: &Fields, index: usize, event: &Event) -> Element<'static, Message> {
    let (track, slot) = (fields.track, fields.slot);
    let field = ClipField::HitChance { event: index };
    let key = field_key(track, slot, field);
    let value = fields.value(field, format!("{} %", event.chance.percent()));
    let error = crate::drafts::field_error(fields.drafts, fields.errors, key, Ok(()));
    fields
        .controls
        .labelled(
            "Chance",
            State::default(),
            fields.controls.number(
                Control::new(
                    ControlId::field(View::Clip, key),
                    Id::HitChance,
                    Number::new("").adjust_text(crate::control::adjustment::percent),
                )
                .role(SizeRole::HitNumber)
                .default_to(100.0)
                .invalid(error.is_some()),
                &value,
                move |s| Message::Draft(key, s),
                Message::HitChance(track, slot, index, value.clone()),
                None,
            ),
        )
        .width(SizeRole::HitNumber.width())
        .into()
}

fn remove_hit(fields: &Fields, index: usize) -> Element<'static, Message> {
    style::flat(&fields.controls.theme(), "Remove hit")
        .on_press(Message::RemoveEvent(fields.track, fields.slot, index))
        .info(Id::RemoveEvent, Message::Info)
}

pub(super) fn hit_panel(
    project: &Project,
    fields: &Fields,
    index: usize,
    event: &Event,
) -> Element<'static, Message> {
    let definitions = hit_fields(project, fields.track, event);
    let path = project
        .clip(fields.track, fields.slot)
        .and_then(|clip| super::hit_path::group(project, fields, clip, &[index]))
        .unwrap_or_default();
    detail::panel(
        fields.controls.theme(),
        hit_row(fields, index, event, definitions, path),
    )
    .into()
}

/// The arguments a hit holds, as its event's owner declares them: a Surface's fields, which
/// name the hit row's arguments. None for a hit whose owner holds the message itself, or one
/// that no longer resolves.
pub(super) fn hit_fields<'a>(
    project: &'a Project,
    track: TrackId,
    event: &Event,
) -> &'a [FieldDef] {
    project
        .track(track)
        .and_then(|t| t.event(&project.definitions, event.definition.event()?))
        .and_then(|(_, info)| match info.values {
            HitValues::OnHit(fields) => Some(fields),
            HitValues::OnEvent(_) | HitValues::OnLane(_) => None,
        })
        .unwrap_or_default()
}

/// The Min and Max a hit's number for `field` stays within. A Toggle's and an Enum's values are
/// its options, not a range.
pub(super) fn number_range(field: &FieldDef) -> Option<[f64; 2]> {
    use qtable_engine::model::Control as Kind;
    matches!(field.control, Kind::NumberBox | Kind::Slider | Kind::Dial)
        .then_some(field.range)
        .flatten()
}

/// Several selected items: their summary, and the Variables group of the selected hits that
/// send with a variable, which sets or clears it on every one of them.
pub(super) fn several(
    project: &Project,
    clip: &Clip,
    fields: &Fields,
    summary: String,
    hits: &[usize],
) -> Element<'static, Message> {
    let summary = text(summary)
        .size(detail::TEXT_SIZE)
        .height(detail::CONTROL_HEIGHT)
        .align_y(iced::Alignment::Center);
    let Some(path) = super::hit_path::group(project, fields, clip, hits) else {
        return detail::panel(fields.controls.theme(), summary).into();
    };
    detail::panel(
        fields.controls.theme(),
        iced::widget::Row::with_children(path)
            .push(summary)
            .spacing(detail::CONTROL_GAP)
            .width(Length::Fill)
            .align_y(iced::alignment::Vertical::Bottom)
            .wrap()
            .vertical_spacing(detail::CONTROL_GAP),
    )
    .into()
}

/// The selected point's Position, Value and Curve. The three fields stay in place and
/// disable when no point is selected; lane identity is already shown by the view.
fn envelope_row(
    project: &Project,
    clip: &Clip,
    fields: &Fields,
    (target, point): (&ArgumentRef, Option<usize>),
) -> Element<'static, Message> {
    let envelope = clip
        .lanes
        .iter()
        .find_map(|l| l.envelope().filter(|e| e.target == *target));
    let points = envelope.map_or(&[][..], |e| e.points.as_slice());
    let selected = point.and_then(|i| points.get(i).map(|p| (i, p)));
    point_fields(
        project,
        fields,
        target,
        selected.map(|(i, p)| (i, p, points.len())),
    )
}

/// A level in the Value dropdown: an Enum option by index, its name, and the text it shows.
/// The shown text is the name, except on the closed face of a level wider than the face, which
/// ends in `…` (the list rows keep the whole name). Levels compare by index and name, so the
/// list still marks the chosen row.
#[derive(Clone)]
struct Level(usize, String, String);

impl Level {
    fn new(index: usize, label: String) -> Self {
        let shown = label.clone();
        Self(index, label, shown)
    }

    /// This level as the closed face of a chooser of `role` shows it.
    fn on_face(mut self, role: SizeRole) -> Self {
        self.2 = role.face_label(&self.1);
        self
    }
}

impl PartialEq for Level {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0 && self.1 == other.1
    }
}

impl std::fmt::Display for Level {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.2)
    }
}

fn point_fields(
    project: &Project,
    fields: &Fields,
    target: &ArgumentRef,
    selected: Option<(usize, &Breakpoint, usize)>,
) -> Element<'static, Message> {
    let (track, slot) = (fields.track, fields.slot);
    let owner = project.track(track);
    let spec = owner.and_then(|t| t.argument_spec(&project.definitions, target));
    let axis = owner.and_then(|t| t.argument_axis(&project.definitions, target));
    let info = owner.and_then(|t| t.argument_info(&project.definitions, target));
    let field = info.as_ref().map(|i| i.field());
    let whole = owner
        .and_then(|t| t.lane_numbers(&project.definitions, target).ok())
        .filter(|lane| lane.kind.is_some());
    let enabled = selected.is_some();
    let signature = project.time_signature;
    let number =
        |field: ClipField, text: String, help: Id, nudge: Nudge, default: Option<f64>, on: bool| {
            let key = field_key(track, slot, field);
            if field == ClipField::PointPosition {
                return fields.controls.time_field(
                    Control::new(
                        ControlId::field(View::Clip, key),
                        help,
                        TimeField::position(signature),
                    )
                    .role(SizeRole::Time)
                    .enabled(on)
                    .invalid(fields.errors.contains_key(&key)),
                    &text,
                    move |s| Message::Draft(key, s),
                    Message::PointText(track, slot, field, text.clone()),
                );
            }
            let kind = Number::new("");
            fields.controls.number(
                {
                    let control = Control::new(ControlId::field(View::Clip, key), help, kind)
                        .nudge(nudge)
                        .role(SizeRole::Float)
                        .enabled(on)
                        .invalid(fields.errors.contains_key(&key));
                    match default {
                        Some(default) => control.default_to(default),
                        None => control,
                    }
                },
                &text,
                move |s| Message::Draft(key, s),
                Message::PointText(track, slot, field, text.clone()),
                None,
            )
        };
    let position = number(
        ClipField::PointPosition,
        selected.map_or_else(String::new, |(_, p, _)| {
            fields.value(
                ClipField::PointPosition,
                super::musical_time::format_position(p.time, project.time_signature),
            )
        }),
        Id::PointPosition,
        Nudge::FLOAT,
        None,
        enabled,
    );
    // An Enum's Value shows its longest level whole; every other form keeps the Float role.
    let value_role = match field.map(|f| f.control) {
        Some(qtable_engine::model::Control::Enum) => SizeRole::options(
            field
                .map(|f| f.value_labels())
                .unwrap_or_default()
                .iter()
                .map(String::as_str),
        ),
        _ => SizeRole::Float,
    };
    let value_key = field_key(track, slot, ClipField::PointValue(0));
    let value_id = ControlId::field(View::Clip, value_key);
    let value: Element<'static, Message> = match (field.map(|f| f.control), &spec) {
        (Some(qtable_engine::model::Control::Toggle), _) => {
            let on = selected.is_some_and(|(_, p, _)| p.value >= 0.5);
            fields.controls.toggle(
                Control::new(
                    value_id,
                    Id::PointValue,
                    Toggle {
                        label: field
                            .map(|f| f.value_labels())
                            .and_then(|labels| labels.get(usize::from(on)).cloned())
                            .unwrap_or_default(),
                    },
                )
                .role(SizeRole::Float)
                .lit(on)
                .enabled(enabled),
                Message::PointValue(track, slot, if on { 0.0 } else { 1.0 }),
            )
        }
        (Some(qtable_engine::model::Control::Enum), _) => {
            let levels: Vec<Level> = field
                .map(|f| {
                    f.value_labels()
                        .into_iter()
                        .enumerate()
                        .map(|(i, label)| Level::new(i, label))
                        .collect()
                })
                .unwrap_or_default();
            let chosen = selected
                .and_then(|(_, p, _)| levels.get(p.value.round().max(0.0) as usize).cloned())
                .map(|level| level.on_face(value_role));
            fields.controls.dropdown(
                Control::new(value_id, Id::PointValue, Dropdown)
                    .role(value_role)
                    .enabled(enabled),
                levels,
                chosen,
                move |level: Level| Message::PointValue(track, slot, level.0 as f64),
            )
        }
        _ => number(
            ClipField::PointValue(0),
            selected.map_or_else(String::new, |(_, p, _)| {
                let shown = spec
                    .as_ref()
                    .map_or_else(|| p.value.to_string(), |s| s.format(p.value));
                fields.value(ClipField::PointValue(0), shown)
            }),
            Id::PointValue,
            spec.as_ref().map_or(Nudge::FLOAT, Nudge::from_spec),
            spec.as_ref().map(|s| s.default),
            enabled,
        ),
    };
    // A last point has no leaving segment, and Discrete arguments have no curvature.
    let bends = whole
        .as_ref()
        .map_or(axis != Some(qtable_engine::model::Axis::Discrete), |lane| {
            let mut numbers = lane.numbers.iter();
            numbers.any(|n| n.axis != qtable_engine::model::Axis::Discrete)
        })
        && selected.is_some_and(|(i, _, len)| i + 1 < len);
    let curve = number(
        ClipField::PointCurve,
        selected.map_or_else(String::new, |(_, p, _)| {
            fields.value(
                ClipField::PointCurve,
                qtable_engine::model::format_float(f64::from(p.curve), Some(2)),
            )
        }),
        Id::PointCurve,
        Nudge::continuous(-1.0, 1.0, 0.05),
        Some(0.0),
        bends,
    );
    if let (Some(lane), Some(info)) = (&whole, &info) {
        // A colour's numbers aren't its arguments' own. Alpha has a field where it is sent.
        let names: Vec<String> = match &lane.colour {
            Some(form) => ["Hue", "Sat", "Bri", "Alpha"]
                .into_iter()
                .take(if form.sends_alpha() { 4 } else { 3 })
                .map(str::to_owned)
                .collect(),
            None => (lane.arguments.iter())
                .map(|argument| {
                    let mut named = info.parameter.fields.iter();
                    let field = named.find(|field| *field.key == argument.field);
                    field.map_or_else(String::new, |field| field.name.to_string())
                })
                .collect(),
        };
        let values = names.into_iter().zip(&lane.numbers).enumerate();
        let values = values.map(|(at, (label, held))| {
            let field = ClipField::PointValue(at);
            let text = selected.map_or_else(String::new, |(_, point, _)| {
                fields.value(field, held.spec.format(point.number(at)))
            });
            let nudge = Nudge::from_spec(&held.spec);
            let default = Some(held.spec.default);
            let help = Id::PointValue;
            // A colour goes on without its alpha while its other numbers have room.
            let leaves = if lane.colour.is_some() && at == ALPHA {
                2
            } else {
                3
            };
            let control = number(field, text, help, nudge, default, enabled);
            (label, leaves, control)
        });
        let choice = lane.kind.and_then(|kind| {
            let choice = super::lane_kind::of(kind).choice()?;
            let ways = kind.ways().iter();
            let ways = ways
                .map(|&way| WayChoice(way, (choice.word)(way)))
                .collect();
            let chosen = selected.map(|(_, p, _)| WayChoice(p.way, (choice.word)(p.way)));
            Some(((choice.label, choice.help), ways, chosen))
        });
        return whole_fields(fields, position, values.collect(), (curve, bends), choice);
    }
    // Each field takes its role's width, left-aligned, and the spare room stays empty at the
    // row's right (decided 2026-12-17): a wide Detail View never stretches them.
    // When the room runs short Curve leaves whole, never clipping or squeezing Value (Position and
    // Value stay): the rule that whole elements leave when room runs out (decided 2026-12-20).
    crate::control::drop_whole::bar(detail::CONTROL_GAP)
        .push(
            fields
                .controls
                .labelled("Position", State::default(), position)
                .width(SizeRole::Time.width()),
        )
        .push(
            fields
                .controls
                .labelled("Value", State::default(), value)
                .width(value_role.width()),
        )
        .leaving(
            0,
            fields
                .controls
                .labelled(
                    "Curve",
                    State {
                        enabled: bends,
                        ..State::default()
                    },
                    curve,
                )
                .width(SizeRole::Float.width()),
        )
        .into()
}

/// A way through a point, in the words of the control's kind.
#[derive(Clone, PartialEq)]
struct WayChoice(Way, &'static str);

impl std::fmt::Display for WayChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}

/// A colour's alpha among its numbers.
const ALPHA: usize = 3;
/// A number's field: its name, when it leaves, and its control.
type Labelled = (String, u8, Element<'static, Message>);
/// A kind's choice of ways: its field's name, the ways, and the selected point's.
type Ways = ((&'static str, Id), Vec<WayChoice>, Option<WayChoice>);

/// The fields of a point that holds several numbers, each named as its argument is. When the room
/// runs short the kind's choice leaves first, then Curve, then a colour's alpha, then the numbers
/// together; Position stays.
fn whole_fields(
    fields: &Fields,
    position: Element<'static, Message>,
    values: Vec<Labelled>,
    (curve, bends): (Element<'static, Message>, bool),
    choice: Option<Ways>,
) -> Element<'static, Message> {
    let labelled = |label: String, role: SizeRole, enabled, control| {
        let state = State {
            enabled,
            ..State::default()
        };
        let controls = &fields.controls;
        controls.labelled(label, state, control).width(role.width())
    };
    let mut bar = crate::control::drop_whole::bar(detail::CONTROL_GAP);
    bar = bar.push(labelled("Position".into(), SizeRole::Time, true, position));
    for (label, leaves, value) in values {
        bar = bar.leaving(leaves, labelled(label, SizeRole::Float, true, value));
    }
    bar = bar.leaving(1, labelled("Curve".into(), SizeRole::Float, bends, curve));
    if let Some(((label, help), ways, chosen)) = choice {
        let (track, slot) = (fields.track, fields.slot);
        let role = SizeRole::options(ways.iter().map(|way| way.1));
        let owner = ControlOwner::ClipSlot(track, slot);
        let id = ControlId::action(View::Clip, "point-way", owner);
        let control = Control::new(id, help, Dropdown)
            .role(role)
            .enabled(chosen.is_some());
        let pick = move |way: WayChoice| Message::PointWay(track, slot, way.0);
        let menu = fields.controls.dropdown(control, ways, chosen, pick);
        bar = bar.leaving(0, labelled(label.into(), role, true, menu));
    }
    bar.into()
}

fn argument_label(definitions: &[FieldDef], position: usize) -> String {
    definitions
        .get(position)
        .map(|field| field.display_name(position).into_owned())
        .unwrap_or_else(|| FieldDef::position_label(position))
}

/// The hit's Variables group (`hit_path`), when it sends with a variable, then its other arguments, its
/// Chance and Remove hit, wrapping onto further lines as the width runs out. The argument names label the
/// fields and the message line above says whose they are, so the row carries no label of its
/// own, nor a hint when there are none (decided 2026-12-14).
fn hit_row(
    fields: &Fields,
    index: usize,
    event: &Event,
    definitions: &[FieldDef],
    path: Vec<Element<'static, Message>>,
) -> Element<'static, Message> {
    let mut args = iced::widget::Row::with_children(path)
        .spacing(detail::CONTROL_GAP)
        .width(Length::Fill)
        .align_y(iced::alignment::Vertical::Bottom);
    for (argument, arg) in event.arguments.iter().enumerate() {
        // One that takes a variable sends the variable's value, set in the Variables group. The
        // hit keeps its own, for when the argument has a control again.
        if definitions.get(argument).is_some_and(|f| !f.has_control()) {
            continue;
        }
        let label = argument_label(definitions, argument);
        let width = argument_role(arg).width();
        args = args.push(
            fields
                .controls
                .labelled(
                    label,
                    State::default(),
                    argument_control(fields, index, argument, arg, definitions.get(argument)),
                )
                .width(width),
        );
    }
    // Chance, then Remove hit, follow the last argument onto its line.
    args.push(chance(fields, index, event))
        .push(remove_hit(fields, index))
        .wrap()
        .vertical_spacing(detail::CONTROL_GAP)
        .into()
}

/// Bool values commit immediately; the other types retain their text draft/submit flow.
fn argument_role(value: &OscArgument) -> SizeRole {
    match value {
        OscArgument::Bool(_) => SizeRole::HitBool,
        OscArgument::String(_) | OscArgument::Colour(_) => SizeRole::HitString,
        _ => SizeRole::HitNumber,
    }
}

fn argument_control(
    fields: &Fields,
    event: usize,
    argument: usize,
    value: &OscArgument,
    definition: Option<&FieldDef>,
) -> Element<'static, Message> {
    let (track, slot) = (fields.track, fields.slot);
    let field = ClipField::EventArgument { event, argument };
    if let OscArgument::Bool(on) = value {
        fields.controls.toggle(
            Control::new(
                ControlId::field(View::Clip, field_key(track, slot, field)),
                Id::ArgumentValue,
                Toggle {
                    label: on.to_string(),
                },
            )
            .role(SizeRole::HitBool)
            .lit(*on),
            Message::Argument(
                track,
                slot,
                event,
                argument,
                "bool".into(),
                (!on).to_string(),
            ),
        )
    } else {
        let raw = fields.value(field, argument_text(value));
        let key = field_key(track, slot, field);
        let submit = Message::Argument(
            track,
            slot,
            event,
            argument,
            ArgKind::of(value).name().into(),
            raw.clone(),
        );
        if matches!(value, OscArgument::Int(_) | OscArgument::Float(_)) {
            let error = crate::drafts::field_error(fields.drafts, fields.errors, key, Ok(()));
            fields.controls.number(
                Control::new(
                    ControlId::field(View::Clip, key),
                    Id::ArgumentValue,
                    Number::new(""),
                )
                .nudge({
                    let range = definition.and_then(number_range);
                    if matches!(value, OscArgument::Int(_)) {
                        let [min, max] =
                            range.unwrap_or([f64::from(i32::MIN), f64::from(i32::MAX)]);
                        crate::control::Nudge::integer(min, max)
                    } else {
                        range.map_or(crate::control::Nudge::FLOAT, |[min, max]| {
                            crate::control::Nudge::continuous(min, max, 0.01)
                        })
                    }
                })
                .role(SizeRole::HitNumber)
                .invalid(error.is_some()),
                &raw,
                move |s| Message::Draft(key, s),
                submit,
                None,
            )
        } else if let OscArgument::Colour(stored) = value {
            let role = (SizeRole::Fill, Id::HitColourText);
            let text = fields.input(field, &raw, role, submit);
            let place = super::hit_colour::Place {
                track,
                slot,
                event,
                argument,
            };
            super::hit_colour::field(&fields.controls, place, &raw, *stored, text)
        } else {
            fields.input(
                field,
                &raw,
                (SizeRole::HitString, Id::ArgumentValue),
                submit,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::{layout, renderer::Headless, widget::Tree};
    use iced::{Renderer, Size};
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };
    #[test]
    fn hit_labels_match_face_positions_instead_of_wire_type_letters() {
        let mut definitions: Vec<_> = [
            qtable_engine::model::FieldType::Int,
            qtable_engine::model::FieldType::Float,
            qtable_engine::model::FieldType::Bool,
            qtable_engine::model::FieldType::String,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, kind)| {
            FieldDef::new(
                qtable_engine::model::FieldKey(format!("f{}", i + 1)),
                kind,
                false,
            )
        })
        .collect();
        definitions[1].name = "Level".into();
        assert_eq!(argument_label(&definitions, 0), "Arg 1");
        assert_eq!(argument_label(&definitions, 1), "Level");
        assert_eq!(argument_label(&definitions, 2), "Arg 3");
        assert_eq!(argument_label(&definitions, 3), "Arg 4");
        definitions.swap(0, 3);
        assert_eq!(argument_label(&definitions, 0), "Arg 1");
        assert_eq!(argument_label(&definitions, 3), "Arg 4");
        assert_eq!(argument_label(&[], 0), "Arg 1");
    }

    #[test]
    fn a_message_hit_row_holds_its_chance_and_remove_hit() {
        let project = qtable_engine::file::load(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/messages.ron"),
        )
        .unwrap();
        let clip = project.clip(TrackId(1), 0).unwrap();
        let (drafts, errors) = (HashMap::new(), HashMap::new());
        let focus = crate::drafts::ControlFocus::default();
        let fields = Fields {
            track: TrackId(1),
            slot: 0,
            drafts: &drafts,
            errors: &errors,
            controls: Controls::new(crate::control::LIVE_DARK, &focus),
            automation: &[],
        };
        let input: Element<'_, Message> = iced::widget::text_input("", "").into();
        let button: Element<'_, Message> = iced::widget::button("Remove hit").into();
        let (input_tag, button_tag) = (Tree::new(&input).tag, Tree::new(&button).tag);
        fn count(tree: &Tree, tag: iced::advanced::widget::tree::Tag) -> usize {
            usize::from(tree.tag == tag)
                + tree.children.iter().map(|c| count(c, tag)).sum::<usize>()
        }
        let message = clip
            .events
            .iter()
            .position(|e| e.definition.event().is_none())
            .unwrap();
        let row = view(&project, clip, &fields, (None, Some(message), None, None));
        let tree = Tree::new(&row);
        assert_eq!(count(&tree, button_tag), 1, "Remove hit");
        assert_eq!(
            count(&tree, input_tag),
            1,
            "its Chance, and no values of its own"
        );
        // A Surface hit of the same clip keeps its own row, Remove hit after its values.
        let target = clip
            .events
            .iter()
            .position(|e| e.definition.event().is_some())
            .unwrap();
        let lane = clip
            .lane_refs()
            .iter()
            .position(|r| clip.events[target].definition == *r);
        let row = view(&project, clip, &fields, (lane, Some(target), None, None));
        assert_eq!(count(&Tree::new(&row), button_tag), 1);
    }

    #[test]
    fn argument_values_use_typed_controls_and_compact_widths() {
        let (drafts, errors) = (HashMap::new(), HashMap::new());
        let focus = crate::drafts::ControlFocus::default();
        let fields = Fields {
            track: TrackId(1),
            slot: 0,
            drafts: &drafts,
            errors: &errors,
            controls: Controls::new(crate::control::LIVE_DARK, &focus),
            automation: &[],
        };
        let input: Element<'_, Message> = iced::widget::text_input("", "").into();
        let button: Element<'_, Message> = iced::widget::button("true").into();
        let input_tag = Tree::new(&input).tag;
        let button_tag = Tree::new(&button).tag;
        fn contains(tree: &Tree, tag: iced::advanced::widget::tree::Tag) -> bool {
            tree.tag == tag || tree.children.iter().any(|child| contains(child, tag))
        }
        for value in [
            OscArgument::Bool(false),
            OscArgument::Bool(true),
            OscArgument::Int(3),
            OscArgument::Float(0.125),
            OscArgument::String("payload".into()),
        ] {
            let control = argument_control(&fields, 0, 0, &value, None);
            let tree = Tree::new(&control);
            let expected_width = match value {
                OscArgument::Bool(_) => 36.0,
                OscArgument::String(_) => 140.0,
                _ => 64.0,
            };
            assert_eq!(
                control.as_widget().size().width,
                Length::Fixed(expected_width)
            );
            let is_bool = matches!(value, OscArgument::Bool(_));
            assert_eq!(contains(&tree, input_tag), !is_bool, "{value:?}");
            assert_eq!(contains(&tree, button_tag), is_bool, "{value:?}");
        }
    }
    #[test]
    fn strip_has_finite_compact_layout_and_leaves_space_for_the_lanes() {
        let project = qtable_engine::file::load(std::path::Path::new(
            "../../examples/generic-receiver.qtable",
        ))
        .unwrap();
        let track = &project.tracks[0];
        let clip = track.slots[0].clip.as_ref().unwrap();
        let mut future = std::pin::pin!(Renderer::new(
            iced::Font::default(),
            iced::Pixels(crate::style::detail::TEXT_SIZE as f32),
            Some("tiny-skia")
        ));
        let renderer = match future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(Some(renderer)) => renderer,
            _ => panic!("software renderer must be available"),
        };
        let (drafts, errors) = (HashMap::new(), HashMap::new());
        let focus = crate::drafts::ControlFocus::default();
        let fields = Fields {
            track: track.id,
            slot: 0,
            drafts: &drafts,
            errors: &errors,
            controls: Controls::new(crate::control::LIVE_DARK, &focus),
            automation: &[],
        };
        let mut strip = view(&project, clip, &fields, (Some(0), Some(0), None, None));
        let mut tree = Tree::new(&strip);
        let node = strip.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(520.0, 220.0)),
        );
        fn finite(node: &layout::Node) {
            assert!(node.bounds().width.is_finite() && node.bounds().height.is_finite());
            for child in node.children() {
                finite(child);
            }
        }
        finite(&node);
        // Labels add one line above hit values at this width.
        assert!(node.size().height < 120.0, "strip uses {:?}", node.size());
        assert_eq!(node.size().width, 520.0);
    }
    fn software_renderer() -> Renderer {
        let mut future = std::pin::pin!(Renderer::new(
            iced::Font::default(),
            iced::Pixels(crate::style::detail::TEXT_SIZE as f32),
            Some("tiny-skia")
        ));
        match future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(Some(renderer)) => renderer,
            _ => panic!("software renderer must be available"),
        }
    }
    fn seven_argument_clip() -> (Project, usize) {
        let mut project = qtable_engine::file::load(std::path::Path::new(
            "../../examples/generic-receiver.qtable",
        ))
        .unwrap();
        let arguments = vec![
            OscArgument::Int(0),
            OscArgument::Float(0.5),
            OscArgument::String("hello".into()),
            OscArgument::Bool(true),
            OscArgument::Int(7),
            OscArgument::Float(-1.25),
            OscArgument::String("wrapped".into()),
        ];
        // A fresh event with the seven-argument signature, played by the first hit.
        let track = project.tracks[0].id;
        let path = qtable_engine::model::OscAddress::Relative("/seven".into());
        let at = qtable_engine::model::BeatTime::ZERO;
        let hit = project.hit(track, at, path, arguments).unwrap();
        let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
        clip.lanes.clear();
        clip.events[0] = hit;
        (project, 0)
    }
    #[test]
    fn hit_arguments_wrap_onto_further_lines_and_keep_the_tail_last() {
        let renderer = software_renderer();
        let (project, _) = seven_argument_clip();
        let track = &project.tracks[0];
        let event = &track.slots[0].clip.as_ref().unwrap().events[0];
        let (drafts, errors) = (HashMap::new(), HashMap::new());
        let focus = crate::drafts::ControlFocus::default();
        let fields = Fields {
            track: track.id,
            slot: 0,
            drafts: &drafts,
            errors: &errors,
            controls: Controls::new(crate::control::LIVE_DARK, &focus),
            automation: &[],
        };
        let lines = |width: f32| {
            let mut row = hit_row(&fields, 0, event, &[], Vec::new());
            let mut tree = Tree::new(&row);
            let node = row.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(width, 600.0)),
            );
            let items = node.children();
            // Seven argument groups, Chance, then Remove hit: no label of the row's own.
            assert_eq!(items.len(), 9);
            for item in items {
                assert!(
                    item.bounds().x + item.bounds().width <= width + 0.5,
                    "{:?} overflows {width}",
                    item.bounds()
                );
            }
            // Items on one line share a bottom edge, so judge lines by overlap:
            // nothing starts below the tail's bottom, and a line break moves past the last one.
            let tail = items.last().unwrap().bounds();
            if width == 2000.0 {
                let baseline = items[0].bounds().y + items[0].bounds().height;
                for item in items {
                    let b = item.bounds();
                    assert!(
                        (b.y + b.height - baseline).abs() < 0.01,
                        "fields and Remove hit share the value-row bottom: {b:?}"
                    );
                }
            }
            let mut count = 1;
            let mut line_bottom = items[0].bounds().y + items[0].bounds().height;
            for item in items {
                let b = item.bounds();
                assert!(b.y <= tail.y + tail.height, "{b:?} below the tail {tail:?}");
                if b.y >= line_bottom {
                    count += 1;
                    line_bottom = b.y + b.height;
                } else {
                    line_bottom = line_bottom.max(b.y + b.height);
                }
            }
            count
        };
        assert_eq!(lines(2000.0), 1);
        assert!(lines(600.0) >= 2);
        assert!(lines(320.0) > lines(600.0));
    }
}
