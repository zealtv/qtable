//! The Particles device: a Generator that moves a fixed number of points generatively and sends a
//! stream of its own, through its track's routes, in a form the user defines. It sets no
//! parameter on a Surface.
//!
//! What the device stores falls in two halves:
//!
//! - **Parameters** (`ParticleValues`), read at every tick: count, size, the motion's own
//!   parameters, centre and spread, edges, rate, Clear. Ordinary automatable parameters with no
//!   address (`parameters.rs`).
//! - **Settings** (`ParticlesSettings`), read once when the generator is built: the seed, the id
//!   offset, the bounds the points are sent in (and a label for their units), the message form and
//!   the Update, Start and End templates (`template.rs`). Changing one is an edit of the
//!   settings, and rebuilds the generator, which keeps its points.
//!
//! Nothing here names a receiver. The defaults fill the settings with one common shape (a point
//! as `/pt id x y size 1`, `/pt/clear id` when it leaves, in a room 10 by 8 metres); a user
//! changes any of it. This is the declaration half of the generator contract; the simulation is
//! the runtime half (`crate::generator`).
use super::*;

mod parameters;
mod template;

pub use parameters::{ParticleEdges, ParticleMotion, ParticleParameter, ParticleValues};
pub use template::{
    DATAGRAM_LIMIT, MAX_CONSTANT_TEXT, MAX_FRAME_POINT_ARGUMENTS, MAX_TEMPLATE_ARGUMENTS,
    MessageTemplate, PointField, TemplateArgument,
};

/// The most points the device moves. A point lives in a fixed slot, `0` to this less one.
pub const MAX_POINTS: usize = 64;
/// The largest id offset: the last point's id still fits an OSC Int.
pub const MAX_ID_OFFSET: i32 = i32::MAX - MAX_POINTS as i32;

/// The longest units label.
pub const MAX_UNITS_LABEL: usize = 16;

/// The largest magnitude a bound may have: far outside any room, and well inside an OSC float.
const MAX_BOUND: f64 = 1.0e9;

/// What the points do when sent: one message per point each tick, or one frame per tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParticleForm {
    /// One Update message per point.
    #[default]
    PerPoint,
    /// One message per tick: the Update template's address, an Int count, then every point's
    /// Update arguments in turn. A receiver that replaces its whole set from a frame takes this
    /// form, and cannot mix it with another sender. It grows with the count (`frame_capacity`).
    Frame,
}

impl ParticleForm {
    pub const ALL: [Self; 2] = [Self::PerPoint, Self::Frame];

    /// The name a face shows for it.
    pub fn label(self) -> &'static str {
        match self {
            Self::PerPoint => "Per point",
            Self::Frame => "Frame",
        }
    }
}

/// The rectangle the points are sent in, in the receiver's units. The simulation works inside it
/// as 0 to 1 on each axis.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParticleBounds {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

impl Default for ParticleBounds {
    fn default() -> Self {
        Self {
            x_min: 0.0,
            x_max: 10.0,
            y_min: 0.0,
            y_max: 8.0,
        }
    }
}

impl ParticleBounds {
    pub fn x_span(&self) -> f64 {
        self.x_max - self.x_min
    }

    pub fn y_span(&self) -> f64 {
        self.y_max - self.y_min
    }

    /// The one scale every length shares, on both axes: the larger span.
    pub fn size_scale(&self) -> f64 {
        self.x_span().max(self.y_span())
    }

    fn validate(&self) -> ModelResult {
        for (low, high) in [(self.x_min, self.x_max), (self.y_min, self.y_max)] {
            require(
                low.abs() <= MAX_BOUND && high.abs() <= MAX_BOUND,
                "bounds must be finite and within 1e9",
            )?;
            require(low < high, "a bound's minimum must be below its maximum")?;
        }
        Ok(())
    }
}

/// One of the messages the device sends, in the order the declaration lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParticleOutput {
    /// Every point, every tick (the frame form's one message, when that form is chosen).
    Update,
    /// A point appearing.
    Start,
    /// A point leaving.
    End,
}

impl ParticleOutput {
    /// The three outputs, Update first.
    pub const ALL: [Self; 3] = [Self::Update, Self::Start, Self::End];

    /// The stable key the declaration names it by.
    pub fn key(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Start => "start",
            Self::End => "end",
        }
    }

    /// The name a face shows for it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Update => "Update",
            Self::Start => "Start",
            Self::End => "End",
        }
    }

    fn class(self) -> StreamClass {
        match self {
            Self::Update => StreamClass::Value,
            Self::Start | Self::End => StreamClass::Event,
        }
    }
}

