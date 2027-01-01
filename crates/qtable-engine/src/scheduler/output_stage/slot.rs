//! One parameter's sends to one output: the latest value wins, an unchanged value isn't resent,
//! Threshold holds small changes until they settle, delay makes edits eligible late, and Every
//! Frame resends on every frame of a transport run, delayed tail included. Under a variable path
//! the address is resolved at each send, and dedup and Threshold count only against a send to
//! the same address (`variable_address`).
//!
//! With its Surface's Send at Play off (decided 2026-12-23), a slot sends only once something
//! moves its control: Play, an opened route and a new address or receiver owe nothing, and Refresh
//! repeats only the last send. Every Frame still streams.
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::budget::Class;
use crate::model::SendMode;
use crate::scheduler::delay;
use crate::scheduler::parameter_controls::SendValues;
use crate::scheduler::values::Values;
use crate::scheduler::variable_address::{Steps, StoredMemo, VariableAddress};
use crate::source::Source;

/// Play to Stop, in musical (unshifted) time. A stopped run still owns its delayed tail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Run {
    pub start: Instant,
    pub stop: Option<Instant>,
}

impl Run {
    fn covers(&self, musical: Instant) -> bool {
        self.start <= musical && self.stop.is_none_or(|stop| musical < stop)
    }
}

/// How a parameter sends; changing any of these sends nothing by itself.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Settings {
    pub mode: SendMode,
    /// In sent units, after Mapping; 0 sends any change.
    pub thresholds: Arc<[f64]>,
    /// Track delay, its ancestors and Main, plus output latency.
    pub delay_ms: f64,
    /// Whether the value also goes by itself: at Play, on a route that opens, and to a new address
    /// or receiver. Off, it goes once its control moves.
    pub send_at_play: bool,
}

#[derive(Clone, Debug)]
struct Entry {
    /// Edit instant plus delay: no frame before it may send this value.
    eligible: Instant,
    value: SendValues,
    /// Sent even when equal to the last value sent: transport start resends every value.
    force: bool,
    /// The value Play or a moved receiver has the slot say again, while that is owed: a send of it
    /// is marked (`stage::Mark::again`), a send of any other isn't.
    again: Option<SendValues>,
    /// Sent at its eligible instant rather than on the next frame (transport start, an exact
    /// jump, a setter line's write).
    immediate: bool,
    /// A setter line's write. It may wait here for the output's delay while frames still sample
    /// what stood before it.
    written: bool,
    /// Sent, or found equal to the last value sent.
    done: bool,
}

/// Why a value joins the history.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Push {
    Edit,
    /// The receiver or the address changed.
    Resend,
    /// Transport start.
    Start,
}

/// When a slot next needs the stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Want {
    /// At this instant, off the frame grid.
    At(Instant),
    /// On the first frame at or after `from`, and before `until`.
    Frame {
        from: Instant,
        until: Option<Instant>,
    },
}

/// A value a frame could send for a slot.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pick {
    pub value: SendValues,
    /// A changed value is sent before a repeat of an unchanged one.
    pub class: Class,
    /// Transport start sends are never deferred; they take Budget tokens like events.
    pub forced: bool,
    /// Said again on purpose (`stage::Mark::again`): Play's resend, one after the receiver or the
    /// address changed, or a Refresh.
    pub again: bool,
}

/// What one frame found for a slot.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Outcome {
    pub pick: Option<Pick>,
    /// Values overwritten before any frame sent them.
    pub merged: u64,
}

pub(crate) struct Slot {
    /// The control's address; under a variable path, with the braces in place (`address_now`
    /// gives what a send goes to).
    pub address: String,
    /// Under a variable path, what resolves each send's address (`route`). Boxed, so a slot with
    /// a fixed address keeps its old size and pays one pointer test.
    routing: Option<Box<Routing>>,
    /// The control this slot sends for, as sends carry it to the Monitor and the meters. Set
    /// when the stage applies the project's controls (`None` before that; a send without one
    /// counts as the Output's own).
    pub source: Option<Source>,
    pub settings: Settings,
    /// Oldest first; one eligible value plus those still inside the delay window. Never empty.
    history: VecDeque<Entry>,
    /// Values compacted between frames, reported by the next prepare.
    merged: u64,
    last_sent: Option<SendValues>,
    last_sent_at: Option<Instant>,
    /// The latest instant this slot was asked for its value, sent or not (`prepare`).
    asked_at: Option<Instant>,
    /// Frames this slot's candidate has waited since it last sent (Budget priority).
    pub accumulator: u64,
    /// The instant whose automation value is the newest entry, until anything else is pushed.
    sampled_at: Option<Instant>,
    /// When this slot reached its receiver: no frame before it is owed automation, however long
    /// ago the stage's last frame went (a reopened track valve).
    pub reached: Instant,
}

