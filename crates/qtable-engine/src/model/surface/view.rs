//! The resolved view of a Surface: the one way to reach "the Surface on this device".
//!
//! A Surface is a *definition* (the receiver's entries: events, parameters, their arguments), kept
//! once in the project's registry (`Project.definitions`), used through an *instance* on a track's
//! chain (`SurfaceDevice`: which definition, the Target Path, the current values). The view joins
//! the two, so no reader needs to know which half holds what.
//!
//! This module is the only place that matches `DeviceKind::Surface` to find a Surface. A caller
//! asks `Device::surface_view`, `Track::surface_view`, `Track::surfaces` or `Project::surface_view`
//! (and the `_mut` forms); a `DeviceKind::Surface(..)` pattern or a `.surface()` elsewhere is a bug.
use super::*;

/// The Surface on a chain device, read: the device (name, Device On), its per-track state and the
/// definition it uses.
#[derive(Clone, Copy)]
pub struct SurfaceView<'a> {
    pub device: &'a Device,
    /// Per track: the Target Path and the current values.
    pub instance: &'a SurfaceDevice,
    /// From the project's registry: the entries, shared by every Surface that uses it.
    pub definition: &'a DefinitionData,
}

impl<'a> SurfaceView<'a> {
    pub fn id(&self) -> DeviceId {
        self.device.id
    }

    /// The Target Path: per track.
    pub fn path(&self) -> &'a Path {
        &self.instance.path
    }

    /// An entry's address before track and output resolution: an absolute one as it is, a
    /// relative one under this Surface's Path, each path variable at the Surface's value. The one
    /// place that composes the two, so playback, previews and `MakeRelative`'s check agree on it.
    pub fn piece(&self, entry_path: &OscAddress) -> OscAddress {
        self.piece_for(entry_path, &NO_PINS)
    }

    /// `piece` for a hit that pins `pins`: each variable at its pinned value, else the Surface's
    /// (`variable_value`).
    pub fn piece_for(&self, entry_path: &OscAddress, pins: &PathValues) -> OscAddress {
        match entry_path {
            OscAddress::Absolute(_) => entry_path.clone(),
            OscAddress::Relative(_) => {
                OscAddress::Relative(resolve_address(&self.resolved_path(pins), entry_path))
            }
        }
    }

    /// A relative parameter's piece with the braces of the Target Path in place, for the
    /// scheduler to fill at each send (the model reads a parameter's address through `piece`, at
    /// the control's stored value) from the variables' values then (decided 2026-12-09).
    /// None for an absolute entry, which ignores the Target Path, and for a Target Path that
    /// places no variable.
    pub(crate) fn parameter_template(&self, entry_path: &OscAddress) -> Option<OscAddress> {
        let path = self.path().as_str();
        (matches!(entry_path, OscAddress::Relative(_))
            && path.contains('{')
            && !self.instance.variables.is_empty())
        .then(|| OscAddress::Relative(resolve_address(path, entry_path)))
    }

    /// The events the definition declares, in definition order.
    pub fn events(&self) -> &'a [EventDef] {
        &self.definition.events
    }

    /// The parameters the definition declares, in definition order.
    pub fn parameters(&self) -> &'a [ParameterDef] {
        &self.definition.parameters
    }

    pub fn event(&self, key: &EntryKey) -> Option<&'a EventDef> {
        self.definition.event(key)
    }

    pub fn parameter(&self, key: &ParameterKey) -> Option<&'a ParameterDef> {
        self.definition.parameter(key)
    }

    /// The current value this Surface holds for an argument, if any.
    pub fn current(&self, entry: &EntryKey, field: &FieldKey) -> Option<&'a CurrentValue> {
        self.instance.values.get(entry, field)
    }

    /// The current numeric value of an entry's argument, as the face shows it: what is held, or
    /// the argument's default while none is. None for an entry or argument the definition lacks,
    /// and for a Text argument, which holds no number. Events and parameters share one key space.
    pub fn value(&self, entry: &EntryKey, field: &FieldKey) -> Option<f64> {
        let (fields, _) = self.definition.entry_fields(entry)?;
        let field = fields.iter().find(|f| &f.key == field)?;
        (field.control != Control::Text).then(|| self.number(entry, field))
    }

    /// `value` for an argument already in hand: what is held, or its default.
    pub fn number(&self, entry: &EntryKey, field: &FieldDef) -> f64 {
        self.current(entry, &field.key)
            .and_then(CurrentValue::number)
            .unwrap_or_else(|| field.default_value())
    }

    /// The current text of a Text argument: what is held, or its default while none is.
    pub fn text(&self, entry: &EntryKey, field: &FieldDef) -> String {
        match self.current(entry, &field.key) {
            Some(CurrentValue::Text(text)) => text.clone(),
            _ => match &field.default {
                OscArgument::String(text) => text.clone(),
                _ => String::new(),
            },
        }
    }

    /// The argument a bang sends for an event's field: its current value, or the default.
    pub fn current_argument(&self, entry: &EntryKey, field: &FieldDef) -> OscArgument {
        field.current_argument(self.current(entry, &field.key))
    }
}