/// What the device reads once, when its generator is built.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ParticlesSettings {
    /// Seeds the stream's random source: the same seed, parameters and timeline give the same
    /// stream.
    pub seed: u64,
    /// A point's id is this plus its slot, so several devices can share a receiver without
    /// clashing.
    pub id_offset: i32,
    pub bounds: ParticleBounds,
    /// What the bounds count, for a face to show ("m", "px"). Sent nowhere.
    pub units: String,
    pub form: ParticleForm,
    pub update: MessageTemplate,
    /// Sent when a point appears; None sends nothing.
    pub start: Option<MessageTemplate>,
    /// Sent when a point leaves; None sends nothing.
    pub end: Option<MessageTemplate>,
}

impl Default for ParticlesSettings {
    fn default() -> Self {
        use TemplateArgument::{Constant, Point};
        Self {
            seed: 1,
            id_offset: 0,
            bounds: ParticleBounds::default(),
            units: "m".into(),
            form: ParticleForm::PerPoint,
            update: MessageTemplate {
                address: OscAddress::Relative("/pt".into()),
                arguments: vec![
                    TemplateArgument::point(PointField::Id),
                    TemplateArgument::point(PointField::X),
                    TemplateArgument::point(PointField::Y),
                    TemplateArgument::point(PointField::Size),
                    Constant(OscArgument::Int(1)),
                ],
            },
            start: None,
            end: Some(MessageTemplate {
                address: OscAddress::Relative("/pt/clear".into()),
                arguments: vec![Point {
                    field: PointField::Id,
                    value_type: FieldType::Int,
                }],
            }),
        }
    }
}

impl ParticlesSettings {
    /// The template an output sends, None for a Start or End that is off.
    pub fn template(&self, output: ParticleOutput) -> Option<&MessageTemplate> {
        match output {
            ParticleOutput::Update => Some(&self.update),
            ParticleOutput::Start => self.start.as_ref(),
            ParticleOutput::End => self.end.as_ref(),
        }
    }

    /// The index the declaration gives `output` (`StreamDecl::outputs`, which lists only the
    /// outputs that are on, Update first), None for one that is off.
    pub fn output_index(&self, output: ParticleOutput) -> Option<usize> {
        self.template(output)?;
        let before = [
            ParticleOutput::Update,
            ParticleOutput::Start,
            ParticleOutput::End,
        ]
        .into_iter()
        .take_while(|other| *other != output)
        .filter(|other| self.template(*other).is_some())
        .count();
        Some(before)
    }

    /// Whether `slot`'s id, the offset plus the slot, fits an OSC Int for every slot.
    fn ids_fit(&self) -> bool {
        (0..=MAX_ID_OFFSET).contains(&self.id_offset)
    }

    pub fn validate(&self) -> ModelResult {
        self.validate_with(validate_address)
    }

    pub(super) fn validate_with(&self, address: fn(&str) -> ModelResult) -> ModelResult {
        require(
            self.ids_fit(),
            "the id offset must be at least 0, leaving room for 64 ids below 2147483647",
        )?;
        self.bounds.validate()?;
        require(
            self.units.chars().count() <= MAX_UNITS_LABEL
                && !self.units.chars().any(char::is_control),
            "the units label is at most 16 characters, with no control characters",
        )?;
        self.update.validate_with(address)?;
        for template in [&self.start, &self.end].into_iter().flatten() {
            template.validate_with(address)?;
        }
        if self.form == ParticleForm::Frame {
            require(
                self.update.arguments.len() <= MAX_FRAME_POINT_ARGUMENTS,
                "the frame form takes at most 7 arguments a point",
            )?;
        }
        Ok(())
    }
}

/// A Particles device's stored shape: its settings and its parameter values.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ParticlesDevice {
    pub settings: ParticlesSettings,
    pub values: ParticleValues,
}

impl ParticlesDevice {
    /// The stream it declares, from the stored device alone: Update always, Start and End when
    /// their templates are on, in that order. In the frame form Update is the frame message.
    pub fn stream(&self) -> StreamDecl {
        let outputs = [
            ParticleOutput::Update,
            ParticleOutput::Start,
            ParticleOutput::End,
        ]
        .into_iter()
        .filter_map(|output| {
            let template = self.settings.template(output)?;
            Some(StreamOutput {
                key: output.key().into(),
                name: output.name().into(),
                address: template.address.clone(),
                class: output.class(),
                ends: output == ParticleOutput::End,
            })
        })
        .collect();
        StreamDecl {
            outputs,
            seed: self.settings.seed,
        }
    }

