//! What a message's reference (`{target.opacity}`, `{target.pos.y}`) reads: one resolver on the
//! track, which the typed check, the planner, playback and every client call, so none can
//! disagree on what a reference names or why it names nothing.
//!
//! A reference names a parameter of **its clip's track's** Surface by key (decided 2026-12-20),
//! so a clip copied to another track reads that track's Surface. The key is looked up across the
//! track's Surfaces and must match exactly one parameter: none, or two Surfaces holding the key,
//! leave it unresolved. A parameter with several arguments needs the argument's key too.
//! Events and Device On are not parameters a reference can name.
//!
//! `surface("Layer B").opacity` names the Surface as well, by its device's name (accepted
//! 2026-12-21, built 2026-12-22), and is looked up on that one alone. Two Surfaces of one name on the
//! track leave it unresolved, whichever has the key, and so does a name no Surface there has.
//!
//! `var.box` names a path variable of the track's Surface by its **shown name** (decided
//! 2026-12-22), as the Target Path's braces do: one match across the track's Surfaces, like a key.
//! `path.box`, as release 4.6.0 spelled it, reads the same.
//! The resolver gives the variable, and everything below it (sampling, envelopes, pins) goes by the
//! variable's key. It reads the control's value, never what another hit pins.
use super::*;

/// The Surface argument a reference names, on its track.
#[derive(Clone, Copy)]
pub struct ResolvedReference<'a> {
    pub surface: SurfaceView<'a>,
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
            device: DeviceRef::Chain(self.surface.id()),
            key: ParameterKey(self.parameter.key.0.clone()),
        }
    }

    /// The argument's stored control value: what the Surface holds, or its default.
    pub fn stored(&self) -> f64 {
        self.surface.number(&self.parameter.key, self.field)
    }

    /// The OSC argument the Surface sends for the control value `value`, as the scheduler sends
    /// it with no modulation (`ParameterInfo::sent_argument`; a Surface has no mapping): an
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

/// How a Surface argument's control value becomes the OSC argument it sends, held: its range,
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

/// The path variable a reference names, on its track.
#[derive(Clone, Copy)]
pub struct ResolvedVariable<'a> {
    pub surface: SurfaceView<'a>,
    pub variable: &'a PathVariable,
}

impl ResolvedVariable<'_> {
    /// The Surface's path variables, as the value seam names them all; this one is the argument
    /// under its key ([`PathVariable::field_key`]).
    pub fn parameter_ref(&self, track: TrackId) -> ParameterRef {
        ParameterRef::path_variables(track, self.surface.id())
    }

    /// What a message reading it gets, whatever its value.
    pub fn read_type(&self) -> ReadType {
        self.variable.values.read_type()
    }

    /// What a message reads from the control's stored value.
    pub fn stored(&self) -> OscArgument {
        self.variable.current().read_as(self.read_type())
    }

    /// What a message reads at the control number `number`.
    pub fn at(&self, number: f64) -> OscArgument {
        self.variable
            .values
            .quantise(number)
            .read_as(self.read_type())
    }
}

/// What a reference names on its track.
#[derive(Clone, Copy)]
pub enum ResolvedRead<'a> {
    Parameter(ResolvedReference<'a>),
    Variable(ResolvedVariable<'a>),
}

impl ResolvedRead<'_> {
    /// What it is, whatever its value.
    pub fn read_type(&self) -> ReadType {
        match self {
            Self::Parameter(resolved) => ReadType::Argument(resolved.field_type()),
            Self::Variable(resolved) => resolved.read_type(),
        }
    }

    /// What it gives with its control at `number`, in the control's own units.
    pub fn at(&self, number: f64) -> ReadValue {
        ReadValue {
            ty: self.read_type().field_type(),
            value: match self {
                Self::Parameter(resolved) => resolved.sent(number),
                Self::Variable(resolved) => Some(resolved.at(number)),
            },
        }
    }

    /// What it gives from the stored values: `at` the stored number, taken straight from what is
    /// stored, since a hit asks for it.
    pub fn stored(&self) -> ReadValue {
        ReadValue {
            ty: self.read_type().field_type(),
            value: match self {
                Self::Parameter(resolved) => resolved.sent(resolved.stored()),
                Self::Variable(resolved) => Some(resolved.stored()),
            },
        }
    }
}