/// A slot's variable path and what it last resolved.
struct Routing {
    variables: Arc<VariableAddress>,
    /// The address `route` last resolved, from which steps, at which instant. Its text is
    /// rewritten only when the steps change, into the same buffer, so a send allocates no more
    /// than it did before.
    routed: Routed,
    /// The address of the last send, as the variables' steps that made it: None before a send,
    /// or once it can't be compared (the places or the sets of values changed).
    last_sent_steps: Option<Steps>,
    /// The project whose stored values the last steps came from, where nothing indexed the
    /// variables: read again only when another project is in force.
    stored: StoredMemo,
}

#[derive(Default)]
struct Routed {
    at: Option<Instant>,
    steps: Option<Steps>,
    address: String,
}

impl Slot {
    #[cfg(test)]
    pub(super) fn history_len(&self) -> usize {
        self.history.len()
    }

    /// A slot that knows its value but owes no send: the scheduler's starting state.
    pub fn quiet(
        address: String,
        value: impl Into<SendValues>,
        settings: Settings,
        now: Instant,
    ) -> Self {
        let value = value.into();
        Self {
            address,
            routing: None,
            source: None,
            settings,
            history: VecDeque::from([Entry {
                eligible: now,
                value,
                force: false,
                again: None,
                immediate: false,
                written: false,
                done: true,
            }]),
            merged: 0,
            last_sent: None,
            last_sent_at: None,
            asked_at: None,
            accumulator: 0,
            sampled_at: None,
            reached: now,
        }
    }

    /// A slot that newly reaches its receiver and sends its value on the first frame from `now`.
    /// Reaching it (an opened track valve or destination, an enabled parameter or device, a new
    /// route) is a routing change applied with its command, not a musical edit, so delay doesn't
    /// shift it. A fresh slot has sent nothing, so Threshold can't
    /// hold it back. With Send at Play off it owes nothing, as `quiet`.
    pub fn new(
        address: String,
        value: impl Into<SendValues>,
        settings: Settings,
        now: Instant,
    ) -> Self {
        let mut slot = Self::quiet(address, value, settings, now);
        slot.history[0].done = !slot.settings.send_at_play;
        slot
    }

    /// The newest value, eligible or not.
    pub fn value(&self) -> SendValues {
        self.history
            .back()
            .expect("slot history is never empty")
            .value
            .clone()
    }

    /// The value a send at `at` starts from: the newest, unless that is a write still waiting for
    /// its delay then.
    pub fn value_at(&self, at: Instant) -> SendValues {
        self.history[self.place_at(at).saturating_sub(1)]
            .value
            .clone()
    }

    /// Where a value belonging to `at` goes: last, or before a write due later.
    fn place_at(&self, at: Instant) -> usize {
        self.history
            .iter()
            .position(|entry| entry.written && !entry.done && entry.eligible > at)
            .unwrap_or(self.history.len())
    }

    /// A value edit at `edited`. An edit to the same value adds nothing.
    pub fn edit(&mut self, value: impl Into<SendValues>, edited: Instant) {
        let value = value.into();
        if !value.same(&self.value()) {
            self.push(value, edited, Push::Edit);
        }
    }

    /// A scheduler sample already belongs to this output frame; do not delay it twice. With Send
    /// at Play off, what automation holds at the instant the slot reaches its receiver is no move
    /// of the control: the slot learns it and owes nothing.
    pub fn sample(&mut self, value: SendValues, at: Instant) {
        self.sampled_at = Some(at);
        if !self.settings.send_at_play
            && at == self.reached
            && let [only] = self.history.make_contiguous()
            && only.done
        {
            only.value = value;
            return;
        }
        let place = self.place_at(at);
        if place > 0 && value.same(&self.history[place - 1].value) {
            return;
        }
        let entry = Entry {
            eligible: at,
            value,
            force: false,
            again: None,
            immediate: false,
            written: false,
            done: false,
        };
        self.history.insert(place, entry);
        self.compact(at);
    }

    /// What the parameter holds once a setter line wrote it, for `eligible` on this output. It
    /// goes at that instant, off the frame grid, as an envelope's jump does, but it isn't forced:
    /// a value already held sends nothing, and one Threshold or the Budget holds back then waits
    /// for the frames, as an edit does. Returns whether it is owed.
    pub fn write(&mut self, value: SendValues, eligible: Instant, now: Instant) -> bool {
        if value.same(&self.value()) {
            return false;
        }
        self.sampled_at = None;
        self.history.push_back(Entry {
            eligible,
            value,
            force: false,
            again: None,
            immediate: true,
            written: true,
            done: false,
        });
        self.compact(now);
        true
    }

