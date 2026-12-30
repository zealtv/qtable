//! What a Surface holds, carried from one definition to another by entry and argument key.
use super::argument::argument_number;
use super::err;
use crate::edit::{EditReport, argument_variable, lanes};
use crate::model::*;

/// Replace a whole definition in one step, conforming every Surface that uses it: entries that
/// went take their lanes, hits and values with them; entries in both carry their hits and values
/// across by argument key, converted where an argument's type or control changed; new entries
/// seed their values. The definition keeps its id, whatever id `with` carries.
pub(in crate::edit) fn replace(
    project: &mut Project,
    id: DefinitionId,
    mut with: DefinitionData,
) -> Result<EditReport, ModelError> {
    let old = project
        .definitions
        .get(id)
        .ok_or_else(|| err("definition not found"))?
        .clone();
    with.id = id;
    let mut report = EditReport::default();
    if *old == with {
        return Ok(report);
    }
    *project.definitions.entry_mut(id).expect("found above") = Definition::new(with);
    let new = project.definitions.get(id).expect("replaced above").clone();
    for (track, device) in project.users_of(id) {
        conform_user(project, track, device, &old, &new, &mut report)?;
    }
    argument_variable::share_missing(project, id);
    Ok(report)
}

/// Bring one Surface, `device` on `track`, from definition `old` to `new` by entry and argument
/// key: what `replace` does for each user, and what Use Definition does for the one Surface it
/// re-points. The Surface's values convert where an argument changed and drop where one went; its
/// events' hits conform to their new argument lists; the lanes and hits of events that went are
/// removed. Envelopes and mappings conform after the edit, across the set (`edit::apply`).
pub(in crate::edit) fn conform_user(
    project: &mut Project,
    track: TrackId,
    device: DeviceId,
    old: &DefinitionData,
    new: &DefinitionData,
    report: &mut EditReport,
) -> Result<(), ModelError> {
    let (track, definitions) = project
        .track_and_definitions_mut(track)
        .ok_or_else(|| err("unknown track"))?;
    let held = &track
        .surface_view(definitions, device)
        .ok_or_else(|| err("device is not a Control Surface"))?
        .instance
        .values;
    let values = convert_values(held, old, new);
    if values != *held {
        track
            .surface_view_mut(definitions, device)
            .expect("resolved above")
            .instance_mut()
            .values = values;
    }
    let gone: Vec<&EntryKey> = old
        .events
        .iter()
        .filter(|e| new.event(&e.key).is_none())
        .map(|e| &e.key)
        .collect();
    if !gone.is_empty() {
        lanes::remove_matching(
            track,
            |r| r.device == device && gone.contains(&&r.key),
            report,
        );
    }
    for event in &old.events {
        let Some(now) = new.event(&event.key) else {
            continue;
        };
        if reshaped(&event.fields, &now.fields) {
            conform_hits(
                track,
                device,
                &event.key,
                &event.fields,
                &now.fields,
                report,
            );
        }
    }
    Ok(())
}

/// Whether an argument list changed what hits hold: an argument's key, position or type.
pub(super) fn reshaped(before: &[FieldDef], after: &[FieldDef]) -> bool {
    before.len() != after.len()
        || before
            .iter()
            .zip(after)
            .any(|(b, a)| b.key != a.key || b.value_type != a.value_type)
}

/// Conform every hit of event `key` on Surface `device` to `fields`: each argument carries across
/// by key from `before` (the fields in the hits' order), converted to its new type, and a new one
/// takes its default. An Enum that stays an Enum through a type change keeps the option a hit
/// chose (`carry_hit_value`). The track is taken for writing only when it holds such a hit. The
/// report counts the hits that had a value retyped or dropped.
pub(super) fn conform_hits(
    track: &mut Track,
    device: DeviceId,
    key: &EntryKey,
    before: &[FieldDef],
    fields: &[FieldDef],
    report: &mut EditReport,
) {
    let plays = |e: &Event| {
        e.definition
            .event()
            .is_some_and(|r| r.device == device && r.key == *key)
    };
    if !track
        .slots
        .iter()
        .filter_map(|s| s.clip.as_ref())
        .any(|clip| clip.events.iter().any(plays))
    {
        return;
    }
    let signature: Vec<_> = fields.iter().map(|f| f.value_type).collect();
    let mut converted = 0;
    for clip in track.slots.iter_mut().filter_map(|s| s.clip.as_mut()) {
        for hit in clip.events.iter_mut().filter(|e| plays(e)) {
            let old = std::mem::take(&mut hit.arguments);
            let held = |f: &FieldDef| {
                before
                    .iter()
                    .position(|b| b.key == f.key)
                    .and_then(|i| Some((&before[i], old.get(i)?)))
            };
            converted += usize::from(
                before
                    .iter()
                    .any(|b| !fields.iter().any(|f| f.key == b.key))
                    || fields
                        .iter()
                        .any(|f| held(f).is_some_and(|(_, v)| FieldType::of(v) != f.value_type)),
            );
            hit.arguments = fields
                .iter()
                .map(|f| {
                    held(f)
                        .map(|(was, v)| carry_hit_value(was, f, v))
                        .unwrap_or_else(|| f.default.clone())
                })
                .collect();
        }
    }
    report.converted(converted, &signature);
}

