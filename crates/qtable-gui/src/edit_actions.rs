//! Edit helpers shared by the update loop.
use crate::app::App;
use crate::drafts::DraftKey;
use crate::grid;
use qtable_engine::edit::{EditReport, ProjectEdit};
use qtable_engine::engine::{Command, EngineError};
use qtable_engine::model::{BeatTime, FieldRef, TrackId};
use std::time::Duration;

/// The one place the GUI sends a command to the engine. It carries the receipt of the message
/// being handled and the undo gesture token (`gesture_steps`).
pub(crate) fn submit(app: &mut App, command: Command) -> Result<EditReport, EngineError> {
    let gesture = crate::gesture_steps::token_for(app, &command);
    let context = app
        .command_context
        .unwrap_or_else(|| {
            app.engine.command_context(qtable_engine::engine::Receipt {
                received_at: std::time::Instant::now(),
                sequence: None,
            })
        })
        .with_gesture(gesture);
    let held = app.selection.held(app.engine.project());
    let revision = app.project_revision();
    let result = app.engine.execute_with_context(command, context);
    if app.project_revision() != revision {
        // Scenes may have moved under the selected slot (an edit from a controller, an undo).
        app.selection.follow(held, app.engine.project());
    }
    result
}

pub(crate) fn execute(app: &mut App, command: Command) {
    let launched_scene = match &command {
        Command::LaunchScene { scene } => Some(*scene),
        _ => None,
    };
    let fired = match &command {
        Command::FireEvent { track, event } => Some((*track, event.clone())),
        Command::SendAll { device } => (app.project().device(*device)).map(|(track, _)| {
            let event = crate::device_chain::delivery_face::send_all_event(*device);
            (track.id, event)
        }),
        _ => None,
    };
    if let Err(error) = submit(app, command) {
        app.status.show_error(error.to_string());
    } else {
        if let Some((track, event)) = fired {
            app.event_feedback
                .fired(track, event, std::time::Instant::now());
        }
        if let Some(scene) = launched_scene {
            app.scene_stop_feedback
                .launched(scene, std::time::Instant::now());
        }
        app.status.clear_transient();
        // Scheduler commands are asynchronous; poll promptly until their state arrives.
        app.fast_poll_until = Some(std::time::Instant::now() + Duration::from_millis(500));
    }
}

/// Creates a clip in an empty slot: one 4/4 bar (four beats), which the engine names and
/// colours from the track.
pub(crate) fn create_clip(app: &mut App, track: TrackId, slot: usize) -> bool {
    run_edit(
        app,
        Command::Edit(ProjectEdit::CreateClip {
            track,
            slot,
            // Four beats is a positive, representable clip length.
            length: BeatTime::from_beats(4).unwrap(),
        }),
    )
}

pub(crate) fn execute_edit(app: &mut App, command: Command) {
    run_edit(app, command);
}

/// What a track added at the end is called.
pub(crate) fn next_track_name(app: &App) -> String {
    format!("Track {}", app.project().clip_tracks().count() + 1)
}

/// Runs an edit and reports whether the engine accepted it.
pub(crate) fn run_edit(app: &mut App, command: Command) -> bool {
    run_edit_report(app, command, None).is_some()
}

/// Runs a synchronous edit/load command and handles its shared GUI bookkeeping.
/// A keyed draft is forgotten on success and retained with the engine error on rejection;
/// without a key, the caller retains control of draft lifetime.
pub(crate) fn run_edit_report(
    app: &mut App,
    command: Command,
    draft_key: Option<DraftKey>,
) -> Option<EditReport> {
    run_edit_reporting(app, command, draft_key, true, None)
}

/// `run_edit` for a field the engine's refusal doesn't name: the status bar leads with what
/// was refused ("Message: the quote before lfo is never closed", as the design of 2026-12-13
/// words it).
pub(crate) fn run_edit_said(app: &mut App, command: Command, what: &str) -> bool {
    run_edit_reporting(app, command, None, true, Some(what)).is_some()
}

