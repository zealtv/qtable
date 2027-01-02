//! One stretch as a script sees it: when it is, the controls and draws in force, and the emitter,
//! which holds the script to its limits. What passes one is dropped and counted, the lower lines
//! first, and never sent.
use super::{BURST, MAX_ARGS, MAX_EMITS, Program, RATE};
use crate::generator::Random;
use crate::model::{
    BeatTime, ClipTime, Draw, MessageLine, OscArgument, RowHit, SendTime, TICKS_PER_BEAT,
};
use std::collections::BinaryHeap;

/// The time a script is asked for: `[from, to)` in ticks since its voice's origin.
#[derive(Clone, Copy, Debug)]
pub struct Stretch {
    pub from: BeatTime,
    pub to: BeatTime,
    /// Where `from` falls in the clip's loop; None with no clip.
    pub place: Option<Place>,
    /// Seconds since the origin, and the tempo: both at `from`.
    pub seconds: f64,
    pub tempo: f64,
}

impl Stretch {
    /// Seconds from `from` to `at`.
    fn until(&self, at: BeatTime) -> f64 {
        at.0.saturating_sub(self.from.0) as f64 / TICKS_PER_BEAT as f64 * 60.0 / self.tempo
    }

    /// What the expressions of `hit`, at `at` in this stretch, draw from and read, where `launch` holds
    /// the launch's keys ([`Turn::new`]): for a host as it sends the hit's messages, and for a chance
    /// worked out.
    pub fn draw(&self, launch: Draw, at: BeatTime, hit: &Hit) -> Draw {
        let draw = keyed(launch, at, hit.tie);
        let clip = self.place.map(|place| {
            let moved = place.at.0.saturating_add(at.0.saturating_sub(self.from.0));
            let length = place.length.0.max(1);
            ClipTime {
                phase: (moved % length) as f64 / length as f64,
                beat: at.0 as f64 / TICKS_PER_BEAT as f64,
            }
        });
        Draw {
            count: u64::from(hit.n),
            time: SendTime::at(draw.beat, self.tempo, clip),
            row: hit.read(0.0),
            ..draw
        }
    }
}

/// The launch's keys at `at`, ticks since its origin. An origin before the set's first beat counts up to
/// it through the wrap ([`Turn::new`]), so the sum is the beat.
fn keyed(launch: Draw, at: BeatTime, tie: u32) -> Draw {
    Draw {
        beat: BeatTime(launch.beat.0.wrapping_add(at.0)),
        tie: u64::from(tie),
        ..launch
    }
}

/// A place in a clip's loop, and how long the loop is.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub at: BeatTime,
    pub length: BeatTime,
}

/// One thing a script does, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Emit {
    pub at: BeatTime,
    /// The line of the text that did it.
    pub line: u16,
    /// Which mark of that line's row ([`Program::mark`]).
    pub mark: u16,
    pub hit: Hit,
    pub what: What,
}

/// What a hit says of itself, for the messages it runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hit {
    /// The times its row's messages ran before it since the origin: `hit.n`.
    pub n: u32,
    /// How many of those were on the same tick, which tells the draws in its messages apart.
    pub tie: u32,
    /// `hit.value`: where a ramp starts, and 0 for a mark that has none, which nothing in its row
    /// then reads.
    pub value: f64,
    pub ramp: Option<Ramp>,
    /// `hit.note`; -1 for a mark that has none, the same way.
    pub note: i32,
    /// `hit.length`, in beats: exactly, since a tick is too coarse for what a message sends (4/7 of a
    /// beat is 0.571, and its nearest tick 0.572).
    pub length: f64,
    pub level: f64,
}

impl Hit {
    /// What its messages read of it a share `through` (0 to 1) of the way through its length.
    pub fn read(&self, through: f64) -> RowHit {
        RowHit {
            note: self.note,
            value: self
                .ramp
                .map_or(self.value, |ramp| ramp.at(self.value, through)),
            length: self.length,
            level: self.level,
        }
    }
}

/// A curve from a hit's value to another number, over its length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ramp {
    pub to: f64,
    /// Starting and ending level, rather than straight.
    pub smooth: bool,
}

