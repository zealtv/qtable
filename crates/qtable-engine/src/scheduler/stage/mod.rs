//! The stage: the one place every message passes on its way out, just before it is packed and
//! sent, where the processors in the chains act on it (decided 2026-12-29).
//!
//! Three producers build messages, and each calls `Passage::pass` where it has one unpacked: a
//! frame's parameter values (`output_stage::stage::Stage::frame`, after change-only, Threshold and
//! Budget; an envelope's exact jump goes this way too), a hit (`OutputStages::event`, before Bundle
//! holds it), and a generator's stream (`Streams::next_packet`, before the message has its place in
//! a packet). Track delay, mute and routes are settled before a message exists, so the stage acts
//! after them, once for each Output. Messages pass in the order they leave, but for one case: under
//! Bundle a hit passes when Bundle takes hold of it, so a value that a setter line between two hits
//! of one instant makes due passes between them and leaves ahead of both.
//!
//! A message from device *d* on track *t*, leaving by Output *o*, passes the processors to the
//! right of *d* in *t*'s chain (all of them for a clip's own message, which enters at the left),
//! then each enclosing Group's, the inner Group's first, then Main's, then *o*'s, unless *o* is
//! Main. The lists are worked out when the project changes, off the scheduler's thread for an
//! engine edit, never per message. Whether a processor is on is read at the message's own beat, as a
//! source's Device On is; one the set didn't hold at that beat is off. The last messages of a stream
//! whose device or track went keep the way out they had (`Leaving`).
//!
//! **With no processor in the set there is no passage**: each producer pays one test, and the same
//! bytes leave at the same instants (`same_sends_tests` holds this).
//!
//! A processor may let a message go on, change it, put several in its place or drop it: `pass` takes
//! the message and adds what comes out of the last processor to the caller's list, in order
//! (`replace_each` is how a step does it). Every caller packs only what came out, so any size and any
//! number will do, none included, and all of it keeps the source, kind and mark the message came
//! with:
//!
//! - A dropped value still counts as sent to its slot, and its Budget token isn't handed back. A
//!   frame, a hit or a stream's packet with nothing left in it sends nothing and moves no meter.
//! - What a processor adds takes a Budget token as a hit does: it goes, and the bucket may run into
//!   debt.
//! - What was one message shares a datagram under Bundle, where one can hold it all (`bundle::pack`).
//! - A stream's packet is filled from what passed. What no longer fits waits at the front of its
//!   route (`streams::route::Passed`) for the next packet. It is on its way, as a built frame's
//!   packets are, so a mute doesn't call it back.
//!
//! **What a processor sends later** waits in its Output's `Passage` (`Owed`) as the key it is remembered
//! under, and joins that Output's frames, at most `SAID_A_FRAME` in each, after the slots' own values
//! and ranked behind them under a Budget. What leaves is the value remembered as the frame is built, so a
//! newer one is never pulled back. `Stage::plan` counts the queue, so an Output that only hits or streams
//! reach has frames for it too. Send All fills it. What is owed waits for room under a Budget.
//!
//! Resend's copies join the same frames, ahead of what is owed, and count towards the same number, of
//! which one in `OWED_EVERY` stays for what is owed while something is. They rank as repeats: one the
//! Budget has no room for is skipped, as a refused Refresh is. Each Delivery's memory knows when its next
//! is due (`delivery::Memory::next_copy`). Under a Budget both leave what each stream's next tick will
//! need (`budget::StreamTicks`), since a tick goes whole or not at all.
//!
//! **Neither gets past a mute** (decided 2026-12-29). A message that comes by was let out before it was built;
//! what a processor says of its own is checked by the same rule here (`Chains::may_send`): the source's
//! own Activator, its Groups', Solo, its route, and the Output's own; and its device must still stand in
//! its chain, and be on at that beat. Send All leaves out what may not leave as it is pressed, and an edit
//! that closes a way or takes the device out drops the copies and the values waiting for it, so opening
//! it again brings none of them back. What is remembered stays: it is what the receiver last heard.
//!
//! **Memory** belongs to a processor and an Output, so a Delivery's (`delivery::Memory`) lives in
//! the Output's `Passage`. An edit carries it by device id (`Passage::keep`), stops and starts leave
//! it alone, and it is forgotten when the device is off as a message comes by, when the Output's host,
//! port or resolved address changes, and when the Delivery stands in another place than before
//! (`Placed::moved`): what went by it there it never saw. After a failed send it stays but settles no
//! repeat (`Passage::doubt`). An edit that changes where values go leaves it alone too: each finds its
//! new address when it is next to be said (`follow`). A device's record of what reached it
//! (`sent::SentLog`) is one for all Outputs: a Monitor shows it, and a Delivery's pick and foot line read
//! it.
mod delivery;
mod follow;
mod remap;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use rosc::OscMessage;

