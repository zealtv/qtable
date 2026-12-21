//! The event seam: every device kind that has events answers "which events do you have, and what
//! does each one say?", as the parameter seam answers for parameters (`model/parameter/host.rs`).
//! An event is a named thing that can be banged: a clip hit bangs it at a beat, a hand or a
//! mapping bangs it now, and banged it gives one message.
//!
//! `DeviceKind::event_host` is the one exhaustive match a new kind must answer. A Target answers
//! from its definition in the project's registry, as it always has; any other kind that has events
//! keeps them itself and implements [`EventHost`]. `DeviceHost` joins the two, and
//! `Track::event` resolves an `EventRef` through it, so validation, labels, the mapping
//! descriptor, the engine's fire guard and `PathLevel::Device` ask the device and never which
//! kind it is. What a hit sends has one answer for every owner, a device's event or a clip's own
//! message lane (`Track::hit_message`, a lean [`HitMessage`]): the planner, the fire queue, prune
//! and dispatch build every hit's packet from it. `Track::event_def` stays for code that edits a Target's definition, as
//! `Track::argument` stayed for parameters.
//!
//! Stored identity doesn't change: a lane and a hit still name `EventRef { device, key }`.
use super::*;
use std::borrow::Cow;

/// What an event's owner says about one event.
#[derive(Clone, Debug)]
pub struct EventInfo<'a> {
    pub key: &'a EntryKey,
    /// The event's own name, as its owner stores it: empty when it has none, in which case it
    /// shows its path (`display_name`). A kind that keeps its own events borrows it from what it
    /// stores, so a send, which looks the event up, builds no name.
    pub name: Cow<'a, str>,
    /// What the owner says the event does; plain text, shown by Info View.
    pub description: &'a str,
    /// Its own address piece as stored, before the device's Path and the track's; for a path
    /// that holds an expression, as typed, braces and all.
    pub path: &'a OscAddress,
    /// The path, when it holds an expression drawn at each send (a Triggers row's may); `None`
    /// sends `path` itself.
    pub drawn: Option<&'a MessagePath>,
    /// Where the values a hit sends live.
    pub values: HitValues<'a>,
    /// How a send that carries no arguments goes on the wire.
    pub trigger: TriggerEncoding,
}

