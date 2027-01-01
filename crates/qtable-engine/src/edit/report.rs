//! What an edit adopted, removed or converted, for every client to report. None of
//! these can be undone yet (the design for Surface devices, "Undo"), so the status bar says what went.
use crate::model::FieldType;

/// Lane/content removal, definition adoption and value conformance across edits.
/// Refused edits return ModelError and leave the project untouched.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditReport {
    /// Mapping rows deleted explicitly or with their controls.
    pub removed_mappings: usize,
    /// Rows a modulator that stays lost with the controls they moved. One removed by itself isn't counted.
    pub removed_modulations: usize,
    /// Lanes, declared or derived, removed explicitly, with definitions or by paste resolution.
    pub removed_lanes: usize,
    pub removed_hits: usize,
    /// Points discarded by lane deletion, paste trimming or duplicate resolution.
    pub removed_points: usize,
    /// Pasted lanes whose event or argument ref was adopted on the receiving track.
    /// Reusing a matching definition also counts; creating a definition is not required.
    pub adopted_lanes: usize,
    /// Clips whose own or incoming content lost a lane, hit or point.
    pub removed_in_clips: usize,
    /// Hits that had a value retyped or dropped. Appending a default changes no value.
    pub converted_hits: usize,
    /// Hits that lost a pinned path-variable value, which now follow the Surface: its variable
    /// went or its set no longer holds the value, or the hit was pasted where the value doesn't
    /// fit.
    pub unpinned_hits: usize,
    /// Envelope points clamped, snapped or remapped by a definition edit, and those of lanes that
    /// became one or came apart, with the points that added. A point of a control's lane is one,
    /// however many numbers it holds.
    pub converted_points: usize,
    /// Smooth points a write to one row of a lane turned into corners.
    pub cornered_points: usize,
    /// Fades of a colour's lane that such a write turned into ones round the wheel.
    pub wheel_fades: usize,
    /// Hits that Double Speed moved down half a tick, to a whole one.
    pub rounded_hits: usize,
    /// Envelope points it moved so.
    pub rounded_points: usize,
    /// Lanes with a loop of their own that joined another's, written out as one pass of it.
    pub joined_loops: usize,
    /// Arguments that had no lane, or an empty one, where the others of their control had, and
    /// whose value the joined lane now holds.
    pub joined_held: usize,
    /// The Default a range edit moved inside the new range (it must stay legal), as it now
    /// stands, as text the way a Default reads; None when the Default stayed where it was.
    pub default_moved_to: Option<String>,
    /// Surfaces whose current value a range edit moved inside the new range.
    pub moved_values: usize,
    /// What an edit set aside or brought back for an argument ("Range 0 to 127 set aside"), one
    /// line per thing, for the session's memory of its range and options.
    pub kept: Vec<String>,
    /// The signature every converted hit now matches; None when nothing converted, or when
    /// hits converted to more than one signature (a paste that conforms several events).
    pub signature: Option<Vec<FieldType>>,
    /// How many Surfaces use the definition this edit changed, when more than one: the change
    /// reached every one of them, which a client says (an entry added from one track's clip
    /// appears on all of them). 0 when no shared definition changed; the largest count when
    /// several did.
    pub shared_definition_users: usize,
    /// Entries `DefinitionEdit::MakeRelative` rewrote from an absolute address to one under the
    /// mount; the address each recipient receives did not change.
    pub made_relative: usize,
    /// Set by `Command::Undo` and `Command::Redo`: the label of the step they applied, like
    /// "Rename Clip". None for every other command, and when there was nothing to undo or redo.
    pub history_step: Option<&'static str>,
    /// Set by a capture (`ProjectEdit::CaptureToClip`): the slot of the clip it made or wrote
    /// into on its track, so a client can select it. None for every other edit.
    pub captured_slot: Option<usize>,
    /// Envelopes a capture replaced in an existing clip; 0 when every argument got a new lane.
    pub replaced_envelopes: usize,
    /// Message lanes this edit left reading a Surface value their track no longer has (a removed
    /// parameter or argument, a deleted Surface, a clip moved or pasted to a track without the
    /// key): kept as typed, their hits send nothing until undo or a matching parameter heals
    /// them. A lane that already read nothing isn't counted again. Undo and redo count the lanes
    /// their step leaves so, as an edit does.
    pub stranded_messages: usize,
    /// Message lanes this edit retyped that read a Surface value their track doesn't have, as
    /// they did before it: the retyping is accepted around the reference it already held
    /// (decided 2026-12-21), and a client says the lane still sends nothing for it.
    pub still_dangling: usize,
    /// Message lanes and Triggers rows that the rename of a path variable or a Surface rewrote to
    /// read it by its new name.
    pub renamed_messages: usize,
    /// The arguments of a message this edit typed that are spelled like a read but sit outside
    /// braces (`surface.opacity`), as typed: they send as text, which a client says as a
    /// notice. The edit is accepted.
    pub bare_reads: Vec<String>,
    /// The controls that a setter line of a message lane this edit typed sets and an envelope of the
    /// same clip drives, as the line's left side names them (`surface.gain`), once each: each hit
    /// overrides the envelope, which a client says as a notice. The edit is accepted.
    pub overridden_envelopes: Vec<String>,
}