use super::delay;
use super::parameter_controls::SourceControls;
use super::values::InForce;
use super::values::Values;
use crate::model::{
    Ancestor, DeliveryParameter, Device, DeviceId, DeviceKind, DeviceRef, FieldDef, ParameterKey,
    ParameterRef, ParticleForm, Project, Track, TrackId,
};
use crate::sent::{MessageKind, PlaceTap, SentMessage};
use crate::source::Source;
use follow::{ByVariables, Goes, Origin, past_remap};

/// What rides with a message through the stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Mark {
    /// What first sent it. A processor never changes this.
    pub source: Source,
    /// A value (a parameter's, a stream output of class Value) or a hit (a clip's, a Triggers
    /// row's, a hand's press, a stream output of class Event).
    pub kind: MessageKind,
    /// Said again on purpose: a Refresh, Play's resend, or the resend after a receiver's host, port
    /// or address changed. A processor that drops repeats lets these pass. Every Frame isn't
    /// marked: that stream is the message itself. A Monitor shows every message alike.
    pub again: bool,
    /// A stream's End (`StreamOutput::ends`): what it names has left the receiver.
    pub ends: bool,
}

/// What a processor does with a message that reaches it, with the settings that say how. What an
/// envelope, a mapping or a hand moves isn't here: a value-only edit leaves the chains as they are, so
/// those are read at each message's beat (`Processor::value`).
#[derive(Clone, Debug, PartialEq)]
enum Step {
    /// A Monitor: keep a copy.
    Record,
    /// A Delivery: drop what repeats.
    Deliver(Arc<delivery::Settings>),
    /// A Remap: change its numbers, and send them where they go.
    Remap(Arc<remap::Settings>),
    /// Test only: what a test has its Probe do (`scripted`).
    #[cfg(test)]
    Scripted,
}

impl Step {
    /// What `device` of `track` does in the stage; None for a kind that only sends messages of its own.
    fn of(track: &Track, device: &Device) -> Option<Self> {
        match &device.kind {
            DeviceKind::Monitor(_) => Some(Self::Record),
            DeviceKind::Remap(remap) => remap::Settings::of(remap, track, device.id)
                .map(|settings| Self::Remap(Arc::new(settings))),
            DeviceKind::Delivery(delivery) => {
                Some(Self::Deliver(Arc::new(delivery::Settings::of(delivery))))
            }
            #[cfg(test)]
            DeviceKind::Probe(_) if scripted::is_set() => Some(Self::Scripted),
            _ => None,
        }
    }
}

/// One processor in a chain.
#[derive(Clone, Debug, PartialEq)]
struct Processor {
    track: TrackId,
    device: DeviceId,
    step: Step,
    /// The parameters its step reads at each message's beat, named here once.
    parameters: Arc<[ParameterRef]>,
}

fn processor(track: &Track, device: &Device) -> Option<Processor> {
    let step = Step::of(track, device)?;
    let keys: Vec<ParameterKey> = match &step {
        Step::Deliver(_) => (DeliveryParameter::ALL.iter())
            .map(|parameter| ParameterKey(parameter.key().into()))
            .collect(),
        Step::Remap(settings) => settings.parameters().collect(),
        _ => Vec::new(),
    };
    let parameters = keys.into_iter().map(|key| ParameterRef {
        track: track.id,
        device: DeviceRef::Chain(device.id),
        key,
    });
    Some(Processor {
        track: track.id,
        device: device.id,
        step,
        parameters: parameters.collect(),
    })
}

impl Processor {
    /// The value in force at `beat` for the `index`th of its parameters: what sets it where
    /// automation indexes it, else what `stored` reads from the device as the set held it then. None
    /// where no set held it. Allocates nothing.
    fn value(
        &self,
        index: usize,
        beat: Instant,
        values: &Values,
        stored: impl Fn(&DeviceKind) -> Option<f64>,
    ) -> Option<f64> {
        let mut set = [0.0; FieldDef::MAX_ARGUMENTS];
        match values.in_force(&self.parameters[index], beat, &mut set) {
            InForce::Indexed(_) => Some(set[0]),
            InForce::Stored(project) => {
                stored(&project.track(self.track)?.device(self.device)?.kind)
            }
            InForce::Unknown => None,
        }
    }

    /// A Delivery's values at `beat`.
    fn live(&self, beat: Instant, values: &Values) -> delivery::Live {
        delivery::Live::of(|parameter| {
            let stored = |kind: &DeviceKind| match kind {
                DeviceKind::Delivery(delivery) => Some(delivery.value(parameter)),
                _ => None,
            };
            self.value(parameter.index(), beat, values, stored)
                .unwrap_or_else(|| parameter.spec().default)
        })
    }
}

fn processors(track: &Track) -> impl Iterator<Item = Processor> + '_ {
    track
        .devices
        .iter()
        .filter_map(|device| processor(track, device))
}