/// `run_edit_said` for a field with a draft: the draft is kept, outlined, on a refusal.
pub(crate) fn run_edit_report_said(
    app: &mut App,
    command: Command,
    draft_key: DraftKey,
    what: &str,
) -> Option<EditReport> {
    run_edit_reporting(app, command, Some(draft_key), true, Some(what))
}

/// `run_edit_report` for an edit made in the Surface editor, beside the Definition row, which
/// already says "used by 3 Surfaces": its status notice leaves out the shared-definition line.
pub(crate) fn run_edit_beside_definition(
    app: &mut App,
    command: Command,
    draft_key: Option<DraftKey>,
) -> Option<EditReport> {
    run_edit_reporting(app, command, draft_key, false, None)
}

fn run_edit_reporting(
    app: &mut App,
    command: Command,
    draft_key: Option<DraftKey>,
    say_shared: bool,
    what: Option<&str>,
) -> Option<EditReport> {
    let submitted = parameter_fields(&command);
    let notice_before = app.project().particles_notice();
    match submit(app, command) {
        Ok(report) => {
            app.snapshot = app.engine.snapshot();
            // The scheduler applies a parameter edit after this snapshot: poll promptly for its
            // effect, and show the stored value of what was just sent until then.
            if !submitted.is_empty() {
                app.fast_poll_until = Some(std::time::Instant::now() + Duration::from_millis(500));
            }
            for field in &submitted {
                crate::parameter_gesture::submitted(app, field);
            }
            app.status.clear_transient();
            notify_conversions(app, &report, say_shared);
            notify_particles(app, notice_before);
            if let Some(key) = draft_key {
                app.drafts.forget(key);
            }
            Some(report)
        }
        Err(error) => {
            let said = match (what, &error) {
                // The field's name stands in for the engine's "invalid project".
                (Some(what), EngineError::Project(refusal)) => format!("{what}: {refusal}"),
                (Some(what), _) => format!("{what}: {error}"),
                (None, _) => error.to_string(),
            };
            app.status.show_error(said.clone());
            if let Some(key) = draft_key {
                app.drafts.errors.insert(key, said);
            }
            None
        }
    }
}

