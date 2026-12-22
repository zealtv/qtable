//! Carrying out one setter line (`surface.gain += 0.1`): the same steps for a clip's hit, on its
//! beat (`runs.rs`), and for a Triggers row, at the press (`oneshots.rs`).
//!
//! The right side is worked out with the hit's own draw, its reads taken as they stand when the
//! line runs, so a line sees what the lines above it wrote. `x op= e` starts from the control's own
//! value, what a hand, an envelope or a write gives it, and not from a modulated one: each nudge
//! would otherwise keep the offset of that moment. The result goes into the write log
//! (`Values::write`), never into the project.
use super::references::{read_now, why_unread};
use super::values::Values;
use super::*;
use crate::model::{Assign, Draw, MessageArgument, Reference, ReferenceError, Setter, Track};

/// Run `setter`, a line on `track`, once at the musical instant `at`. False where it wrote nothing:
/// `unwritten` says why.
pub(super) fn run(
    (project, track): (&Project, &Track),
    setter: &Setter,
    draw: &Draw,
    values: &mut Values,
    at: Instant,
) -> bool {
    let definitions = &project.definitions;
    let Ok(target) = track.resolve_setter(definitions, setter.target()) else {
        return false;
    };
    // What strands the right side stops the line before it is worked out. One of a type the control
    // can't take gives it no value below.
    let stranded = |expression| track.expression_strands(definitions, expression);
    if setter.value().expression().and_then(stranded).is_some() {
        return false;
    }
    // A late line is stamped after what already stands, so it reads there too.
    let at = values.write_instant(at);
    let read = |reference: &Reference| read_now(values, project, track, reference, at).ok();
    let Some(given) = setter.value().evaluate(draw, &read) else {
        return false;
    };
    let own = match setter.assign() {
        Assign::Set => target.stored,
        _ => values.own(&target.field, at).unwrap_or(target.stored),
    };
    target
        .value(setter.assign(), own, &given)
        .is_some_and(|value| values.write(&target.field, value, at))
}

/// Why `setter` wrote nothing at `at`, and the part of it to name.
#[cold]
pub(super) fn unwritten(
    (project, track): (&Project, &Track),
    setter: &Setter,
    draw: &Draw,
    values: &Values,
    at: Instant,
) -> (String, ReferenceError) {
    if let Some(stranded) = track.setter_strands(&project.definitions, setter) {
        return stranded;
    }
    let at = values.write_instant(at);
    let read_now = |reference: &Reference| read_now(values, project, track, reference, at);
    let given = setter
        .value()
        .evaluate(draw, &|reference: &Reference| read_now(reference).ok());
    let why = match (given, setter.value()) {
        (None, MessageArgument::Expr(expression)) => return why_unread(expression, read_now),
        (Some(given), _) if setter.assign() == Assign::Set => track
            .resolve_setter(&project.definitions, setter.target())
            .ok()
            .and_then(|target| target.no_option(&setter.target().text(), &given))
            .unwrap_or(ReferenceError::NoResult),
        _ => ReferenceError::NoResult,
    };
    (setter.text(), why)
}

#[cfg(test)]
mod tests;
