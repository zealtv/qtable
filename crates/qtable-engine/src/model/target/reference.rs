//! What a message's reference (`{target.opacity}`, `{target.pos.y}`) reads: one resolver on the
//! track, which the typed check, the planner, playback and every client call, so none can
//! disagree on what a reference names or why it names nothing.
//!
//! A reference names a parameter of **its clip's track's** Target by key (decided 2026-12-20),
//! so a clip copied to another track reads that track's Target. The key is looked up across the
//! track's Targets and must match exactly one parameter: none, or two Targets holding the key,
//! leave it unresolved. A parameter with several arguments needs the argument's key too.
//! Events, Device On and the path variables are not parameters a reference can name.
use super::*;

/// The Target argument a reference names, on its track.
#[derive(Clone, Copy)]
pub struct ResolvedReference<'a> {
    pub target: TargetView<'a>,
    pub parameter: &'a ParameterDef,
    /// The argument's place among the parameter's.
    pub position: usize,
    pub field: &'a FieldDef,
}

impl ResolvedReference<'_> {
    /// The parameter, as the value seam names it.
    pub fn parameter_ref(&self, track: TrackId) -> ParameterRef {
        ParameterRef {
            track,
            device: DeviceRef::Chain(self.target.id()),
            key: ParameterKey(self.parameter.key.0.clone()),
        }
    }

    /// The argument's stored control value: what the Target holds, or its default.
    pub fn stored(&self) -> f64 {
        self.target.number(&self.parameter.key, self.field)
    }

    /// The OSC argument the Target sends for the control value `value`, as the scheduler sends
    /// it with no modulation (`ParameterInfo::sent_argument`; a Target has no mapping): an
    /// Enum's index as it is, anything else clamped to the argument's range, then converted.
    /// None where it selects nothing.
    pub fn sent(&self, value: f64) -> Option<OscArgument> {
        self.wire().argument(value)
    }

    /// What `sent` needs of the argument, held apart from the project: what playback converts a
    /// value read at a hit's beat with, so the send allocates nothing to convert it.
    pub fn wire(&self) -> ArgumentWire {
        ArgumentWire::of(self.field)
    }

    /// The type it sends: the argument's own.
    pub fn field_type(&self) -> FieldType {
        self.field.value_type
    }
}

/// How a Target argument's control value becomes the OSC argument it sends, held: its range,
/// its conversion and its Enum options. The same steps as `wire_input` with no mapping and no
/// offset, which `ParameterInfo::sent_argument` takes too.
#[derive(Clone, Debug, PartialEq)]
pub struct ArgumentWire {
    min: f64,
    max: f64,
    conversion: Conversion,
    options: Vec<EnumOption>,
}

impl ArgumentWire {
    pub fn of(field: &FieldDef) -> Self {
        let spec = field.spec();
        Self {
            min: spec.min,
            max: spec.max,
            conversion: field.conversion(),
            options: field.options.clone(),
        }
    }

    /// The argument the control value `value` sends: an Enum's index as it is (past its options
    /// it selects nothing), anything else clamped to the range, then converted. None where it
    /// selects nothing.
    pub fn argument(&self, value: f64) -> Option<OscArgument> {
        let input = if self.conversion.control == Control::Enum {
            value
        } else {
            value.clamp(self.min, self.max)
        };
        self.conversion.argument(&self.options, input)
    }
}

/// Why a reference names nothing on a track. Its text is what a client shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReferenceError {
    /// The track holds no Target.
    NoTarget,
    /// No Target on the track has the parameter; `known` lists the keys they do have.
    NoParameter {
        parameter: EntryKey,
        known: Vec<String>,
    },
    /// Two Targets on the track both have it (two instances of one definition, say).
    Several { parameter: EntryKey },
    /// The parameter has several arguments and the reference names none of them; `spellings`
    /// lists the references that would.
    NeedsArgument {
        parameter: EntryKey,
        spellings: Vec<String>,
    },
    /// The parameter has no argument under that key.
    NoArgument {
        parameter: EntryKey,
        field: FieldKey,
        spellings: Vec<String>,
    },
    /// The argument holds text a message can't read (a Text control).
    Text { reference: String },
}

impl std::fmt::Display for ReferenceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoTarget => write!(f, "this track has no Target"),
            Self::NoParameter { parameter, known } if known.is_empty() => write!(
                f,
                "no parameter '{}' on this track's Target, which has none",
                parameter.0
            ),
            Self::NoParameter { parameter, known } => write!(
                f,
                "no parameter '{}' on this track's Target: {}",
                parameter.0,
                known.join(", ")
            ),
            Self::Several { parameter } => write!(
                f,
                "two Targets on this track have a parameter '{}'",
                parameter.0
            ),
            Self::NeedsArgument {
                parameter,
                spellings,
            } => write!(
                f,
                "{} has {} arguments: {}",
                parameter.0,
                spellings.len(),
                spellings.join(", ")
            ),
            Self::NoArgument {
                parameter,
                field,
                spellings,
            } => write!(
                f,
                "no argument '{}' on {}: {}",
                field.0,
                parameter.0,
                spellings.join(", ")
            ),
            Self::Text { reference } => {
                write!(f, "{reference} holds text, which a message can't read")
            }
        }
    }
}

