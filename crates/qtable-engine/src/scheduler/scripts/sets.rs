//! What a script's rows set. A set is the clip's automation (`automation/scripted.rs` has who wins), where a
//! clip's message with the same line acts as a hand. The voice keeps which controls its text sets and from
//! which beat, so that a sync can give them their place beside the lanes before the first of them is set.
use super::voice::Held;
use super::{Playable, VoiceScript};
use crate::clock::TempoClock;
use crate::model::{
    Assign, BeatTime, Draw, Expression, FieldRef, MessageArgument, MessageBlock, MessageLine,
    Project, ReadValue, Reference, ReferenceError, Setter, TICKS_PER_BEAT, Track,
};
use crate::scheduler::ahead::Ahead;
use crate::scheduler::references::why_unread;
use crate::scheduler::values::{ScriptHold, Values};
use crate::scheduler::{Planner, Voice};
use crate::script::Emit;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A control that a voice's script sets from the set's beat `from`, to where an edit takes it away.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::scheduler) struct Part {
    pub field: FieldRef,
    pub from: BeatTime,
    pub until: Option<BeatTime>,
}

/// What came of a setter line of a row.
enum Outcome {
    Set,
    /// It wrote nothing, and what is wrong was told of as the script began.
    Quiet,
    /// A lane of its clip has the control.
    Lane,
    /// It wrote nothing: the part of it to name, and why.
    Skipped(String, ReferenceError),
}

/// Run `setter`, a line of a row of `voice`'s script, once at the musical instant `at`. Its reads are the
/// script's own, with the defaults of its `control` lines. `x op= e` starts from what the script set last,
/// heard or not, and before its first set from what stands.
fn run(
    (playable, voice): (&Playable, u64),
    (project, track): (&Project, &Track),
    setter: &Setter,
    draw: &Draw,
    values: &mut Values,
    at: Instant,
) -> Outcome {
    let Ok(target) = track.resolve_setter(&project.definitions, setter.target()) else {
        return Outcome::Quiet;
    };
    // One of another kind than the text gives has no target.
    if !playable.targets().any(|field| *field == target.field) {
        return Outcome::Quiet;
    }
    // A late line is stamped after what already stands, so it reads there too.
    let at = values.write_instant(at);
    let own = match values.script_hold(voice, &target.field, at) {
        ScriptHold::Sets(own) => own,
        ScriptHold::Lane => return Outcome::Lane,
        ScriptHold::Nothing => return Outcome::Quiet,
    };
    let read = |reference: &Reference| playable.read(reference, values, at);
    let Some(given) = setter.value().evaluate(draw, &read) else {
        let MessageArgument::Expr(expression) = setter.value() else {
            return Outcome::Skipped(setter.text(), ReferenceError::NoResult);
        };
        // What it hasn't got was told of.
        let (what, why) = why_unread(expression, |reference| {
            read(reference).ok_or(ReferenceError::NoSurface)
        });
        return Outcome::Skipped(what, why);
    };
    let own = match setter.assign() {
        Assign::Set => target.stored,
        _ => own
            .or_else(|| values.own(&target.field, at))
            .unwrap_or(target.stored),
    };
    let Some(value) = target.value(setter.assign(), own, &given) else {
        let option = (setter.assign() == Assign::Set)
            .then(|| target.no_option(&setter.target().text(), &given))
            .flatten();
        let why = option.unwrap_or(ReferenceError::NoResult);
        return Outcome::Skipped(setter.text(), why);
    };
    values.write_by(voice, &target.field, value, at);
    Outcome::Set
}

/// A row's hit as it plays: its voice, the answer it came in, and what its lines draw from and read.
#[derive(Clone)]
pub(in crate::scheduler) struct RowHit<'a> {
    pub voice: &'a Voice,
    pub held: &'a Held,
    pub emit: &'a Emit,
    pub draw: Draw,
    /// How long after its instant it reads and sets: see `VoiceScript::turn`.
    pub turn: Duration,
}

/// What a row's lines did as they ran.
#[derive(Default)]
pub(in crate::scheduler) struct Ran {
    /// What each message read, among what the setters above it wrote: its place, and the read.
    pub reads: Vec<(usize, Reference, Option<ReadValue>)>,
    /// The setters that wrote nothing: their places, the part of each to name, and why.
    pub skipped: Vec<(usize, (String, ReferenceError))>,
    /// Those whose control a lane of the clip has: their places, and the control.
    pub lanes: Vec<(usize, String)>,
}

impl RowHit<'_> {
    pub fn block(&self) -> Option<&MessageBlock> {
        self.held.playable.program.line(self.emit.line)
    }
}