    /// Exact jump samples are already delayed, and share transport-start deduplication (to
    /// the same address).
    pub fn jump(&mut self, value: SendValues, at: Instant, values: &Values) {
        if self.last_sent_at == Some(at) {
            self.route(at, values);
        }
        if self.last_sent_at == Some(at)
            && self.same_address()
            && self
                .last_sent
                .as_ref()
                .is_some_and(|last| last.same(&value))
        {
            return;
        }
        let entry = Entry {
            eligible: at,
            value,
            force: true,
            again: None,
            immediate: true,
            written: false,
            done: false,
        };
        self.history.insert(self.place_at(at), entry);
        self.compact(at);
        self.sampled_at = Some(at);
    }

    /// Whether sampling automation at `at` again would change nothing.
    pub fn sampled(&self, at: Instant) -> bool {
        self.sampled_at == Some(at)
    }

    /// The instant the newest entry was sampled for, if it is automation's.
    pub fn sampled_at(&self) -> Option<Instant> {
        self.sampled_at
    }

    /// The automation changed: the next sample counts, whatever its instant, and the next
    /// send resolves its address again.
    pub fn forget_sample(&mut self) {
        self.sampled_at = None;
        if let Some(routing) = &mut self.routing {
            routing.routed.at = None;
        }
    }

    /// Take the control's variable path (None: a fixed address). A change of the variables'
    /// stored values sends nothing; a change of their places or sets of values leaves the last
    /// send's address unknown, so the next value counts as a change.
    pub fn set_variables(&mut self, variables: Option<Arc<VariableAddress>>) {
        match (&mut self.routing, variables) {
            (None, None) => {}
            (Some(routing), Some(variables)) => {
                if Arc::ptr_eq(&routing.variables, &variables) || routing.variables == variables {
                    return;
                }
                if !routing.variables.same_places(&variables) {
                    routing.last_sent_steps = None;
                }
                routing.variables = variables;
                routing.routed.at = None;
                routing.routed.steps = None;
                routing.stored = StoredMemo::default();
            }
            (routing, variables) => {
                // Without its variables the last send can't be compared: a number they filled in
                // isn't the one this slot's value holds.
                let filled = |routing: &Routing| routing.variables.fills_arguments();
                if routing.as_deref().is_some_and(filled) {
                    self.last_sent = None;
                }
                *routing = variables.map(|variables| {
                    Box::new(Routing {
                        variables,
                        routed: Routed::default(),
                        last_sent_steps: None,
                        stored: StoredMemo::default(),
                    })
                });
            }
        }
    }

    /// Whether this slot's variable path and `other` place the same variables in the same text
    /// (`VariableAddress::same_places`): then their braced addresses differ only in names, and
    /// every send resolves to the same address under both.
    pub fn same_places(&self, other: Option<&VariableAddress>) -> bool {
        match (&self.routing, other) {
            (Some(routing), Some(other)) => routing.variables.same_places(other),
            _ => false,
        }
    }

    /// Resolve the address a send at the output time `at` goes to: each variable at its value at
    /// that send's beat (`at` less this slot's delay). Nothing to do with a fixed address, or
    /// once resolved at `at`.
    pub fn route(&mut self, at: Instant, values: &Values) {
        let Some(routing) = &mut self.routing else {
            return;
        };
        if routing.routed.at == Some(at) {
            return;
        }
        let variables = &routing.variables;
        let steps = delay::shift(at, -self.settings.delay_ms).map_or_else(
            || variables.stored(),
            |musical| variables.steps(values, musical, &mut routing.stored),
        );
        if routing.routed.steps != Some(steps) {
            variables.write(&steps, &mut routing.routed.address);
            routing.routed.steps = Some(steps);
        }
        routing.routed.at = Some(at);
    }

    /// The address a send goes to: the fixed one, or under a variable path the one `route` last
    /// resolved.
    pub fn address_now(&self) -> &str {
        match &self.routing {
            Some(routing) => &routing.routed.address,
            None => &self.address,
        }
    }

    /// The variables the address `route` last resolved has, and their steps; None with a fixed address.
    pub fn routed(&self) -> Option<(&Arc<VariableAddress>, &Steps)> {
        let routing = self.routing.as_ref()?;
        Some((&routing.variables, routing.routed.steps.as_ref()?))
    }