impl Ramp {
    /// Where it has got to, a share `through` (0 to 1) of the way. Both ends are exactly as typed.
    pub fn at(&self, from: f64, through: f64) -> f64 {
        if through <= 0.0 {
            return from;
        }
        if through >= 1.0 {
            return self.to;
        }
        let share = if self.smooth {
            through * through * (3.0 - 2.0 * through)
        } else {
            through
        };
        from + (self.to - from) * share
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// The line's own messages and setters ([`Program::line`]): all that rows use.
    Line,
    /// A message a script made up itself.
    Message {
        piece: Box<str>,
        args: Vec<OscArgument>,
    },
    /// The control at `control` in [`Program::reads`], moved to `to` over `over`.
    Set {
        control: u16,
        to: f64,
        over: BeatTime,
    },
}

/// The outputs a track sends to: how many, and their Frame Rates summed.
#[derive(Clone, Copy, Debug)]
pub struct Outputs {
    pub count: u8,
    pub frames: f32,
}

/// What one clip's script may still send: so many a second of its own time, and a burst saved up.
#[derive(Clone, Debug)]
pub struct Bucket {
    left: f64,
    /// As far as it has been filled, in seconds since the origin.
    at: f64,
    /// The ramps under way: when each ends, and how many a second it sends.
    ramps: Vec<(f64, f64)>,
}

impl Default for Bucket {
    fn default() -> Self {
        Self {
            left: BURST,
            at: 0.0,
            ramps: Vec::new(),
        }
    }
}

impl Bucket {
    /// Let time go to `to`. The ramps under way are paid first: gives what they came to.
    fn fill(&mut self, to: f64) -> f64 {
        let from = self.at;
        if to <= from {
            return 0.0;
        }
        let ramps = self.ramps.iter();
        let paid: f64 = ramps
            .map(|(end, rate)| (end.min(to) - from).max(0.0) * rate)
            .sum();
        self.left += (to - from) * RATE - paid;
        self.ramps.retain(|(end, _)| *end > to);
        self.at = to;
        paid
    }

    /// How many a second the ramps under way send.
    fn ramping(&self) -> f64 {
        self.ramps.iter().map(|(_, rate)| rate).sum()
    }

    /// Keep no more than a burst for later.
    fn settle(&mut self) {
        self.left = self.left.min(BURST);
    }
}

/// Something a limit over several scripts is asked about ([`Turn::finish_within`]), in messages and sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Charge {
    /// What the ramps under way have come to since the last stretch: paid, whatever there is.
    Owed(f64),
    /// A hit, or a ramp as far as its stretch goes, that sends `each_second` after that.
    New { cost: f64, each_second: f64 },
}

/// What a script's voice keeps from one stretch to the next, outside the script.
#[derive(Clone, Debug)]
pub struct Run {
    bucket: Bucket,
    random: Random,
}

impl Run {
    /// How many a second its ramps under way send.
    pub fn ramping(&self) -> f64 {
        self.bucket.ramping()
    }

    /// For a launch whose draws are keyed as `draw`'s.
    pub fn new(draw: &Draw) -> Self {
        /// Keeps a script's own numbers apart from every other draw.
        const TAG: u64 = 0x7363_7269_7074_2072;
        Self {
            bucket: Bucket::default(),
            random: Random::new(draw.raw(TAG, false)),
        }
    }
}

/// An emit in the order it may be kept: the upper line first, then the sooner, then as emitted.
struct Ranked {
    order: u32,
    emit: Emit,
}

impl Ranked {
    fn rank(&self) -> (u16, BeatTime, u32) {
        (self.emit.line, self.emit.at, self.order)
    }
}

impl PartialEq for Ranked {
    fn eq(&self, other: &Self) -> bool {
        self.rank() == other.rank()
    }
}

impl Eq for Ranked {}

impl PartialOrd for Ranked {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Ranked {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.rank().cmp(&other.rank())
    }
}

/// One stretch, handed to [`super::Script::render`].
pub struct Turn<'a> {
    program: &'a dyn Program,
    stretch: Stretch,
    controls: &'a [Option<OscArgument>],
    draw: Draw,
    outputs: Outputs,
    run: &'a mut Run,
    /// The most there may be, the first to go on top.
    emits: BinaryHeap<Ranked>,
    emitted: u32,
    dropped: u32,
}

impl<'a> Turn<'a> {
    /// For a host. `controls` are the values of the program's `reads()` at the stretch's first beat,
    /// in their order: what the Surface would send, else the default, else None. `draw` carries the
    /// launch's keys: the set's seed, the session's, the voice, and as its beat the voice's origin, which
    /// wraps round where it lies before the set's first beat (a clip that took over from one at half speed).
    pub fn new(
        program: &'a dyn Program,
        stretch: Stretch,
        controls: &'a [Option<OscArgument>],
        draw: Draw,
        outputs: Outputs,
        run: &'a mut Run,
    ) -> Self {
        Self {
            program,
            stretch,
            controls,
            draw,
            outputs,
            run,
            emits: BinaryHeap::new(),
            emitted: 0,
            dropped: 0,
        }
    }

    pub fn stretch(&self) -> &Stretch {
        &self.stretch
    }

    /// The value of the control at `index` in `reads()`, as it stood at the stretch's first beat; None
    /// where the track has no such control and the text gives it no default.
    pub fn control(&self, index: usize) -> Option<&OscArgument> {
        self.controls.get(index)?.as_ref()
    }