/// Run the setters of `hit`'s row once at the musical instant `at`, from the top, and take what its messages
/// read among them.
pub(in crate::scheduler) fn run_row(
    planner: &Planner,
    hit: &RowHit,
    values: &mut Values,
    at: Instant,
) -> Ran {
    let mut ran = Ran::default();
    let track = planner.project.track(hit.voice.track);
    let Some((track, block)) = track.zip(hit.block()) else {
        return ran;
    };
    let at = at + hit.turn;
    let playable = &*hit.held.playable;
    let (by, on) = ((playable, hit.voice.id), (&*planner.project, track));
    for (place, line) in block.lines.iter().enumerate() {
        match line {
            MessageLine::Setter(setter) => match run(by, on, setter, &hit.draw, values, at) {
                Outcome::Set | Outcome::Quiet => {}
                Outcome::Lane => ran.lanes.push((place, setter.target().text())),
                Outcome::Skipped(what, why) => ran.skipped.push((place, (what, why))),
            },
            MessageLine::Message(message) => {
                // A late line reads where the writes above it stand.
                let at = values.write_instant(at);
                for reference in message.expressions().flat_map(Expression::references) {
                    let value = playable.read(reference, values, at);
                    ran.reads.push((place, reference.clone(), value));
                }
            }
            MessageLine::Comment(_) => {}
        }
    }
    ran
}

fn sets(playable: Option<&Arc<Playable>>) -> Vec<&FieldRef> {
    let mut fields = Vec::new();
    for field in playable.into_iter().flat_map(|playable| playable.targets()) {
        // Two spellings may name one.
        if !fields.contains(&field) {
            fields.push(field);
        }
    }
    fields
}

/// What `playable` sets from `from` on.
pub(super) fn parts(playable: Option<&Arc<Playable>>, from: BeatTime) -> Arc<[Part]> {
    let sets = sets(playable).into_iter().cloned();
    sets.map(|field| Part {
        field,
        from,
        until: None,
    })
    .collect()
}

/// `parts` once a text that sets `to` takes over at `at`: what both set goes on.
fn taken_over(parts: &[Part], to: Option<&Arc<Playable>>, at: BeatTime) -> Arc<[Part]> {
    let to = sets(to);
    let open = |part: &Part| part.until.is_none();
    let goes_on = |field: &FieldRef| parts.iter().any(|p| open(p) && p.field == *field);
    let kept = parts.iter().map(|part| Part {
        until: (part.until).or_else(|| (!to.contains(&&part.field)).then_some(at)),
        ..part.clone()
    });
    let new = to.iter().filter(|field| !goes_on(field)).map(|field| Part {
        field: FieldRef::clone(field),
        from: at,
        until: None,
    });
    kept.chain(new).collect()
}

impl VoiceScript {
    /// What it sets, with an edit that waits.
    fn sets_to_come(&self) -> Arc<[Part]> {
        let coming = self.coming.as_ref();
        let coming = coming.and_then(|coming| Some((coming, self.origin.plus(coming.at.0)?)));
        match coming {
            Some((coming, at)) => taken_over(&self.played, coming.playable.as_ref(), at),
            None => Arc::clone(&self.played),
        }
    }

    /// The edit that waits is coming in. What its text no longer sets ends on its beat, which may be ahead.
    pub(super) fn sets_come_in(&mut self) {
        self.played = self.sets_to_come();
        self.sets = Arc::clone(&self.played);
    }

    /// The text, the edit to come or the track's controls may have changed at the set's beat `now`.
    pub(super) fn reset_sets(&mut self, now: BeatTime) {
        // A late row of an edited text may still be to run.
        let past = |until: BeatTime| until.0.saturating_add(TICKS_PER_BEAT) < now.0;
        let left = self.played.iter();
        let left: Vec<_> = left
            .filter(|part| !part.until.is_some_and(past))
            .cloned()
            .collect();
        let now = now.max(self.launched);
        self.played = taken_over(&left, self.playable.as_ref(), now);
        self.sets = self.sets_to_come();
    }
}

impl Planner {
    /// Add to `ahead` what `voice`'s script has still to set before `beat`, or of the rows on that beat those
    /// before message `number`: each row, and each ramp as far as it has come by then.
    pub(in crate::scheduler) fn sets_ahead<'a>(
        &'a self,
        voice: &'a Voice,
        (beat, number): (BeatTime, Option<u64>),
        clock: &impl TempoClock,
        ahead: &mut Vec<(Instant, Ahead<'a>)>,
    ) {
        let Some(script) = voice.script.as_ref().filter(|s| !s.sets.is_empty()) else {
            return;
        };
        let before = |(this, _, emit): &(u64, &Held, &Emit)| match number {
            Some(number) => *this < number,
            None => script.origin.plus(emit.at.0).is_some_and(|at| at < beat),
        };
        for (number, held, emit) in script.sets_left().take_while(before) {
            let Some(at) = script.instant(emit.at, clock) else {
                continue;
            };
            let draw = script.draw((held, emit), clock);
            let hit = RowHit {
                voice,
                held,
                emit,
                draw,
                turn: script.turn(number),
            };
            ahead.push((at, Ahead::Row(hit)));
            ahead.extend(self.ramp_ahead(voice, (held, emit), beat, clock));
        }
        for (held, emit) in script.ramps_setting() {
            ahead.extend(self.ramp_ahead(voice, (held, emit), beat, clock));
        }
    }
}
