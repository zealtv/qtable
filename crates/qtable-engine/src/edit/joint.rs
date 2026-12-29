//! What definition edits do to a control that takes a run of arguments (`JointControl`): the edit
//! that gives or ends one, and the ones that end it by taking an argument from it (decided
//! 2026-12-28). It lives in the definition, so every Surface sharing that sees the same, and since
//! each argument keeps its own Control, value, lane and mapping under it, ending one changes
//! nothing but who plays them.
use super::EditReport;
use super::definition::{default_text, numeric_default};
use crate::model::*;

/// Give the argument at `index` the joint control `control`, ending any other that takes an argument
/// it takes, or with None end the one that takes the argument. What the arguments don't allow,
/// validation refuses.
fn set(
    fields: &mut [FieldDef],
    index: usize,
    control: Option<JointControl>,
    report: &mut EditReport,
) {
    let Some(control) = control else {
        end_at(fields, index);
        return;
    };
    for position in control.positions(index) {
        // Positions past the end are for validation to refuse.
        if position >= fields.len() {
            break;
        }
        if let Some((first, kind)) = end_at(fields, position)
            && first != index
        {
            report.kept.push(note(kind));
        }
    }
    fields[index].joint = Some(control);
}

/// `set`, and what the arguments it takes must then share: the two of a span one range and their order.
pub(super) fn give(
    fields: &mut [FieldDef],
    index: usize,
    control: Option<JointControl>,
    report: &mut EditReport,
) {
    set(fields, index, control, report);
    // The two arguments of a new span take the one range that covers both, which moves nothing.
    for ends in JointControl::spans(fields).collect::<Vec<_>>() {
        if let [Some(low), Some(high)] = ends.map(|end| fields[end].range)
            && low != high
        {
            let both = [low[0].min(high[0]), low[1].max(high[1])];
            for end in ends {
                fields[end].range = Some(both);
            }
        }
    }
    order_defaults(fields, None, report);
}

/// End the joint control that takes the argument at `position`, if one does, answering where it
/// stood and what it was.
pub(super) fn end_at(fields: &mut [FieldDef], position: usize) -> Option<(usize, JointKind)> {
    let (first, kind) =
        JointControl::taking(fields, position).map(|(first, joint)| (first, joint.kind))?;
    fields[first].joint = None;
    Some((first, kind))
}

/// Put the Defaults of each span in order: the one at `set` stops at the other's, and with neither set
/// they trade places.
pub(super) fn order_defaults(fields: &mut [FieldDef], set: Option<usize>, report: &mut EditReport) {
    for ends in JointControl::spans(fields).collect::<Vec<_>>() {
        let mut numbers = ends.map(|end| fields[end].default_value());
        if !JointKind::Span.order(&mut numbers, |end| u8::from(set != Some(ends[end]))) {
            continue;
        }
        for (end, number) in ends.into_iter().zip(numbers) {
            fields[end].default = numeric_default(fields[end].value_type, number);
        }
        if let Some(set) = set.filter(|set| ends.contains(set)) {
            report.default_moved_to = Some(default_text(&fields[set]));
        }
    }
}

/// End each joint control of `was`, the list before an edit, that the edit broke: it stands only
/// while the same arguments follow each other in the same order, and each is still one it can take.
/// A change between Float and Int leaves it, also while they differ from each other: they change one
/// at a time (decided 2026-12-28), but for a span's two, which change together. One that the whole list moved round, or that an edit gave another,
/// stands.
pub(super) fn end_broken(was: &[FieldDef], fields: &mut [FieldDef], report: &mut EditReport) {
    for (first, joint) in JointControl::all(was) {
        let taken = &was[joint.positions(first)];
        let first = fields.iter().position(|field| field.key == taken[0].key);
        if let Some(first) = first {
            if fields[first].joint.as_ref() != Some(joint) {
                // The edit itself ended or replaced it.
                continue;
            }
            let same = fields
                .get(joint.positions(first))
                .is_some_and(|now| now.iter().zip(taken).all(|(now, was)| now.key == was.key));
            if same && joint.check(fields, first).is_ok() {
                continue;
            }
            fields[first].joint = None;
            if joint.is_one_colour() {
                // It went with what its one argument was, as an Enum's options do.
                continue;
            }
        }
        report.kept.push(note(joint.kind));
    }
}

/// A Colour argument always sends its alpha, whatever its control was given while it was text. Text
/// again, it leaves alpha out if it did before.
pub(super) fn keep_alpha(was: &[FieldDef], fields: &mut [FieldDef]) {
    for field in fields.iter_mut().filter(|field| field.is_colour()) {
        let had = was.iter().find(|was| was.key == field.key);
        let was_colour = had.is_some_and(|was| was.value_type == FieldType::Colour);
        let Some(joint) = field.joint.as_mut().filter(|joint| joint.is_one_colour()) else {
            continue;
        };
        let JointKind::Colour(colour) = &mut joint.kind else {
            continue;
        };
        if field.value_type == FieldType::Colour {
            if !was_colour && !colour.alpha {
                field.set_aside.short_hex = true;
            }
            colour.alpha = true;
        } else if std::mem::take(&mut field.set_aside.short_hex) && was_colour {
            colour.alpha = false;
        }
    }
}

/// Give each argument that holds a whole colour a control to play it, the one it had last or a new one, and
/// set aside the control of one that holds a colour no more.
pub(super) fn play_colours(was: &[FieldDef], fields: &mut [FieldDef]) {
    for field in fields.iter_mut().filter(|field| field.joint.is_none()) {
        let had = was.iter().find(|was| was.key == field.key);
        let had = had.and_then(|was| was.joint.clone());
        if let Some(had) = had.filter(JointControl::is_one_colour) {
            field.set_aside.joint = Some(had);
        }
        if field.is_colour() && field.has_control() {
            let kept = field.set_aside.joint.take();
            field.joint = kept.or_else(|| Some(JointControl::one_colour(field.value_type)));
        }
    }
    keep_alpha(was, fields);
    for field in fields.iter_mut().filter(|field| field.is_colour()) {
        // As its control now sends it, with its alpha or without. `validate` refuses what writes none.
        if !matches!(&field.default, OscArgument::String(text) if Rgba::parse(text).is_none()) {
            field.default = field.argument_at(field.default_value());
        }
    }
}

/// The status bar's line for a joint control that an edit of something else ended.
fn note(kind: JointKind) -> String {
    format!(
        "{} ended: its arguments have their own controls again",
        kind.name()
    )
}