/// The way out of one track, up to and including Main's chain.
#[derive(Debug, Default)]
struct Strip {
    /// Its delay with its Groups' and Main's, before the Output's latency.
    delay_ms: f64,
    /// Its chain's processors from the left, then its Groups', the inner first, then Main's.
    processors: Vec<Processor>,
    /// Where in `processors` each of its devices' messages enter: past those at or left of the
    /// device.
    enters: Vec<(DeviceId, usize)>,
}

impl Strip {
    fn of(project: &Project, track: &Track) -> Self {
        let mut strip = Self {
            delay_ms: project.effective_delay_ms(track.id),
            ..Self::default()
        };
        for device in &track.devices {
            strip.processors.extend(processor(track, device));
            strip.enters.push((device.id, strip.processors.len()));
        }
        for ancestor in project.ancestors(track.id) {
            let (Ancestor::Group(above) | Ancestor::Main(above)) = ancestor;
            strip.processors.extend(processors(above));
        }
        strip
    }

    /// What a message of `device` passes: everything, for a clip's own message (None) and for a
    /// device the chain no longer holds.
    fn from(&self, device: Option<DeviceId>) -> &[Processor] {
        let enters = device.and_then(|device| {
            let mut places = self.enters.iter();
            places.find(|(held, _)| *held == device)
        });
        &self.processors[enters.map_or(0, |(_, at)| *at)..]
    }
}

/// Every track's way out and every Output's own processors, shared by the Outputs' passages. Worked
/// out with the send controls and carried with them (`parameter_controls::Controls`): on the engine's
/// thread for an engine edit, and freed on the reaper's.
#[derive(Debug)]
pub(super) struct Chains {
    strips: HashMap<TrackId, Strip>,
    /// The way of a message no track in the set stands behind: Main's chain.
    main: Strip,
    outs: Vec<Out>,
    /// The Outputs that what each track sends may leave by now (`Project::open_outputs`), an Output's and
    /// Main's own among them. A message that comes by has been let out already; what a processor says of
    /// its own hasn't.
    open: HashMap<TrackId, Vec<TrackId>>,
    /// Every device that stands in a track's chain, and whether its stream says all its points in one
    /// message (the Frame form of a Particles).
    devices: HashMap<(TrackId, DeviceId), bool>,
    /// Every Delivery, by which an edit tells what its memory may keep.
    deliveries: Vec<Placed>,
    /// Which edition of the ways this is: a value that came by another may go elsewhere now (`follow`).
    way: u64,
    /// Where each source's values go; None without a Delivery to remember them.
    goes: Option<Goes>,
}

/// A Delivery where it stands.
#[derive(Debug)]
struct Placed {
    device: DeviceId,
    settings: Arc<delivery::Settings>,
    track: TrackId,
    /// The devices left of it in its chain, and those right of it.
    before: Vec<DeviceId>,
    after: Vec<DeviceId>,
    /// The tracks whose way out it stands in.
    passed_by: HashSet<TrackId>,
}

impl Placed {
    /// Every Delivery in `track`'s chain.
    fn in_chain<'a>(
        track: &'a Track,
        strips: &'a HashMap<TrackId, Strip>,
    ) -> impl Iterator<Item = Self> + 'a {
        let ids = |devices: &[Device]| devices.iter().map(|device| device.id).collect();
        (track.devices.iter().enumerate()).filter_map(move |(at, device)| {
            let DeviceKind::Delivery(delivery) = &device.kind else {
                return None;
            };
            let stands_in = |strip: &Strip| {
                let mut way = strip.processors.iter();
                way.any(|processor| processor.device == device.id)
            };
            let passed_by = strips.iter().filter(|(_, strip)| stands_in(strip));
            Some(Self {
                device: device.id,
                settings: Arc::new(delivery::Settings::of(delivery)),
                track: track.id,
                before: ids(&track.devices[..at]),
                after: ids(&track.devices[at + 1..]),
                passed_by: passed_by.map(|(track, _)| *track).collect(),
            })
        })
    }

    /// Whether the edit from `old` to `new`, whose Delivery `self` and `now` are, has moved it: to
    /// another track, past another device in its chain, or into or out of the way of a track that both
    /// hold (the track went into a Group, or came out of one). What comes or goes around it moves nothing.
    fn moved(&self, old: &Chains, now: &Self, new: &Chains) -> bool {
        let crossed = |was: &[DeviceId], is: &[DeviceId]| was.iter().any(|id| is.contains(id));
        let changed = |from: &Self, to: &Self, held: &Chains| {
            let mut gone = from.passed_by.difference(&to.passed_by);
            gone.any(|track| held.strips.contains_key(track))
        };
        self.track != now.track
            || crossed(&self.before, &now.after)
            || crossed(&self.after, &now.before)
            || changed(self, now, new)
            || changed(now, self, old)
    }
}

fn says_all_at_once(kind: &DeviceKind) -> bool {
    matches!(kind, DeviceKind::Particles(device) if device.settings.form == ParticleForm::Frame)
}

/// The end of the way, at one Output.
#[derive(Debug)]
struct Out {
    output: TrackId,
    /// Its own processors, last; none for Main, whose chain every strip ends in.
    processors: Vec<Processor>,
    latency_ms: f64,
    /// Its own Activator is on.
    accepts: bool,
}