/// Why a reference names nothing on a track. Its text is what a client shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReferenceError {
    /// The control currently selects or produces no value.
    NoValue { reference: String },
    /// A setter's right side gives a value that none of its control's choices has; `value` is that
    /// value and `options` the choices there are, as a setter writes them.
    NoOption {
        control: String,
        value: String,
        options: String,
    },
    /// A setter's right side has a value, and its operator gives none from it (`surface.gain /= 0`).
    NoResult,
    /// The track holds no Surface.
    NoSurface,
    /// The track holds no Surface of the name the reference gives; `known` lists the names it has.
    NoSurfaceNamed { name: String, known: Vec<String> },
    /// Two Surfaces on the track have the name the reference gives.
    SeveralNamed { name: String },
    /// No Surface on the track has the parameter, or the one the reference names (`surface`)
    /// doesn't; `known` lists the keys they do have.
    NoParameter {
        parameter: EntryKey,
        surface: Option<String>,
        known: Vec<String>,
        /// Set where the key reads as a parameter's key with a number after a hyphen
        /// (`gain-2`), and that parameter exists: the way to subtract, in the scope as typed.
        subtract: Option<String>,
    },
    /// The key names an event of a Surface on the track, which a read can't take; `known` lists
    /// the parameter keys it can.
    Event { event: EntryKey, known: Vec<String> },
    /// Two Surfaces on the track both have it (two instances of one definition, say). `spellings`
    /// lists the references that name one of them, where their names tell them apart.
    Several {
        parameter: EntryKey,
        spellings: Vec<String>,
    },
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
    /// The argument takes a variable's value and has none of its own to read or set; `read` is
    /// the reference that names the variable.
    TakesVariable {
        argument: String,
        variable: String,
        read: String,
    },
    /// The argument holds text a message can't read (a Text control).
    Text { reference: String },
    /// No Surface on the track has a path variable of that name; `known` lists the names they do
    /// have, and `subtract` is as [`Self::NoParameter`]'s (`var.box-1`).
    NoVariable {
        name: String,
        known: Vec<String>,
        subtract: Option<String>,
    },
    /// Two Surfaces on the track each have a path variable of that name.
    SeveralVariables { name: String },
    /// A fired row's expression reads the clip playing on its track (`clip.phase`, `clip.beat`),
    /// and none plays.
    NoClip { reference: String },
    /// What it names is there, but the expression round it makes no sense with a value of that
    /// type (a parameter changed from a number to text under `surface.mode * 2`); `reason` in the
    /// words the typing refuses it with.
    Untyped { reason: String },
}

/// The longest list of a choice's options, in characters, that a refusal gives in full.
const OPTIONS_SHOWN: usize = 80;

impl std::fmt::Display for ReferenceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoValue { reference } => write!(f, "{reference} has no value"),
            Self::NoOption {
                control,
                value,
                options,
            } => {
                write!(f, "{control} has no option {value}")?;
                // A list too long for the status bar would push the reason out of it.
                if options.chars().count() > OPTIONS_SHOWN {
                    return Ok(());
                }
                write!(f, ": {options}")
            }
            Self::NoResult => f.write_str("it gives no value"),
            Self::NoClip { reference } => {
                write!(
                    f,
                    "{reference} reads the clip, and no clip plays on this track"
                )
            }
            Self::Untyped { reason } => f.write_str(reason),
            Self::NoSurface => write!(f, "this track has no Surface"),
            Self::NoSurfaceNamed { name, known } => {
                write!(f, "no Surface '{name}' on this track: {}", known.join(", "))
            }
            Self::SeveralNamed { name } => write!(
                f,
                "two Surfaces on this track are named '{name}'; rename one"
            ),
            Self::NoParameter {
                parameter,
                surface,
                known,
                subtract,
            } => {
                write!(f, "no parameter '{}' on ", parameter.0)?;
                match surface {
                    Some(name) => write!(f, "Surface '{name}'")?,
                    None => f.write_str("this track's Surface")?,
                }
                if known.is_empty() {
                    return f.write_str(", which has none");
                }
                write!(f, ": {}", known.join(", "))?;
                match subtract {
                    Some(how) => write!(f, "; to subtract, write {how}"),
                    None => Ok(()),
                }
            }
            Self::NoVariable { name, known, .. } if known.is_empty() => write!(
                f,
                "no variable '{name}' on this track's Surface, which has none"
            ),
            Self::NoVariable {
                name,
                known,
                subtract,
            } => {
                write!(
                    f,
                    "no variable '{name}' on this track's Surface: {}",
                    known.join(", ")
                )?;
                match subtract {
                    Some(how) => write!(f, "; to subtract, write {how}"),
                    None => Ok(()),
                }
            }
            Self::SeveralVariables { name } => {
                write!(f, "two Surfaces on this track have a variable '{name}'")
            }
            Self::Event { event, known } => write!(
                f,
                "{} is an event; a read takes a parameter: {}",
                event.0,
                known.join(", ")
            ),
            Self::Several {
                parameter,
                spellings,
            } => {
                write!(
                    f,
                    "two Surfaces on this track have a parameter '{}'",
                    parameter.0
                )?;
                if spellings.is_empty() {
                    return Ok(());
                }
                write!(f, "; write {}", spellings.join(" or "))
            }
            Self::TakesVariable {
                argument,
                variable,
                read,
            } => write!(
                f,
                "{argument} takes the variable {variable}: write {{{read}}}"
            ),
            // Its other arguments take a variable.
            Self::NeedsArgument {
                parameter,
                spellings,
            } if spellings.len() == 1 => {
                write!(f, "{} needs its argument: {}", parameter.0, spellings[0])
            }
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