impl From<ReferenceError> for ModelError {
    fn from(error: ReferenceError) -> Self {
        ModelError(error.to_string())
    }
}

impl Track {
    /// The Target argument `reference` names on this track, or why it names none.
    pub fn resolve_reference<'a>(
        &'a self,
        definitions: &'a Definitions,
        reference: &Reference,
    ) -> Result<ResolvedReference<'a>, ReferenceError> {
        let key = ParameterKey(reference.parameter.0.clone());
        let mut found = None;
        let mut targets = 0;
        for target in self.targets(definitions) {
            targets += 1;
            if let Some(parameter) = target.parameter(&key) {
                if found.is_some() {
                    return Err(ReferenceError::Several {
                        parameter: reference.parameter.clone(),
                    });
                }
                found = Some((target, parameter));
            }
        }
        let Some((target, parameter)) = found else {
            if targets == 0 {
                return Err(ReferenceError::NoTarget);
            }
            let known = self
                .targets(definitions)
                .flat_map(|target| target.parameters())
                .map(|parameter| parameter.key.0.clone())
                .collect();
            return Err(ReferenceError::NoParameter {
                parameter: reference.parameter.clone(),
                known,
            });
        };
        let spellings = || {
            parameter
                .fields
                .iter()
                .map(|field| {
                    Reference {
                        parameter: parameter.key.clone(),
                        field: Some(field.key.clone()),
                    }
                    .text()
                })
                .collect()
        };
        let position = match &reference.field {
            Some(field) => parameter
                .fields
                .iter()
                .position(|f| &f.key == field)
                .ok_or_else(|| ReferenceError::NoArgument {
                    parameter: reference.parameter.clone(),
                    field: field.clone(),
                    spellings: spellings(),
                })?,
            None if parameter.fields.len() == 1 => 0,
            None => {
                return Err(ReferenceError::NeedsArgument {
                    parameter: reference.parameter.clone(),
                    spellings: spellings(),
                });
            }
        };
        let field = &parameter.fields[position];
        if field.control == Control::Text {
            return Err(ReferenceError::Text {
                reference: reference.text(),
            });
        }
        Ok(ResolvedReference {
            target,
            parameter,
            position,
            field,
        })
    }

    /// What `reference` sends from the values the project stores (what the planner builds a
    /// packet with): None where it names nothing or selects nothing.
    pub fn reference_value(
        &self,
        definitions: &Definitions,
        reference: &Reference,
    ) -> Option<OscArgument> {
        let resolved = self.resolve_reference(definitions, reference).ok()?;
        resolved.sent(resolved.stored())
    }

    /// How many of the clips' message lanes on this track read a reference that names nothing
    /// here. Such a lane stays as typed and its hits send nothing (decided 2026-12-20).
    pub fn dangling_messages(&self, definitions: &Definitions) -> usize {
        self.dangling_lanes(definitions).count()
    }

    /// Each clip's message lane on this track that reads a reference naming nothing here, by
    /// clip id and lane key.
    pub fn dangling_lanes<'a>(
        &'a self,
        definitions: &'a Definitions,
    ) -> impl Iterator<Item = (ClipId, &'a MessageKey)> + 'a {
        self.slots
            .iter()
            .filter_map(|slot| slot.clip.as_ref())
            .flat_map(|clip| {
                clip.lanes
                    .iter()
                    .filter_map(Lane::message)
                    .map(move |lane| (clip.id, lane))
            })
            .filter(move |(_, lane)| self.lane_dangles(definitions, lane).is_some())
            .map(|(clip, lane)| (clip, &lane.key))
    }

    /// Why `lane` reads nothing on this track: its first reference that names nothing here, and
    /// the resolver's reason. None when every reference resolves, or it holds none. The one
    /// test of a dangling lane, for the edit report, the set-open count and the lane's flag.
    pub fn lane_dangles(
        &self,
        definitions: &Definitions,
        lane: &MessageLane,
    ) -> Option<ReferenceError> {
        lane.references()
            .find_map(|r| self.resolve_reference(definitions, r).err())
    }
}

impl Project {
    /// How many message lanes in the set read a reference that names nothing on their track
    /// (what a client says when a set opens).
    pub fn dangling_messages(&self) -> usize {
        self.tracks
            .iter()
            .map(|track| track.dangling_messages(&self.definitions))
            .sum()
    }
}
