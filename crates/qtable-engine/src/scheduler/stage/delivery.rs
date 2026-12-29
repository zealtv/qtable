//! What a Delivery does to a message (decided 2026-12-29): Changes Only drops a value that says what
//! the last one let through to that receiver said, and Pass Again lets it by once a time has passed.
//!
//! **A repeat** has the same key as a message let through before (the address as it leaves, and the
//! first Key Arguments arguments), the same number of arguments, of the same types, with the same
//! bytes on the wire: a Float is compared as the `f32` that goes out. Nothing here is "nearly the same".
//!
//! **What always passes**: a message the pick doesn't name; one without arguments, in which nothing
//! could differ (a lone Nil or Impulse is how such a hit may leave, and counts as none); one said again
//! on purpose (`Mark::again`), which refreshes the memory; an End; and a hit, unless Hits says Filter.
//! Under Filter a stream's hit with a single argument passes too: it only names the point it is of, as a
//! Start may. A hit that passes unlooked at has told the receiver something else than the memory holds,
//! so its key is forgotten, and the next value there passes.
//!
//! **An End** (`Mark::ends`) says that a point has left, so nothing may bring it back: the memory forgets
//! what the same device said with the same first argument, its copies and what Send All would say
//! included (`Memory::end`; decided 2026-12-29). It reads the remembered messages themselves, so it
//! holds whatever Messages and Key Arguments say: with Key Arguments 0 one message is remembered for all
//! the points, and it goes if it was the last of the one that left. An End that names no point, or one
//! of a device that says all its points in one message, forgets everything the device said.
//!
//! The memory is one Delivery's for one Output, on the scheduler's thread. It is asked for each
//! message, so a key met before allocates nothing: the key's arguments are written over the last
//! ones'. Forgetting, whether everything or a point, only notes the turn it came at, which is later than
//! that of what was said before it, so a switch turned off in the middle of a performance frees nothing
//! on this thread.
//!
//! **A failed send** leaves it unknown what the receiver holds, so from then on no value counts as a
//! repeat until it has been let by again (`Memory::doubt`). The values stay, for their copies and Send
//! All to repair the loss with.
//!
//! **Resend** says a value that went on again, Sent times in all, at least a Gap apart. A copy is no
//! message of its own: it is a time at which the key's value is said once more, so a newer value takes
//! the older one's copies with it, and a value that keeps moving faster than the Gap makes none until
//! it rests. No copy is made of a hit, of a message without arguments, or of one said again on purpose.
use std::cmp::Reverse;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use rosc::{OscMessage, OscType};

use super::Mark;
use super::follow::Origin;
use crate::model::{DeliveryDevice, DeliveryHits, DeliveryParameter, DeviceId, Pick};
use crate::sent::MessageKind;
use crate::source::Source;

/// The most keys a memory holds. Past it the one met first is forgotten, which only lets one repeat
/// through.
pub const MAX_KEYS: usize = 4096;

/// How much short of its time a repeat may come and still pass again: a message said every second, with
/// Pass Again at a second, falls a hair short of it by rounding.
const SLACK: Duration = Duration::from_millis(1);

/// A Delivery's settings as the stage reads them, worked out when the project changes.
#[derive(Debug, PartialEq)]
pub struct Settings {
    pub pick: Pick,
    pub hits: DeliveryHits,
    pub key_arguments: usize,
}

impl Settings {
    pub fn of(device: &DeliveryDevice) -> Self {
        Self {
            // A stored pick was read when the project was checked.
            pick: Pick::parse(&device.messages).unwrap_or_default(),
            hits: device.hits,
            key_arguments: usize::from(device.key_arguments),
        }
    }
}

/// The values in force at a message's beat, which envelopes, mappings and hands move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Live {
    pub changes_only: bool,
    /// None while Pass Again is off.
    pub pass_again: Option<Duration>,
    /// None while Resend is off.
    pub resend: Option<Resend>,
}

/// How a value is said again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resend {
    /// How many times after the first.
    pub copies: u8,
    pub gap: Duration,
}

