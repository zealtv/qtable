//! Editable project data, independent of playback and the project-file format.
//!
//! Public fields allow command clients to assemble edits; call [`Project::validate`]
//! before accepting an edit or loading it into playback. IDs survive reordering.

use serde::de::{Error as DeError, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{HashMap, HashSet};
use std::fmt;

/// One beat is a quarter note. 960 ticks exactly represent common straight,
/// dotted and triplet note values; finer input must be rounded at the boundary.
pub const TICKS_PER_BEAT: u64 = 960;

/// Maximum absolute track delay in milliseconds (inclusive).
/// qtable's safety limit bounds delay-driven speculative planning to one second;
/// decided 2026-10-11.
pub const MAX_TRACK_DELAY_MS: f64 = 1000.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelError(pub String);

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for ModelError {}

type ModelResult<T = ()> = Result<T, ModelError>;

fn require(condition: bool, message: &str) -> ModelResult {
    if condition {
        Ok(())
    } else {
        Err(ModelError(message.to_owned()))
    }
}

macro_rules! id_type {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub struct $name(pub u64);
    };
}

id_type!(TrackId);

id_type!(SceneId);
id_type!(ClipId);
id_type!(DeviceId);
id_type!(MappingId);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Colour {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Colour {
    /// Black marks a colour nobody chose (a missing field, an old file). Live
    /// never shows black, so loading replaces it from the palette.
    pub const UNSET: Colour = Colour {
        red: 0,
        green: 0,
        blue: 0,
    };

    pub fn is_unset(self) -> bool {
        self == Self::UNSET
    }
}

pub(crate) fn unset_colour() -> Colour {
    Colour::UNSET
}

mod address;
mod ancestors;
mod capabilities;
mod clip_speed;
mod colour;
mod curve_fit;
mod delay;
mod device;
mod envelope;
pub use envelope::*;
mod event;
mod expression;
mod figure;
pub use event::{
    EventCarry, EventHost, EventInfo, EventMessage, EventValues, HitMessage, HitValues, KindEvents,
};
pub(crate) use expression::{
    AtCursor, Typed, lane_hash, name_at, opens_read, quote_older, quote_older_address, row_key,
    typed_at,
};
pub use expression::{
    ClipTime, Completion, Draw, Expression, Gives, NAMES, NO_END, Name, NameGroup, Offer,
    OfferKind, Place, ROW_NAMES, Reach, ReadType, ReadValue, Reference, RenamedRead, RowHit,
    RowRead, RowReads, RowValue, SHUFFLE_MAX, SendAt, SendTime, Summary, TimeRead, fire_key,
    session_seed,
};
mod grouping;
mod lane_colour;
mod lane_cut;
mod lane_join;
mod lane_numbers;
mod main_track;
mod message;
mod message_block;
pub use message_block::*;
mod setter;
pub use setter::{Assign, ResolvedSetter, Setter};
mod mixer;
mod modulation;
pub use modulation::{DepthRange, MAX_MODULATION_ROWS, ModulationRow, Polarity, keep_rows_among};
mod osc;
pub use message::*;
mod output_checks;
mod output_stage;
mod parameter;
mod path;
mod pick;
mod project;
mod quantisation;
pub mod region;
mod remote;
mod shape;
mod simplify;
mod strip_ids;
mod surface;
mod time;
mod topology;
mod track_facts;
mod track_kind;
mod validate;
pub use address::{EntryAddress, PathLevel, resolve_address};
pub use ancestors::{Ancestor, Ancestors};
pub use capabilities::{Capabilities, Region, device_refusal};
pub use clip_speed::SpeedChange;
pub use colour::LIVE_CLIP_PALETTE;
pub use device::*;
pub use figure::{Figure, figure_points, placed};
pub use lane_colour::{ColourForm, colour_of, point_colour};
pub use lane_cut::LaneEdge;
pub use lane_numbers::{LaneNumber, LaneNumbers, LaneReader, MAX_LANE_NUMBERS};
pub use main_track::Main;
pub use mixer::{MixerState, SoloLook, Valve};
pub use osc::*;
mod row_line;
pub use output_stage::{BUDGET, EVERY_FRAME_RATE_NOTICE, FRAME_RATE, OutputStage, REFRESH};
pub use parameter::{
    ArgumentInfo, DeviceHost, DeviceRef, FieldInfo, FieldRef, Mapping, MappingError,
    OUTPUT_LATENCY, Parameter, ParameterHost, ParameterInfo, ParameterKey, ParameterKind,
    ParameterOutput, ParameterRef, ParameterSpec, STREAM_RATE, SendMode, THRESHOLD, TRACK_DELAY,
    Unit, effective_value, format_float, parameter_value_flow,
};
pub(crate) use parameter::{ParameterRoute, wire_input};
pub use path::{Path, lead_with_slash};
pub use pick::{MAX_PICK, Pick};
pub use project::*;
pub use quantisation::*;
pub use remote::{
    ACTIVATOR_WINDOW, ControlAccess, ControlDescriptor, ControlKind, ControlRef, ControlValue,
    DEFAULT_SENSITIVITY, Facet, Facets, Handle, HandleMove, JointPlayed, KeyName, KeySource,
    Limits, MidiMessage, MidiSource, PickedColours, RelativeEncoding, RemoteMapping,
    SENSITIVITY_RANGE, SceneNavigation, Source, SourceMode, TEMPO_RANGE, Takeover,
    TransportControl, UNRANGED_FLOAT, UNRANGED_INT, control_address, control_limits,
    describe_control, describe_value, learn_range, parse_control_address,
};
pub(crate) use row_line::{PlacedRead, RowLine, read_row_expression, read_row_line, setter_sides};
pub use shape::{Link, MIN_SHAPE_SPAN, Shape, shape_points};
pub use simplify::{
    simplify_colour_points, simplify_points, simplify_tolerance, simplify_whole_points, thin,
};
pub use surface::*;
pub use time::{
    BeatTime, Meter, SCENE_SIGNATURE_DENOMINATORS, SCENE_SIGNATURE_NUMERATORS, Tempo, TimeSignature,
};
pub use topology::{SiblingRun, Topology};
pub use track_facts::TrackFacts;
pub use track_kind::TrackKind;
mod address_validation;
use address_validation::{advise_brace, refuse_braces, validate_stored_address};
pub use address_validation::{validate_address, validate_address_part};
#[cfg(test)]
pub(crate) use validate::StoredChecks;
pub(crate) use validate::validate_route;
#[cfg(test)]
mod group_shape_tests;
#[cfg(test)]
mod mixer_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod topology_tests;
#[cfg(test)]
mod track_facts_tests;