/// A hit's value for argument `was`, carried to the same argument as `now` defines it. An Enum
/// that stays an Enum through a type change keeps its options' order and count while their
/// values are renumbered or retexted (decided 2026-12-19), so a value one of the old options held
/// becomes the new value of that option; any other value converts on its own.
fn carry_hit_value(was: &FieldDef, now: &FieldDef, value: &OscArgument) -> OscArgument {
    if was.control == Control::Enum
        && now.control == Control::Enum
        && was.value_type != now.value_type
        && let Some(option) = was
            .options
            .iter()
            .position(|o| o.value == *value)
            .and_then(|i| now.options.get(i))
    {
        return option.value.clone();
    }
    value.clone().convert(now.value_type)
}

/// The values a Surface holds for `old`, carried to `new` by entry and argument key: a value
/// whose argument kept its shape stays as it is, one whose argument changed converts
/// (`convert_value`), one whose entry or argument went (or turned from an event into a
/// parameter, or back) is dropped, and a new argument is seeded from its default. A value the
/// Surface didn't hold stays unheld, reading as its default.
fn convert_values(
    held: &SurfaceValues,
    old: &DefinitionData,
    new: &DefinitionData,
) -> SurfaceValues {
    let mut values = SurfaceValues::default();
    for (entry, fields) in new.entries() {
        let is_parameter = new.event(entry).is_none();
        let before = old
            .entry_fields(entry)
            .filter(|(_, was_parameter)| *was_parameter == is_parameter)
            .map(|(fields, _)| fields);
        for field in fields {
            match before.and_then(|b| b.iter().find(|f| f.key == field.key)) {
                Some(previous) => {
                    if let Some(current) = held.get(entry, &field.key) {
                        values.set(entry, &field.key, convert_value(previous, field, current));
                    }
                }
                None => values.seed(entry, field),
            }
        }
        if is_parameter {
            values.order_spans(entry, fields);
        }
    }
    values
}

/// A current value for argument `old`, carried to the same argument as `new` defines it. It
/// stays as it is while the shape (type, control, range, options) is unchanged; otherwise the
/// argument it sends converts to the new type and is read back under the new control: the
/// matching option for an Enum (else the default), on or off for a Toggle, the text for a Text
/// argument, and a number clamped into the new range for the rest.
fn convert_value(old: &FieldDef, new: &FieldDef, current: &CurrentValue) -> CurrentValue {
    if same_shape(old, new) {
        return current.clone();
    }
    // A number kept as a number under a new range or a new numeric control is clamped as it is
    // held, as the field edits do: sending it through an argument would round it to f32.
    let numeric =
        |f: &FieldDef| !matches!(f.control, Control::Text | Control::Enum | Control::Toggle);
    if let CurrentValue::Number(value) = current
        && old.value_type == new.value_type
        && numeric(old)
        && numeric(new)
    {
        let spec = new.spec();
        return CurrentValue::Number(
            spec.check(value.clamp(spec.min, spec.max))
                .unwrap_or(spec.default),
        );
    }
    let argument = old.current_argument(Some(current)).convert(new.value_type);
    match new.control {
        Control::Text => CurrentValue::Text(match argument {
            OscArgument::String(text) => text,
            _ => match &new.default {
                OscArgument::String(text) => text.clone(),
                _ => String::new(),
            },
        }),
        Control::Enum => CurrentValue::Number(
            new.options
                .iter()
                .position(|o| o.value == argument)
                .map_or_else(|| new.default_value(), |i| i as f64),
        ),
        Control::Toggle => CurrentValue::Number(f64::from(argument_number(&argument) >= 0.5)),
        _ => {
            let spec = new.spec();
            CurrentValue::Number(
                spec.check(argument_number(&argument).clamp(spec.min, spec.max))
                    .unwrap_or(spec.default),
            )
        }
    }
}

/// Whether an argument kept what its values and envelope points depend on: type, control, range
/// and options.
fn same_shape(old: &FieldDef, new: &FieldDef) -> bool {
    old.value_type == new.value_type
        && old.control == new.control
        && old.range == new.range
        && old.options == new.options
}