/// The Surface on a chain device, for writing. The two halves are separate borrows, so a site that
/// edits the Target Path or a value says `instance_mut`, and one that edits the entries says
/// `definition_mut` (which copies the definition first if an undo snapshot still shares it).
pub struct SurfaceViewMut<'a> {
    device: DeviceId,
    instance: &'a mut SurfaceDevice,
    definition: &'a mut Definition,
}

impl<'a> SurfaceViewMut<'a> {
    pub fn id(&self) -> DeviceId {
        self.device
    }

    /// Per-track state: the Target Path, current values.
    pub fn instance_mut(&mut self) -> &mut SurfaceDevice {
        self.instance
    }

    /// The entries: events and parameters and their arguments.
    pub fn definition_mut(&mut self) -> &mut DefinitionData {
        self.definition.make_mut()
    }

    /// Both halves at once, for an edit that changes an entry and the values it holds.
    pub fn split(&mut self) -> (&mut SurfaceDevice, &mut DefinitionData) {
        (self.instance, self.definition.make_mut())
    }

    /// `definition_mut`, for a borrow that outlives this handle: a reference into the entries.
    pub fn into_definition(self) -> &'a mut DefinitionData {
        self.definition.make_mut()
    }

    /// `instance_mut`, for a borrow that outlives this handle. Leaves the definition shared.
    pub fn into_instance(self) -> &'a mut SurfaceDevice {
        self.instance
    }

    /// `split`, for borrows that outlive this handle.
    pub fn into_split(self) -> (&'a mut SurfaceDevice, &'a mut DefinitionData) {
        (self.instance, self.definition.make_mut())
    }
}

impl DeviceKind {
    /// The Surface's stored instance, or None for any other kind. The match stays exhaustive, so a
    /// new kind fails to compile here until it says what it answers. Tests and fixtures read it
    /// directly; app code goes through `Device::surface_view`.
    pub fn surface(&self) -> Option<&SurfaceDevice> {
        match self {
            Self::Surface(surface) => Some(surface),
            Self::Monitor(_)
            | Self::Particles(_)
            | Self::Triggers(_)
            | Self::Delivery(_)
            | Self::Remap(_)
            | Self::Lfo(_) => None,
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) | Self::Pulse(_) => None,
        }
    }

    pub fn surface_mut(&mut self) -> Option<&mut SurfaceDevice> {
        match self {
            Self::Surface(surface) => Some(surface),
            Self::Monitor(_)
            | Self::Particles(_)
            | Self::Triggers(_)
            | Self::Delivery(_)
            | Self::Remap(_)
            | Self::Lfo(_) => None,
            #[cfg(feature = "test-kinds")]
            Self::Probe(_) | Self::Pulse(_) => None,
        }
    }
}