/// The arguments a parameter edit sends.
fn parameter_fields(command: &Command) -> Vec<FieldRef> {
    match command {
        Command::Edit(ProjectEdit::SetParameter { target, values }) => values
            .iter()
            .map(|(field, _)| FieldRef {
                parameter: target.clone(),
                field: field.clone(),
            })
            .collect(),
        Command::Edit(ProjectEdit::SetParameters(parameters)) => parameters
            .iter()
            .flat_map(|(target, values)| {
                values.iter().map(|(field, _)| FieldRef {
                    parameter: target.clone(),
                    field: field.clone(),
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Submits a name field: its draft is dropped only once the rename lands, so a rejected
/// name stays in the field for correction.
pub(crate) fn submit_name(app: &mut App, draft_key: DraftKey, edit: ProjectEdit) {
    if run_edit(app, Command::Edit(edit)) {
        app.drafts.forget(draft_key);
    }
}

/// Runs an edit that shifts what a draft key points at (event indices, clip slots), then
/// drops every draft and error, since they may now belong to a different entity.
pub(crate) fn execute_structural_edit(app: &mut App, command: Command) -> bool {
    let accepted = run_edit(app, command);
    if accepted {
        app.drafts.clear_inspector();
    }
    accepted
}

/// Clear unsubmitted inspector state on selection changes, retaining rejected edits
/// under their original field IDs so they remain available for correction.
pub(crate) fn clear_drafts(app: &mut App) {
    let rejected: Vec<_> = app
        .drafts
        .values
        .iter()
        .filter(|(key, _)| app.drafts.errors.contains_key(key))
        .map(|(key, value)| (*key, value.clone(), app.drafts.errors[key].clone()))
        .collect();
    app.drafts.clear_inspector();
    for (key, value, error) in rejected {
        app.drafts.values.insert(key, value);
        app.drafts.errors.insert(key, error);
    }
}

pub(crate) fn shifted_index(index: usize, delta: isize, len: usize) -> Option<usize> {
    let target = index.checked_add_signed(delta)?;
    (target < len).then_some(target)
}

pub(crate) fn move_clip_edit(
    source: grid::Selection,
    target: grid::Selection,
) -> Option<ProjectEdit> {
    (source != target).then_some(ProjectEdit::MoveClip {
        from: (source.track, source.slot),
        to: (target.track, target.slot),
    })
}

/// Says so when an edit makes a Particles device's frame message outgrow one datagram, as a
/// notice (the set is valid, and the user may go on). A notice that stood before the edit and
/// reads the same after it is not repeated on every drag step.
fn notify_particles(app: &mut App, before: Option<String>) {
    if let Some(notice) = app.project().particles_notice()
        && before.as_ref() != Some(&notice)
    {
        app.status.show(notice, crate::status::Severity::Notice);
    }
}

/// Reports values lost or retyped by an otherwise successful edit.
fn notify_conversions(app: &mut App, report: &EditReport, say_shared: bool) {
    if let Some(text) = conversions_text(report, say_shared) {
        app.status.show(text, crate::status::Severity::Notice);
    }
}

/// What an otherwise successful edit retyped, adopted or lost, as the status bar says it, or
/// None when it did none of that.
pub(crate) fn conversions_text(report: &EditReport, say_shared: bool) -> Option<String> {
    let shared_users = if say_shared {
        report.shared_definition_users
    } else {
        0
    };
    if report.converted_hits == 0
        && report.converted_points == 0
        && report.adopted_lanes == 0
        && report.removed_lanes == 0
        && report.removed_hits == 0
        && report.removed_points == 0
    {
        let mut parts = Vec::new();
        if let Some(moved) = moved_text(report) {
            parts.push(moved);
        }
        if shared_users > 1 {
            parts.push(shared_notice(shared_users));
        }
        parts.extend(modulations_text(report).map(|text| format!("Removed {text}")));
        parts.extend(rounded_text(report));
        parts.extend(cornered_text(report.cornered_points));
        parts.extend(wheel_text(report.wheel_fades));
        parts.extend(joined_text(report));
        parts.extend(renamed_text(report.renamed_messages));
        parts.extend(stranded_text(report.stranded_messages, true));
        parts.extend(stranded_text(report.still_dangling, false));
        parts.extend(bare_read_text(&report.bare_reads));
        parts.extend(envelope_text(&report.overridden_envelopes));
        return (!parts.is_empty()).then(|| parts.join("; "));
    }
    let hits = format!(
        "{} {}",
        report.converted_hits,
        if report.converted_hits == 1 {
            "hit"
        } else {
            "hits"
        }
    );
    let text = match &report.signature {
        Some(signature) => format!(
            "Converted {hits} to {}",
            qtable_engine::model::signature_text(signature)
        ),
        None => format!("Converted {hits}"),
    };
    let text = if report.converted_points > 0 {
        let points = format!(
            "{} envelope {}",
            report.converted_points,
            if report.converted_points == 1 {
                "point"
            } else {
                "points"
            }
        );
        if report.converted_hits == 0 {
            format!("Converted {points}")
        } else {
            format!("{text}; converted {points}")
        }
    } else {
        text
    };
    let mut parts = Vec::new();
    if report.converted_hits + report.converted_points > 0 {
        parts.push(text);
    }
    if report.adopted_lanes > 0 {
        parts.push(format!(
            "Adopted {} lane {}",
            report.adopted_lanes,
            if report.adopted_lanes == 1 {
                "reference"
            } else {
                "references"
            }
        ));
    }
    if report.removed_lanes + report.removed_hits + report.removed_points > 0 {
        parts.push(format!(
            "Removed {} {}, {} {}, {} envelope {}",
            report.removed_lanes,
            if report.removed_lanes == 1 {
                "lane"
            } else {
                "lanes"
            },
            report.removed_hits,
            if report.removed_hits == 1 {
                "hit"
            } else {
                "hits"
            },
            report.removed_points,
            if report.removed_points == 1 {
                "point"
            } else {
                "points"
            }
        ));
    }
    parts.extend(modulations_text(report).map(|text| format!("Removed {text}")));
    parts.extend(rounded_text(report));
    parts.extend(cornered_text(report.cornered_points));
    parts.extend(wheel_text(report.wheel_fades));
    parts.extend(joined_text(report));
    if let Some(moved) = moved_text(report) {
        parts.push(moved);
    }
    if shared_users > 1 {
        parts.push(shared_notice(shared_users));
    }
    parts.extend(stranded_text(report.stranded_messages, true));
    parts.extend(stranded_text(report.still_dangling, false));
    parts.extend(bare_read_text(&report.bare_reads));
    parts.extend(envelope_text(&report.overridden_envelopes));
    Some(parts.join("; "))
}

/// How the status bar says that arguments typed in a message are spelled like a read but sit
/// outside braces, so they send as text (`surface.opacity`): a notice, not a refusal.
pub(crate) fn bare_read_text(reads: &[String]) -> Option<String> {
    match reads {
        [] => None,
        [read] => Some(format!(
            "{read} outside braces sends as text; {{{read}}} reads the value"
        )),
        reads => Some(format!(
            "{} arguments spelled like reads send as text; in braces they read the value",
            reads.len()
        )),
    }
}

/// How the status bar says that a setter typed in a clip writes a value (`surface.gain`) that an
/// envelope of the same clip drives, and so takes it over at its first hit: a notice, not a refusal.
fn envelope_text(targets: &[String]) -> Option<String> {
    match targets {
        [] => None,
        [target] => Some(format!(
            "This clip's envelope drives {target}; the setter overrides it"
        )),
        targets => Some(format!(
            "This clip's envelopes drive {}; the setters override them",
            targets.join(", ")
        )),
    }
}

/// How the status bar says that the rename of a variable or a Surface rewrote the messages that
/// read it by name.
fn renamed_text(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 message now reads it by the new name".to_owned()),
        n => Some(format!("{n} messages now read it by the new name")),
    }
}

/// How the status bar says that `count` message lanes read a Surface value their track doesn't
/// have, so their hits send nothing (decided 2026-12-20): after an edit that left them so
/// (`now`), or when a set opens holding them, or after retyping a lane that still reads one
/// (decided 2026-12-21). None for none.
pub(crate) fn stranded_text(count: usize, now: bool) -> Option<String> {
    let now = if now { "now " } else { "" };
    match count {
        0 => None,
        1 => Some(format!(
            "1 message {now}refers to a parameter or variable its track doesn't have"
        )),
        n => Some(format!(
            "{n} messages {now}refer to parameters or variables their tracks don't have"
        )),
    }
}

/// What a range edit moved to keep the Default and the held values legal: "Default moved to
/// 0.70; 2 Surfaces' values moved".
fn moved_text(report: &EditReport) -> Option<String> {
    let default = report
        .default_moved_to
        .as_ref()
        .map(|to| format!("Default moved to {to}"));
    let values = (report.moved_values > 0).then(|| {
        format!(
            "{} {} moved",
            report.moved_values,
            if report.moved_values == 1 {
                "Surface's value"
            } else {
                "Surfaces' values"
            }
        )
    });
    let kept = (!report.kept.is_empty()).then(|| report.kept.join("; "));
    let moved = match (default, values) {
        (Some(default), Some(values)) => Some(format!("{default}; {values}")),
        (default, values) => default.or(values),
    };
    match (kept, moved) {
        (Some(kept), Some(moved)) => Some(format!("{kept}; {moved}")),
        (kept, moved) => kept.or(moved),
    }
}

/// What Double Speed could not halve exactly, and moved down to the tick before.
fn rounded_text(report: &EditReport) -> Option<String> {
    let count = |n, one: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {one}s")),
    };
    let rounded: Vec<_> = [
        count(report.rounded_hits, "hit"),
        count(report.rounded_points, "envelope point"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let whole = match report.rounded_hits + report.rounded_points {
        0 => return None,
        1 => "a whole tick",
        _ => "whole ticks",
    };
    let rounded = rounded.join(" and ");
    Some(format!("Moved {rounded} half a tick earlier, to {whole}"))
}

/// The Smooth points that drawing or pasting on one row of a lane turned into corners.
fn cornered_text(points: usize) -> Option<String> {
    match points {
        0 => None,
        1 => Some("1 Smooth point became a corner".to_owned()),
        n => Some(format!("{n} Smooth points became corners")),
    }
}

/// The fades of a colour's lane that drawing or pasting on one of its rows took round the wheel, the
/// only ones on which its rows are lines.
fn wheel_text(fades: usize) -> Option<String> {
    match fades {
        0 => None,
        1 => Some("1 fade became a Wheel fade".to_owned()),
        n => Some(format!("{n} fades became Wheel fades")),
    }
}

/// How the status bar says what a control's one lane couldn't take from the lanes it was joined
/// from as they were: a loop of its own, and a lane that wasn't there.
fn joined_text(report: &EditReport) -> Option<String> {
    let loops = match report.joined_loops {
        0 => None,
        1 => Some("1 lane with its own loop joined as one pass plays it".to_owned()),
        n => Some(format!(
            "{n} lanes with their own loops joined as one pass plays them"
        )),
    };
    let held = match report.joined_held {
        0 => None,
        1 => Some("1 argument with no lane joined at its Surface's value".to_owned()),
        n => Some(format!(
            "{n} arguments with no lane joined at their Surfaces' values"
        )),
    };
    match (loops, held) {
        (Some(loops), Some(held)) => Some(format!("{loops}; {held}")),
        (loops, held) => loops.or(held),
    }
}

/// What an edit to a shared definition says it reached.
fn shared_notice(users: usize) -> String {
    format!("Edited the definition shared by {users} Surfaces")
}

/// The modulations that went with the control they moved, or None for none.
fn modulations_text(report: &EditReport) -> Option<String> {
    match report.removed_modulations {
        0 => None,
        1 => Some("1 modulation".to_owned()),
        n => Some(format!("{n} modulations")),
    }
}

/// Reports what went with a track, a device or a Surface entry: lanes, and modulations that a modulator
/// elsewhere had on it.
pub(crate) fn notify_removal(app: &mut App, report: &EditReport, name: &str) {
    let lanes = (report.removed_lanes + report.removed_hits > 0).then(|| {
        format!(
            "{} {} in {} {}",
            report.removed_lanes,
            if report.removed_lanes == 1 {
                "lane"
            } else {
                "lanes"
            },
            report.removed_in_clips,
            if report.removed_in_clips == 1 {
                "clip"
            } else {
                "clips"
            }
        )
    });
    let suffix = match (lanes, modulations_text(report)) {
        (Some(lanes), Some(modulations)) => format!(", {lanes} and {modulations}"),
        (lanes, modulations) => (lanes.or(modulations))
            .map(|went| format!(" and {went}"))
            .unwrap_or_default(),
    };
    let stranded = stranded_text(report.stranded_messages, true)
        .map(|text| format!("; {text}"))
        .unwrap_or_default();
    app.status.show(
        format!("Removed {name}{suffix}{stranded}"),
        crate::status::Severity::Notice,
    );
}

#[cfg(test)]
mod tests;
