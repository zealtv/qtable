//! Typed field identities keep UI drafts separate from the authoritative model.
use std::collections::HashMap;

use crate::control_focus::ControlKey;
use qtable_engine::model::{
    DeliveryParameter, DeviceId, LfoParameter, ParticleOutput, ParticleParameter, RemapNumber,
    SceneId, TrackId,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ClipField {
    Name,
    Length,
    Start,
    End,
    Position,
    FollowTime,
    ChanceA,
    ChanceB,
    PercentA,
    PercentB,
    Multiplier,
    EventArgument {
        event: usize,
        argument: usize,
    },
    /// The selected hit's Chance, by the hit it edits.
    HitChance {
        event: usize,
    },
    /// The selected envelope point's position, value and curve. The point is the editor's
    /// selection, so its drafts are dropped whenever that selection changes.
    PointPosition,
    /// By the number's place in the point: 0 for a slider's one.
    PointValue(usize),
    PointCurve,
    LaneMarker(crate::inspector::lane_view::region::Field),
    /// A variable's field in the hit row's Variables group: by the first selected hit it edits
    /// and the field's place in the group.
    HitPath {
        event: usize,
        place: usize,
    },
    /// The Message field: a new message, or the selected message lane retyped. The draft
    /// belongs to the lane it was typed for and is dropped when another is selected.
    Message,
}

/// A field of the selected entry of a Surface device, or of the Surface itself (`Path`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SurfaceField {
    Path,
    /// The name of the definition the Surface uses.
    DefinitionName,
    Name,
    EntryPath,
    Definition(usize, DefinitionField),
    Face(bool, usize, usize),
    /// A variable's control in the face's VARIABLES section, by the variable's place.
    Variable(usize),
    /// The selected variable's Name and Values in the entry editor.
    VariableName,
    VariableValues,
    /// A figure of the open colour popup.
    Colour(ColourFigure),
}

/// The figures of a colour popup, in Tab's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ColourFigure {
    Hue,
    Saturation,
    Brightness,
    Hex,
}

impl ColourFigure {
    pub(crate) const ALL: [Self; 4] = [Self::Hue, Self::Saturation, Self::Brightness, Self::Hex];

    pub(crate) fn draft(self, device: DeviceId) -> DraftKey {
        DraftKey::Surface(device, SurfaceField::Colour(self))
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Hue => "Hue",
            Self::Saturation => "Sat",
            Self::Brightness => "Bri",
            Self::Hex => "Hex",
        }
    }
}

/// A text field of a Particles device's face or editor: a parameter typed as a number, or one of
/// its settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ParticlesField {
    Parameter(ParticleParameter),
    Seed,
    IdOffset,
    XMin,
    XMax,
    YMin,
    YMax,
    Units,
    /// A template's address.
    Address(ParticleOutput),
    /// The value of a template's constant argument, by its place in the argument list.
    Constant(ParticleOutput, usize),
}

/// A control of a Delivery that a value belongs to: its pick, how many arguments its key takes, or one of
/// its parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum DeliveryField {
    Messages,
    KeyArguments,
    Parameter(DeliveryParameter),
}

/// A text field of an open Remap: its pick, its Send As with its variable's values, or the address or a
/// number of one of its rows, known by the argument the row takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum RemapField {
    Messages,
    SendAs,
    Values,
    /// The Address of the row that takes this argument.
    Address(u8),
    Number(u8, RemapBox),
}

/// A number box of a Remap's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum RemapBox {
    /// Which argument the row takes.
    Argument,
    InStart,
    InEnd,
    /// Out Start, Out End or Curve, which a lane or a knob moves too.
    Moved(RemapNumber),
}

/// A number or a list on an LFO's face: a parameter of its own, or a number of the row with this id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum LfoField {
    Parameter(LfoParameter),
    Depth(u32),
    Curve(u32),
}

/// A text field of a Triggers device's expanded face: the device's Path in the title strip, or
/// the selected row's Name and Message, typed in place. With no row selected, Message is the
/// last row's field, where a new message is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum TriggersField {
    Path,
    Name,
    Message,
    /// A row's fire button, by the row's place: the focus identity of a button, never a draft.
    Fire(usize),
}

