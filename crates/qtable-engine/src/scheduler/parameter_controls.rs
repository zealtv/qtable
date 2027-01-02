//! What each enabled parameter wants sent to each recipient: address, mapped value, send mode,
//! Threshold and delay. The output stages do the sending, on frames.
//!
//! **A parameter whose Send Mode is Off has no control here, so no stage has a slot for it.** Every
//! send of a parameter's value leaves through its slot, whatever moved it, so that is the one place
//! Off is decided. What the parameter holds is in `Values`, which a message reads and an envelope
//! or a setter moves with or without a slot, as it is on a track with no route.
use super::output_stage::slot::Settings;
use super::stage::Chains;
use super::variable_address::VariableAddress;
use super::*;
use crate::model::{Definition, DefinitionId, DeviceRef, FieldRef, ParameterKey, Track};
use crate::model::{OscArgument, ParameterRef, Rgba, wire_input};
use crate::source::Source;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Control {
    pub target: ParameterRef,
    /// `target`'s handle for the sends it makes, hashed once here, not per send.
    pub source: Source,
    pub output: TrackId,
    /// The full address; under a variable path, with the Target Path's braces in place.
    pub address: String,
    /// Under a variable path, or with an argument that takes a variable: what the slot resolves
    /// at each send.
    pub variables: Option<Arc<VariableAddress>>,
    /// The value in its receiver's OSC type and units.
    pub send: SendValues,
    pub settings: Settings,
}

/// Every send slot's control, by the strip whose parameters it sends (each track, each output,
/// then Main, in that order), with what each strip's controls were built from. `rebuild` builds
/// again only the strips whose inputs changed, so a structural edit's work scales with what it
/// changed, not with what the set holds (the scheduler rebuild, designed 2026-12-06).
#[derive(Clone, Default)]
pub(super) struct Controls {
    sources: Vec<SourceControls>,
    /// What every strip's valve reads besides its own path: the soloed strips and their groups,
    /// while any Solo is on. A change here builds every strip again.
    solo: Vec<Track>,
    templates: Templates,
    /// Every control a setter line of the set may write (`Project::setter_targets`).
    targets: Arc<[FieldRef]>,
    /// The ways out past the set's processors; None where it has none. Not a control, but built,
    /// carried and freed as they are.
    chains: Option<Arc<Chains>>,
    /// The clips' scripts, as read: no control either, and built and carried with them as the chains are.
    programs: super::scripts::Programs,
}

/// What a send needs from one definition entry, whichever Surface uses it. It depends on the
/// definition alone, so it is prepared once per definition version and shared by every user;
/// each control then adds only its own address, value and delay.
struct Prepared {
    key: ParameterKey,
    template: SendTemplate,
    thresholds: Arc<[f64]>,
    mode: crate::model::SendMode,
}

/// Each definition's prepared entries, in its entry order, with the definition they were
/// prepared from.
#[derive(Clone, Default)]
struct Templates(HashMap<DefinitionId, (Definition, Arc<[Prepared]>)>);

impl Templates {
    /// Those of `previous` whose definitions the project still holds unchanged.
    fn kept(previous: &Self, project: &Project) -> Self {
        Self(
            previous
                .0
                .iter()
                .filter(|(id, (held, _))| {
                    project
                        .definitions
                        .get(**id)
                        .is_some_and(|current| current.ptr_eq(held))
                })
                .map(|(id, prepared)| (*id, prepared.clone()))
                .collect(),
        )
    }

    /// The prepared entries of `definition`, which `host` (a Surface) uses; prepared now if need
    /// be. Every held entry is current: `kept` dropped those of changed definitions.
    fn of(
        &mut self,
        definition: &Definition,
        host: crate::model::DeviceHost<'_>,
    ) -> Arc<[Prepared]> {
        if let Some((_, prepared)) = self.0.get(&definition.id) {
            return Arc::clone(prepared);
        }
        let prepared: Arc<[Prepared]> = host
            .addressed_parameters()
            .iter()
            // The definition's parameters, in its order; the path variables (no address,
            // per instance) send nothing themselves.
            .filter(|(_, piece)| piece.is_some())
            .map(|(parameter, _)| Prepared {
                key: parameter.key.clone(),
                template: SendTemplate::new(parameter),
                thresholds: parameter.fields.iter().map(|f| f.threshold).collect(),
                mode: parameter.output.send_mode,
            })
            .collect();
        self.0
            .insert(definition.id, (definition.clone(), Arc::clone(&prepared)));
        prepared
    }
}