impl Chains {
    /// The project's chains, with its send controls `sources`; None where no chain holds a processor.
    /// `before` are those the edit replaces.
    pub fn of(
        project: &Project,
        sources: &[SourceControls],
        before: Option<&Arc<Self>>,
    ) -> Option<Arc<Self>> {
        let tracks = || {
            let tracks = project.tracks.iter().chain(&project.outputs);
            tracks.chain([&project.main])
        };
        tracks().find(|track| processors(track).next().is_some())?;
        #[cfg(test)]
        built::note();
        let strips = project.tracks.iter();
        let strips: HashMap<_, _> = strips
            .map(|track| (track.id, Strip::of(project, track)))
            .collect();
        let deliveries = tracks().flat_map(|track| Placed::in_chain(track, &strips));
        let deliveries: Vec<_> = deliveries.collect();
        let goes = (!deliveries.is_empty()).then(|| {
            let before = before.and_then(|before| before.goes.as_ref());
            Goes::of(project, sources, before)
        });
        let mut chains = Self {
            strips,
            main: Strip {
                delay_ms: project.effective_delay_ms(project.main.id),
                processors: processors(&project.main).collect(),
                enters: Vec::new(),
            },
            outs: project
                .configured_destinations()
                .map(|output| Out {
                    output: output.id,
                    processors: processors(output)
                        .filter(|_| output.id != project.main.id)
                        .collect(),
                    latency_ms: project.output_latency_ms(output.id),
                    accepts: output.accepts_sends(),
                })
                .collect(),
            open: tracks()
                .map(|track| {
                    let outputs = project.open_outputs(track.id);
                    let outputs = outputs.into_iter().map(|output| output.id);
                    (track.id, outputs.collect())
                })
                .collect(),
            devices: tracks()
                .flat_map(|track| {
                    let devices = track.devices.iter();
                    devices.map(|device| ((track.id, device.id), says_all_at_once(&device.kind)))
                })
                .collect(),
            deliveries,
            way: 0,
            goes,
        };
        chains.number(before.map(|before| &**before));
        Some(Arc::new(chains))
    }

    fn delivery(&self, device: DeviceId) -> Option<&Placed> {
        self.deliveries.iter().find(|held| held.device == device)
    }

    /// Whether what `source` sends may leave by the Output at `out` now, by the rule its slots, its
    /// streams and its clips' hits go by, but for its Device On, which depends on the beat (`standing`).
    /// A track or a device that has gone may not.
    fn may_send(&self, source: Source, out: usize) -> bool {
        let out = &self.outs[out];
        source.track().map_or(out.accepts, |track| {
            let open = self.open.get(&track);
            let device = source.device();
            open.is_some_and(|outputs| outputs.contains(&out.output))
                && device.is_none_or(|device| self.devices.contains_key(&(track, device)))
        })
    }

    /// Whether the device of `source` says all its points in one message.
    fn says_all_at_once(&self, source: Source) -> bool {
        let device = source.track().zip(source.device());
        device.is_some_and(|device| self.devices.get(&device) == Some(&true))
    }

    fn strip(&self, track: Option<TrackId>) -> &Strip {
        track
            .and_then(|track| self.strips.get(&track))
            .unwrap_or(&self.main)
    }
}

/// The way out as it stood when a stream's device or track went: its last messages leave as its
/// first did, past the same processors, each on or off as it was then. Shares what it holds, so
/// taking one allocates nothing.
#[derive(Clone)]
pub(super) struct Leaving {
    /// None where no chain held a processor then.
    pub chains: Option<Arc<Chains>>,
    pub values: Arc<Values>,
    pub at: Instant,
}

/// What each Delivery remembers of one Output, by device id.
#[derive(Debug, Default)]
pub(super) struct Memories(Vec<(DeviceId, delivery::Memory)>);

impl Memories {
    fn of(&mut self, device: DeviceId) -> &mut delivery::Memory {
        let held = self.0.iter().position(|(id, _)| *id == device);
        let index = held.unwrap_or_else(|| {
            self.0.push((device, delivery::Memory::default()));
            self.0.len() - 1
        });
        &mut self.0[index].1
    }