impl Device {
    /// A Surface device holding `instance`, named `name`.
    pub fn new_surface(id: DeviceId, name: impl Into<String>, instance: SurfaceDevice) -> Self {
        Self {
            name: name.into(),
            ..Self::new(id, DeviceKind::Surface(instance))
        }
    }

    /// This device's Surface, resolved through `definitions`; None for any other kind, or for a
    /// Surface whose definition isn't there (validation refuses that).
    pub fn surface_view<'a>(&'a self, definitions: &'a Definitions) -> Option<SurfaceView<'a>> {
        let instance = self.kind.surface()?;
        Some(SurfaceView {
            device: self,
            instance,
            definition: definitions.get(instance.definition)?,
        })
    }

    pub fn surface_view_mut<'a>(
        &'a mut self,
        definitions: &'a mut Definitions,
    ) -> Option<SurfaceViewMut<'a>> {
        let device = self.id;
        let instance = self.kind.surface_mut()?;
        let definition = definitions.entry_mut(instance.definition)?;
        Some(SurfaceViewMut {
            device,
            instance,
            definition,
        })
    }

    /// The Surface's stored instance, for tests and fixtures that build or read it directly. Code
    /// that runs in the app asks `surface_view`; `tests/surface_view_seam.rs` keeps it so.
    pub fn surface(&self) -> Option<&SurfaceDevice> {
        self.kind.surface()
    }

    /// `target`, for building a Surface's stored instance in a test or fixture.
    pub fn surface_mut(&mut self) -> Option<&mut SurfaceDevice> {
        self.kind.surface_mut()
    }

    pub fn is_surface(&self) -> bool {
        self.kind.surface().is_some()
    }

    /// The definition this device's Surface uses, if it is a Surface.
    pub fn definition_id(&self) -> Option<DefinitionId> {
        Some(self.kind.surface()?.definition)
    }
}

impl Track {
    pub fn surface_view<'a>(
        &'a self,
        definitions: &'a Definitions,
        device: DeviceId,
    ) -> Option<SurfaceView<'a>> {
        self.device(device)?.surface_view(definitions)
    }

    pub fn surface_view_mut<'a>(
        &'a mut self,
        definitions: &'a mut Definitions,
        device: DeviceId,
    ) -> Option<SurfaceViewMut<'a>> {
        self.device_mut(device)?.surface_view_mut(definitions)
    }

    /// The chain's Surfaces, in chain order.
    pub fn surfaces<'a>(
        &'a self,
        definitions: &'a Definitions,
    ) -> impl Iterator<Item = SurfaceView<'a>> + 'a {
        self.devices
            .iter()
            .filter_map(move |device| device.surface_view(definitions))
    }
}

impl Project {
    /// The Surface on a device anywhere in the set (a track, an output or Main).
    pub fn surface_view(&self, device: DeviceId) -> Option<SurfaceView<'_>> {
        self.device(device)?.1.surface_view(&self.definitions)
    }

    /// `surface_view`, for writing. Takes mutable access to the one track that holds the device.
    pub fn surface_view_mut(&mut self, device: DeviceId) -> Option<SurfaceViewMut<'_>> {
        let (track, definitions) = self.device_owner_mut(device)?;
        track.surface_view_mut(definitions, device)
    }

    /// The definition a Surface device uses.
    pub fn definition_of(&self, device: DeviceId) -> Option<&DefinitionData> {
        Some(self.surface_view(device)?.definition)
    }

    /// `definition_of`, for writing the entries (every Surface that uses the definition sees the
    /// change).
    pub fn definition_of_mut(&mut self, device: DeviceId) -> Option<&mut DefinitionData> {
        Some(self.surface_view_mut(device)?.into_definition())
    }
}

#[cfg(test)]
mod tests;