/// One strip's controls, in parameter then receiver order.
#[derive(Clone)]
pub(super) struct SourceControls {
    pub track: TrackId,
    inputs: Inputs,
    pub controls: Arc<[Control]>,
}

/// Every stored thing a strip's controls read, held by handle. Equal handles mean an unchanged
/// input; holding them (not their addresses) means a freed one can't be mistaken for its successor.
#[derive(Clone)]
struct Inputs {
    /// The strip, then its groups outward, then Main: path, route, delay, Activator, devices.
    path: Vec<Track>,
    /// Each destination its route names, as found (None: no such destination).
    destinations: Vec<Option<Track>>,
    /// The definition each of its devices uses, in chain order (None: no definition).
    definitions: Vec<Option<crate::model::Definition>>,
}

impl Inputs {
    fn of(project: &Project, track: &Track) -> Self {
        let path = std::iter::once(track.clone())
            .chain(project.ancestors(track.id).map(|ancestor| match ancestor {
                crate::model::Ancestor::Group(group) => group.clone(),
                crate::model::Ancestor::Main(main) => main.clone(),
            }))
            .collect();
        let destinations = if track.capabilities().destination {
            Vec::new()
        } else {
            project
                .resolved_route(track.id)
                .iter()
                .map(|id| project.destination(*id).cloned())
                .collect()
        };
        let definitions = track
            .devices
            .iter()
            .map(|device| {
                device
                    .definition_id()
                    .and_then(|id| project.definitions.get(id).cloned())
            })
            .collect();
        Self {
            path,
            destinations,
            definitions,
        }
    }

    fn same(&self, other: &Self) -> bool {
        same_tracks(&self.path, &other.path)
            && self.destinations.len() == other.destinations.len()
            && self
                .destinations
                .iter()
                .zip(&other.destinations)
                .all(|pair| match pair {
                    (Some(a), Some(b)) => a.ptr_eq(b),
                    (None, None) => true,
                    _ => false,
                })
            && self.definitions.len() == other.definitions.len()
            && self
                .definitions
                .iter()
                .zip(&other.definitions)
                .all(|pair| match pair {
                    (Some(a), Some(b)) => a.ptr_eq(b),
                    (None, None) => true,
                    _ => false,
                })
    }
}

fn same_tracks(a: &[Track], b: &[Track]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.ptr_eq(b))
}

/// What `Project::track_sends` reads about other strips: while any Solo is on, every soloed track
/// and receiver, with the groups and routes around each soloed track.
fn solo(project: &Project) -> Vec<Track> {
    if !project.any_solo() {
        return Vec::new();
    }
    let mut solo = Vec::new();
    for track in project.tracks.iter().chain(&project.outputs) {
        if track.mixer.solo {
            solo.push(track.clone());
            solo.extend(
                project
                    .ancestors(track.id)
                    .filter_map(crate::model::Ancestor::group)
                    .cloned(),
            );
        }
    }
    solo
}

impl Controls {
    /// This project's controls, reusing each strip's from `self` where nothing it reads changed.
    pub fn rebuild(&self, project: &Project) -> Self {
        let solo = solo(project);
        let previous: HashMap<TrackId, &SourceControls> = if same_tracks(&solo, &self.solo) {
            self.sources.iter().map(|s| (s.track, s)).collect()
        } else {
            HashMap::new()
        };
        let mut templates = Templates::kept(&self.templates, project);
        let sources = project
            .tracks
            .iter()
            .chain(&project.outputs)
            .chain([&project.main])
            .map(|track| {
                let inputs = Inputs::of(project, track);
                match previous.get(&track.id) {
                    Some(old) if old.inputs.same(&inputs) => (*old).clone(),
                    _ => SourceControls {
                        track: track.id,
                        controls: track_controls(project, track, &mut templates).into(),
                        inputs,
                    },
                }
            })
            .collect();
        let sources: Vec<_> = sources;
        let chains = Chains::of(project, &sources, self.chains.as_ref());
        let programs = self.programs.rebuild(project);
        Self {
            sources,
            solo,
            templates,
            targets: self.rebuilt_targets(project, &programs),
            chains,
            programs,
        }
    }

