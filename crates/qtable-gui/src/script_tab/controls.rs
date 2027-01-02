//! Add controls, and what the status bar says of the controls a script reads: those its `control` lines declare and
//! the track lacks, and those that are there on another scale.
use super::{clip_of, mistakes, say};
use crate::app::App;
use crate::status::Severity;
use qtable_engine::edit::{ProjectEdit, missing_controls};
use qtable_engine::engine::Command;
use qtable_engine::model::{
    ClipId, Control, FieldDef, FieldType, ParameterKey, Project, SurfaceView, Track, TrackId,
};
use qtable_engine::script::{self, ControlLine, Kind, Program};

/// The controls that the `control` lines of `text` declare, each line read by itself: a mistake elsewhere in a text
/// half typed takes none of them away.
pub(super) fn declared(text: &str) -> Vec<ControlLine> {
    if mistakes::is_lua(text) {
        return vec![];
    }
    let lines = text.lines().filter(|line| line.starts_with("control"));
    let read = lines.filter_map(|line| script::read(line).ok());
    read.flat_map(|program| program.controls().to_vec())
        .collect()
}

/// Whether `track` lacks any of `declared`.
pub(super) fn any_missing(project: &Project, track: TrackId, declared: &[ControlLine]) -> bool {
    let missing = |track| !missing_controls(track, &project.definitions, declared).is_empty();
    !declared.is_empty() && project.track(track).is_some_and(missing)
}

/// Makes those that the text on screen declares and the track lacks, applied or not.
pub(super) fn add(app: &mut App, clip: ClipId) {
    let Some(page) = app.scripts.page(clip) else {
        return;
    };
    let controls = page.changed.of(page).controls.clone();
    let project = app.engine.project();
    let Some((id, _, _)) = clip_of(project, clip) else {
        return;
    };
    let Some(track) = project.track(id) else {
        return;
    };
    let missing = missing_controls(track, &project.definitions, &controls);
    let names = listed(&missing);
    if missing.is_empty() {
        return;
    }
    let surface = track.surfaces(&project.definitions).next();
    let said = match surface {
        Some(surface) => format!("Added {names} to {}, Send Mode Off", surface.device.name),
        None => format!(
            "Made a Surface on {} with {names}, Send Mode Off",
            track.name
        ),
    };
    let edit = Command::Edit(ProjectEdit::AddControls {
        track: id,
        controls,
    });
    let report = crate::gesture_steps::isolated(app, |app| {
        crate::edit_actions::run_edit_report(app, edit, None)
    });
    let Some(report) = report else {
        return;
    };
    // The other tracks that the same definition gives them to.
    let said = match report.shared_definition_users {
        0 | 1 => said,
        users => format!("{said}; {users} Surfaces share it"),
    };
    app.status.show(said, Severity::Notice);
}

/// What to say of the controls of a text just applied to a clip of `track`. None where each is there as the script
/// expects it.
pub(super) fn said(project: &Project, track: TrackId, program: &dyn Program) -> Option<String> {
    let track = project.track(track)?;
    let missing = missing_controls(track, &project.definitions, program.controls());
    let mut parts = vec![];
    if !missing.is_empty() {
        // The status bar cuts a long line, so what to do comes first.
        let names = listed(&missing);
        parts.push(format!("Add controls makes {names}, which the track lacks"));
    }
    let lacks = |line: &ControlLine| missing.iter().any(|other| other.name == line.name);
    let unresolved = program.reads().iter().find_map(|named| {
        let line = named
            .control
            .and_then(|at| program.controls().get(at as usize));
        if line.is_some_and(lacks) {
            return None;
        }
        track.resolve_read(&project.definitions, &named.name).err()
    });
    parts.extend(unresolved.map(|why| why.to_string()));
    let other = program.controls().iter();
    parts.extend(other.filter_map(|line| unlike(track, project, line)));
    (!parts.is_empty()).then(|| parts.join("; "))
}

fn listed(lines: &[&ControlLine]) -> String {
    let names: Vec<_> = lines.iter().map(|line| &*line.name).collect();
    say::listed(&names)
}

/// How the control that `line` names on `track` differs from what the line says: its range, or its kind.
fn unlike(track: &Track, project: &Project, line: &ControlLine) -> Option<String> {
    let (surface, fields) = the_one(track, project, &line.name)?;
    let on = format!("{} on {}", line.name, surface.device.name);
    let (is, expected) = (kind(fields), expects(&line.kind));
    if is != expected {
        return Some(format!("{on} is {is}; this script expects {expected}"));
    }
    let (Kind::Number { range, .. } | Kind::Pad { range, .. }) = line.kind else {
        return None;
    };
    let range = [range.0, range.1];
    let other = fields.iter().filter_map(|field| field.range);
    let [low, high] = other.into_iter().find(|other| *other != range)?;
    let [from, to] = range;
    Some(format!(
        "{on} runs {low} to {high}; this script expects {from} to {to}"
    ))
}

/// The arguments of the parameter `name`, where one Surface alone has it. Two that have it are said already.
fn the_one<'a>(
    track: &'a Track,
    project: &'a Project,
    name: &str,
) -> Option<(SurfaceView<'a>, &'a [FieldDef])> {
    let key = ParameterKey(name.to_owned());
    let mut found = track
        .surfaces(&project.definitions)
        .filter_map(|surface| Some((surface, &*surface.parameter(&key)?.fields)));
    found.next().filter(|_| found.next().is_none())
}

fn kind(fields: &[FieldDef]) -> &'static str {
    match fields {
        [field] => match (field.value_type, field.control) {
            (FieldType::Bool, _) | (_, Control::Toggle) => "a switch",
            (FieldType::Colour, _) | (_, Control::Colour) => "a colour",
            (FieldType::String, _) | (_, Control::Enum) => "a list",
            _ => "a number",
        },
        [_, _] => "a pad",
        _ => "several numbers",
    }
}

fn expects(kind: &Kind) -> &'static str {
    match kind {
        Kind::Number { .. } => "a number",
        Kind::Switch { .. } => "a switch",
        Kind::List { .. } => "a list",
        Kind::Pad { .. } => "a pad",
    }
}