/// Where the values of an event's message live: the owner decides.
#[derive(Clone, Copy, Debug)]
pub enum HitValues<'a> {
    /// On each hit, typed as these fields say (a Target's events: every hit holds its own).
    OnHit(&'a [FieldDef]),
    /// On the event itself, the same for every hit, which holds none.
    OnEvent(&'a [OscArgument]),
    /// On a message its owner holds whole, a clip's message lane or a Triggers row, the same for
    /// every hit, which holds none; an expression among them takes its value from the send's
    /// draw, worked out only when the packet meets one.
    OnLane(&'a [MessageArgument]),
}

impl<'a> EventInfo<'a> {
    /// A Target event, as its definition declares it.
    pub fn of_definition(event: &'a EventDef) -> Self {
        Self {
            key: &event.key,
            name: Cow::Borrowed(&event.name),
            description: &event.description,
            path: &event.path,
            drawn: None,
            values: HitValues::OnHit(&event.fields),
            trigger: event.trigger_encoding,
        }
    }

    /// The event's name, else its path's text.
    pub fn display_name(&self) -> Cow<'a, str> {
        if self.name.is_empty() {
            Cow::Borrowed(self.path.text())
        } else {
            self.name.clone()
        }
    }

    /// The types of the arguments its message carries, wherever they live.
    pub fn signature(&self) -> Vec<FieldType> {
        match self.values {
            HitValues::OnHit(fields) => fields.iter().map(|f| f.value_type).collect(),
            HitValues::OnEvent(arguments) => arguments.iter().map(FieldType::of).collect(),
            // A Triggers row holds no reference, the one argument whose type its track decides.
            HitValues::OnLane(arguments) => arguments
                .iter()
                .filter_map(MessageArgument::field_type)
                .collect(),
        }
    }

    /// The signature as it reads in a label: the argument letters, `N` or `I` for a Nil or
    /// Impulse trigger, or "no arguments" for a bare one (as `EventDef::signature_text`).
    pub fn signature_text(&self) -> String {
        match self.trigger.letter() {
            Some(letter) => letter.to_string(),
            None => signature_text(&self.signature()),
        }
    }

    /// Whether a hit holding `arguments` fits what the owner says a hit holds: the signature,
    /// where values live on each hit; nothing, where they live on the event.
    pub fn hit_fits(&self, arguments: &[OscArgument]) -> ModelResult {
        match self.values {
            HitValues::OnHit(fields) => require(
                fields
                    .iter()
                    .map(|f| f.value_type)
                    .eq(arguments.iter().map(FieldType::of)),
                "a hit's arguments must match its event's signature",
            ),
            HitValues::OnEvent(_) | HitValues::OnLane(..) => require(
                arguments.is_empty(),
                "a hit of an event that holds its own message carries no arguments",
            ),
        }
    }

    /// Whether `other` is this same entry. Two Targets sharing one definition reach one entry
    /// twice, and it is still one event for telling events apart.
    fn same_entry(&self, other: &EventInfo<'_>) -> bool {
        std::ptr::eq(self.key, other.key)
    }
}

/// One device kind's events, for a kind that keeps its own (every kind but the Target, whose
/// `TargetView` answers the same questions through `DeviceHost`).
pub trait EventHost {
    /// Every event, in display order.
    fn events(&self) -> Vec<EventInfo<'_>>;

    /// The event under `key`, found by its key without building the others: every send of the
    /// event asks it (the planner, the fire queue, prune and dispatch), so it builds nothing a
    /// send doesn't need. No default, so a kind can't fall back on searching `events`.
    fn event(&self, key: &EntryKey) -> Option<EventInfo<'_>>;

    /// The device's own Path, which its relative events sit under; empty for a kind that has
    /// none. A `Path` (empty, or slash-led with no trailing slash), so a send, which joins the
    /// pieces with `resolve_address`, and a read-out, which writes them one after another, give
    /// the same address.
    fn path(&self) -> &Path {
        Path::EMPTY
    }

    /// The event's address piece before track and output resolution: an absolute one as it is,
    /// a relative one under the device's own Path.
    fn piece(&self, key: &EntryKey) -> Option<OscAddress> {
        Some(piece_under(self.path(), self.event(key)?.path))
    }

    /// What a clip's lane and hits of this event become when the clip is moved or pasted to a
    /// track without this device. A Target's events travel with their definition instead
    /// (`edit::Carried::Event`); a kind that keeps its own answers here, and by default its
    /// event's lane and hits go.
    fn carry(&self, _key: &EntryKey) -> EventCarry {
        EventCarry::Drop
    }
}

/// The kind's answer to "what does a clip's lane of your event become on a track without you?"
/// (decided 2026-12-15, for every kind that keeps its own events). The Target's answer is not
/// here: its events travel with their definition and are adopted into a Target on the new track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EventCarry {
    /// The lane and its hits go, and the edit's report counts them, as a Device On lane goes.
    /// A kind whose events could stand without it (as a clip's own message lanes, say) would add
    /// its own answer beside this one.
    #[default]
    Drop,
    /// The lane becomes one of the clip's own message lanes, holding the message the event
    /// sends (its piece under the device's Path, and its values), and its hits become that
    /// lane's: a kind whose event is a whole message loses nothing (Triggers, decided
    /// 2026-12-15). A lane that already holds the same message takes them instead.
    Message,
}

/// What an event sends, held apart from its owner: a carried copy to compare with the event a
/// device on another track answers under the same ref (`edit::Carried::Own`). An owner that
/// holds the whole message can answer one ref with another message (`/cue 1` and `/cue 2` share a
/// path), so the path alone doesn't say it is the same event.
#[derive(Clone, Debug, PartialEq)]
pub struct EventMessage {
    /// Its own address piece as stored, before the device's Path and the track's.
    pub path: OscAddress,
    pub values: EventValues,
    pub trigger: TriggerEncoding,
}

/// [`HitValues`], held: where each hit holds its own values, only their types say what it sends.
#[derive(Clone, Debug, PartialEq)]
pub enum EventValues {
    OnHit(Vec<FieldType>),
    OnEvent(Vec<OscArgument>),
    OnLane(Vec<MessageArgument>),
}

impl EventInfo<'_> {
    /// What the event sends, held.
    pub fn message(&self) -> EventMessage {
        EventMessage {
            path: self.path.clone(),
            values: match self.values {
                HitValues::OnHit(fields) => {
                    EventValues::OnHit(fields.iter().map(|f| f.value_type).collect())
                }
                HitValues::OnEvent(arguments) => EventValues::OnEvent(arguments.to_vec()),
                HitValues::OnLane(arguments) => EventValues::OnLane(arguments.to_vec()),
            },
            trigger: self.trigger,
        }
    }
}