impl EditReport {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn removed(&mut self, lanes: usize, hits: usize) {
        if lanes + hits == 0 {
            return;
        }
        self.removed_lanes += lanes;
        self.removed_hits += hits;
        self.removed_in_clips += 1;
    }

    /// Adds `other`'s counts to these, as one edit that applied both: a signature stays only
    /// while every converted hit matches it, and the shared-definition count is the larger.
    pub(super) fn absorb(&mut self, other: EditReport) {
        if other.converted_hits > 0 {
            match other.signature.as_deref() {
                Some(signature) => self.converted(other.converted_hits, signature),
                None => {
                    self.converted_hits += other.converted_hits;
                    self.signature = None;
                }
            }
        }
        self.removed_mappings += other.removed_mappings;
        self.removed_modulations += other.removed_modulations;
        self.removed_lanes += other.removed_lanes;
        self.removed_hits += other.removed_hits;
        self.removed_points += other.removed_points;
        self.adopted_lanes += other.adopted_lanes;
        self.removed_in_clips += other.removed_in_clips;
        self.unpinned_hits += other.unpinned_hits;
        self.converted_points += other.converted_points;
        self.cornered_points += other.cornered_points;
        self.wheel_fades += other.wheel_fades;
        self.rounded_hits += other.rounded_hits;
        self.rounded_points += other.rounded_points;
        self.joined_loops += other.joined_loops;
        self.joined_held += other.joined_held;
        self.shared_definition_users = self
            .shared_definition_users
            .max(other.shared_definition_users);
        self.default_moved_to = other.default_moved_to.or(self.default_moved_to.take());
        self.moved_values += other.moved_values;
        self.kept.extend(other.kept);
        self.made_relative += other.made_relative;
        self.replaced_envelopes += other.replaced_envelopes;
        self.stranded_messages += other.stranded_messages;
        self.still_dangling += other.still_dangling;
        self.renamed_messages += other.renamed_messages;
        self.bare_reads.extend(other.bare_reads);
        for name in other.overridden_envelopes {
            if !self.overridden_envelopes.contains(&name) {
                self.overridden_envelopes.push(name);
            }
        }
        self.history_step = self.history_step.or(other.history_step);
        self.captured_slot = self.captured_slot.or(other.captured_slot);
    }

    pub(super) fn converted(&mut self, hits: usize, signature: &[FieldType]) {
        if hits == 0 {
            return;
        }
        self.signature = if self.converted_hits == 0 || self.signature.as_deref() == Some(signature)
        {
            Some(signature.to_vec())
        } else {
            None
        };
        self.converted_hits += hits;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_to_several_signatures_name_none() {
        let mut report = EditReport::default();
        report.converted(0, &[FieldType::Int]);
        assert!(report.is_empty());
        report.converted(2, &[FieldType::Int]);
        report.converted(1, &[FieldType::Int]);
        assert_eq!(report.signature, Some(vec![FieldType::Int]));
        report.converted(1, &[FieldType::Float]);
        report.converted(1, &[FieldType::Int]);
        assert_eq!((report.converted_hits, report.signature), (5, None));
    }

    #[test]
    fn absorbing_reports_sums_their_counts_and_keeps_a_shared_signature() {
        let one = |hits| {
            let mut r = EditReport::default();
            r.converted(hits, &[FieldType::Int]);
            r.adopted_lanes = 1;
            r.removed(1, 2);
            r
        };
        let mut sum = EditReport::default();
        sum.absorb(one(1));
        sum.absorb(EditReport::default());
        sum.absorb(one(2));
        assert_eq!(sum.converted_hits, 3);
        assert_eq!(sum.signature, Some(vec![FieldType::Int]));
        assert_eq!(
            (sum.adopted_lanes, sum.removed_lanes, sum.removed_hits),
            (2, 2, 4)
        );
        assert_eq!(sum.removed_in_clips, 2);
        let mut other = EditReport::default();
        other.converted(1, &[FieldType::Float]);
        sum.absorb(other);
        assert_eq!((sum.converted_hits, sum.signature), (4, None));
    }
}
