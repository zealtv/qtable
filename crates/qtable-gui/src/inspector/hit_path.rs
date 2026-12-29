//! The hit row's Variables group: one field per variable the selected hits send with, in their path
//! or an argument, before the arguments. An empty field means the hits follow the Surface, and shows the Surface's
//! value dim as its placeholder; typing a value pins it, clearing it unpins. With several hits
//! selected, a field sets or clears the variable on every one of them, as one edit (decided
//! 2026-12-09: no Fill; a value is typed here, or the hits follow the variable's control).
use super::{Message, field_key};
use crate::app::App;
use crate::control::{Dropdown, Nudge, Number, SizeRole, State};
use crate::control_focus::View;
use crate::drafts::{ClipField, Control, ControlId, DraftKey};
use crate::info::{Id, Subject};
use iced::Element;
use iced::widget::text;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::model::{
    AutomationEnvelope, Clip, DeviceId, Event, HitValues, LaneNumber, LaneReader, PathValue,
    PathValues, PathVariable, Project, SurfaceView, TrackId, ValuePart, VariableKey,
    VariableValues,
};

/// What the empty field of a selection whose hits disagree shows.
pub(crate) const MIXED: &str = "mixed";

/// One variable's field in the Variables group.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PathField {
    /// The Surface declaring the variable: each Surface keys its variables apart from the others',
    /// so two Surfaces on a track can both have `var`.
    pub(crate) device: DeviceId,
    pub(crate) key: VariableKey,
    pub(crate) name: String,
    pub(crate) values: VariableValues,
    /// The selected hits that send with the variable, which the field sets or clears.
    pub(crate) hits: Vec<usize>,
    /// The value every one of those hits pins, when they all pin the same one.
    pub(crate) pinned: Option<PathValue>,
    /// What the empty field shows: the Surface's value while every hit follows, else `MIXED`.
    pub(crate) placeholder: String,
}

impl PathField {
    pub(crate) fn reference(&self, place: usize) -> FieldRef {
        FieldRef {
            place,
            device: self.device,
            key: self.key.clone(),
        }
    }
}

/// The Surface, and the variables one hit on `track` sends with: those its relative path holds, and
/// those its event's arguments take.
pub(crate) fn hit_variables<'a>(
    project: &'a Project,
    track: TrackId,
    hit: &Event,
) -> Option<(SurfaceView<'a>, Vec<&'a PathVariable>)> {
    #[cfg(test)]
    tests::LOOKUPS.with(|count| count.set(count.get() + 1));
    // Variables are a Surface's own: another owner's hit has none.
    let (device, event) = project.event(track, hit.definition.event()?)?;
    let surface = device.surface_view(&project.definitions)?;
    let fields = match event.values {
        HitValues::OnHit(fields) => fields,
        HitValues::OnEvent(_) | HitValues::OnLane(_) => &[],
    };
    let variables = surface.entry_variables(event.path, fields);
    Some((surface, variables))
}

/// The value `clip`'s own envelope on `variable` of the Surface `device` gives at `at`, read to
/// the nearest step, as the scheduler reads it for a following hit. Only an envelope that follows
/// the clip counts: one on its own timeline, another clip's, a mapping or a hand move isn't seen
/// here.
pub(crate) fn envelope_value(
    clip: &Clip,
    device: DeviceId,
    variable: &PathVariable,
    at: qtable_engine::model::BeatTime,
) -> Option<PathValue> {
    read_envelope(own_envelope(clip, device, variable)?, variable, at)
}

/// `clip`'s own envelope on `variable`, as `envelope_value` counts one.
fn own_envelope<'a>(
    clip: &'a Clip,
    device: DeviceId,
    variable: &PathVariable,
) -> Option<&'a AutomationEnvelope> {
    use qtable_engine::model::{DeviceRef, TARGET_PATH};
    clip.lanes.iter().filter_map(|l| l.envelope()).find(|e| {
        e.region.is_none()
            && !e.points.is_empty()
            && e.target.device == DeviceRef::Chain(device)
            && e.target.parameter.0 == TARGET_PATH
            && e.target.field.0 == variable.key.0
    })
}

fn read_envelope(
    envelope: &AutomationEnvelope,
    variable: &PathVariable,
    at: qtable_engine::model::BeatTime,
) -> Option<PathValue> {
    let number = LaneNumber {
        spec: variable.spec(),
        axis: variable.axis(),
    };
    let points = &envelope.points;
    let read = LaneReader::new(vec![number], points).read(points, at.ticks() as f64)?;
    Some(variable.values.quantise(read[0]))
}

/// The values `hit` of `clip` sends with, as far as the clip shows: its pins, and for each
/// variable it follows, what the clip's envelope gives at its beat (else nothing, and the
/// Surface's value stands).
pub(crate) fn sounding_pins(
    project: &Project,
    track: TrackId,
    clip: &Clip,
    hit: &Event,
) -> PathValues {
    Followed::by(project, track, clip, hit).pins(hit)
}

/// The clip's own envelopes on the variables one event sends with, looked up once for however many
/// of its hits are read.
pub(crate) struct Followed<'a>(Vec<(&'a PathVariable, &'a AutomationEnvelope)>);

