//! Receiver-independent OSC outputs, addresses and events.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UdpMode {
    #[default]
    Unicast,
    Broadcast,
}

/// Where an output's packets go: one receiver.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Destination {
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub mode: UdpMode,
}

/// The output component: what makes a track an output. Name, colour, Activator, Solo and latency (`delay_ms`) live on the
/// `Track`. Shared receiver references are deferred to v3.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub destination: Destination,
    /// Omitted at its defaults, so the set still opens in v3.0.
    #[serde(default, skip_serializing_if = "OutputStage::is_default")]
    pub stage: OutputStage,
}

impl Track {
    /// An output track: a track of kind Output with a destination component. It holds no
    /// clips, routes nowhere and never groups.
    pub fn new_output(
        id: TrackId,
        name: impl Into<String>,
        host: impl Into<String>,
        port: u16,
    ) -> Self {
        let name = name.into();
        let mut track = Self::new(id, name, 0);
        track.kind = TrackKind::Output;
        track.route = Route::Group;
        track.output = Some(Output {
            destination: Destination {
                host: host.into(),
                port,
                mode: UdpMode::Unicast,
            },
            stage: OutputStage::default(),
        });
        track
    }

    /// Builder-style setters for building outputs by hand (tests, tools).
    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Path::new(path).expect("valid OSC path");
        self
    }

    pub fn with_mode(mut self, mode: UdpMode) -> Self {
        if let Some(destination) = self.destination_mut() {
            destination.mode = mode;
        }
        self
    }

    pub fn is_output(&self) -> bool {
        self.kind == TrackKind::Output
    }

    /// The destination of an output track; None for any other kind.
    pub fn destination(&self) -> Option<&Destination> {
        self.output.as_ref().map(|o| &o.destination)
    }

    /// Whether it already sends where `destination` says: the same port, and the same host
    /// whatever its case. Unicast or broadcast isn't compared.
    pub fn sends_to(&self, destination: &Destination) -> bool {
        self.destination().is_some_and(|own| {
            own.port == destination.port && own.host.eq_ignore_ascii_case(&destination.host)
        })
    }

    pub fn destination_mut(&mut self) -> Option<&mut Destination> {
        self.output.as_mut().map(|o| &mut o.destination)
    }
}