impl Live {
    /// With each parameter's value as `value` gives it.
    pub fn of(value: impl Fn(DeliveryParameter) -> f64) -> Self {
        Self {
            changes_only: value(DeliveryParameter::ChangesOnly) >= 0.5,
            pass_again: (value(DeliveryParameter::PassAgainOn) >= 0.5).then(|| {
                let seconds = value(DeliveryParameter::PassAgain);
                Duration::try_from_secs_f64(seconds).unwrap_or_default()
            }),
            resend: (value(DeliveryParameter::Resend) >= 0.5).then(|| Resend {
                // A lane may stand between two whole numbers.
                copies: (value(DeliveryParameter::Sent).round() as u8).saturating_sub(1),
                gap: Duration::try_from_secs_f64(value(DeliveryParameter::Gap) / 1000.0)
                    .unwrap_or_default(),
            }),
        }
    }
}

/// The last message let through at one key.
#[derive(Debug)]
struct Entry {
    /// The turn it was let by at (`Memory::turn`); 0 once it is forgotten by itself.
    said: u64,
    /// The point it is of, in `Memory::points`; None for what is no stream's.
    point: Option<u64>,
    message: OscMessage,
    /// How it came here, by which it finds where it goes after an edit.
    origin: Origin,
    source: Source,
    kind: MessageKind,
    /// The beat it belongs to.
    at: Instant,
    /// How many messages had been let through by then (`Memory::met`): the newer of two has the higher.
    met: u64,
    /// Its number in `Memory::order`.
    nth: u64,
    /// The copies still to come of it.
    copies: Option<Copies>,
    /// When the key next comes up in `Memory::waiting`; None where it isn't there.
    waits: Option<Instant>,
}

#[derive(Clone, Copy, Debug)]
struct Copies {
    left: u8,
    due: Instant,
}

/// A stream's point, or whatever else its messages name by their first argument.
#[derive(Debug, Default)]
struct Point {
    /// How many entries are of it; without one it isn't kept.
    held: usize,
    /// The turn it last ended at.
    ended: u64,
}

/// A value a memory holds.
#[derive(Clone, Copy, Debug)]
pub struct Value<'a> {
    pub key: u64,
    pub source: Source,
    pub message: &'a OscMessage,
    pub origin: &'a Origin,
    /// The newer of two has the higher.
    pub met: u64,
}

/// What one Delivery remembers of one Output.
#[derive(Debug, Default)]
pub struct Memory {
    /// Counts what has been forgotten, a point or everything, and each doubt: what was let by at an
    /// earlier turn, or at that one, came before it.
    turn: u64,
    /// The turn everything was last forgotten at.
    forgotten: u64,
    /// The turn of the last doubt.
    doubted: u64,
    points: HashMap<u64, Point>,
    /// The turn each device's messages were last forgotten at all together.
    ended: Vec<(DeviceId, u64)>,
    entries: HashMap<u64, Entry>,
    /// The keys of `entries` in the order they were first met, each with its entry's number: one whose
    /// entry has gone elsewhere (`Memory::moved`) names nothing any more.
    order: VecDeque<(u64, u64)>,
    numbered: u64,
    met: u64,
    /// Values whose key another took after an edit, and that still have to be said where they go now.
    displaced: HashMap<u64, Entry>,
    /// When to look at a key for a copy, the soonest first. A key stands in it once however often its
    /// value changes: it comes up at its old time, and goes back in for the new one.
    waiting: BinaryHeap<Reverse<(Instant, u64)>>,
}