/// A property of one ordered field in the selected Surface entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum DefinitionField {
    Name,
    Min,
    Max,
    Default,
    Threshold,
    OptionLabel(usize),
    OptionValue(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SceneField {
    Name,
    Tempo,
    Signature,
    FollowTime,
    ChanceA,
    ChanceB,
    PercentA,
    PercentB,
}

/// A track's own fields, after the LOM's Track: its name, delay and path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum TrackField {
    Name,
    Delay,
    Path,
}

/// A setting of an output track: its endpoint and stage (`output_detail`), and its latency,
/// edited on the strip's Track Delay row (`delay_fields`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum OutputField {
    Host,
    Port,
    Latency,
    FrameRate,
    Budget,
    Refresh,
}

/// A field as a domain plus a field. The domain names the panel or LOM object that owns the
/// field's commit, so adding a field touches only that domain's field enum and its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum DraftKey {
    Tempo,
    SignatureNumerator,
    SignatureDenominator,
    Clip {
        track: TrackId,
        slot: usize,
        field: ClipField,
    },
    Scene {
        scene: SceneId,
        field: SceneField,
    },
    Surface(DeviceId, SurfaceField),
    Particles(DeviceId, ParticlesField),
    Triggers(DeviceId, TriggersField),
    Delivery(DeviceId, DeliveryField),
    Remap(DeviceId, RemapField),
    Lfo(DeviceId, LfoField),
    /// A Monitor's address filter while it is typed. The face filters by the draft at once, and
    /// one `SetMonitor` edit lands on Enter, when focus leaves the field or after a short pause.
    Monitor(DeviceId),
    Track(TrackId, TrackField),
    Output(TrackId, OutputField),
    /// A cell of the mapping list: a row's Min, Max, Mode or Takeover.
    Mapping(qtable_engine::model::MappingId, crate::map_mode::Cell),
}

impl DraftKey {
    pub(crate) fn clip(track: TrackId, slot: usize, field: ClipField) -> Self {
        Self::Clip { track, slot, field }
    }

    pub(crate) fn scene(scene: SceneId, field: SceneField) -> Self {
        Self::Scene { scene, field }
    }

    pub(crate) fn input_id(self) -> iced::widget::Id {
        iced::widget::Id::from(format!("field:{self:?}"))
    }

    fn is_inspector(self) -> bool {
        matches!(
            self,
            Self::Clip { .. } | Self::Scene { .. } | Self::Track(_, TrackField::Name)
        )
    }
}

/// The control layer names a text input by the key it is given, and never reads the key.
impl ControlKey for DraftKey {
    type Help = crate::info::Id;

    fn input_id(self) -> iced::widget::Id {
        DraftKey::input_id(self)
    }
}

// The control layer's types as the app uses them, keyed by `DraftKey`.
pub(crate) type ControlId = crate::control_focus::ControlId<DraftKey>;
pub(crate) type ControlFocus = crate::control_focus::ControlFocus<DraftKey>;
pub(crate) type Control<K> = crate::control::Control<K, DraftKey>;
pub(crate) type Controls<'a> = crate::control::Controls<'a, DraftKey>;

#[derive(Default)]
pub(crate) struct Drafts {
    pub values: HashMap<DraftKey, String>,
    pub errors: HashMap<DraftKey, String>,
}

impl Drafts {
    /// Drops the draft and error of one field, once its edit has landed.
    pub(crate) fn forget(&mut self, key: DraftKey) {
        self.values.remove(&key);
        self.errors.remove(&key);
    }

    /// Preserve Routes-tab drafts across inspector selection/structural changes.
    pub(crate) fn clear_inspector(&mut self) {
        self.values.retain(|key, _| !key.is_inspector());
        self.errors.retain(|key, _| !key.is_inspector());
    }
}

/// A rejected draft wins; otherwise expose an invalid stored value until editing starts.
/// Deriving this from the model keeps load errors visible after selection changes/Escape.
pub(crate) fn field_error(
    values: &HashMap<DraftKey, String>,
    errors: &HashMap<DraftKey, String>,
    key: DraftKey,
    validation: Result<(), qtable_engine::model::ModelError>,
) -> Option<String> {
    errors.get(&key).cloned().or_else(|| {
        if values.contains_key(&key) {
            None
        } else {
            validation.err().map(|error| error.to_string())
        }
    })
}

impl Drafts {
    pub(crate) fn address_error(
        &self,
        key: DraftKey,
        validation: Result<(), qtable_engine::model::ModelError>,
    ) -> Option<String> {
        field_error(&self.values, &self.errors, key, validation)
    }
}
