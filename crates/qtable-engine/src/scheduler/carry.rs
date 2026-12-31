//! What the lines of a beat that writes read, fixed as each line ran and carried to every output's
//! send. A run (`runs.rs`) goes once, lanes top first and line by line, so a line reads what the
//! lines above it wrote and nothing from below. The sends go later, each output at its own time,
//! when the beat's writes all stand: a send asks here first, and reads the value seam at the hit's
//! beat only where nothing was carried (a beat that wrote nothing, or a line an edit put there
//! behind the run).
//!
//! The worker holds the carries, outside the planner, which the look-ahead clones, and outside
//! `Values`, which every write clones. A carry goes by its voice and its beat, which a stop, a
//! relaunch and a tempo change leave alone, and by the lane and the line, which an edit to other
//! hits leaves alone. It is let go once every output of its track has sent the beat.
use super::references::ReferenceRead;
use super::runs::RunHit;
use super::*;
use crate::model::{FieldRef, HitRef};

/// What one beat's lines read: a number, in the control's own units, for each read of `hits`, in
/// order. None where nothing was known, which leaves the read to the value seam.
struct Carry {
    voice: u64,
    beat: BeatTime,
    hits: Arc<[RunHit]>,
    numbers: Vec<Option<f64>>,
    /// Worked out ahead of the beat for the outputs that send early (`rehearse`), and read by no
    /// other: the beat itself is still to run.
    rehearsed: bool,
}

/// The beats whose sends are still to go, and the emptied buffers the next ones fill.
#[derive(Default)]
pub(super) struct Carries {
    held: Vec<Carry>,
    spare: Vec<Vec<Option<f64>>>,
}

impl Carries {
    /// A buffer for the numbers of a run about to go.
    pub fn buffer(&mut self) -> Vec<Option<f64>> {
        self.spare.pop().unwrap_or_default()
    }

    /// Hold what the run of `beat` read, `numbers` from `buffer`. One with nothing to carry gives its
    /// buffer back.
    pub fn hold(
        &mut self,
        (voice, beat): (u64, BeatTime),
        hits: &Arc<[RunHit]>,
        numbers: Vec<Option<f64>>,
        rehearsed: bool,
    ) {
        if numbers.is_empty() {
            self.spare.push(numbers);
            return;
        }
        self.held.push(Carry {
            voice,
            beat,
            hits: Arc::clone(hits),
            numbers,
            rehearsed,
        });
    }

    /// Let go of every beat no output still has to send.
    pub fn release(&mut self, planner: &Planner) {
        let mut at = 0;
        while let Some(carry) = self.held.get(at) {
            if planner.awaits_sends(carry.voice, carry.beat) {
                at += 1;
                continue;
            }
            let mut numbers = self.held.swap_remove(at).numbers;
            numbers.clear();
            self.spare.push(numbers);
        }
    }

    /// Forget what was rehearsed: a command has changed what plays or a value, so the next early
    /// send starts from what stands now.
    pub fn forget_rehearsals(&mut self) {
        while let Some(at) = self.held.iter().position(|carry| carry.rehearsed) {
            let mut numbers = self.held.swap_remove(at).numbers;
            numbers.clear();
            self.spare.push(numbers);
        }
    }

    /// What the hit `event` sends read as its beat ran, or was rehearsed where it sends early. None
    /// at once where nothing is held, as in any set without setters.
    pub fn of(&self, planner: &Planner, event: &DueEvent) -> Option<Fixed<'_>> {
        if self.held.is_empty() {
            return None;
        }
        let hit = planner.planned_hit(event)?;
        let early = matches!(
            event.action,
            PlannedAction::Send {
                rehearsed: true,
                ..
            }
        );
        let carry = self.at((event.voice, hit.place.beat), early)?;
        let turn = planner.turn_on_beat(&hit, event.cursor);
        carry.fixed(&hit.event().definition, turn)
    }

    fn at(&self, (voice, beat): (u64, BeatTime), rehearsed: bool) -> Option<&Carry> {
        self.held.iter().find(|carry| {
            carry.voice == voice && carry.beat == beat && carry.rehearsed == rehearsed
        })
    }

    #[cfg(test)]
    pub fn rehearsed(&self) -> usize {
        self.held.iter().filter(|carry| carry.rehearsed).count()
    }

    #[cfg(test)]
    pub fn beats(&self) -> impl Iterator<Item = (u64, BeatTime)> + '_ {
        self.held.iter().map(|carry| (carry.voice, carry.beat))
    }
}

impl Carry {
    fn fixed(&self, lane: &HitRef, turn: usize) -> Option<Fixed<'_>> {
        let hit = self
            .hits
            .iter()
            .find(|hit| hit.turn == turn && hit.lane == *lane)?;
        Some(Fixed {
            hit,
            numbers: self.numbers.get(hit.first_read..)?,
        })
    }
}

/// What one hit's lines read as they ran.
#[derive(Clone, Copy)]
pub(super) struct Fixed<'a> {
    hit: &'a RunHit,
    numbers: &'a [Option<f64>],
}