    /// The arguments a send of `value` carries: its own, or those the variables `route` last
    /// resolved fill in their place.
    pub fn arguments_now(&self, value: &SendValues) -> Vec<rosc::OscType> {
        let mut arguments = value.arguments();
        if let Some(routing) = &self.routing
            && let Some(steps) = &routing.routed.steps
        {
            routing.variables.fill(steps, &mut arguments);
        }
        arguments
    }

    /// Whether the address `route` last resolved is the last send's: always with a fixed address.
    fn same_address(&self) -> bool {
        self.routing.as_ref().is_none_or(|routing| {
            routing.last_sent_steps.is_some() && routing.last_sent_steps == routing.routed.steps
        })
    }

    /// Whether a frame or a send off the grid asked this slot for its value at `at` or later.
    pub fn asked_since(&self, at: Instant) -> bool {
        self.asked_at.is_some_and(|asked| asked >= at)
    }

    pub fn sent_since(&self, at: Instant) -> bool {
        self.last_sent_at.is_some_and(|sent| sent >= at)
    }

    pub fn sent_at(&mut self, value: SendValues, at: Instant) {
        self.sent(value);
        self.last_sent_at = Some(at);
    }

    /// The receiver or address changed: the current value goes again. With Send at Play off it
    /// doesn't: only what a control's move already owed goes there.
    pub fn resend(&mut self, now: Instant) {
        self.last_sent = None;
        if let Some(routing) = &mut self.routing {
            routing.last_sent_steps = None;
        }
        if self.settings.send_at_play && self.history.back().is_some_and(|entry| entry.done) {
            self.push(self.value(), now, Push::Resend);
        }
    }

    /// Transport start resends the current value as soon as it is eligible, ahead of the frame
    /// grid, so it still wins its tie with a clip event launched at the same instant. With Send at
    /// Play off it adds nothing.
    pub fn start(&mut self, now: Instant) {
        if !self.settings.send_at_play {
            return;
        }
        let sampled = self.sampled_at;
        self.push(self.value(), now, Push::Start);
        // The same value goes again, so it is still the automation value sampled at that instant.
        self.sampled_at = sampled;
    }

    fn push(&mut self, value: SendValues, edited: Instant, why: Push) {
        self.sampled_at = None;
        // A value still unsent says itself for the first time, whatever asks for it.
        let again = match self.history.back() {
            _ if why == Push::Edit => None,
            Some(unsent) if !unsent.done => unsent.again.clone(),
            _ => Some(value.clone()),
        };
        self.history.push_back(Entry {
            eligible: delay::shift(edited, self.settings.delay_ms).unwrap_or(edited),
            value,
            force: why == Push::Start,
            again,
            immediate: why == Push::Start,
            written: false,
            done: false,
        });
        self.compact(edited);
    }

    /// Keep the newest value eligible by `at` and every value still waiting for its delay.
    fn compact(&mut self, at: Instant) -> bool {
        let Some(newest) = self.history.iter().rposition(|entry| entry.eligible <= at) else {
            return false;
        };
        let (mut force, mut immediate) = (false, false);
        let mut again = None;
        for entry in self.history.drain(..newest) {
            if !entry.done {
                self.merged += 1;
                force |= entry.force;
                immediate |= entry.immediate;
                again = entry.again.or(again);
            }
        }
        self.history[0].force |= force;
        if self.history[0].again.is_none() {
            self.history[0].again = again;
        }
        self.history[0].immediate |= immediate;
        true
    }

    /// Whether this value is a change too small to send yet. It settles, and sends, once it has
    /// been eligible for a full frame with no newer edit. Only a send to the same address
    /// (`same_address`) holds it back.
    fn holds(&self, entry: &Entry, at: Instant, period: Duration, same_address: bool) -> bool {
        self.settings.mode != SendMode::EveryFrame
            && same_address
            && !entry.force
            && self
                .last_sent
                .as_ref()
                .is_some_and(|last| entry.value.holds(last, &self.settings.thresholds))
            && entry.eligible + period > at
    }

    /// Whether frame time `at` falls within a run, once shifted back by this slot's delay.
    fn streams(&self, at: Instant, runs: &[Run]) -> bool {
        self.settings.mode == SendMode::EveryFrame
            && delay::shift(at, -self.settings.delay_ms)
                .is_some_and(|musical| runs.iter().any(|run| run.covers(musical)))
    }