    /// The draw of a mark at `at`, from 0 up to 1: the same whenever it is asked. `row` is its row's
    /// key, and `tie` how many of the row's marks stand on the same tick before it.
    pub fn chance(&self, row: u64, at: BeatTime, tie: u32) -> f64 {
        keyed(self.draw, at, tie).chance(row)
    }

    /// The next of the launch's own run of numbers, from 0 up to 1. Rows never ask.
    pub fn random(&mut self) -> f64 {
        self.run.random.next_f64()
    }

    /// [`Stretch::draw`] for a hit of this stretch.
    pub fn draw(&self, at: BeatTime, hit: &Hit) -> Draw {
        self.stretch.draw(self.draw, at, hit)
    }

    /// Emit something inside the stretch, in any order.
    pub fn emit(&mut self, emit: Emit) {
        let Stretch { from, to, .. } = self.stretch;
        let fits = match &emit.what {
            What::Message { args, .. } => args.len() <= MAX_ARGS,
            What::Line | What::Set { .. } => true,
        };
        if !fits || emit.at < from || emit.at >= to {
            return self.give_up(1);
        }
        let order = self.emitted;
        self.emitted = order.saturating_add(1);
        self.emits.push(Ranked { order, emit });
        if self.emits.len() > MAX_EMITS {
            self.emits.pop();
            self.give_up(1);
        }
    }

    /// Count `count` more that a script gave up itself, knowing they would pass a limit.
    pub fn give_up(&mut self, count: u32) {
        self.dropped = self.dropped.saturating_add(count);
    }

    /// How many messages and sets one emit comes to: once, and for each frame of a ramp, a second.
    fn cost(&self, emit: &Emit) -> (f64, f64) {
        let Outputs { count, frames } = self.outputs;
        let (messages, sets) = match &emit.what {
            What::Message { .. } => (1.0, 0.0),
            What::Set { .. } => (0.0, 1.0),
            What::Line => {
                let lines = self
                    .program
                    .line(emit.line)
                    .map_or(&[][..], |block| &block.lines);
                let sets = lines
                    .iter()
                    .filter(|line| matches!(line, MessageLine::Setter(_)));
                let sets = sets.count();
                ((lines.len() - sets) as f64, sets as f64)
            }
        };
        let once = messages * f64::from(count) + sets;
        (once, (messages + sets) * f64::from(frames))
    }

    /// What may go out, in the order of time and then of lines, and how many were dropped. For a host.
    pub fn finish(self) -> (Vec<Emit>, u32) {
        self.finish_within(|_| true)
    }

    /// [`Turn::finish`], with what it comes to also put to `spend`: first what is owed, then each emit, the
    /// upper lines' first. Where that is false the emit is dropped too, and is the caller's to count.
    pub fn finish_within(mut self, mut spend: impl FnMut(Charge) -> bool) -> (Vec<Emit>, u32) {
        let begins = self.stretch.seconds;
        let mut owed = self.run.bucket.fill(begins);
        self.run.bucket.settle();
        let ends = begins + self.stretch.until(self.stretch.to);
        owed += self.run.bucket.fill(ends);
        if owed > 0.0 {
            spend(Charge::Owed(owed));
        }
        let mut kept = Vec::with_capacity(self.emits.len());
        for Ranked { emit, .. } in std::mem::take(&mut self.emits).into_sorted_vec() {
            let (once, each_second) = self.cost(&emit);
            let bucket = &mut self.run.bucket;
            // Both limits are met or neither is spent: this one's first, which needs no other's word.
            let mut refused = false;
            let mut shared = |cost, each_second| {
                refused = !spend(Charge::New { cost, each_second });
                !refused
            };
            let fits = if emit.hit.ramp.is_some() {
                let starts = begins + self.stretch.until(emit.at);
                let ramp_ends = starts + emit.hit.length * 60.0 / self.stretch.tempo;
                let running = bucket.ramping();
                // Both its ends, and its frames as far as this stretch goes.
                let now = 2.0 * once + (ramp_ends.min(ends) - starts) * each_second;
                let fits =
                    running + each_second <= RATE && bucket.left >= now && shared(now, each_second);
                if fits {
                    bucket.left -= now;
                    if ramp_ends > ends {
                        bucket.ramps.push((ramp_ends, each_second));
                    }
                }
                fits
            } else {
                let fits = bucket.left >= once && shared(once, 0.0);
                if fits {
                    bucket.left -= once;
                }
                fits
            };
            if fits {
                kept.push(emit);
            } else if !refused {
                self.dropped = self.dropped.saturating_add(1);
            }
        }
        self.run.bucket.settle();
        kept.sort_by_key(|emit| (emit.at, emit.line));
        (kept, self.dropped)
    }
}