impl Memory {
    /// Whether `message`, which came as `origin` says, goes on, remembering it, and the copies to come of
    /// it, if it does. `beat` is the instant it belongs to, `now` the one it leaves at.
    pub fn admits(
        &mut self,
        message: &OscMessage,
        mark: Mark,
        (beat, now): (Instant, Instant),
        settings: &Settings,
        live: Live,
        origin: &Origin,
    ) -> bool {
        if says_nothing(&message.args) || !settings.pick.picks(&message.addr) {
            return true;
        }
        let key = key_of(message, settings.key_arguments);
        let names_only = matches!(mark.source, Source::Generator { .. }) && message.args.len() == 1;
        let passes_by = settings.hits == DeliveryHits::Pass || names_only;
        if mark.kind == MessageKind::Event && passes_by {
            if let Some(entry) = self.entries.get_mut(&key) {
                entry.said = 0;
            }
            return true;
        }
        let point = point_of(mark.source, message);
        let trusted = (self.entries.get(&key))
            .is_some_and(|entry| entry.said > self.doubted && self.stands(entry));
        if let Some(entry) = self.entries.get_mut(&key) {
            let repeats = trusted && same_message(&entry.message, message);
            let since = beat.saturating_duration_since(entry.at) + SLACK;
            let waited = live.pass_again.is_some_and(|time| since >= time);
            if live.changes_only && repeats && !mark.again && !waited {
                return false;
            }
            // A Refresh of the same value leaves the copies of it to come; anything else ends them.
            if !(mark.again && repeats) {
                entry.copies = None;
            }
            entry.said = self.turn + 1;
            self.met += 1;
            entry.met = self.met;
            entry.origin.clone_from(origin);
            let was = std::mem::replace(&mut entry.point, point);
            // The same address nearly always: two keys sharing a hash take turns here.
            if entry.message.addr != message.addr {
                entry.message.addr.clone_from(&message.addr);
            }
            entry.message.args.clone_from(&message.args);
            (entry.source, entry.kind, entry.at) = (mark.source, mark.kind, beat);
            if was != point {
                self.release(was);
                self.hold(point);
            }
            self.copy(key, mark, now, live);
            return true;
        }
        self.met += 1;
        let entry = Entry {
            said: self.turn + 1,
            point,
            message: message.clone(),
            origin: origin.clone(),
            source: mark.source,
            kind: mark.kind,
            at: beat,
            met: self.met,
            nth: 0,
            copies: None,
            waits: None,
        };
        self.insert(key, entry);
        self.copy(key, mark, now, live);
        true
    }

    /// Remember `entry` at `key`, where there is none, as the last one met.
    fn insert(&mut self, key: u64, mut entry: Entry) {
        while self.entries.len() >= MAX_KEYS
            && let Some((nth, oldest)) = self.order.pop_front()
        {
            if self
                .entries
                .get(&oldest)
                .is_some_and(|held| held.nth == nth)
                && let Some(entry) = self.entries.remove(&oldest)
            {
                self.release(entry.point);
            }
        }
        self.numbered += 1;
        entry.nth = self.numbered;
        self.order.push_back((entry.nth, key));
        self.hold(entry.point);
        self.entries.insert(key, entry);
    }

