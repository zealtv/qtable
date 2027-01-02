//! The scripts' hold on the controls they set. A playing clip's script automates each control its text
//! sets, as a lane does, from the clip's launch on (decided 2027-01-01):
//!
//! - **A lane** of the same clip has the control, and the script's sets do nothing. The newer launch has it
//!   over an older one, whichever of the two each plays.
//! - **A hand**, or a setter line of a message, takes it from the script until Re-Enable Automation or the
//!   next launch, though the script hasn't set it yet. The script counts on unheard, and `+=` goes from its
//!   own value.
//! - **Until its first set** the script has no value of its own, and what stood before stands.
//!
//! Its sets go in the write log as a line's do, each under its voice. A new `State` takes them in.
use super::log::Write;
use super::*;
use crate::scheduler::scripts::Part;

/// One script's hold on an argument: from its launch, or from the beat where an edit comes in that sets it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Scripted {
    pub voice: u64,
    pub launch: BeatTime,
    pub from: BeatTime,
    pub end: Option<BeatTime>,
    /// What it set last, of the sets the state holds. None before its first.
    pub value: Option<f64>,
    /// The stored value, which stands until something moves the control.
    pub base: f64,
}

/// What a voice's script sets, as a sync gives each argument its `Scripted`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Sets {
    voice: u64,
    launch: BeatTime,
    end: Option<BeatTime>,
    parts: Arc<[Part]>,
}

/// What a script may do to a control at one instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScriptHold {
    /// It may set it. What it set last, where it has.
    Sets(Option<f64>),
    /// A lane of its clip has it.
    Lane,
    /// It doesn't set this control, as far as the last sync knew.
    Nothing,
}

/// Which of two that automate an argument has it, both begun: the greater.
type Rank = (BeatTime, u64, bool, BeatTime);

#[derive(Clone, Copy)]
enum Owner<'a> {
    Lane(&'a Driver),
    Script(&'a Scripted),
}

/// Every control the planner's voices set by script: none, and no allocation, in a set without one.
pub(super) fn sets(planner: &Planner) -> Vec<Sets> {
    let mut sets = Vec::new();
    for voice in &planner.voices {
        let Some(script) = voice.script.as_ref().filter(|s| !s.sets.is_empty()) else {
            continue;
        };
        let Some(clip) = planner.project.clip(voice.track, voice.slot) else {
            continue;
        };
        let stop = planner.stops.get(&voice.track).map(|stop| stop.beat);
        sets.push(Sets {
            voice: voice.id,
            launch: voice.launch,
            end: voice.timeline(clip).end().into_iter().chain(stop).min(),
            parts: Arc::clone(&script.sets),
        });
    }
    sets
}

/// Give each of `fields` the scripts in `sets` that set it, with what each had set of it in `old`. Where a lane
/// of its clip has the control, or had it, the script begins again with no value of its own.
pub(super) fn hold(
    fields: &mut HashMap<FieldRef, Arc<Field>>,
    sets: &[Sets],
    (previous, project): (Option<&Arc<Project>>, &Project),
    old: Option<&State>,
) {
    for (key, mut hold) in sets.iter().flat_map(Sets::holds) {
        let Some(current) = project.field(key) else {
            continue;
        };
        let before = old.and_then(|old| old.fields.get(key));
        let before = before.filter(|before| !before.has_lane(hold.voice));
        let same = |script: &&Scripted| (script.voice, script.from) == (hold.voice, hold.from);
        let value = before.and_then(|before| before.scripts.iter().find(same)?.value);
        let field = Arc::make_mut(fields.entry(key.clone()).or_default());
        if !field.has_lane(hold.voice) {
            hold.value = value.map(|value| {
                // A list's numbers mean other values once it changes: it stays on the value.
                let lists = previous.and_then(|before| changed_lists(before, project, key));
                let value = lists.map_or(value, |(was, now)| was.followed(value, now));
                let spec = &current.spec;
                let value = spec.check(value.clamp(spec.min, spec.max));
                value.unwrap_or(current.value)
            });
        }
        hold.base = current.value;
        field.scripts.push(hold);
    }
}

impl Sets {
    /// As `Source::live`.
    pub fn live(&self, ticks: f64) -> bool {
        self.end.is_none_or(|end| end.0 as f64 > ticks)
    }

    /// Each argument it sets, and its hold on it.
    pub fn holds(&self) -> impl Iterator<Item = (&FieldRef, Scripted)> {
        self.parts.iter().map(|part| {
            let hold = Scripted {
                voice: self.voice,
                launch: self.launch,
                from: part.from,
                end: part.until.into_iter().chain(self.end).min(),
                value: None,
                base: 0.0,
            };
            (&part.field, hold)
        })
    }
}

impl Scripted {
    pub fn begun(&self, ticks: f64) -> bool {
        self.from.0 as f64 <= ticks
    }

    fn state(&self, ticks: f64) -> AutomationState {
        match self.end {
            Some(end) if ticks >= end.0 as f64 => AutomationState::Held,
            _ => AutomationState::Following,
        }
    }
}

impl Field {
    /// The voices whose lane or script has begun on it by `ticks`: a hand's move then takes it from them.
    pub(super) fn voices_by(&self, ticks: f64) -> Vec<u64> {
        let lanes = self
            .drivers
            .iter()
            .filter(|driver| driver.launch.0 as f64 <= ticks);
        let scripts = self.scripts.iter().filter(|script| script.begun(ticks));
        let lanes = lanes.map(|driver| driver.voice);
        lanes.chain(scripts.map(|script| script.voice)).collect()
    }

    /// Whether `voice`'s lane or script had begun on it by `ticks`.
    fn began(&self, voice: u64, ticks: f64) -> bool {
        let mut lanes = self.drivers.iter();
        lanes.any(|driver| driver.voice == voice && driver.launch.0 as f64 <= ticks)
            || (self.scripts.iter()).any(|script| script.voice == voice && script.begun(ticks))
    }

    /// Whether a lane of `voice` has it, whose script then does nothing.
    pub(super) fn has_lane(&self, voice: u64) -> bool {
        self.drivers.iter().any(|driver| driver.voice == voice)
    }

    /// Which has it at `ticks`, of those ranked under `below`.
    fn owner(&self, ticks: f64, below: Option<Rank>) -> Option<(Rank, Owner<'_>)> {
        let lanes = self.drivers.iter().map(|driver| {
            let rank = (driver.launch, driver.voice, true, driver.launch);
            (rank, Owner::Lane(driver))
        });
        let scripts = self.scripts.iter().map(|script| {
            let rank = (script.launch, script.voice, false, script.from);
            (rank, Owner::Script(script))
        });
        let begun = |(_, _, _, from): &Rank| from.0 as f64 <= ticks;
        lanes
            .chain(scripts)
            .filter(|(rank, _)| begun(rank) && below.is_none_or(|below| *rank < below))
            .max_by_key(|(rank, _)| *rank)
    }

    /// Whether only its stored value stands: a script is to set it, and nothing has moved it yet.
    pub(super) fn untouched(&self) -> bool {
        self.held.is_none()
            && self.overridden.is_none()
            && self.drivers.is_empty()
            && self.scripts.iter().all(|script| script.value.is_none())
    }

    /// Whether a lane has it at `ticks`, or had it last.
    pub(super) fn in_a_lane(&self, ticks: f64) -> bool {
        matches!(self.owner(ticks, None), Some((_, Owner::Lane(_))))
    }

    /// The voice that has it at `ticks`.
    pub(super) fn owned_by(&self, ticks: f64) -> Option<u64> {
        let (rank, _) = self.owner(ticks, None)?;
        Some(rank.1)
    }

    /// What stands at `ticks` where a script is among those that automate it: `hand` is the newest write by
    /// a line, and `said` gives each script's newest set that the field doesn't hold. A script that has set
    /// nothing yet leaves what stood under it.
    pub(super) fn standing_scripted<'a>(
        &'a self,
        hand: Option<&Write>,
        said: impl Fn(&Scripted) -> Option<f64>,
        ticks: f64,
        last: &mut LastRead<'a>,
    ) -> Option<(f64, AutomationState)> {
        let (mut below, mut under, mut base) = (None, None, None);
        loop {
            let owner = self.owner(ticks, below);
            let voice = owner.map(|((_, voice, ..), _)| voice);
            if let Some(write) = hand
                && voice.is_none_or(|voice| self.began(voice, write.ticks))
            {
                return Some((write.value, under.unwrap_or(write.state)));
            }
            if let Some(by) = &self.overridden
                && voice.is_none_or(|voice| by.voices.contains(&voice))
            {
                return Some((by.value, under.unwrap_or(by.state)));
            }
            match owner {
                None => {
                    let held = |value| (value, under.unwrap_or(AutomationState::Held));
                    return self.held.or(base).map(held);
                }
                Some((_, Owner::Lane(driver))) => {
                    let state = match driver.active(ticks) {
                        true => AutomationState::Following,
                        false => AutomationState::Held,
                    };
                    return Some((driver.value(ticks, last), under.unwrap_or(state)));
                }
                Some((rank, Owner::Script(script))) => {
                    let state = *under.get_or_insert(script.state(ticks));
                    if let Some(value) = said(script).or(script.value) {
                        return Some((value, state));
                    }
                    (below, base) = (Some(rank), Some(script.base));
                }
            }
        }
    }
}