    pub fn programs(&self) -> &super::scripts::Programs {
        &self.programs
    }

    pub fn chains(&self) -> Option<&Arc<Chains>> {
        self.chains.as_ref()
    }

    /// The controls that `project`'s setter lines write, its scripts' too; the same list where they are
    /// the same ones.
    fn rebuilt_targets(
        &self,
        project: &Project,
        programs: &super::scripts::Programs,
    ) -> Arc<[FieldRef]> {
        let mut targets = project.setter_targets();
        programs.add_targets(&mut targets);
        if *self.targets == *targets {
            return Arc::clone(&self.targets);
        }
        targets.into()
    }

    /// These controls, for a set whose setter lines write `targets`.
    #[cfg(test)]
    pub fn writing(self, targets: &[FieldRef]) -> Self {
        Self {
            targets: targets.into(),
            ..self
        }
    }

    pub fn targets(&self) -> &Arc<[FieldRef]> {
        &self.targets
    }

    /// `project` with its controls, which become these: what the engine sends for an edit it
    /// has checked (`SchedulerHandle::prepare`), built on its own thread.
    pub fn prepare(&mut self, project: crate::ingress::ValidatedProject) -> PreparedProject {
        *self = self.rebuild(project.project());
        PreparedProject {
            project,
            controls: self.clone(),
            quiet: false,
        }
    }

    /// Each strip's controls, in project order.
    pub fn sources(&self) -> &[SourceControls] {
        &self.sources
    }

    /// Every control, in strip, parameter, then receiver order.
    #[cfg(test)]
    pub fn iter(&self) -> impl Iterator<Item = &Control> {
        self.sources
            .iter()
            .flat_map(|source| source.controls.iter())
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }

    #[cfg(test)]
    pub fn to_vec(&self) -> Vec<Control> {
        self.iter().cloned().collect()
    }
}

/// An engine-checked project and its send controls, built off the scheduler thread from the
/// controls of the project it replaces (`SchedulerHandle::prepare`). Opaque to clients, as
/// `ValidatedProject` is.
#[derive(Clone)]
pub struct PreparedProject {
    project: crate::ingress::ValidatedProject,
    controls: Controls,
    /// Whether the slots this update brings owe no send: an import or a preset's load, its undo
    /// and its redo.
    quiet: bool,
}

impl PreparedProject {
    /// A project checked on the scheduler thread (a raw `UpdateProject`), its controls built
    /// there from the stages' own.
    pub(super) fn on_scheduler(project: crate::ingress::ValidatedProject, from: &Controls) -> Self {
        let controls = from.rebuild(project.project());
        Self {
            project,
            controls,
            quiet: false,
        }
    }

    /// This update brings its slots in quiet, as a set opens: they know their values and owe
    /// no send. A slot the scheduler already held keeps what it owed.
    pub(crate) fn quiet(self) -> Self {
        Self {
            quiet: true,
            ..self
        }
    }

    pub(crate) fn project(&self) -> &Project {
        self.project.project()
    }

    pub(super) fn into_parts(self) -> (crate::ingress::ValidatedProject, Controls, bool) {
        (self.project, self.controls, self.quiet)
    }
}

impl std::fmt::Debug for PreparedProject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedProject")
            .field("project", &self.project)
            .field("strips", &self.controls.sources.len())
            .field("quiet", &self.quiet)
            .finish()
    }
}

/// Every send slot's control, built afresh.
pub(super) fn controls(project: &Project) -> Controls {
    Controls::default().rebuild(project)
}