impl<'a> Followed<'a> {
    /// For the event `hit` is of, in `clip`.
    pub(crate) fn by(project: &'a Project, track: TrackId, clip: &'a Clip, hit: &Event) -> Self {
        let (device, variables) = hit_variables(project, track, hit)
            .map_or((None, Vec::new()), |(s, found)| (Some(s.id()), found));
        let envelope = |variable| own_envelope(clip, device?, variable);
        let followed = variables
            .into_iter()
            .filter_map(|v| Some((v, envelope(v)?)));
        Self(followed.collect())
    }

    /// `sounding_pins` for a hit of that event.
    pub(crate) fn pins(&self, hit: &Event) -> PathValues {
        let mut pins = hit.variables.clone();
        for (variable, envelope) in &self.0 {
            if !pins.contains_key(&variable.key)
                && let Some(value) = read_envelope(envelope, variable, hit.position)
            {
                pins.insert(variable.key.clone(), value);
            }
        }
        pins
    }
}

/// The field a Path edit comes from: its place in the group, which keys its draft, and the
/// variable it edits, by its Surface and key.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FieldRef {
    pub(crate) place: usize,
    pub(crate) device: DeviceId,
    pub(crate) key: VariableKey,
}

/// The Variables group's fields for `hits` of `clip`, in the order the variables are declared and
/// first met: one per variable any of the hits' paths holds. Nothing here lists a range's
/// values, which may run to billions.
pub(crate) fn fields(
    project: &Project,
    track: TrackId,
    clip: &Clip,
    hits: &[usize],
) -> Vec<PathField> {
    let mut found: Vec<(PathField, Vec<Option<PathValue>>)> = Vec::new();
    for &index in hits {
        let Some(hit) = clip.events.get(index) else {
            continue;
        };
        let Some((surface, variables)) = hit_variables(project, track, hit) else {
            continue;
        };
        for variable in variables {
            let pin = hit
                .variables
                .get(&variable.key)
                .filter(|v| variable.values.contains(v))
                .cloned();
            let device = surface.id();
            match found
                .iter_mut()
                .find(|(f, _)| f.device == device && f.key == variable.key)
            {
                Some((field, pins)) => {
                    field.hits.push(index);
                    pins.push(pin);
                }
                None => found.push((
                    PathField {
                        device,
                        key: variable.key.clone(),
                        name: variable.name.clone(),
                        values: variable.values.clone(),
                        hits: vec![index],
                        pinned: None,
                        placeholder: surface.surface_value(variable).text().into_owned(),
                    },
                    vec![pin],
                )),
            }
        }
    }
    found
        .into_iter()
        .map(|(mut field, pins)| {
            let same = pins.windows(2).all(|w| w[0] == w[1]);
            if same {
                field.pinned = pins[0].clone();
            } else {
                field.placeholder = MIXED.into();
            }
            field
        })
        .collect()
}

/// The hits the strip edits: the editor's selected hits when it holds several, else its one
/// selected hit.
pub(crate) fn selected_hits(app: &App, track: TrackId, slot: usize) -> Vec<usize> {
    let editor = &app.clip_view.editor;
    if let Some(content) = editor
        .content
        .as_ref()
        .filter(|c| (c.key.track, c.key.slot) == (track, slot) && !c.hits.is_empty())
    {
        return content.hits.clone();
    }
    editor
        .selected
        .filter(|(key, _)| (key.track, key.slot) == (track, slot))
        .map(|(_, index)| vec![index])
        .unwrap_or_default()
}

/// The draft key of a Variables field: by the first hit it edits and the field's place.
pub(crate) fn draft_key(track: TrackId, slot: usize, field: &PathField, place: usize) -> DraftKey {
    field_key(
        track,
        slot,
        ClipField::HitPath {
            event: field.hits[0],
            place,
        },
    )
}

/// Reads a Variables field's text: empty clears the pin (the hits follow), a whole number past either
/// end of a lone range (the number box's case) gives that end, and anything else must be one of
/// the variable's values.
pub(crate) fn parse(
    values: &VariableValues,
    name: &str,
    text: &str,
) -> Result<Option<PathValue>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let nearest = match (values.parts(), text.parse::<f64>()) {
        ([ValuePart::Range(first, last)], Ok(n)) if n.is_finite() && n.fract() == 0.0 => {
            let (low, high) = (*first.min(last), *first.max(last));
            Some(PathValue::Int(
                n.clamp(f64::from(low), f64::from(high)) as u32
            ))
        }
        _ => None,
    };
    values
        .value_of(text)
        .or(nearest)
        .map(Some)
        .ok_or_else(|| format!("{text} isn't one of {name}'s values ({})", values.text()))
}