    /// The value that waits at `key` still goes where it was said, now as `origin` says. False where
    /// another value has taken that address, so that this one isn't to be said.
    pub fn stays(&mut self, key: u64, origin: Origin) -> bool {
        if let Some(entry) = self.displaced.remove(&key) {
            self.release(entry.point);
            return false;
        }
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.origin = origin;
        }
        true
    }

    /// The value that waits at `key` reaches this Delivery as `messages` now, by the way `origin` says. It
    /// is remembered at their keys instead, which are given to be said; its copies end, since they repeat
    /// what was said elsewhere. A key where something newer has been said already is left alone, and an older
    /// value there waits to go where it goes itself. Where Messages names none of `messages`, it stays.
    pub fn moved(
        &mut self,
        key: u64,
        messages: Vec<OscMessage>,
        origin: &Origin,
        settings: &Settings,
    ) -> Vec<u64> {
        let is_ours = |message: &OscMessage| {
            !says_nothing(&message.args) && settings.pick.picks(&message.addr)
        };
        let mut keys = Vec::new();
        if !messages.iter().any(is_ours) {
            return keys;
        }
        let Some(entry) = self.take(key) else {
            return keys;
        };
        for message in messages.into_iter().filter(is_ours) {
            let to = key_of(&message, settings.key_arguments);
            if let Some(held) = self.entries.get(&to) {
                let is_value = held.kind == MessageKind::Parameter && self.stands(held);
                if is_value && held.met >= entry.met {
                    continue;
                }
                if let Some(held) = self.entries.remove(&to) {
                    if is_value {
                        self.displaced.insert(to, held);
                    } else {
                        self.release(held.point);
                    }
                }
            }
            let moved = Entry {
                said: self.turn + 1,
                point: point_of(entry.source, &message),
                message,
                origin: origin.clone(),
                source: entry.source,
                kind: entry.kind,
                at: entry.at,
                met: entry.met,
                nth: 0,
                copies: None,
                waits: None,
            };
            self.insert(to, moved);
            keys.push(to);
        }
        keys
    }

    /// The value that waits at `key`, out of the memory.
    fn take(&mut self, key: u64) -> Option<Entry> {
        let displaced = self.displaced.remove(&key);
        let entry = displaced.or_else(|| self.entries.remove(&key))?;
        self.release(entry.point);
        Some(entry)
    }

    pub fn is_displaced(&self, key: u64) -> bool {
        self.displaced.contains_key(&key)
    }

    /// The value displaced at `key` goes nowhere now.
    pub fn drop_displaced(&mut self, key: u64) {
        if let Some(entry) = self.displaced.remove(&key) {
            self.release(entry.point);
        }
    }

    /// Give back the room of what was forgotten while it waited, and of keys that name nothing.
    pub fn tidy(&mut self) {
        let mut gone = std::mem::take(&mut self.displaced);
        for (key, entry) in gone.drain() {
            if self.stands(&entry) {
                self.displaced.insert(key, entry);
            } else {
                self.release(entry.point);
            }
        }
        if self.order.len() > self.entries.len() {
            let entries = &self.entries;
            let names = |(nth, key): &(u64, u64)| entries.get(key).is_some_and(|e| e.nth == *nth);
            self.order.retain(names);
        }
    }

    fn hold(&mut self, point: Option<u64>) {
        if let Some(point) = point {
            self.points.entry(point).or_default().held += 1;
        }
    }

    fn release(&mut self, point: Option<u64>) {
        if let Some(id) = point
            && let Some(point) = self.points.get_mut(&id)
        {
            point.held -= 1;
            if point.held == 0 {
                self.points.remove(&id);
            }
        }
    }

    /// Whether `entry` is still remembered.
    fn stands(&self, entry: &Entry) -> bool {
        let point = entry.point.and_then(|point| self.points.get(&point));
        let device = entry.source.device();
        let mut devices = self.ended.iter();
        entry.said > self.forgotten
            && point.is_none_or(|point| entry.said > point.ended)
            && devices.all(|(ended, turn)| Some(*ended) != device || entry.said > *turn)
    }

    /// `message` is an End of `source`: forget what that device said of the same point, or everything it
    /// said where the End names none or the device says them all in one message (`whole`).
    pub fn end(&mut self, source: Source, message: &OscMessage, whole: bool) {
        self.turn += 1;
        let point = point_of(source, message).filter(|_| !whole);
        if let Some(point) = point {
            if let Some(point) = self.points.get_mut(&point) {
                point.ended = self.turn;
            }
        } else if let Some(device) = source.device() {
            match self.ended.iter_mut().find(|(ended, _)| *ended == device) {
                Some((_, turn)) => *turn = self.turn,
                None => self.ended.push((device, self.turn)),
            }
        }
    }

    /// Something let by never reached the receiver: until each value has been let by again, none is a
    /// repeat.
    pub fn doubt(&mut self) {
        self.turn += 1;
        self.doubted = self.turn;
    }

    /// Have the message just let through at `key` said again, if it is one that is.
    fn copy(&mut self, key: u64, mark: Mark, now: Instant, live: Live) {
        let resend = live.resend.filter(|resend| resend.copies > 0);
        if let Some(Resend { copies, gap }) = resend
            && !mark.again
            && mark.kind == MessageKind::Parameter
        {
            self.wait(key, copies, now + gap);
        }
    }

    fn wait(&mut self, key: u64, left: u8, due: Instant) {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.copies = Some(Copies { left, due });
            if entry.waits.is_none_or(|at| due < at) {
                entry.waits = Some(due);
                self.waiting.push(Reverse((due, key)));
            }
        }
    }

    /// End the copies still to come of every value whose source `may_send` refuses.
    pub fn end_copies(&mut self, may_send: impl Fn(Source) -> bool) {
        for Reverse((_, key)) in &self.waiting {
            if let Some(entry) = self.entries.get_mut(key)
                && !may_send(entry.source)
            {
                entry.copies = None;
            }
        }
    }

    /// When a copy may be due next; None while none is to come.
    pub fn next_copy(&self) -> Option<Instant> {
        self.waiting.peek().map(|Reverse((at, _))| *at)
    }

    /// The next key with a copy due by `at`. The caller says it or not, and tells with `copied`.
    pub fn take_copy(&mut self, at: Instant) -> Option<u64> {
        while let Some(&Reverse((up, key))) = self.waiting.peek()
            && up <= at
        {
            self.waiting.pop();
            let Some(entry) = self.entries.get_mut(&key) else {
                continue;
            };
            if entry.waits != Some(up) {
                // A shorter Gap put it in again, sooner.
                continue;
            }
            entry.waits = None;
            let copies = entry.copies;
            let stands = self
                .entries
                .get(&key)
                .is_some_and(|entry| self.stands(entry));
            match copies.filter(|_| stands) {
                Some(Copies { due, .. }) if due <= at => return Some(key),
                Some(Copies { left, due }) => self.wait(key, left, due),
                None => {
                    if let Some(entry) = self.entries.get_mut(&key) {
                        entry.copies = None;
                    }
                }
            }
        }
        None
    }

    /// The copy `take_copy` gave has had its turn at `now`: the next one comes a Gap later. With no
    /// `resend`, Resend is off by now and there is none.
    pub fn copied(&mut self, key: u64, now: Instant, resend: Option<Resend>) {
        let Some(entry) = self.entries.get_mut(&key) else {
            return;
        };
        let left = entry.copies.take().map_or(0, |copies| copies.left - 1);
        if let Some(Resend { gap, .. }) = resend.filter(|_| left > 0) {
            self.wait(key, left, now + gap);
        }
    }

    /// Forget everything: messages went by unseen, or the receiver is another one.
    pub fn forget(&mut self) {
        self.turn += 1;
        self.forgotten = self.turn;
        self.ended.clear();
    }

    /// Follow a change of the device's own settings: a key of another make names nothing any more, and
    /// what the pick no longer names is forgotten.
    pub fn follow(&mut self, old: &Settings, new: &Settings) {
        if old.key_arguments != new.key_arguments {
            self.forget();
        } else if old.pick != new.pick {
            for entry in self.entries.values_mut() {
                if !new.pick.picks(&entry.message.addr) {
                    entry.said = 0;
                }
            }
        }
    }

    /// The values it remembers, in the order their keys were first met: what Send All says again. Hits
    /// are never among them. Those displaced come first.
    pub fn values(&self) -> impl Iterator<Item = Value<'_>> {
        let held = self.order.iter().filter_map(|(nth, key)| {
            let entry = self.entries.get(key).filter(|entry| entry.nth == *nth)?;
            self.as_value(*key, entry)
        });
        let displaced = self.displaced.iter();
        let displaced = displaced.filter_map(|(key, entry)| self.as_value(*key, entry));
        displaced.chain(held)
    }

    /// The value remembered at `key` as it stands now; None where there is none, or it has gone since.
    pub fn value(&self, key: u64) -> Option<Value<'_>> {
        self.as_value(key, self.entries.get(&key)?)
    }

    /// The next value to say of those that wait at `key`: one displaced there goes first.
    pub fn waits_at(&self, key: u64) -> Option<Value<'_>> {
        match self.displaced.get(&key) {
            Some(entry) => self.as_value(key, entry),
            None => self.value(key),
        }
    }

    fn as_value<'a>(&'a self, key: u64, entry: &'a Entry) -> Option<Value<'a>> {
        let stands = entry.kind == MessageKind::Parameter && self.stands(entry);
        stands.then_some(Value {
            key,
            source: entry.source,
            message: &entry.message,
            origin: &entry.origin,
            met: entry.met,
        })
    }

    /// Pass Again counts from `beat` on: Send All has said the value at `key`. A copy doesn't move it,
    /// or a repeat each second, with Pass Again at a second, would come too soon after the last copy.
    pub fn said(&mut self, key: u64, beat: Instant) {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.at = entry.at.max(beat);
        }
    }
}

