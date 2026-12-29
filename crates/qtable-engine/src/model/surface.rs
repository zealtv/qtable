//! Receiver event and parameter definitions, with stable device-local keys.
use super::*;
mod convert;
mod definition;
mod host;
mod joint;
mod lookup;
mod picked;
mod reference;
mod rgba;
mod source;
mod span;
mod variable;
mod view;

pub use convert::{Conversion, Wire, signature_text};
pub use reference::{
    ArgumentWire, ReferenceError, ResolvedRead, ResolvedReference, ResolvedVariable,
};

/// What the lookups below cost, counted per thread so a test can tell a keyed search from a pass.
#[cfg(test)]
pub(crate) mod lookup_counts {
    use std::cell::Cell;
    thread_local! {
        static SEARCHES: Cell<usize> = const { Cell::new(0) };
        static INFOS: Cell<usize> = const { Cell::new(0) };
    }
    pub(crate) fn reset() {
        SEARCHES.set(0);
        INFOS.set(0);
    }
    /// Calls of `DefinitionData::parameter`, each a linear search by key.
    pub(crate) fn searches() -> usize {
        SEARCHES.get()
    }
    /// `ParameterInfo`s built from a Surface's definitions.
    pub(crate) fn infos() -> usize {
        INFOS.get()
    }
    pub(super) fn search() {
        SEARCHES.set(SEARCHES.get() + 1);
    }
    pub(super) fn info() {
        INFOS.set(INFOS.get() + 1);
    }
}
pub use definition::{
    CurrentValue, Definition, DefinitionData, DefinitionId, Definitions, SurfaceValues,
};
pub use field::{
    Control, EnumOption, FieldDef, FieldKey, FieldType, SetAside, bound_arrow_limits, slide_range,
};
pub(in crate::model) use host::{path_info, set_variables};
pub use joint::{JointControl, JointKind, JointLane, JointPress, JointReach, JointRelease};
pub use picked::{ColourControl, ColourModel, ColourSize, PALETTE_COLOURS, Palette, PickedColour};
pub(in crate::model) use picked::{packed, part_of};
pub use rgba::Rgba;
pub use source::{
    CategorySource, DefinitionSource, EntrySource, FieldSource, RangeEnd, SeedSource, SourceOrigin,
    SourceSnapshot, TriggerEncoding,
};
pub(crate) use span::Firmness;
pub use span::Window;
pub use variable::{
    MAX_LISTED_VALUES, MAX_VARIABLE_NAMES, NO_PINS, PathValue, PathValues, PathVariable, ValuePart,
    VariableKey, VariableValues, validate_variable_name,
};
pub(crate) use variable::{parts as brace_parts, remove_braces, rename_braces};
pub use view::{SurfaceView, SurfaceViewMut};
mod field;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EntryKey(pub String);

impl EntryKey {
    pub fn validate(&self) -> ModelResult {
        require(
            !self.0.is_empty()
                && self.0 != DEVICE_ON
                && self.0 != TARGET_PATH
                && self.0.bytes().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-'
                }),
            "entry key must be lowercase [a-z0-9_-]+ and not device_on or target_path",
        )
    }
}

/// A Surface device: an instance of a definition the project keeps in its registry
/// (`Project.definitions`), with what is per track: the Target Path and the current values
/// (decided 2026-12-06: the value belongs to the instance, as a Live device parameter's value
/// belongs to its device, so two Surfaces on one definition may hold different values), and its
/// path variables, which the Target Path places with braces (format 21). Code reaches it through
/// `SurfaceView`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceDevice {
    pub definition: DefinitionId,
    #[serde(default, skip_serializing_if = "Path::is_empty")]
    pub path: Path,
    /// Whether this Surface sends its values by itself, as Play makes it (format 30). It belongs
    /// to the instance, not the definition.
    #[serde(
        default = "super::device::yes",
        skip_serializing_if = "super::device::is_true"
    )]
    pub send_at_play: bool,
    /// Declared here, never on the shared definition: each Surface chooses for itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<PathVariable>,
    #[serde(default, skip_serializing_if = "SurfaceValues::is_empty")]
    pub values: SurfaceValues,
}