    /// The frame at `at`: take the newest eligible value and decide whether it could go. A
    /// `refresh` step offers the value again even when nothing else would send it (with Send at
    /// Play off, only a value already sent to the address it would go to now). Nothing
    /// counts as sent until `sent` says so, so a value the Budget defers stays dirty. Under a
    /// variable path the address at `at` is resolved only where it decides something: for a
    /// value not yet sent, for the same-instant check, and for a Refresh with Send at Play off.
    pub fn prepare(
        &mut self,
        at: Instant,
        period: Duration,
        runs: &[Run],
        refresh: bool,
        values: &Values,
    ) -> Outcome {
        let mut outcome = Outcome::default();
        self.asked_at = self.asked_at.max(Some(at));
        if !self.compact(at) {
            return outcome;
        }
        outcome.merged = std::mem::take(&mut self.merged);
        // An unforced value has had its instant once it is offered. If it is held back now, it
        // waits for the frames: still due in the past, it would wake the stage on every pass.
        if !self.history[0].force {
            self.history[0].immediate = false;
        }
        let quiet_refresh = refresh && !self.settings.send_at_play;
        if !self.history[0].done || self.last_sent_at == Some(at) || quiet_refresh {
            self.route(at, values);
        }
        let same_address = self.same_address();
        // An immediate start/jump and a grid tick at the same instant share one send,
        // including Every Frame and Refresh repeats.
        if self.last_sent_at == Some(at)
            && same_address
            && self
                .last_sent
                .as_ref()
                .is_some_and(|last| last.same(&self.history[0].value))
        {
            self.history[0].done = true;
            return outcome;
        }
        let streams = self.streams(at, runs);
        let held = self.holds(&self.history[0], at, period, same_address);
        let last_sent = self.last_sent.as_ref();
        let entry = &mut self.history[0];
        // A value already sent counts as sent only to the same address.
        let repeats = same_address && last_sent.is_some_and(|last| last.same(&entry.value));
        let changed = entry.force || !repeats;
        let refresh = refresh && (repeats || !quiet_refresh);
        if !changed {
            entry.done = true;
        }
        let class = if !entry.done && changed && !held {
            Class::Change
        } else if streams || refresh {
            Class::Repeat
        } else {
            return outcome;
        };
        outcome.pick = Some(Pick {
            value: entry.value.clone(),
            class,
            forced: class == Class::Change && entry.force,
            // A Refresh step marks what it offers even where Every Frame would send it too, but not a
            // value that hasn't gone yet (a Threshold held it, or the set opened with it).
            again: match class {
                Class::Change => entry.again.as_ref().is_some_and(|v| v.same(&entry.value)),
                Class::Repeat => refresh && repeats,
            },
        });
        outcome
    }

    /// The picked value doesn't go: its device is off at this send's beat. It counts as done but
    /// not as sent, so nothing is owed when the device comes back on, and the next change sends.
    pub fn drop_value(&mut self) {
        self.history[0].done = true;
    }

    /// The picked value went out, to the address `route` last resolved.
    pub fn sent(&mut self, value: impl Into<SendValues>) {
        self.last_sent = Some(value.into());
        if let Some(routing) = &mut self.routing {
            routing.last_sent_steps = routing.routed.steps;
        }
        self.history[0].done = true;
    }

    /// Whether an off-grid start send is due by `now`.
    pub fn starts_by(&self, now: Instant) -> bool {
        self.history
            .iter()
            .any(|entry| entry.immediate && !entry.done && entry.eligible <= now)
    }

    pub fn next_start(&self) -> Option<Instant> {
        self.history
            .iter()
            .filter(|entry| entry.immediate && !entry.done)
            .map(|entry| entry.eligible)
            .min()
    }

    /// Report each reason this slot needs a frame or an off-grid send.
    pub fn wants(&self, period: Duration, runs: &[Run], mut want: impl FnMut(Want)) {
        for entry in self.history.iter().filter(|entry| !entry.done) {
            if entry.immediate {
                want(Want::At(entry.eligible));
            // Under a variable path the address isn't known before the frame resolves it, so
            // no hold is foreseen: the frame decides.
            } else if self.holds(entry, entry.eligible, period, self.routing.is_none()) {
                want(Want::Frame {
                    from: entry.eligible + period,
                    until: None,
                });
            } else {
                want(Want::Frame {
                    from: entry.eligible,
                    until: None,
                });
            }
        }
        if self.settings.mode != SendMode::EveryFrame {
            return;
        }
        let Some(first) = self.history.iter().map(|entry| entry.eligible).min() else {
            return;
        };
        for run in runs {
            let Some(start) = delay::shift(run.start, self.settings.delay_ms) else {
                continue;
            };
            let until = match run.stop {
                Some(stop) => match delay::shift(stop, self.settings.delay_ms) {
                    Some(until) => Some(until),
                    None => continue,
                },
                None => None,
            };
            want(Want::Frame {
                from: start.max(first),
                until,
            });
        }
    }
}

#[cfg(test)]
mod tests;