/// Whether a message with these arguments only says that something happened: `sender` sends a hit without
/// arguments with none, or with a lone Nil or Impulse where its trigger says so.
fn says_nothing(arguments: &[OscType]) -> bool {
    matches!(arguments, [] | [OscType::Nil] | [OscType::Inf])
}

/// The point `message` of a stream is of: its device, and its first argument, which an End may give as
/// an Int and a value as a Float. None for what no stream sent, and where nothing names one.
fn point_of(source: Source, message: &OscMessage) -> Option<u64> {
    let Source::Generator { device, .. } = source else {
        return None;
    };
    let mut hasher = DefaultHasher::new();
    device.hash(&mut hasher);
    let number = match message.args.first()? {
        OscType::Int(value) => f64::from(*value),
        OscType::Long(value) => *value as f64,
        OscType::Float(value) => f64::from(*value),
        OscType::Double(value) => *value,
        name => {
            hash_argument(name, &mut hasher);
            return Some(hasher.finish());
        }
    };
    // 0 and -0 are one number.
    (number + 0.0).to_bits().hash(&mut hasher);
    Some(hasher.finish())
}

/// The key of `message`: its address and its first `arguments` arguments. Two keys that share a hash
/// are told apart by the message itself (`same_message`), and then neither is ever a repeat.
fn key_of(message: &OscMessage, arguments: usize) -> u64 {
    let mut hasher = DefaultHasher::new();
    message.addr.hash(&mut hasher);
    for argument in message.args.iter().take(arguments) {
        hash_argument(argument, &mut hasher);
    }
    hasher.finish()
}