impl EventMessage {
    /// Whether `event` sends this message: the same path, values and trigger.
    pub fn is_sent_by(&self, event: &EventInfo<'_>) -> bool {
        let values = match (&self.values, event.values) {
            (EventValues::OnHit(types), HitValues::OnHit(fields)) => types
                .iter()
                .copied()
                .eq(fields.iter().map(|f| f.value_type)),
            (EventValues::OnEvent(held), HitValues::OnEvent(arguments)) => held == arguments,
            (EventValues::OnLane(held), HitValues::OnLane(arguments)) => held == arguments,
            _ => false,
        };
        values && self.path == *event.path && self.trigger == event.trigger
    }
}

/// An event's piece under its device's own Path: an absolute path as it is.
fn piece_under(device_path: &Path, path: &OscAddress) -> OscAddress {
    match path {
        OscAddress::Absolute(_) => path.clone(),
        OscAddress::Relative(_) => {
            OscAddress::Relative(resolve_address(device_path.as_str(), path))
        }
    }
}

/// What one send of an event, or of a clip's message lane, carries, as its owner answers: the
/// lean answer the planner, the fire queue and dispatch build a packet from, with no name or
/// description. The route adds the rest of the address (`Project::resolve_event_address`).
#[derive(Clone, Debug)]
pub struct HitMessage<'a> {
    /// The address piece before track and output resolution.
    pub piece: Cow<'a, OscAddress>,
    /// Where the arguments live: on each hit (a Target's), or with the owner.
    pub values: HitValues<'a>,
    /// How a send that carries no arguments goes on the wire.
    pub trigger: TriggerEncoding,
    /// The device whose Device On gates the send; None for a clip's own message, which no
    /// device owns, so no Device On reaches it.
    pub switch: Option<DeviceId>,
    /// The parameter holding the path variables the send takes from its Target, which playback
    /// samples again when the hit is sent; None for a send that takes none.
    pub follows: Option<ParameterRef>,
}

impl<'a> HitMessage<'a> {
    /// The arguments a send carries: `own` (a hit's, or a fire's current values) where values
    /// live on each hit, else the owner's, a lane's expressions drawn by `draw` and its
    /// references read by `read`. None where a reference reads nothing: the send carries
    /// nothing. The packet builder (`sender::hit_packet`) makes the same values without this
    /// list.
    pub fn arguments<'b>(
        &self,
        own: &'b [OscArgument],
        draw: &Draw,
        read: ReadReference,
    ) -> Option<Cow<'b, [OscArgument]>>
    where
        'a: 'b,
    {
        Some(match self.values {
            HitValues::OnHit(_) => Cow::Borrowed(own),
            HitValues::OnEvent(arguments) => Cow::Borrowed(arguments),
            HitValues::OnLane(arguments) => arguments
                .iter()
                .map(|argument| argument.evaluate(draw, read))
                .collect::<Option<_>>()?,
        })
    }
}

impl MessageLane {
    /// What a hit of this lane sends: its whole message, which the clip owns. No device gates
    /// it and nothing follows. A path that holds an expression is built for this send, with the
    /// key `draw` works out; a constant path is borrowed and `draw` isn't called, so a constant
    /// message does what it did before expressions. The arguments are drawn as the packet is
    /// built (`sender::hit_packet`).
    pub fn hit_message(&self, draw: impl FnOnce() -> Draw) -> HitMessage<'_> {
        HitMessage {
            piece: if self.path.is_constant() {
                Cow::Borrowed(self.path.address())
            } else {
                Cow::Owned(self.path.evaluate(&draw()))
            },
            values: HitValues::OnLane(&self.arguments),
            trigger: TriggerEncoding::Bare,
            switch: None,
            follows: None,
        }
    }
}