/// One strip's controls, in device, parameter, then receiver order. Each parameter is read once,
/// from the pass over its device; its recipients' addresses and delays come from the strip's
/// routes, so nothing is found again by key. A Surface's entries take their definition's prepared
/// templates.
fn track_controls(project: &Project, track: &Track, templates: &mut Templates) -> Vec<Control> {
    let mut controls = Vec::new();
    let routes = project.parameter_routes(track.id);
    if routes.is_empty() {
        return controls;
    }
    for device in &track.devices {
        let id = DeviceRef::Chain(device.id);
        let Some(host) = track.host(&project.definitions, id) else {
            continue;
        };
        let target = |key: &ParameterKey| ParameterRef {
            track: track.id,
            device: id,
            key: key.clone(),
        };
        if let Some(view) = device.surface_view(&project.definitions) {
            // Device On doesn't decide the controls: each send samples it at its beat
            // (`OutputStage::frame`), so an envelope can switch the device during playback.
            // A Surface's view resolves only through its definition, so this holds it.
            let Some(definition) = device
                .definition_id()
                .and_then(|id| project.definitions.get(id))
            else {
                continue;
            };
            let prepared = templates.of(definition, host);
            // Built once per Surface, shared by every control under its variable path.
            let mut variables: Option<(ParameterRef, Arc<[crate::model::PathVariable]>)> = None;
            for (entry, prepared) in view.parameters().iter().zip(prepared.iter()) {
                if !prepared.mode.sends() {
                    continue;
                }
                let values = entry.fields.iter().map(|f| view.number(&entry.key, f));
                let Some(send) = prepared.template.convert(values) else {
                    continue;
                };
                let piece = view.piece(&entry.path);
                let fills = entry.fields.iter().any(|field| field.variable.is_some());
                let template = view
                    .parameter_template(&entry.path)
                    .or_else(|| fills.then(|| piece.clone()));
                let variables = template.as_ref().map(|template| {
                    let (parameter, list) = variables.get_or_insert_with(|| {
                        (
                            ParameterRef::path_variables(track.id, device.id),
                            view.variables().into(),
                        )
                    });
                    (template, &*parameter, &*list, &entry.fields[..])
                });
                push(
                    &mut controls,
                    &routes,
                    target(&prepared.key),
                    &piece,
                    variables,
                    SendValues(send.into()),
                    (prepared.mode, view.instance.send_at_play),
                    &prepared.thresholds,
                );
            }
            continue;
        }
        for (parameter, piece) in host.addressed_parameters() {
            // `Project::parameter_recipients`: an enabled parameter that has an address (Device
            // On has none) and isn't Off.
            let sends = parameter.enabled && parameter.output.send_mode.sends();
            let Some(piece) = piece.filter(|_| sends) else {
                continue;
            };
            let Some(send) = send_values(&parameter) else {
                continue;
            };
            let thresholds: Arc<[f64]> = parameter.fields.iter().map(|f| f.threshold).collect();
            push(
                &mut controls,
                &routes,
                target(&parameter.key),
                &piece,
                None,
                send,
                (parameter.output.send_mode, true),
                &thresholds,
            );
        }
    }
    controls
}

/// The piece with its braces, the Surface's `TARGET_PATH` parameter, its variables and the
/// parameter's arguments.
type Taken<'a> = (
    &'a crate::model::OscAddress,
    &'a ParameterRef,
    &'a Arc<[crate::model::PathVariable]>,
    &'a [crate::model::FieldDef],
);

/// One parameter's control for each of the strip's routes. Where its address or an argument takes
/// a variable, `variables` holds what gives it: each control then carries what its slot resolves at
/// every send, else the stored value's address.
/// `mode` comes with whether the parameter also sends by itself (`Settings::send_at_play`).
#[allow(clippy::too_many_arguments)]
fn push(
    controls: &mut Vec<Control>,
    routes: &[crate::model::ParameterRoute],
    target: ParameterRef,
    piece: &crate::model::OscAddress,
    variables: Option<Taken>,
    send: SendValues,
    (mode, send_at_play): (crate::model::SendMode, bool),
    thresholds: &Arc<[f64]>,
) {
    let source = target.source();
    for route in routes {
        #[cfg(test)]
        built::control();
        let (address, variables) =
            match variables.and_then(|(template, parameter, list, fields)| {
                let address = route.address(template);
                let variables = VariableAddress::new(&address, parameter.clone(), list, fields)?;
                Some((address, Some(Arc::new(variables))))
            }) {
                Some(routed) => routed,
                None => (route.address(piece), None),
            };
        controls.push(Control {
            source,
            target: target.clone(),
            output: route.output,
            address,
            variables,
            send: send.clone(),
            settings: Settings {
                mode,
                thresholds: Arc::clone(thresholds),
                delay_ms: route.delay_ms,
                send_at_play,
            },
        });
    }
}