impl SurfaceDevice {
    /// An instance of `definition` with no Target Path and no values yet; seed them with
    /// `SurfaceValues::seed_all`.
    pub fn new(definition: DefinitionId) -> Self {
        Self {
            definition,
            path: Path::default(),
            send_at_play: true,
            variables: Vec::new(),
            values: SurfaceValues::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventDef {
    pub key: EntryKey,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub path: OscAddress,
    /// What the receiver says the event does; plain text, shown by Info View.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldDef>,
    /// How a hit without arguments goes on the wire; Bare unless the event has none.
    #[serde(default, skip_serializing_if = "TriggerEncoding::is_bare")]
    pub trigger_encoding: TriggerEncoding,
    /// Where an imported event came from; None for one typed by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<EntrySource>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParameterDef {
    pub key: EntryKey,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub path: OscAddress,
    /// What the receiver says the parameter controls; plain text, shown by Info View.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub fields: Vec<FieldDef>,
    #[serde(default)]
    pub send_mode: SendMode,
    /// Where an imported parameter came from; None for one typed by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<EntrySource>,
}

impl ParameterDef {
    pub fn display_name(&self) -> &str {
        display_name(&self.name, &self.path)
    }
    pub fn field(&self, key: &FieldKey) -> Option<&FieldDef> {
        self.fields.iter().find(|f| &f.key == key)
    }
    /// The spec of the field at `position`, named as its face labels it: the parameter's own
    /// name for the only field with a control, else the field's ("X", or "Arg 2" when unnamed).
    /// A field that takes a variable has no control on the face, so it doesn't count.
    pub fn field_spec(&self, position: usize) -> Option<ParameterSpec> {
        let field = self.fields.get(position)?;
        Some(if FieldDef::only_control(&self.fields) == Some(position) {
            field.spec_named(self.display_name())
        } else {
            field.spec_named(&field.display_name(position))
        })
    }
    pub fn signature(&self) -> impl Iterator<Item = FieldType> + '_ {
        self.fields.iter().map(|f| f.value_type)
    }
    pub fn fresh_field_key(&self, name: &str) -> FieldKey {
        FieldKey::fresh(&self.fields, name)
    }
    pub fn validate(&self) -> ModelResult {
        self.validate_with(validate_address)
    }
    fn validate_with(&self, address: fn(&str) -> ModelResult) -> ModelResult {
        self.key.validate()?;
        address(self.path.text())?;
        FieldDef::validate_fields(&self.fields, true)
    }
}

fn display_name<'a>(name: &'a str, path: &'a OscAddress) -> &'a str {
    if name.is_empty() { path.text() } else { name }
}

impl EventDef {
    pub fn validate_with(&self, address: fn(&str) -> ModelResult) -> ModelResult {
        address(self.path.text())?;
        require(
            self.trigger_encoding.is_bare() || self.fields.is_empty(),
            "a Nil or Impulse event takes no arguments",
        )?;
        FieldDef::validate_fields(&self.fields, false)
    }

    pub fn signature(&self) -> impl Iterator<Item = FieldType> + '_ {
        self.fields.iter().map(|field| field.value_type)
    }

    pub fn display_name(&self) -> &str {
        display_name(&self.name, &self.path)
    }

    /// The signature as it reads in a label: the argument letters, `N` or `I` for a Nil or
    /// Impulse trigger, or "no arguments" for a bare one.
    pub fn signature_text(&self) -> String {
        match self.trigger_encoding.letter() {
            Some(letter) => letter.to_string(),
            None => signature_text(&self.signature().collect::<Vec<_>>()),
        }
    }

    /// The spec of the argument at `position`, named as a hit's argument reads.
    pub fn field_spec(&self, position: usize) -> Option<ParameterSpec> {
        let field = self.fields.get(position)?;
        Some(field.spec_named(&field.display_name(position)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventRef {
    pub device: DeviceId,
    pub key: EntryKey,
}

impl Track {
    /// The clip rules that need its track: every lane and hit plays an event its track's
    /// devices answer for, each lane its own, and every hit holds what its event's owner says a
    /// hit holds (`EventInfo::hit_fits`).
    pub(super) fn validate_clip(&self, definitions: &Definitions, clip: &Clip) -> ModelResult {
        let mut events = HashSet::new();
        let mut arguments = HashSet::new();
        for lane in &clip.lanes {
            match lane {
                Lane::Events(lane) => {
                    require(
                        self.event(definitions, &lane.definition).is_some(),
                        "a lane plays an event that isn't on its track",
                    )?;
                    require(
                        events.insert(&lane.definition),
                        "another lane already plays that event",
                    )?;
                }
                Lane::Message(_) => {}
                Lane::Envelope(envelope) => {
                    require(
                        arguments.insert(&envelope.target),
                        "another lane already automates that argument",
                    )?;
                    self.validate_envelope_values(definitions, &envelope.target, &envelope.points)?;
                }
            }
        }
        for event in &clip.events {
            let Some(reference) = event.definition.event() else {
                continue;
            };
            let (device, info) = self
                .event(definitions, reference)
                .ok_or_else(|| ModelError("a hit plays an event that isn't on its track".into()))?;
            info.hit_fits(&event.arguments)?;
            if !event.variables.is_empty() {
                // Path variables are a Surface's alone.
                require(
                    device
                        .surface_view(definitions)
                        .is_some_and(|t| t.instance.pins_fit(&event.variables)),
                    "a hit pins a variable its Surface doesn't declare, or a value outside its set",
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn validate_envelope_values(
        &self,
        definitions: &Definitions,
        target: &ArgumentRef,
        points: &[Breakpoint],
    ) -> ModelResult {
        self.lane_numbers(definitions, target)?.check(points)
    }
}

impl Project {
    /// Give every Surface a current value for each argument that holds none, from its default,
    /// as a set saved without values (or a hand-written one) needs. Takes mutable access only to
    /// the tracks where a value is missing.
    pub fn seed_values(&mut self) {
        let Project {
            tracks,
            outputs,
            main,
            definitions,
            ..
        } = self;
        for track in tracks.iter_mut().chain(outputs.iter_mut()).chain([main]) {
            let missing = |track: &Track| {
                track.surfaces(definitions).any(|surface| {
                    surface.definition.entries().any(|(entry, fields)| {
                        fields
                            .iter()
                            .any(|f| surface.current(entry, &f.key).is_none())
                    })
                })
            };
            if !missing(track) {
                continue;
            }
            for device in &mut track.devices {
                let Some(instance) = device.kind.surface_mut() else {
                    continue;
                };
                if let Some(definition) = definitions.get(instance.definition) {
                    instance.values.seed_all(definition);
                }
            }
        }
    }
}