fn hash_argument(argument: &OscType, hasher: &mut impl Hasher) {
    std::mem::discriminant(argument).hash(hasher);
    match argument {
        OscType::Int(value) => value.hash(hasher),
        OscType::Long(value) => value.hash(hasher),
        OscType::Float(value) => value.to_bits().hash(hasher),
        OscType::Double(value) => value.to_bits().hash(hasher),
        OscType::String(value) => value.hash(hasher),
        OscType::Char(value) => value.hash(hasher),
        OscType::Bool(value) => value.hash(hasher),
        OscType::Blob(value) => value.hash(hasher),
        // No id is one of the rest: they share a hash, and so are never taken for repeats.
        _ => {}
    }
}

fn same_message(a: &OscMessage, b: &OscMessage) -> bool {
    a.addr == b.addr && same_arguments(&a.args, &b.args)
}

fn same_arguments(a: &[OscType], b: &[OscType]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_bytes(a, b))
}

/// Whether two arguments leave as the same bytes: `==`, but for the numbers it calls equal that
/// aren't the same (0 and -0), and the one it calls different that is (NaN).
fn same_bytes(a: &OscType, b: &OscType) -> bool {
    match (a, b) {
        (OscType::Float(a), OscType::Float(b)) => a.to_bits() == b.to_bits(),
        (OscType::Double(a), OscType::Double(b)) => a.to_bits() == b.to_bits(),
        (OscType::Array(a), OscType::Array(b)) => same_arguments(&a.content, &b.content),
        _ => a == b,
    }
}

#[cfg(test)]
mod sim_tests;
#[cfg(test)]
mod tests;