impl Track {
    /// What a hit in `clip` on this track sends, whichever owns its message: a device's event
    /// (`event_message`) or one of the clip's own message lanes. `pins` holds the path
    /// variables the send pins (the hit's own, or values playback sampled), and `draw` the key
    /// a lane's or a Triggers row's expressions draw from, called only when its path holds one.
    /// None for a hit
    /// that doesn't resolve.
    pub fn hit_message<'a>(
        &'a self,
        definitions: &'a Definitions,
        clip: &'a Clip,
        hit: &HitRef,
        pins: &PathValues,
        draw: impl FnOnce() -> Draw,
    ) -> Option<HitMessage<'a>> {
        match hit {
            HitRef::Event(reference) => self.event_message(definitions, reference, pins, draw),
            HitRef::Message(key) => clip
                .lanes
                .iter()
                .filter_map(Lane::message)
                .find(|lane| lane.key == *key)
                .map(|lane| lane.hit_message(draw)),
        }
    }

    /// What a send of a device's event sends, as its kind answers: one device lookup, one key
    /// search and one piece. A Target's piece takes each path variable at the value `pins`
    /// holds, else the Target's, and the send follows the Target for any variable it doesn't
    /// pin. Device On gates every device's event; it is sampled when the hit is sent
    /// (`scheduler::switch`), not here, since an envelope may switch the device in between.
    /// `draw` keys a Triggers row's expressions, called only when its path holds one.
    pub fn event_message<'a>(
        &'a self,
        definitions: &'a Definitions,
        reference: &EventRef,
        pins: &PathValues,
        draw: impl FnOnce() -> Draw,
    ) -> Option<HitMessage<'a>> {
        let device = self.device(reference.device)?;
        let switch = Some(device.id);
        match device.kind.event_host() {
            KindEvents::Target(_) => {
                let target = device.target_view(definitions)?;
                let event = target.event(&reference.key)?;
                Some(HitMessage {
                    piece: Cow::Owned(target.piece_for(&event.path, pins)),
                    values: HitValues::OnHit(&event.fields),
                    trigger: event.trigger_encoding,
                    switch,
                    follows: target
                        .follows(&event.path, pins)
                        .then(|| ParameterRef::path_variables(self.id, device.id)),
                })
            }
            KindEvents::Own(host) => {
                let event = host.event(&reference.key)?;
                let piece = match event.drawn {
                    Some(path) => piece_under(host.path(), &path.evaluate(&draw())),
                    None => piece_under(host.path(), event.path),
                };
                Some(HitMessage {
                    piece: Cow::Owned(piece),
                    values: event.values,
                    trigger: event.trigger,
                    switch,
                    follows: None,
                })
            }
            KindEvents::None => None,
        }
    }
}

impl ParameterRef {
    /// The parameter under `TARGET_PATH` that holds the path variables of the Target `device`
    /// on `track`. A following send carries it, so dispatch builds no key.
    pub fn path_variables(track: TrackId, device: DeviceId) -> Self {
        Self {
            track,
            device: DeviceRef::Chain(device),
            key: ParameterKey(TARGET_PATH.into()),
        }
    }
}

/// How a kind answers for its events: a Target through its definition, another kind from what
/// it stores itself, or not at all.
pub enum KindEvents<'a> {
    Target(&'a TargetDevice),
    Own(&'a dyn EventHost),
    None,
}

impl DeviceKind {
    /// The one match a new kind must answer for its events ("which events do you have, and what
    /// does each say?"), as `parameters` is for parameters. Everything that resolves, names or
    /// addresses an event reaches a kind through here, by `DeviceHost`.
    pub fn event_host(&self) -> KindEvents<'_> {
        match self {
            Self::Target(target) => KindEvents::Target(target),
            Self::Monitor(_) | Self::Particles(_) => KindEvents::None,
            Self::Triggers(triggers) => KindEvents::Own(triggers),
            #[cfg(feature = "test-kinds")]
            Self::Probe(probe) => probe.events_host(),
            #[cfg(feature = "test-kinds")]
            Self::Pulse(_) => KindEvents::None,
        }
    }

    /// The events this kind answers for, in display order; none for a kind without events. A
    /// Target's come from its definition.
    pub fn events<'a>(&'a self, definitions: &'a Definitions) -> Vec<EventInfo<'a>> {
        match self.event_host() {
            KindEvents::Target(target) => definitions
                .get(target.definition)
                .map_or_else(Vec::new, |d| {
                    d.events.iter().map(EventInfo::of_definition).collect()
                }),
            KindEvents::Own(host) => host.events(),
            KindEvents::None => Vec::new(),
        }
    }

    /// Whether the kind answers for events at all (`DeviceCapabilities::has_events`).
    pub(super) fn has_events(&self) -> bool {
        !matches!(self.event_host(), KindEvents::None)
    }
}