/// Output IDs retain insertion order; validation rejects duplicates.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Route {
    #[default]
    Group,
    /// Ordered output destinations: Main and/or tracks in Project.outputs.
    Outputs(Vec<TrackId>),
}
impl Route {
    pub fn is_group(&self) -> bool {
        *self == Self::Group
    }
    pub fn single(id: TrackId) -> Self {
        Self::Outputs(vec![id])
    }
    pub fn empty() -> Self {
        Self::Outputs(Vec::new())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OscAddress {
    /// Slash-led suffix appended to the composed path, e.g. `/play`.
    Relative(String),
    /// Full slash-led address, ignoring every path.
    Absolute(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum OscArgument {
    Int(i32),
    Float(f32),
    String(String),
    Bool(bool),
    /// OSC's `r` (format 31), stored as its hex text: `Colour("#FF8800FF")`.
    Colour(Rgba),
}

/// Stable identity of the source a timed hit plays.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HitRef {
    Event(EventRef),
    Message(MessageKey),
}
impl HitRef {
    pub fn event(&self) -> Option<&EventRef> {
        match self {
            Self::Event(reference) => Some(reference),
            Self::Message(_) => None,
        }
    }
    pub fn event_mut(&mut self) -> Option<&mut EventRef> {
        match self {
            Self::Event(reference) => Some(reference),
            Self::Message(_) => None,
        }
    }
}
impl From<EventRef> for HitRef {
    fn from(reference: EventRef) -> Self {
        Self::Event(reference)
    }
}
impl PartialEq<EventRef> for HitRef {
    fn eq(&self, other: &EventRef) -> bool {
        self.event() == Some(other)
    }
}
impl PartialEq<HitRef> for EventRef {
    fn eq(&self, other: &HitRef) -> bool {
        other == self
    }
}

/// One timed hit. Message hits are bangs; Surface hits hold values and optional pins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "StoredEvent", into = "StoredEvent")]
pub struct Event {
    pub position: BeatTime,
    pub definition: HitRef,
    pub arguments: Vec<OscArgument>,
    pub variables: PathValues,
    /// How likely the hit is to fire each time its turn comes (`Draw::fires`).
    pub chance: Chance,
}

/// How likely a hit is to fire each time its turn comes, as a whole percentage from 0 to 100,
/// as Live's per-note chance is (Live 12's manual, "Editing Probabilities", read 2026-12-21:
/// "the likelihood of a MIDI note being triggered during clip playback", set "between 0-100%").
/// Every kind of hit has one. 100 fires every time, as a hit did before chance; 0 never fires.
/// Format 29; the writer leaves it out at 100.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Chance(u8);

impl Chance {
    /// Fires every time: a new hit's chance, and every hit's before chance existed.
    pub const ALWAYS: Self = Self(100);
    /// Never fires.
    pub const NEVER: Self = Self(0);

    /// A chance of `percent`, refused above 100.
    pub fn new(percent: u8) -> ModelResult<Self> {
        require(
            percent <= 100,
            "a hit's chance is a percentage from 0 to 100",
        )?;
        Ok(Self(percent))
    }

    /// The chance as a whole percentage.
    pub fn percent(self) -> u8 {
        self.0
    }

    /// Whether the hit fires every time, so no draw is needed.
    pub fn is_always(&self) -> bool {
        *self == Self::ALWAYS
    }
}

impl Default for Chance {
    fn default() -> Self {
        Self::ALWAYS
    }
}

impl TryFrom<u8> for Chance {
    type Error = ModelError;
    fn try_from(percent: u8) -> ModelResult<Self> {
        Self::new(percent)
    }
}

impl From<Chance> for u8 {
    fn from(chance: Chance) -> Self {
        chance.0
    }
}

// Keep Surface hits' established `definition:` text without flattening a tagged enum:
// serde cannot combine flatten with deny_unknown_fields. Exactly one source is required.
#[derive(Serialize, Deserialize)]
#[serde(rename = "Event", deny_unknown_fields)]
struct StoredEvent {
    position: BeatTime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    definition: Option<EventRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    message: Option<MessageKey>,
    #[serde(default)]
    arguments: Vec<OscArgument>,
    #[serde(default, skip_serializing_if = "PathValues::is_empty")]
    variables: PathValues,
    /// Format 29: left out at 100, so a hit that always fires is stored as before.
    #[serde(default, skip_serializing_if = "Chance::is_always")]
    chance: Chance,
}
impl TryFrom<StoredEvent> for Event {
    type Error = ModelError;
    fn try_from(event: StoredEvent) -> ModelResult<Self> {
        let definition = match (event.definition, event.message) {
            (Some(reference), None) => HitRef::Event(reference),
            (None, Some(key)) => HitRef::Message(key),
            _ => {
                return Err(ModelError(
                    "a hit must name exactly one event or message lane".into(),
                ));
            }
        };
        Ok(Self {
            position: event.position,
            definition,
            arguments: event.arguments,
            variables: event.variables,
            chance: event.chance,
        })
    }
}
impl From<Event> for StoredEvent {
    fn from(event: Event) -> Self {
        let (definition, message) = match event.definition {
            HitRef::Event(reference) => (Some(reference), None),
            HitRef::Message(key) => (None, Some(key)),
        };
        Self {
            position: event.position,
            definition,
            message,
            arguments: event.arguments,
            variables: event.variables,
            chance: event.chance,
        }
    }
}

/// One row of a clip's event editor: every hit of this event sits on it.
/// A struct, not a bare ref, so later lane kinds (parameter curves) and
/// presentation fields can join without a format break.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventLane {
    pub definition: EventRef,
}

impl OscAddress {
    pub fn text(&self) -> &str {
        let (Self::Relative(text) | Self::Absolute(text)) = self;
        text
    }

    /// Add a missing leading slash and validate, preserving the address kind.
    pub fn normalised(self) -> ModelResult<Self> {
        let path = match self {
            Self::Relative(text) => Self::Relative(lead_with_slash(text)),
            Self::Absolute(text) => Self::Absolute(lead_with_slash(text)),
        };
        path.validate()?;
        Ok(path)
    }

    /// Validate the literal address, whether relative to track paths or absolute.
    pub fn validate(&self) -> ModelResult {
        validate_address(self.text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalisation_preserves_kind_and_literal_slashes() {
        for (text, expected) in [
            ("cue", "/cue"),
            ("/cue", "/cue"),
            ("//cue/", "//cue/"),
            ("/", "/"),
        ] {
            for absolute in [false, true] {
                let address = |text: &str| {
                    if absolute {
                        OscAddress::Absolute(text.into())
                    } else {
                        OscAddress::Relative(text.into())
                    }
                };
                assert_eq!(address(text).text(), text);
                let normalised = address(text).normalised().unwrap();
                assert_eq!(normalised, address(expected));
                assert_eq!(normalised.clone().normalised().unwrap(), normalised);
            }
        }
    }

    #[test]
    fn normalisation_keeps_strict_validation_for_new_paths() {
        for text in ["", "a b", "/a*", "/a\0"] {
            assert!(OscAddress::Relative(text.into()).normalised().is_err());
            assert!(OscAddress::Absolute(text.into()).normalised().is_err());
        }
    }
}