impl Fixed<'_> {
    /// The number the control `field` held when the line `line` ran. None for a line that didn't
    /// read it then.
    pub fn number(&self, line: usize, field: &FieldRef) -> Option<f64> {
        let reads = self.hit.reads();
        let at = reads
            .into_iter()
            .position(|(at, read): (usize, &ReferenceRead)| at == line && read.field() == field)?;
        self.numbers.get(at).copied().flatten()
    }
}

/// Carry out the run `event` of `hits`, once, at its beat's own instant however late it is: its
/// setters write through `stages`, and what its messages read is held in `carries` for their sends.
/// Gives the values it replaced, for the caller to free off this thread, the lines that wrote
/// nothing and are still to report, and the hits that had one.
pub(super) fn run(
    planner: &Planner,
    stages: &mut output_stage::OutputStages,
    carries: &mut Carries,
    event: &DueEvent,
    hits: &Arc<[RunHit]>,
) -> (Arc<values::Values>, Vec<runs::Unwritten>, Vec<usize>) {
    let mut numbers = carries.buffer();
    let (mut unwritten, mut failed) = (Vec::new(), Vec::new());
    let previous = stages.write(event.at, |values, at| {
        unwritten = planner.run_lines(event.voice, hits, values, at, &mut numbers, &mut failed);
    });
    carries.hold((event.voice, BeatTime(event.cursor)), hits, numbers, false);
    carries.release(planner);
    (previous, unwritten, failed)
}

/// Work out what the hit `event` reads, for an output that sends it before its beat: the runs of its
/// track still to come, up to and with its own beat, go on a copy of `values`. It starts from
/// what stands now, so a hand's move or a stop before the beat needs nothing undone, and the beat
/// itself still runs for real. One rehearsal serves every early output. Gives the copy, for the
/// caller to free off this thread; None where one was held already or nothing is still to run.
pub(super) fn rehearse(
    planner: &Planner,
    clock: &impl TempoClock,
    values: &values::Values,
    carries: &mut Carries,
    event: &DueEvent,
) -> Option<values::Values> {
    let hit = planner.planned_hit(event)?;
    let (voice, beat) = (hit.voice, hit.place.beat);
    if carries.at((voice.id, beat), true).is_some() {
        return None;
    }
    let runs = planner.runs_until(voice.track, beat, clock)?;
    if runs.is_empty() {
        return None;
    }
    let PlannedAction::Send { output, .. } = event.action else {
        return None;
    };
    let delay = planner.project.send_delay_ms(voice.track, output);
    let at = delay::shift(event.at, -delay)?;
    #[cfg(test)]
    REHEARSALS.set(REHEARSALS.get() + 1);
    let mut copy = values.clone();
    let mut numbers = carries.buffer();
    for &(before, ran, at) in &runs {
        if (before.id, ran) == (voice.id, beat) {
            continue;
        }
        let hits = planner.run_hits(before, ran, clock);
        planner.run_lines(
            before.id,
            &hits,
            &mut copy,
            at,
            &mut numbers,
            &mut Vec::new(),
        );
        numbers.clear();
    }
    let hits: Arc<[RunHit]> = planner.beat_hits(voice, beat, clock).0.into();
    planner.run_lines(
        voice.id,
        &hits,
        &mut copy,
        at,
        &mut numbers,
        &mut Vec::new(),
    );
    carries.hold((voice.id, beat), &hits, numbers, true);
    Some(copy)
}

#[cfg(test)]
thread_local! {
    /// How many times this thread rehearsed a beat.
    pub(super) static REHEARSALS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Planner {
    /// Whether an output has still to send a hit of `beat`, for `voice`.
    pub(super) fn awaits_sends(&self, voice: u64, beat: BeatTime) -> bool {
        let Some(voice) = self.voices.iter().find(|v| v.id == voice) else {
            return false;
        };
        let Some(clip) = self.project.clip(voice.track, voice.slot) else {
            return false;
        };
        let timeline = voice.timeline(clip);
        self.project.sending_outputs(voice.track).any(|output| {
            let sent = voice.output_cursors.get(&output.id).copied();
            voice
                .place(clip, timeline, sent.unwrap_or(voice.cursor))
                .is_some_and(|next| next.beat <= beat)
        })
    }

    /// How many hits of `hit`'s own lane come before it on its beat, `cursor` its place in the voice's
    /// hits.
    fn turn_on_beat(&self, hit: &packets::PlannedHit, cursor: u64) -> usize {
        let lane = &hit.event().definition;
        (0..cursor)
            .rev()
            .map_while(|before| hit.voice.place(hit.clip, hit.timeline, before))
            .take_while(|before| before.beat == hit.place.beat)
            .filter(|before| hit.clip.events[before.index].definition == *lane)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A beat may be held twice, as it was rehearsed and as it ran: each send finds its own.
    #[test]
    fn a_beat_held_twice_gives_each_send_its_own() {
        let mut carries = Carries::default();
        let beat = (1, BeatTime(960));
        for (number, rehearsed) in [(3.0, true), (51.0, false)] {
            carries.hold(beat, &Arc::default(), vec![Some(number)], rehearsed);
        }
        let numbers = |rehearsed| carries.at(beat, rehearsed).unwrap().numbers.clone();
        assert_eq!(numbers(true), [Some(3.0)]);
        assert_eq!(numbers(false), [Some(51.0)]);
    }
}