/// The one wire conversion boundary for manual and sampled parameter values.
pub(super) fn send_values(parameter: &crate::model::ParameterInfo<'_>) -> Option<SendValues> {
    let template = SendTemplate::new(parameter);
    Some(SendValues(
        template
            .convert(parameter.fields.iter().map(|f| f.value))?
            .into(),
    ))
}

/// Prepared at sync: enum strings and specs never need rebuilding on a frame.
#[derive(Clone)]
pub(super) struct SendTemplate {
    fields: Arc<[WireField]>,
}
#[derive(Clone)]
struct WireField {
    spec: crate::model::ParameterSpec,
    /// The model's one conversion decides what a value selects; this holds its inputs.
    conversion: crate::model::Conversion,
    /// The Enum options as send values, for `Wire::Option`.
    options: Arc<[SendValue]>,
    /// The parameter's mapping, where its kind has one; None passes the value through.
    mapping: Option<crate::model::Mapping>,
}
impl SendTemplate {
    pub fn new(parameter: &crate::model::ParameterInfo<'_>) -> Self {
        Self {
            fields: parameter
                .fields
                .iter()
                .map(|field| WireField {
                    spec: field.spec.clone().into_owned(),
                    conversion: field.conversion(),
                    options: field
                        .options
                        .iter()
                        .map(|o| SendValue::from(o.value.clone()))
                        .collect(),
                    mapping: parameter.mapping,
                })
                .collect(),
        }
    }

    /// Whether argument `index` is a number that moves in steps.
    pub fn stepped(&self, index: usize) -> bool {
        let field = &self.fields[index];
        !field.enumerated()
            && matches!(
                field.spec.kind,
                crate::model::ParameterKind::Quantised { .. }
            )
    }

    pub fn checked(&self, index: usize, value: f64) -> Option<f64> {
        let spec = &self.fields[index].spec;
        spec.check(value.clamp(spec.min, spec.max)).ok()
    }

    /// The control value argument `index` converts, before its mapping: the setter plus the
    /// offset, by the parameter flow's `effective_value`. An Enum's index passes as it is.
    pub fn effective(&self, index: usize, value: f64, offset: f64) -> f64 {
        let field = &self.fields[index];
        if field.enumerated() {
            value
        } else {
            crate::model::effective_value(&field.spec, value, offset)
        }
    }

    pub fn convert(&self, values: impl IntoIterator<Item = f64>) -> Option<Vec<SendValue>> {
        self.fields
            .iter()
            .zip(values)
            .map(|(field, value)| field.convert(value))
            .collect()
    }

    /// One complete sampled message: the control value each argument stands at, any modulation in it,
    /// through the parameter flow and the wire conversion.
    pub fn sample(&self, values: impl IntoIterator<Item = f64>) -> Option<SendValues> {
        let mut result = std::array::from_fn(|_| SendValue::Bool(false));
        for (out, (field, value)) in result.iter_mut().zip(self.fields.iter().zip(values)) {
            *out = field.convert(value)?;
        }
        Some(SendValues(ValueStorage::Sampled {
            values: result,
            len: self.fields.len(),
        }))
    }
}
impl WireField {
    /// An Enum's value is an option index, which the flow doesn't touch (`wire_input`).
    fn enumerated(&self) -> bool {
        self.conversion.control == crate::model::Control::Enum
    }

    fn convert(&self, value: f64) -> Option<SendValue> {
        use crate::model::Wire;
        let value = wire_input(&self.spec, self.mapping, self.conversion.control, value)?;
        Some(match self.conversion.wire(value)? {
            Wire::Float(v) => SendValue::Float(v),
            Wire::Int(v) => SendValue::Int(v),
            Wire::Bool(v) => SendValue::Bool(v),
            Wire::Option(index) => self.options.get(index)?.clone(),
            Wire::Colour(v) => SendValue::Colour(v),
            Wire::Hex(v, alpha) => SendValue::Hex(v, alpha),
        })
    }
}