impl Automation {
    /// What `script` has set of control `number` by `at`, in the log of a state that holds the writes before
    /// `folded`.
    pub(super) fn said(
        &self,
        number: u32,
        script: &Scripted,
        folded: u64,
        at: Instant,
    ) -> Option<f64> {
        let write = self.log.newest(number, Some(script.voice), folded, at)?;
        (write.ticks >= script.from.0 as f64).then_some(write.value)
    }

    /// What the lane or the script that plays on `field` says at `at`, whatever overrides it.
    pub(super) fn playing(&self, state: &State, field: &FieldRef, at: Instant) -> Option<f64> {
        let held = state.fields.get(field)?;
        if held.scripts.is_empty() {
            return state.playing(field, at);
        }
        let ticks = state.clock.fractional_ticks_at(at)?;
        match held.owner(ticks, None)?.1 {
            Owner::Lane(_) => state.playing(field, at),
            Owner::Script(script) if script.state(ticks) == AutomationState::Following => {
                let number = self.log.number(field);
                let said = number.and_then(|number| self.said(number, script, state.folded, at));
                said.or(script.value)
            }
            Owner::Script(_) => None,
        }
    }

    /// What `voice`'s script may do to `target` at `at`.
    pub fn script_hold(&self, voice: u64, target: &FieldRef, at: Instant) -> ScriptHold {
        let hold = || {
            let state = self.history.last()?;
            let field = state.fields.get(target)?;
            let ticks = state.clock.fractional_ticks_at(at)?;
            let begun = (field.scripts.iter()).filter(|s| s.voice == voice && s.begun(ticks));
            let script = begun.max_by_key(|script| script.from)?;
            if field.has_lane(voice) {
                return Some(ScriptHold::Lane);
            }
            let number = self.log.number(target)?;
            let said = self.said(number, script, state.folded, at);
            Some(ScriptHold::Sets(said.or(script.value)))
        };
        hold().unwrap_or(ScriptHold::Nothing)
    }
}