    /// The most points whose frame message fits one datagram, as far as the stored address says
    /// (`frame_capacity_at` takes the address as sent), and at most `MAX_POINTS`. Meaningful for
    /// the frame form only.
    pub fn frame_capacity(&self) -> usize {
        self.frame_capacity_at(self.settings.update.address.text().len())
    }

    /// The most points whose frame message fits one datagram when the address on the wire is
    /// `address_len` bytes (the output's prefix, the groups' paths and the track's own path
    /// come in front of the stored one).
    pub fn frame_capacity_at(&self, address_len: usize) -> usize {
        (0..=MAX_POINTS)
            .rev()
            .find(|points| {
                self.settings.update.frame_bytes_at(address_len, *points) <= DATAGRAM_LIMIT
            })
            .unwrap_or(0)
    }

    /// The warning the frame form earns when `points` points outgrow one datagram at an address
    /// of `address_len` bytes: the receiver would get a message over the limit that the output
    /// sends plain and counts as oversize. A notice, not an error: the set is valid, and the
    /// user may raise the count anyway.
    pub fn frame_notice_at(&self, address_len: usize, points: usize) -> Option<String> {
        if self.settings.form != ParticleForm::Frame {
            return None;
        }
        let capacity = self.frame_capacity_at(address_len);
        (points > capacity).then(|| {
            format!("{points} points outgrow one datagram in the frame form above {capacity}")
        })
    }

    /// `frame_notice_at` for the stored address and the stored Count.
    pub fn frame_notice(&self) -> Option<String> {
        self.frame_notice_at(
            self.settings.update.address.text().len(),
            self.values.points(),
        )
    }

    pub(super) fn validate_with(&self, address: fn(&str) -> ModelResult) -> ModelResult {
        self.settings.validate_with(address)?;
        self.values.validate(&self.settings.bounds)
    }
}

impl Project {
    /// The most points `device`'s Count can reach on `track`: the stored Count, the highest point
    /// of any envelope on it, and `MAX_POINTS` when a remote mapping drives it (a mapping's
    /// range is the control's whole range as far as this check can tell).
    pub fn particles_count_reach(&self, track: &Track, device: &Device) -> usize {
        let DeviceKind::Particles(particles) = &device.kind else {
            return 0;
        };
        let count = ParticleParameter::Count.key();
        let driven = self.mappings.iter().any(|mapping| {
            matches!(&mapping.control, ControlRef::Argument(field)
                if field.parameter.device == DeviceRef::Chain(device.id)
                    && field.parameter.key.0 == count)
        });
        if driven {
            return MAX_POINTS;
        }
        let enveloped = track
            .slots
            .iter()
            .filter_map(|slot| slot.clip.as_ref())
            .flat_map(|clip| clip.lanes.iter().filter_map(Lane::envelope))
            .filter(|e| {
                e.target.device == DeviceRef::Chain(device.id) && e.target.parameter.0 == count
            })
            .flat_map(|e| e.points.iter().map(|p| p.value))
            .fold(0.0_f64, f64::max);
        particles
            .values
            .points()
            .max((enveloped.round().max(0.0) as usize).min(MAX_POINTS))
    }

    /// The first notice a Particles device earns (its frame form outgrowing a datagram), named by
    /// its device. The address counted is the longest one the frame is sent to: the stored
    /// address with each destination's path, the groups' paths and the track's own path in front
    /// of it (an absolute address goes as it is). The count is the most the Count can reach, not
    /// only the stored one. None while every device is within limits.
    pub fn particles_notice(&self) -> Option<String> {
        self.tracks.iter().find_map(|track| {
            track.devices.iter().find_map(|device| {
                let DeviceKind::Particles(particles) = &device.kind else {
                    return None;
                };
                let stored = &particles.settings.update.address;
                let address_len = self
                    .path_destinations(track.id)
                    .into_iter()
                    .filter_map(|destination| {
                        self.resolve_event_address(track.id, destination.id, stored)
                    })
                    .map(|address| address.len())
                    .max()
                    .unwrap_or(stored.text().len());
                particles
                    .frame_notice_at(address_len, self.particles_count_reach(track, device))
                    .map(|notice| format!("{}: {notice}", device.name))
            })
        })
    }
}

#[cfg(test)]
mod tests;