/// How to subtract, for a key that is a parameter's key, a hyphen and a whole number
/// (`gain-2`) where no such parameter exists but the parameter before the hyphen does:
/// `surface.gain - 2`, in the scope as typed. A path variable's name likewise.
fn subtraction(reference: &Reference, known: &[String]) -> Option<String> {
    let (base, number) = reference.parameter.0.rsplit_once('-')?;
    (!number.is_empty()
        && number.bytes().all(|c| c.is_ascii_digit())
        && reference.field.is_none()
        && known.iter().any(|key| key == base))
    .then(|| format!("{}.{base} - {number}", reference.opening()))
}

impl Track {
    /// The name a reference can give the Surface on `device`: its own, where no other Surface on
    /// this track has it and a message can spell it. None for a device that is no Surface.
    pub fn surface_name(&self, definitions: &Definitions, device: DeviceId) -> Option<&str> {
        let name = &self
            .device(device)
            .filter(|device| device.is_surface())?
            .name;
        let alike = self
            .surfaces(definitions)
            .filter(|surface| surface.device.name == *name)
            .count();
        (alike == 1 && Reference::can_name(name)).then_some(name.as_str())
    }

    /// Whether the Surface `reference` names, where it names one, is there and the only one of that
    /// name on this track.
    fn named_surface(
        &self,
        definitions: &Definitions,
        reference: &Reference,
    ) -> Result<(), ReferenceError> {
        let Some(name) = &reference.surface else {
            return Ok(());
        };
        let alike = self
            .surfaces(definitions)
            .filter(|surface| surface.device.name == *name)
            .count();
        match alike {
            1 => Ok(()),
            0 => {
                // Each name once, in chain order.
                let mut known: Vec<String> = Vec::new();
                for surface in self.surfaces(definitions) {
                    if !known.contains(&surface.device.name) {
                        known.push(surface.device.name.clone());
                    }
                }
                Err(if known.is_empty() {
                    ReferenceError::NoSurface
                } else {
                    ReferenceError::NoSurfaceNamed {
                        name: name.clone(),
                        known,
                    }
                })
            }
            _ => Err(ReferenceError::SeveralNamed { name: name.clone() }),
        }
    }