/// Wire values stay typed through frame coalescing, including delayed edits.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum SendValue {
    Float(f32),
    Int(i32),
    Bool(bool),
    String(Arc<str>),
    Colour(Rgba),
    /// A colour as text, with its alpha or without it: written when it is sent.
    Hex(Rgba, bool),
}
impl From<OscArgument> for SendValue {
    fn from(value: OscArgument) -> Self {
        match value {
            OscArgument::Float(v) => Self::Float(v),
            OscArgument::Int(v) => Self::Int(v),
            OscArgument::Bool(v) => Self::Bool(v),
            OscArgument::String(v) => Self::String(v.into()),
            OscArgument::Colour(v) => Self::Colour(v),
        }
    }
}
impl SendValue {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Float(a), Self::Float(b)) => a.to_bits() == b.to_bits(),
            // Alpha it doesn't say changes nothing it sends.
            (Self::Hex(a, false), Self::Hex(b, false)) => a.opaque() == b.opaque(),
            _ => self == other,
        }
    }
    fn distance(&self, other: &Self) -> f64 {
        match (self, other) {
            (Self::Float(a), Self::Float(b)) => (f64::from(*a) - f64::from(*b)).abs(),
            (Self::Int(a), Self::Int(b)) => (f64::from(*a) - f64::from(*b)).abs(),
            (Self::Bool(a), Self::Bool(b)) => {
                if a == b {
                    0.0
                } else {
                    1.0
                }
            }
            _ => f64::INFINITY,
        }
    }
    fn argument(&self) -> rosc::OscType {
        match self {
            Self::Float(v) => rosc::OscType::Float(*v),
            Self::Int(v) => rosc::OscType::Int(*v),
            Self::Bool(v) => rosc::OscType::Bool(*v),
            Self::String(v) => rosc::OscType::String(v.to_string()),
            Self::Colour(v) => crate::sender::osc_colour(*v),
            Self::Hex(v, alpha) => rosc::OscType::String(v.hex(*alpha)),
        }
    }
}

/// Manual edits share snapshots; frame samples use bounded inline storage so retaining
/// a sample (including last-sent and delayed histories) never allocates or aliases mutation.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SendValues(pub ValueStorage);
// Boxing the bounded sample would reintroduce the per-frame allocation this storage avoids.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub(super) enum ValueStorage {
    Shared(Arc<[SendValue]>),
    Sampled {
        values: [SendValue; crate::model::FieldDef::MAX_ARGUMENTS],
        len: usize,
    },
}
impl std::ops::Deref for ValueStorage {
    type Target = [SendValue];
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Shared(values) => values,
            Self::Sampled { values, len } => &values[..*len],
        }
    }
}
impl PartialEq for ValueStorage {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}
impl From<Vec<SendValue>> for ValueStorage {
    fn from(values: Vec<SendValue>) -> Self {
        Self::Shared(values.into())
    }
}
impl From<&[SendValue]> for ValueStorage {
    fn from(values: &[SendValue]) -> Self {
        Self::Shared(values.into())
    }
}
#[cfg(test)]
impl ValueStorage {
    pub fn shared(&self) -> &Arc<[SendValue]> {
        match self {
            Self::Shared(values) => values,
            _ => panic!("expected shared manual values"),
        }
    }
}
impl From<SendValue> for SendValues {
    fn from(value: SendValue) -> Self {
        Self(ValueStorage::Shared(Arc::from([value])))
    }
}
impl From<f32> for SendValues {
    fn from(value: f32) -> Self {
        SendValue::Float(value).into()
    }
}
impl SendValues {
    pub fn same(&self, other: &Self) -> bool {
        self.0.len() == other.0.len() && self.0.iter().zip(other.0.iter()).all(|(a, b)| a.same(b))
    }
    pub fn holds(&self, last: &Self, thresholds: &[f64]) -> bool {
        !self.same(last)
            && self.0.len() == last.0.len()
            && self.0.len() == thresholds.len()
            && self
                .0
                .iter()
                .zip(last.0.iter())
                .zip(thresholds)
                .all(|((a, b), threshold)| {
                    std::mem::discriminant(a) == std::mem::discriminant(b)
                        && (a.same(b) || a.distance(b) < *threshold)
                })
    }
    pub fn arguments(&self) -> Vec<rosc::OscType> {
        self.0.iter().map(SendValue::argument).collect()
    }
}