/// Pins (or with empty text, clears) the variable on `hits`, as one edit and one undo step. A
/// refused value stays in the field with its error look, and the status bar says why (shown by
/// the field machinery, which `clip_panel_update::submitted` tells which draft this is).
pub(crate) fn submit(
    app: &mut App,
    (track, slot): (TrackId, usize),
    hits: Vec<usize>,
    variable: FieldRef,
    text: &str,
) {
    let Some(clip) = app.project().clip(track, slot) else {
        return;
    };
    let fields = fields(app.project(), track, clip, &hits);
    let Some((place, field)) = fields
        .iter()
        .enumerate()
        .find(|(_, f)| f.device == variable.device && f.key == variable.key)
    else {
        return;
    };
    let key = draft_key(track, slot, field, place);
    match parse(&field.values, &field.name, text) {
        Ok(value) => crate::inspector_update::execute_inspector_edit(
            app,
            key,
            ProjectEdit::SetHitsVariable {
                track,
                slot,
                events: field.hits.clone(),
                variable: variable.key,
                value,
            },
        ),
        // The field keeps its text and error look; the submit or commit that sent the text
        // shows the error in the status bar, once.
        Err(error) => {
            app.drafts.errors.insert(key, error);
        }
    }
}

/// A value in a listed variable's dropdown, as its text, or Follow, which unpins.
#[derive(Debug, Clone, PartialEq)]
enum Choice {
    Follow,
    Name(String),
}
impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Follow => f.write_str("Follow"),
            Self::Name(name) => f.write_str(name),
        }
    }
}

/// A listed variable's dropdown: Follow, then every value in order.
fn choices(values: &VariableValues) -> Vec<Choice> {
    std::iter::once(Choice::Follow)
        .chain(values.iter().map(|v| Choice::Name(v.text().into_owned())))
        .collect()
}

/// The Variables group's items, or None when no selected hit sends with a variable: the label
/// "Variables" and a field for each variable: a number box for a lone range, else a dropdown of the
/// values in order.
pub(super) fn group(
    project: &Project,
    fields: &super::event_strip::Fields<'_>,
    clip: &Clip,
    hits: &[usize],
) -> Option<Vec<Element<'static, Message>>> {
    let (track, slot) = (fields.track, fields.slot);
    let found = self::fields(project, track, clip, hits);
    if found.is_empty() {
        return None;
    }
    let mut group: Vec<Element<'static, Message>> = vec![
        text("Variables")
            .size(crate::style::detail::TEXT_SIZE)
            .height(crate::style::detail::CONTROL_HEIGHT)
            .align_y(iced::Alignment::Center)
            .into(),
    ];
    for (place, field) in found.iter().enumerate() {
        let subject = Subject::Hit {
            track,
            slot,
            hits: field.hits.clone(),
            variable: field.key.clone(),
        };
        let controls = fields.controls.about(&subject);
        let key = draft_key(track, slot, field, place);
        let submit = |text: String| {
            Message::HitPath(
                track,
                slot,
                field.hits.clone(),
                field.reference(place),
                text,
            )
        };
        let control: Element<'static, Message> = match field.values.parts() {
            [ValuePart::Range(start, end)] => {
                let shown = fields.drafts.get(&key).cloned().unwrap_or_else(|| {
                    field
                        .pinned
                        .as_ref()
                        .map_or_else(String::new, |v| v.text().into_owned())
                });
                controls.number(
                    Control::new(
                        ControlId::field(View::Clip, key),
                        Id::HitPath,
                        Number::new(field.placeholder.clone()),
                    )
                    .nudge(range_nudge(*start, *end))
                    .role(SizeRole::HitNumber)
                    .invalid(fields.errors.contains_key(&key)),
                    &shown,
                    move |s| Message::Draft(key, s),
                    submit(shown.clone()),
                    None,
                )
            }
            _ => {
                let options = choices(&field.values);
                let chosen = field
                    .pinned
                    .as_ref()
                    .map(|v| Choice::Name(v.text().into_owned()));
                let (hits, variable) = (field.hits.clone(), field.reference(place));
                controls.dropdown_with_placeholder(
                    Control::new(ControlId::field(View::Clip, key), Id::HitPath, Dropdown)
                        .role(SizeRole::HitString),
                    options,
                    chosen,
                    field.placeholder.clone(),
                    move |choice: Choice| {
                        let text = match choice {
                            Choice::Follow => String::new(),
                            Choice::Name(name) => name,
                        };
                        Message::HitPath(track, slot, hits.clone(), variable.clone(), text)
                    },
                )
            }
        };
        let width = if field.values.is_listed() {
            SizeRole::HitString.width()
        } else {
            SizeRole::HitNumber.width()
        };
        // Two Surfaces' variables may share a name: their Surface's name tells them apart.
        let shared = found
            .iter()
            .any(|f| f.name == field.name && f.device != field.device);
        let label = match project.device(field.device) {
            Some((_, device)) if shared => format!("{} {}", device.name, field.name),
            _ => field.name.clone(),
        };
        group.push(
            controls
                .labelled(label, State::default(), control)
                .width(width)
                .into(),
        );
    }
    Some(group)
}

/// The arrow keys' span over a lone range typed `start..end`: its lower end to its upper, so a
/// range typed high to low (`48..0`) nudges between the same numbers as `0..48`.
fn range_nudge(start: u32, end: u32) -> Nudge {
    Nudge::integer(f64::from(start.min(end)), f64::from(start.max(end)))
}

#[cfg(test)]
pub(crate) mod tests;