    fn forget(&mut self, device: DeviceId) {
        if let Some((_, memory)) = self.0.iter_mut().find(|(id, _)| *id == device) {
            memory.forget();
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The most of their own that processors say in one frame, copies and what is owed together, so that
/// thousands at once neither hold the scheduler's thread nor fill a frame.
pub(super) const SAID_A_FRAME: usize = 256;

/// The most values that a frame sends through the ways again to find where they go after an edit. The
/// others wait for the next.
pub(super) const FOLLOWED_A_FRAME: usize = 256;

/// While something is owed, every so-manieth of those is one of it, so that copies, which come first, never
/// keep Send All waiting for good.
pub(super) const OWED_EVERY: usize = 4;

/// A value to say again in a frame to come: what `device` remembers at `key` by then.
#[derive(Clone, Copy, Debug)]
pub(super) struct Owed {
    device: DeviceId,
    key: u64,
}

/// The stage as one Output's messages meet it. But for its Deliveries' memories it holds only what
/// others share, so an edit replaces one without allocating, and frees nothing: what a memory gives
/// up goes to the caller.
#[derive(Debug)]
pub(super) struct Passage {
    chains: Arc<Chains>,
    output: TrackId,
    /// Its place in `Chains::outs`.
    out: usize,
    /// Where the records of what reached each device go; None in a rig that has no reader.
    places: Option<PlaceTap>,
    memories: Memories,
    owed: VecDeque<Owed>,
    /// When the oldest of `owed` came.
    owed_since: Option<Instant>,
    /// How the message that passes now came, kept between messages for its room.
    origin: Origin,
    /// How many more values this frame may follow (`FOLLOWED_A_FRAME`).
    follows: usize,
}

impl Passage {
    /// The passage of `output`'s messages; None where no chain has a processor (or `chains` don't
    /// know the Output).
    pub fn of(
        chains: Option<&Arc<Chains>>,
        output: TrackId,
        places: Option<&PlaceTap>,
    ) -> Option<Self> {
        let chains = chains?;
        Some(Self {
            chains: Arc::clone(chains),
            output,
            out: chains.outs.iter().position(|out| out.output == output)?,
            places: places.cloned(),
            memories: Memories::default(),
            owed: VecDeque::new(),
            owed_since: None,
            origin: Origin::default(),
            follows: 0,
        })
    }

    /// Take over what the Deliveries of `old` remember, as far as their settings still hold it, and what
    /// they still have to say, as far as its sources may still send here: a track muted for a moment
    /// must not be heard of afterwards. One that has moved starts again knowing nothing. Gives back the memories of those that have gone, to be freed
    /// elsewhere.
    pub fn keep(&mut self, old: Self) -> Memories {
        let mut gone = Memories::default();
        for (device, mut memory) in old.memories.0 {
            match (old.chains.delivery(device), self.chains.delivery(device)) {
                (Some(before), Some(now)) => {
                    memory.follow(&before.settings, &now.settings);
                    if before.moved(&old.chains, now, &self.chains) {
                        memory.forget();
                    }
                    memory.end_copies(|source| self.chains.may_send(source, self.out));
                    self.memories.0.push((device, memory));
                }
                _ => gone.0.push((device, memory)),
            }
        }
        self.owed = old.owed;
        self.owed.retain(|owed| {
            let mut memories = self.memories.0.iter();
            let memory = memories.find(|(id, _)| *id == owed.device);
            let value = memory.and_then(|(_, memory)| memory.waits_at(owed.key));
            value.is_some_and(|value| self.chains.may_send(value.source, self.out))
        });
        self.owed_since = old.owed_since.filter(|_| !self.owed.is_empty());
        gone
    }

    /// Owe every value `device` remembers here whose source may send here now, once each however often
    /// it is asked: in the order they were first met, or, where an edit may have moved some, the newest
    /// first, so that of two that go to one address now it is the newer that is said there.
    pub fn owe_all(&mut self, device: DeviceId, now: Instant, values: &Values) {
        self.owed.retain(|owed| owed.device != device);
        for (id, memory) in &mut self.memories.0 {
            if *id == device {
                memory.tidy();
            }
        }
        let memory = self.memories.0.iter().find(|(id, _)| *id == device);
        if let Some((_, memory)) = memory {
            let mut settled = true;
            let mut keys = Vec::new();
            for value in memory.values() {
                if self.chains.may_send(value.source, self.out) {
                    let beat = self.beat(value.source, now);
                    settled = settled && self.settled(value.origin, beat, values);
                    keys.push((value.met, value.key));
                }
            }
            if !settled {
                keys.sort_unstable_by_key(|(met, _)| std::cmp::Reverse(*met));
            }
            let keys = keys.into_iter();
            self.owed.extend(keys.map(|(_, key)| Owed { device, key }));
        }
        self.owed_since = (!self.owed.is_empty()).then(|| self.owed_since.unwrap_or(now));
    }

    /// Its receiver is another one now, though the project names the same: forget what it was told.
    pub fn forget(&mut self) {
        for (_, memory) in &mut self.memories.0 {
            memory.forget();
        }
    }

    /// Something that passed never left, so none of its Deliveries can tell what the receiver holds.
    pub fn doubt(&mut self) {
        for (_, memory) in &mut self.memories.0 {
            memory.doubt();
        }
    }

    /// A frame begins: it may follow so many values.
    pub fn begin_frame(&mut self) {
        self.follows = FOLLOWED_A_FRAME;
    }

    /// Whether this frame may still say something of what is owed.
    pub fn owes(&self) -> bool {
        self.owed_since.is_some() && self.follows > 0
    }

    /// When it next has something to say of its own, owed or a copy; None while it hasn't. A copy may
    /// turn out to be due later, never sooner.
    pub fn says_from(&self) -> Option<Instant> {
        let copies = self.memories.0.iter();
        let copies = copies.filter_map(|(_, memory)| memory.next_copy());
        copies.chain(self.owed_since).min()
    }

    /// The next copy due by `at`, for `say` or, where the Budget has no room for it, for nothing: its
    /// turn is over, and the next comes a Gap after `now`.
    pub fn take_copy(&mut self, at: Instant, now: Instant, values: &Values) -> Option<Owed> {
        for index in 0..self.memories.0.len() {
            while self.follows > 0
                && let (device, memory) = &mut self.memories.0[index]
                && let Some(key) = memory.take_copy(at)
            {
                let device = *device;
                let source = memory.value(key).map(|value| value.source);
                if source.is_none_or(|source| !self.still_goes(index, key, source, at, values)) {
                    self.memories.0[index].1.copied(key, now, None);
                    continue;
                }
                let resend = source.and_then(|source| {
                    let beat = self.beat(source, at);
                    let processor = self.standing(source, device, beat, values)?;
                    processor.live(beat, values).resend
                });
                self.memories.0[index].1.copied(key, now, resend);
                if resend.is_some() {
                    return Some(Owed { device, key });
                }
            }
        }
        None
    }

    /// Whether the value a copy repeats, at `key` in the memory at `index`, still goes to the address it
    /// was said at. A copy says again what was said there, so one whose value has moved is no copy.
    fn still_goes(
        &mut self,
        index: usize,
        key: u64,
        source: Source,
        at: Instant,
        values: &Values,
    ) -> bool {
        let beat = self.beat(source, at);
        let (device, memory) = &self.memories.0[index];
        let Some(value) = memory.value(key) else {
            return false;
        };
        if self.settled(value.origin, beat, values) {
            return true;
        }
        let goes = self.goes_now(*device, &value, beat, values);
        let stays = goes.filter(|(to, now)| value.stands_among(to, now));
        self.follows -= 1;
        stays.is_some_and(|(_, now)| self.memories.0[index].1.stays(key, now))
    }

    /// Say the next of what is owed, in the frame of `at`: what comes out of the processors after the
    /// device that owed it is added to `out`. Gives the source of it all, and None once nothing is owed
    /// or this frame has followed enough of it. A value forgotten since, or whose device is off now, is
    /// passed over.
    pub fn say_owed(
        &mut self,
        at: Instant,
        now: Instant,
        values: &Values,
        out: &mut Vec<OscMessage>,
    ) -> Option<Source> {
        while self.follows > 0
            && let Some(owed) = self.owed.pop_front()
        {
            let mut said = None;
            for key in self.follow(owed, at, values) {
                let owed = Owed { key, ..owed };
                if let Some(source) = self.say(owed, at, now, values, out) {
                    let beat = self.beat(source, at);
                    self.memories.of(owed.device).said(key, beat);
                    said = Some(source);
                }
            }
            if said.is_some() {
                if self.owed.is_empty() {
                    self.owed_since = None;
                }
                return said;
            }
        }
        if self.owed.is_empty() {
            self.owed_since = None;
        }
        None
    }

    /// The keys at which what is owed is to be said, in the frame of `at`: its own, or after an edit
    /// those it goes to now, where it is remembered from here on. None where the set no longer sends it,
    /// or something newer has been said there.
    fn follow(&mut self, owed: Owed, at: Instant, values: &Values) -> Vec<u64> {
        let Owed { device, key } = owed;
        let found = self.memories.0.iter().position(|(id, _)| *id == device);
        let Some(index) = found else {
            return Vec::new();
        };
        let memory = &self.memories.0[index].1;
        let Some(value) = memory.waits_at(key) else {
            return Vec::new();
        };
        let source = value.source;
        let beat = self.beat(source, at);
        // Nothing moves for a value that isn't said.
        if self.standing(source, device, beat, values).is_none() {
            return Vec::new();
        }
        if self.settled(value.origin, beat, values) && !memory.is_displaced(key) {
            return vec![key];
        }
        let goes = self.goes_now(device, &value, beat, values);
        let stays = (goes.as_ref()).is_some_and(|(to, now)| value.stands_among(to, now));
        self.follows -= 1;
        let memory = &mut self.memories.0[index].1;
        match (goes, self.chains.delivery(device)) {
            (Some((_, now)), _) if stays => Vec::from_iter(memory.stays(key, now).then_some(key)),
            (Some((to, now)), Some(placed)) => memory.moved(key, to, &now, &placed.settings),
            _ => {
                memory.drop_displaced(key);
                Vec::new()
            }
        }
    }

    /// Say `owed` in the frame of `at`, past the processors after its device. Gives its source, and
    /// None where the value has gone or the device is off.
    pub fn say(
        &mut self,
        Owed { device, key }: Owed,
        at: Instant,
        now: Instant,
        values: &Values,
        out: &mut Vec<OscMessage>,
    ) -> Option<Source> {
        let mut memories = self.memories.0.iter();
        let (_, memory) = memories.find(|(id, _)| *id == device)?;
        let value = memory.value(key)?;
        let source = value.source;
        let beat = self.beat(source, at);
        self.standing(source, device, beat, values)?;
        let message = value.message.clone();
        let mut origin = std::mem::take(&mut self.origin);
        origin.clone_from(value.origin);
        let mark = Mark {
            source,
            kind: MessageKind::Parameter,
            again: true,
            ends: false,
        };
        if let Some(places) = &self.places {
            places.said(device, now);
        }
        self.pass_from(
            Some(device),
            message,
            mark,
            &mut origin,
            beat,
            now,
            values,
            out,
        );
        self.origin = origin;
        Some(source)
    }

    /// `device` where it stands, on, at `beat` in the way of `source`'s messages, while those may leave
    /// here and what sends them is on too. One that no longer stands there has nothing to say of them.
    fn standing(
        &self,
        source: Source,
        device: DeviceId,
        beat: Instant,
        values: &Values,
    ) -> Option<&Processor> {
        let mut sender = source.track().zip(source.device()).into_iter();
        if !self.chains.may_send(source, self.out)
            || !sender.all(|(track, device)| values.device_on(track, device, beat, 0.0))
        {
            return None;
        }
        let strip = self.chains.strip(source.track());
        let last = &self.chains.outs[self.out].processors;
        let mut way = strip.from(source.device()).iter().chain(last);
        way.find(|processor| processor.device == device)
            .filter(|processor| values.processor_on(processor.track, device, beat))
    }

    /// What its Deliveries remember, taken out: for a message that goes another way to the same
    /// Output (`Leaving`), and for freeing it.
    pub fn take_memories(&mut self) -> Memories {
        std::mem::take(&mut self.memories)
    }

    pub fn set_memories(&mut self, memories: Memories) {
        self.memories = memories;
    }

    /// Send the records of what reached each device to `places` from now on.
    pub fn record_to(&mut self, places: PlaceTap) {
        self.places = Some(places);
    }

    /// The beat of a message of `source` due here at `at`: that instant less the way's delays.
    pub fn beat(&self, source: Source, at: Instant) -> Instant {
        let delay_ms =
            self.chains.strip(source.track()).delay_ms + self.chains.outs[self.out].latency_ms;
        delay::shift(at, -delay_ms).unwrap_or(at)
    }

    /// Take `message` past every processor on its way, in order, and add what comes out to `out`:
    /// the message, changed or not, several in its place, or nothing. `route` gives the variables that
    /// made its address, if any did; `beat` is the musical instant it belongs to, where each Device On is
    /// read; `now` is the pass that sends it.
    #[allow(clippy::too_many_arguments)]
    pub fn pass(
        &mut self,
        message: OscMessage,
        mark: Mark,
        route: ByVariables,
        beat: Instant,
        now: Instant,
        values: &Values,
        out: &mut Vec<OscMessage>,
    ) {
        #[cfg(test)]
        seen::note(self.output, &message, mark, beat);
        let mut origin = std::mem::take(&mut self.origin);
        origin.begin(self.chains.way, route);
        self.pass_from(None, message, mark, &mut origin, beat, now, values, out);
        self.origin = origin;
    }

    /// `pass`, past only those processors that stand after `said_by` where that is a processor on the
    /// way: what it says itself has been past it and all before it.
    #[allow(clippy::too_many_arguments)]
    fn pass_from(
        &mut self,
        said_by: Option<DeviceId>,
        message: OscMessage,
        mark: Mark,
        origin: &mut Origin,
        beat: Instant,
        now: Instant,
        values: &Values,
        out: &mut Vec<OscMessage>,
    ) {
        let first = out.len();
        // Only a value is said again, and only by a Delivery.
        let follows = self.chains.goes.is_some() && mark.kind == MessageKind::Parameter;
        out.push(message);
        let (output, places) = (self.output, &self.places);
        // `message` reached `device`, which made `came_out` of it.
        let record = |device: DeviceId, message: &OscMessage, came_out: usize| {
            if let Some(places) = places {
                let sent = SentMessage {
                    at: now,
                    output,
                    track: mark.source.track(),
                    source: mark.source,
                    kind: mark.kind,
                    address: message.addr.clone(),
                    args: message.args.clone(),
                };
                places.record(device, sent, came_out);
            }
        };
        let strip = self.chains.strip(mark.source.track());
        let last = &self.chains.outs[self.out].processors;
        let way = strip.from(mark.source.device()).iter().chain(last);
        let before =
            |processor: &&Processor| said_by.is_some_and(|device| processor.device != device);
        for processor in way.skip_while(before).skip(usize::from(said_by.is_some())) {
            let on = values.processor_on(processor.track, processor.device, beat);
            if let Step::Remap(settings) = &processor.step
                && (on || follows)
            {
                let origin = follows.then_some(&mut *origin);
                let remap = (processor, settings);
                past_remap(
                    origin,
                    remap,
                    on,
                    None,
                    (beat, values),
                    out,
                    first,
                    |message| {
                        record(processor.device, message, 1);
                    },
                );
            }
            if !on {
                // What goes by unseen would make its memory wrong when it comes back on.
                if let Step::Deliver(_) = processor.step {
                    self.memories.forget(processor.device);
                }
                continue;
            }
            match &processor.step {
                Step::Record => {
                    for message in &out[first..] {
                        record(processor.device, message, 1);
                    }
                }
                // Passed above, on or off.
                Step::Remap(_) => {}
                Step::Deliver(_) if mark.ends => {
                    let whole = self.chains.says_all_at_once(mark.source);
                    let memory = self.memories.of(processor.device);
                    for message in &out[first..] {
                        memory.end(mark.source, message, whole);
                        record(processor.device, message, 1);
                    }
                }
                Step::Deliver(settings) => {
                    let live = processor.live(beat, values);
                    let memory = self.memories.of(processor.device);
                    replace_each(out, first, |message, out| {
                        let times = (beat, now);
                        let goes_on = memory.admits(&message, mark, times, settings, live, origin);
                        record(processor.device, &message, usize::from(goes_on));
                        if goes_on {
                            out.push(message);
                        }
                    });
                }
                #[cfg(test)]
                Step::Scripted => {
                    replace_each(out, first, |message, out| {
                        scripted::run(processor.device, message, out);
                    });
                }
            }
            if out.len() == first {
                return;
            }
        }
    }
}

/// Put what `act` makes of each message of `messages` from `first` on in its place, in order: `act`
/// adds the message to the list it is given to let it go on, others to add them, and nothing to drop
/// it. Allocates nothing beyond the list's own room.
fn replace_each(
    messages: &mut Vec<OscMessage>,
    first: usize,
    mut act: impl FnMut(OscMessage, &mut Vec<OscMessage>),
) {
    let end = messages.len();
    for index in first..end {
        let empty = OscMessage {
            addr: String::new(),
            args: Vec::new(),
        };
        let message = std::mem::replace(&mut messages[index], empty);
        act(message, messages);
    }
    messages.drain(first..end);
}

/// Test only: what this thread's tests have a Probe do to a message, to show that each producer takes
/// whatever a processor makes of one. With no script a Probe is no processor.
#[cfg(test)]
pub(super) mod scripted {
    use super::*;
    use std::cell::RefCell;

    type Script = Box<dyn FnMut(DeviceId, OscMessage, &mut Vec<OscMessage>)>;

    thread_local! {
        static SCRIPT: RefCell<Option<Script>> = const { RefCell::new(None) };
    }

    /// Have every Probe in a chain worked out from now on do `script`.
    pub fn set(script: impl FnMut(DeviceId, OscMessage, &mut Vec<OscMessage>) + 'static) {
        SCRIPT.set(Some(Box::new(script)));
    }

    pub fn is_set() -> bool {
        SCRIPT.with_borrow(Option::is_some)
    }

    pub fn run(device: DeviceId, message: OscMessage, out: &mut Vec<OscMessage>) {
        SCRIPT.with_borrow_mut(|script| match script {
            Some(script) => script(device, message, out),
            None => out.push(message),
        });
    }
}

/// Test only: how often this thread has worked out a project's chains.
#[cfg(test)]
pub(super) mod built {
    use std::cell::Cell;

    thread_local! {
        static BUILT: Cell<usize> = const { Cell::new(0) };
        static FREED: Cell<usize> = const { Cell::new(0) };
    }

    impl Drop for super::Chains {
        fn drop(&mut self) {
            FREED.set(FREED.get() + 1);
        }
    }

    /// How often this thread has freed one.
    pub fn freed() -> usize {
        FREED.get()
    }

    pub fn note() {
        BUILT.set(BUILT.get() + 1);
    }

    pub fn chains() -> usize {
        BUILT.get()
    }
}

/// Test only: what passed on this thread, for tests of the marks and of where each hook stands.
#[cfg(test)]
pub(super) mod seen {
    use super::*;
    use std::cell::RefCell;

    #[derive(Clone, Debug, PartialEq)]
    pub struct Seen {
        pub output: TrackId,
        pub message: OscMessage,
        pub mark: Mark,
        pub beat: Instant,
    }

    thread_local! {
        static SEEN: RefCell<Vec<Seen>> = const { RefCell::new(Vec::new()) };
    }

    pub fn note(output: TrackId, message: &OscMessage, mark: Mark, beat: Instant) {
        let message = message.clone();
        SEEN.with_borrow_mut(|seen| {
            seen.push(Seen {
                output,
                message,
                mark,
                beat,
            });
        });
    }

    /// What passed since the last call.
    pub fn take() -> Vec<Seen> {
        SEEN.take()
    }
}

#[cfg(test)]
mod tests;