/// Test-only count of the controls built on this thread, so a test can show what an edit rebuilt.
#[cfg(test)]
pub(crate) mod built {
    use std::cell::Cell;
    thread_local! {
        static CONTROLS: Cell<usize> = const { Cell::new(0) };
    }
    pub(crate) fn reset() {
        CONTROLS.set(0);
    }
    pub(crate) fn controls() -> usize {
        CONTROLS.get()
    }
    pub(super) fn control() {
        CONTROLS.set(CONTROLS.get() + 1);
    }
}

#[cfg(test)]
mod cache_tests;
#[cfg(test)]
pub(super) mod lookups;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        DeviceId, DeviceRef, EntryKey, FieldDef, FieldKey, FieldType, OscAddress, ParameterDef,
        SendMode, Track,
    };

    /// One parameter with an argument of each wire type, so one table covers every conversion.
    fn project() -> (Project, ParameterRef) {
        let mut track = Track::new(TrackId(1), "Track", 0);
        let mut definitions = crate::model::Definitions::default();
        let device = track.first_surface_mut_or_insert(&mut definitions, || DeviceId(1));
        let fields = [
            ("f", FieldType::Float),
            ("i", FieldType::Int),
            ("b", FieldType::Bool),
            ("e", FieldType::String),
        ]
        .map(|(key, kind)| FieldDef::new(FieldKey(key.into()), kind, true))
        .to_vec();
        device.into_definition().parameters.push(ParameterDef {
            key: EntryKey("p".into()),
            name: String::new(),
            path: OscAddress::Relative("/p".into()),
            fields,
            send_mode: SendMode::Continuous,
            description: String::new(),
            source: None,
        });
        let target = ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(DeviceId(1)),
            key: crate::model::ParameterKey("p".into()),
        };
        let mut project = Project {
            tracks: vec![track],
            definitions,
            ..Project::default()
        };
        project.seed_values();
        (project, target)
    }

    #[test]
    fn a_sent_frame_converts_as_every_other_client_does() {
        let (project, target) = project();
        let info = project.parameter(&target).unwrap();
        let template = SendTemplate::new(&info);
        // Whole and fractional values, and the Enum's two option indexes.
        for value in [0.0, 0.4, 0.5, 1.0] {
            for (position, field) in info.fields.iter().enumerate() {
                assert_eq!(
                    template.fields[position].convert(value),
                    field.argument(value).map(SendValue::from),
                    "{} at {value}",
                    field.key.0
                );
            }
        }
    }

    #[test]
    fn every_parameter_takes_the_pipeline_except_that_an_enum_index_past_its_options_sends_nothing()
    {
        let (project, target) = project();
        let info = project.parameter(&target).unwrap();
        let template = SendTemplate::new(&info);
        // A Float past its range is clamped to the spec first.
        assert_eq!(template.fields[0].convert(1.6), Some(SendValue::Float(1.0)));
        // An Enum index past its options selects nothing, here and in every other client.
        assert_eq!(template.fields[3].convert(5.0), None);
        assert_eq!(template.convert([0.0, 0.0, 0.0, 2.0]), None);
        assert_eq!(info.fields[3].argument(2.0), None);
        // A negative index saturates to the first option, as everywhere.
        assert_eq!(
            template.fields[3].convert(-3.0),
            template.fields[3].convert(0.0)
        );
    }

    #[test]
    fn a_surface_value_passes_the_pipeline_untouched_whatever_its_range() {
        let (mut project, target) = project();
        // A range wider than a default Mapping's [0, 1] input must not squeeze the value.
        let field = &mut project.definition_of_mut(DeviceId(1)).unwrap().parameters[0].fields[0];
        field.range = Some([0.0, 127.0]);
        let key = field.key.clone();
        project.tracks[0].devices[0]
            .surface_mut()
            .unwrap()
            .values
            .set_number(&EntryKey("p".into()), &key, 100.5);
        let info = project.parameter(&target).unwrap();
        let template = SendTemplate::new(&info);
        assert_eq!(
            template.fields[0].convert(100.5),
            Some(SendValue::Float(100.5))
        );
        assert_eq!(
            template.fields[1].convert(0.3),
            Some(SendValue::Int(0)),
            "an Int argument still rounds after the pipeline"
        );
    }
}