impl<'a> DeviceHost<'a> {
    /// Every event the device answers for, in display order.
    pub fn events(self) -> Vec<EventInfo<'a>> {
        match (self.target_view(), self.own_events()) {
            (Some(target), _) => target
                .events()
                .iter()
                .map(EventInfo::of_definition)
                .collect(),
            (None, Some(host)) => host.events(),
            (None, None) => Vec::new(),
        }
    }

    pub fn event(self, key: &EntryKey) -> Option<EventInfo<'a>> {
        match (self.target_view(), self.own_events()) {
            (Some(target), _) => target.event(key).map(EventInfo::of_definition),
            (None, Some(host)) => host.event(key),
            (None, None) => None,
        }
    }

    /// The event's address piece before track and output resolution: under the device's own
    /// Path, a Target's path variables at its values.
    pub fn event_piece(self, key: &EntryKey) -> Option<OscAddress> {
        match (self.target_view(), self.own_events()) {
            (Some(target), _) => Some(target.piece(&target.event(key)?.path)),
            (None, Some(host)) => host.piece(key),
            (None, None) => None,
        }
    }

    /// What a clip's lane of this event becomes on a track without the device, as its kind
    /// answers (`EventHost::carry`); None for a Target's event, which travels with its
    /// definition, and for a key the device doesn't answer for.
    pub fn event_carry(self, key: &EntryKey) -> Option<EventCarry> {
        let host = self.own_events()?;
        host.event(key)?;
        Some(host.carry(key))
    }

    /// The device's own Path, as read-outs show it before an event's piece (`PathLevel::Device`):
    /// a Target's Target Path, another kind's own; None for a device that has no events.
    pub fn path(self) -> Option<&'a Path> {
        match (self.target_view(), self.own_events()) {
            (Some(target), _) => Some(target.path()),
            (None, Some(host)) => Some(host.path()),
            (None, None) => None,
        }
    }
}

impl Track {
    /// The event a ref names on this track, as its device's kind answers for it, with the
    /// device. None for a ref that doesn't resolve.
    pub fn event<'a>(
        &'a self,
        definitions: &'a Definitions,
        reference: &EventRef,
    ) -> Option<(&'a Device, EventInfo<'a>)> {
        let device = self.device(reference.device)?;
        let event = DeviceHost::new(device, definitions).event(&reference.key)?;
        Some((device, event))
    }

    /// Every event the chain's devices answer for, in chain order.
    pub fn event_refs<'a>(
        &'a self,
        definitions: &'a Definitions,
    ) -> impl Iterator<Item = EventRef> + 'a {
        self.devices.iter().flat_map(move |device| {
            DeviceHost::new(device, definitions)
                .events()
                .into_iter()
                .map(|event| EventRef {
                    device: device.id,
                    key: event.key.clone(),
                })
        })
    }

    /// The event's label in lane labels, Info lines and the Target face: its display name,
    /// with `abs ` before an unnamed absolute path that another event also shows, then its
    /// signature (` (i f)`) when another event on the track still reads the same. Every
    /// device's events count. Computed, never stored, so it follows every name and path edit.
    /// Empty for a ref that doesn't resolve.
    pub fn event_label<'a>(
        &'a self,
        definitions: &'a Definitions,
        reference: &EventRef,
    ) -> Cow<'a, str> {
        let Some((_, event)) = self.event(definitions, reference) else {
            return Cow::Borrowed("");
        };
        let events: Vec<EventInfo<'a>> = self
            .devices
            .iter()
            .flat_map(|device| DeviceHost::new(device, definitions).events())
            .collect();
        let shows_absolute =
            |e: &EventInfo<'_>| e.name.is_empty() && matches!(e.path, OscAddress::Absolute(_));
        let marked = |e: &EventInfo<'a>| -> Cow<'a, str> {
            let shown = e.display_name();
            if shows_absolute(e)
                && events
                    .iter()
                    .any(|o| !shows_absolute(o) && o.display_name() == shown)
            {
                Cow::Owned(format!("abs {shown}"))
            } else {
                shown
            }
        };
        let label = marked(&event);
        if events
            .iter()
            .any(|o| !o.same_entry(&event) && marked(o) == label)
        {
            Cow::Owned(format!("{label} ({})", event.signature_text()))
        } else {
            label
        }
    }
}

impl Project {
    /// The event a ref names on a track, with its device, as its kind answers for it.
    pub fn event(&self, track: TrackId, reference: &EventRef) -> Option<(&Device, EventInfo<'_>)> {
        self.track(track)?.event(&self.definitions, reference)
    }
}
