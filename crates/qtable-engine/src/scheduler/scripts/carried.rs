//! What the messages of a row read as its setters ran, kept for the outputs that send it at another time: later, or
//! early, from a rehearsal (`ahead::rehearse_row`).
use super::Scripts;
use crate::model::{ReadValue, Reference};
use crate::scheduler::Planner;

/// What a message of a row that also sets controls read as the row ran: each line sees what the lines
/// above it wrote and nothing of those below, whenever an output sends it.
pub(super) struct Carried {
    voice: u64,
    /// The message's, among those its voice has been given.
    number: u64,
    /// The line's place in the row's block.
    place: usize,
    reference: Reference,
    value: Option<ReadValue>,
    /// Worked out ahead of the row's beat, for the outputs that send early.
    rehearsed: bool,
}

impl Scripts {
    /// Keep what the lines of message `number` of `voice` read as its row ran, until every output has
    /// sent it.
    pub fn carry(
        &mut self,
        planner: &Planner,
        (voice, number): (u64, u64),
        reads: impl IntoIterator<Item = (usize, Reference, Option<ReadValue>)>,
        rehearsed: bool,
    ) {
        self.carried.retain(|carried| {
            let voice = planner.voices.iter().find(|v| v.id == carried.voice);
            let script = voice.and_then(|voice| voice.script.as_ref());
            script.is_some_and(|script| script.message(carried.number).is_some())
        });
        let reads = reads.into_iter();
        self.carried
            .extend(reads.map(|(place, reference, value)| Carried {
                voice,
                number,
                place,
                reference,
                value,
                rehearsed,
            }));
    }

    /// Whether what message `number` of `voice` reads was worked out ahead of its beat.
    pub fn has_rehearsed(&self, (voice, number): (u64, u64)) -> bool {
        let mut all = self.carried.iter();
        all.any(|read| read.rehearsed && (read.voice, read.number) == (voice, number))
    }

    /// A command or a clip's end has changed what stands or what plays: see `Carries::forget_rehearsals`.
    pub fn forget_rehearsals(&mut self) {
        self.carried.retain(|carried| !carried.rehearsed);
    }

    /// What `carry` kept for a read of one line, sent `early` or not. None where its row sets nothing, or
    /// hasn't run yet.
    pub fn carried(
        &self,
        (voice, number, place): (u64, u64, usize),
        (reference, early): (&Reference, bool),
    ) -> Option<&Option<ReadValue>> {
        let of = self.carried.iter().filter(|carried| {
            (carried.voice, carried.number, carried.place) == (voice, number, place)
                && carried.reference == *reference
                && (early || !carried.rehearsed)
        });
        // Every early output hears the one rehearsal, whether the row has run since or not.
        let carried = of.max_by_key(|carried| carried.rehearsed)?;
        Some(&carried.value)
    }
}