    /// What `reference` names on this track, a parameter's argument by key or a path variable by
    /// name, or why it names nothing.
    pub fn resolve_read<'a>(
        &'a self,
        definitions: &'a Definitions,
        reference: &Reference,
    ) -> Result<ResolvedRead<'a>, ReferenceError> {
        if reference.is_variable() {
            self.resolve_path_variable(definitions, reference)
                .map(ResolvedRead::Variable)
        } else {
            self.resolve_reference(definitions, reference)
                .map(ResolvedRead::Parameter)
        }
    }

    /// The path variable `reference` (`var.box`) names on this track by its shown name, or why it
    /// names none. Two Surfaces that each have the name leave it unresolved, whatever their order.
    pub fn resolve_path_variable<'a>(
        &'a self,
        definitions: &'a Definitions,
        reference: &Reference,
    ) -> Result<ResolvedVariable<'a>, ReferenceError> {
        let name = &reference.parameter.0;
        let mut found = None;
        let mut surfaces = 0;
        for surface in self.surfaces(definitions) {
            surfaces += 1;
            if let Some(variable) = surface.variables().iter().find(|v| v.name == *name) {
                if found.is_some() {
                    return Err(ReferenceError::SeveralVariables { name: name.clone() });
                }
                found = Some(ResolvedVariable { surface, variable });
            }
        }
        if let Some(found) = found {
            return Ok(found);
        }
        if surfaces == 0 {
            return Err(ReferenceError::NoSurface);
        }
        let mut known: Vec<String> = Vec::new();
        for variable in self
            .surfaces(definitions)
            .flat_map(|surface| surface.variables())
        {
            if !known.contains(&variable.name) {
                known.push(variable.name.clone());
            }
        }
        let subtract = subtraction(reference, &known);
        Err(ReferenceError::NoVariable {
            name: name.clone(),
            known,
            subtract,
        })
    }

    /// The Surface argument `reference` names on this track, or why it names none. For a parameter's
    /// reference: [`Track::resolve_read`] takes either kind.
    pub fn resolve_reference<'a>(
        &'a self,
        definitions: &'a Definitions,
        reference: &Reference,
    ) -> Result<ResolvedReference<'a>, ReferenceError> {
        debug_assert!(!reference.is_variable(), "a variable is no parameter");
        self.named_surface(definitions, reference)?;
        let named = reference.surface.as_deref();
        let asked = || {
            self.surfaces(definitions)
                .filter(move |surface| named.is_none_or(|name| surface.device.name == name))
        };
        let key = ParameterKey(reference.parameter.0.clone());
        let mut found = None;
        let mut surfaces = 0;
        for surface in asked() {
            surfaces += 1;
            if let Some(parameter) = surface.parameter(&key) {
                if found.is_some() {
                    return Err(ReferenceError::Several {
                        parameter: reference.parameter.clone(),
                        spellings: asked()
                            .filter(|surface| surface.parameter(&key).is_some())
                            .filter_map(|surface| self.surface_name(definitions, surface.id()))
                            .map(|name| reference.on_surface(name).text())
                            .collect(),
                    });
                }
                found = Some((surface, parameter));
            }
        }
        let Some((surface, parameter)) = found else {
            if surfaces == 0 {
                return Err(ReferenceError::NoSurface);
            }
            // Each key once, in chain order, though two Surfaces of one definition both have it.
            let mut known: Vec<String> = Vec::new();
            for parameter in asked().flat_map(|surface| surface.parameters()) {
                if !known.contains(&parameter.key.0) {
                    known.push(parameter.key.0.clone());
                }
            }
            if asked().any(|surface| surface.event(&reference.parameter).is_some()) {
                return Err(ReferenceError::Event {
                    event: reference.parameter.clone(),
                    known,
                });
            }
            let subtract = subtraction(reference, &known);
            return Err(ReferenceError::NoParameter {
                parameter: reference.parameter.clone(),
                surface: reference.surface.clone(),
                known,
                subtract,
            });
        };
        let spellings = || {
            parameter
                .fields
                .iter()
                .filter(|field| field.variable.is_none())
                .map(|field| {
                    reference
                        .spelled_as(parameter.key.clone(), Some(field.key.clone()))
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
        if let Some(variable) = &field.variable {
            return Err(ReferenceError::TakesVariable {
                argument: format!("{}.{}", parameter.key.0, field.key.0),
                variable: variable.clone(),
                read: Reference::variable(variable).text(),
            });
        }
        if field.control == Control::Text {
            return Err(ReferenceError::Text {
                reference: reference.text(),
            });
        }
        Ok(ResolvedReference {
            surface,
            parameter,
            position,
            field,
        })
    }

    /// A better reason than the parser's for `inner`, the text between a pair of braces that
    /// failed to parse, now the track is known: a shown name typed as a key ("Cut Off's key is
    /// cutoff: {surface.cutoff}"), a key or a path variable's name typed with no scope ("did you
    /// mean {surface.opacity}?", "did you mean {var.box}?") and brackets after a key (the argument
    /// keys that work). In an address, as `place` says, only a path variable is offered: a
    /// parameter's value can't stand there alone. None where the parser's own reason stands.
    pub fn explain_read(
        &self,
        definitions: &Definitions,
        place: Place,
        inner: &str,
    ) -> Option<String> {
        let inner = inner.trim();
        let variable = self
            .surfaces(definitions)
            .flat_map(|surface| surface.variables())
            .any(|variable| variable.name == inner)
            .then(|| format!("{{{}}}", Reference::variable(inner).text()));
        let did_you_mean = |spellings: &[String]| {
            (!spellings.is_empty()).then(|| format!("did you mean {}?", spellings.join(" or ")))
        };
        if place == Place::Address {
            return did_you_mean(variable.as_slice());
        }
        // `surface("Layer B").Cut Off` is about that Surface's parameters alone.
        let named = Expression::named_scope(inner);
        let on = named.as_ref().map(|(_, name, _)| name.as_str());
        let parameters = || {
            self.surfaces(definitions)
                .filter(move |surface| on.is_none_or(|name| surface.device.name == name))
                .flat_map(|surface| surface.parameters())
        };
        let by_key = |key: &str| parameters().find(|parameter| parameter.key.0 == key);
        // How each argument of `parameter` is spelled in `scope`: a parameter with one argument
        // by its key alone.
        let spelled = |parameter: &ParameterDef, scope: &'static str| -> Vec<String> {
            let only = parameter.fields.len() == 1;
            parameter
                .fields
                .iter()
                .filter(|field| field.variable.is_none())
                .map(|field| Reference {
                    parameter: parameter.key.clone(),
                    field: (!only).then(|| field.key.clone()),
                    scope,
                    surface: on.map(str::to_owned),
                })
                .map(|reference| reference.text())
                .collect()
        };
        let scoped = match &named {
            Some((scope, _, rest)) => Some((*scope, rest.trim())),
            None => [Reference::SCOPE, Reference::OLD_SCOPE]
                .into_iter()
                .find_map(|scope| {
                    inner
                        .strip_prefix(scope)
                        .and_then(|rest| rest.strip_prefix('.'))
                        .map(|rest| (scope, rest.trim()))
                }),
        };
        let Some((scope, rest)) = scoped else {
            // A key with no scope: `{opacity}`, `{pos.y}`.
            let (key, field) = match inner.split_once('.') {
                Some((key, field)) => (key, Some(field)),
                None => (inner, None),
            };
            let Some(parameter) = by_key(key) else {
                return did_you_mean(variable.as_slice());
            };
            let reference =
                Reference::new(parameter.key.clone(), field.map(|f| FieldKey(f.to_owned())));
            let spellings = match field {
                Some(_) if self.resolve_reference(definitions, &reference).is_ok() => {
                    vec![reference.text()]
                }
                Some(_) => return None,
                None => spelled(parameter, Reference::SCOPE),
            };
            let spellings: Vec<String> = spellings
                .iter()
                .map(|s| format!("{{{s}}}"))
                .chain(variable)
                .collect();
            return did_you_mean(&spellings);
        };
        if let Some((key, _)) = rest.split_once('[') {
            let parameter = by_key(key.split('.').next().unwrap_or(key))?;
            return Some(format!(
                "name an argument by its key: {}",
                spelled(parameter, scope).join(", ")
            ));
        }
        if by_key(rest).is_some() {
            return None;
        }
        let words = |text: &str| {
            text.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        let mut named = parameters().filter(|parameter| {
            words(parameter.display_name()) == words(rest) && parameter.key.0 != rest
        });
        let parameter = named.next()?;
        if named.any(|other| other.key != parameter.key) {
            return None;
        }
        Some(format!(
            "{}'s key is {}: {}",
            parameter.display_name(),
            parameter.key.0,
            spelled(parameter, scope)
                .iter()
                .map(|s| format!("{{{s}}}"))
                .collect::<Vec<_>>()
                .join(" or ")
        ))
    }

    /// What `reference` gives from the values the project stores (what the planner builds a packet
    /// with): None where it names nothing, and no value where it selects nothing.
    pub fn reference_value(
        &self,
        definitions: &Definitions,
        reference: &Reference,
    ) -> Option<ReadValue> {
        Some(self.resolve_read(definitions, reference).ok()?.stored())
    }

    /// What each Surface value `expression` reads is on this track, in the order of
    /// [`Expression::references`]; else the first that names nothing here, as typed, and why.
    pub fn read_types(
        &self,
        definitions: &Definitions,
        expression: &Expression,
    ) -> Result<Vec<ReadType>, (String, ReferenceError)> {
        expression
            .references()
            .iter()
            .map(|reference| {
                self.resolve_read(definitions, reference)
                    .map(|resolved| resolved.read_type())
                    .map_err(|why| (reference.text(), why))
            })
            .collect()
    }

    /// The type `expression` sends on this track; None where it is stranded here
    /// ([`Track::expression_strands`]).
    pub fn expression_type(
        &self,
        definitions: &Definitions,
        expression: &Expression,
    ) -> Option<FieldType> {
        let types = self.read_types(definitions, expression).ok()?;
        expression.typed_on(&types).ok()
    }

    /// Why `expression` can send nothing on this track, whatever its Surface holds, and the part
    /// of it to name: a reference that names nothing here, or the whole expression where the
    /// types its reads have here make no sense in it. None where it can. The one test of it, for
    /// the typed check, the edit report, the set-open count, the lane's flag and playback.
    pub fn expression_strands(
        &self,
        definitions: &Definitions,
        expression: &Expression,
    ) -> Option<(String, ReferenceError)> {
        if expression.references().is_empty() {
            return None;
        }
        let types = match self.read_types(definitions, expression) {
            Ok(types) => types,
            Err(stranded) => return Some(stranded),
        };
        if expression.fits(&types) {
            return None;
        }
        let text = expression.text().trim().to_owned();
        let reason = match expression.typed_on(&types) {
            Err(refusal) => refusal.0,
            Ok(_) => format!("{text} has no type here"),
        };
        Some((text, ReferenceError::Untyped { reason }))
    }

    /// [`Track::expression_strands`] for the first expression of `message` that does, its address
    /// first.
    pub fn message_strands(
        &self,
        definitions: &Definitions,
        message: &Message,
    ) -> Option<(String, ReferenceError)> {
        message
            .expressions()
            .find_map(|expression| self.expression_strands(definitions, expression))
    }

    /// The first of the block's lines that can do nothing on this track, a message or a setter, and
    /// why.
    fn block_strands(
        &self,
        definitions: &Definitions,
        block: &MessageBlock,
    ) -> Option<ReferenceError> {
        block
            .lines
            .iter()
            .find_map(|line| match line {
                MessageLine::Message(message) => self.message_strands(definitions, message),
                MessageLine::Setter(setter) => self.setter_strands(definitions, setter),
                MessageLine::Comment(_) => None,
            })
            .map(|(_, why)| why)
    }

    /// How many of the clips' message lanes on this track read a reference that names nothing
    /// here. Such a lane stays as typed and its hits send nothing (decided 2026-12-20).
    pub fn dangling_messages(&self, definitions: &Definitions) -> usize {
        self.dangling_lanes(definitions).count() + self.dangling_rows(definitions).count()
    }

    /// Each Triggers row on this track that reads a reference naming nothing here, by device and
    /// row key. A row reads the Surfaces of the track its device sits on, in a clip's hit and
    /// when fired alike.
    pub fn dangling_rows<'a>(
        &'a self,
        definitions: &'a Definitions,
    ) -> impl Iterator<Item = (DeviceId, &'a EntryKey)> + 'a {
        self.devices
            .iter()
            .filter_map(|device| Some((device.id, device.triggers()?)))
            .flat_map(|(device, list)| list.entries.iter().map(move |row| (device, row)))
            .filter(move |(_, row)| self.block_strands(definitions, &row.block).is_some())
            .map(|(device, row)| (device, &row.key))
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

    /// Why `lane` does less than it holds on this track: the first of its expressions that can
    /// send nothing here ([`Track::expression_strands`]), or of its setters that can write nothing
    /// ([`Track::setter_strands`]). None when every one can. The one test of
    /// a dangling lane, for the edit report, the set-open count and the lane's flag.
    pub fn lane_dangles(
        &self,
        definitions: &Definitions,
        lane: &MessageLane,
    ) -> Option<ReferenceError> {
        self.block_strands(definitions, &lane.block)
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
