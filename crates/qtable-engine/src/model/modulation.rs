//! What a modulator does to the numbers it moves: its rows, each naming one number of one control, and what
//! a row may name.
//!
//! A modulator adds to whatever sets a control and never sets it, so the hand's value stays where the hand
//! left it. A row says which number, how far it goes (Depth, in the control's own units), which way
//! (Polarity) and how the travel bends (Curve). The source of the travel, a wave say, belongs to the device
//! that holds the row.
//!
//! A row may name a number of any control in the set. It names it as a mapping does, so it follows the control
//! wherever that goes, and goes when the control does (`crate::edit`).
use super::curve_fit::bend;
use super::*;
use std::borrow::Cow;

/// Which way a row takes its control from the value that sets it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Polarity {
    /// That value is the middle of the swing.
    #[default]
    Around,
    /// The swing starts at that value and goes one way.
    OneWay,
}

impl Polarity {
    pub const ALL: [Self; 2] = [Self::Around, Self::OneWay];

    pub fn label(self) -> &'static str {
        match self {
            Self::Around => "±",
            Self::OneWay => "+",
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// How far Depth may go either way, and on what steps: what the row's control allows. It is worked out from
/// the control (`Project::fit_modulation`), so it isn't stored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthRange {
    pub most: f64,
    /// 0 for a number that has none.
    pub step: f64,
}

impl Default for DepthRange {
    fn default() -> Self {
        Self {
            most: Self::MOST,
            step: 0.0,
        }
    }
}

impl DepthRange {
    /// The furthest any row goes, as far as a Remap's bound: a control with no range of its own has one too
    /// wide to mean anything.
    pub const MOST: f64 = 1.0e9;

    /// The whole width of the range `spec` gives, in whole steps where it has them.
    pub fn of(spec: &ParameterSpec) -> Self {
        let most = (spec.max - spec.min).min(Self::MOST);
        match spec.kind {
            ParameterKind::Quantised { step } if step > 0.0 => Self {
                // The allowance is for a division that rounding left a hair short.
                most: (most / step + 1e-9).floor() * step,
                step,
            },
            _ => Self { most, step: 0.0 },
        }
    }

    /// What a new row goes: a quarter of the range, at least one step; 1 where the control has no range.
    pub fn first(self) -> f64 {
        let quarter = if self.most >= Self::MOST {
            1.0
        } else {
            self.most / 4.0
        };
        if self.step > 0.0 {
            ((quarter / self.step).round().max(1.0) * self.step).min(self.most)
        } else {
            quarter
        }
    }

    /// `depth` as near as this lets it be.
    pub fn hold(self, depth: f64) -> f64 {
        let depth = depth.clamp(-self.most, self.most);
        if self.step > 0.0 {
            (depth / self.step).round() * self.step
        } else {
            depth
        }
    }
}

/// One number a modulator moves. A field at its default is left out of the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModulationRow {
    /// Names the row in its device, and its Depth to a lane or a mapping. Never 0.
    pub id: u32,
    pub target: FieldRef,
    /// How far it goes, in the target's own units; below 0 turns the travel over.
    pub depth: f64,
    #[serde(default, skip_serializing_if = "Polarity::is_default")]
    pub polarity: Polarity,
    /// How the travel bends from its low end to its high one, as an envelope's segment does: -1 to 1.
    #[serde(default, skip_serializing_if = "is_straight")]
    pub curve: f64,
    /// Off, it keeps its Depth and moves nothing.
    #[serde(default = "super::device::yes", skip_serializing_if = "is_on")]
    pub on: bool,
    #[serde(skip)]
    pub range: DepthRange,
}

fn is_straight(curve: &f64) -> bool {
    *curve == 0.0
}
fn is_on(on: &bool) -> bool {
    *on
}

/// What a row's Depth parameter key begins with, before the row's id.
const DEPTH: &str = "depth-";

impl ModulationRow {
    /// A row on `target`, whose control allows `range`.
    pub fn new(id: u32, target: FieldRef, range: DepthRange) -> Self {
        Self {
            id,
            target,
            depth: range.first(),
            polarity: Polarity::default(),
            curve: 0.0,
            on: true,
            range,
        }
    }

    pub fn depth_key(&self) -> ParameterKey {
        ParameterKey(format!("{DEPTH}{}", self.id))
    }

    /// The row whose Depth `key` names.
    pub(crate) fn id_of(key: &ParameterKey) -> Option<u32> {
        let digits = key.0.strip_prefix(DEPTH)?;
        // One row has one key: no sign, and no zero in front.
        let plain = !digits.starts_with(['+', '0']);
        digits.parse().ok().filter(|_| plain)
    }

    /// What it adds with its Depth at `depth`, `way` of the way from the travel's low end (0) to its high
    /// one (1).
    pub fn offset(&self, depth: f64, way: f64) -> f64 {
        let way = bend(way, self.curve as f32);
        depth
            * match self.polarity {
                Polarity::Around => 2.0 * way - 1.0,
                Polarity::OneWay => way,
            }
    }

    /// What its Depth may be: as far either way as its control allows, by default where a new row stands.
    pub fn depth_spec(&self) -> ParameterSpec {
        let DepthRange { most, step } = self.range;
        ParameterSpec {
            name: "Depth".into(),
            min: -most,
            max: most,
            default: self.range.first(),
            kind: if step > 0.0 {
                ParameterKind::Quantised { step }
            } else {
                ParameterKind::Continuous
            },
            unit: Unit::None,
        }
    }

    /// Its Depth as a parameter, `place` counting the device's rows from 0.
    pub(super) fn depth_info(&self, place: usize) -> ParameterInfo<'_> {
        let spec = ParameterSpec {
            name: format!("Depth {}", place + 1).into(),
            ..self.depth_spec()
        };
        own_number(self.depth_key(), spec, self.depth)
    }

    fn validate(&self) -> ModelResult {
        require(self.id > 0, "a modulator's rows are numbered from 1")?;
        require(
            self.depth.abs() <= DepthRange::MOST,
            "a modulator's Depth must be finite and within 1e9",
        )?;
        require(
            (-1.0..=1.0).contains(&self.curve),
            "a modulator's Curve is between -1 and 1",
        )
    }
}

/// The most rows one modulator holds.
pub const MAX_MODULATION_ROWS: usize = 256;

pub(super) fn validate_rows(rows: &[ModulationRow]) -> ModelResult {
    require(
        rows.len() <= MAX_MODULATION_ROWS,
        "a modulator moves at most 256 controls",
    )?;
    let (mut ids, mut targets) = (HashSet::new(), HashSet::new());
    for row in rows {
        row.validate()?;
        require(ids.insert(row.id), "two rows of a modulator have one id")?;
        require(
            targets.insert(&row.target),
            "two rows of a modulator move the same control",
        )?;
    }
    Ok(())
}

/// A number that a device keeps itself and that sends nothing, as the parameter `key`.
pub(super) fn own_number<'a>(
    key: ParameterKey,
    spec: ParameterSpec,
    value: f64,
) -> ParameterInfo<'a> {
    let name = spec.name.clone();
    let stepped = matches!(spec.kind, ParameterKind::Quantised { .. });
    ParameterInfo {
        key,
        name: Cow::Owned(name.clone().into_owned()),
        fields: vec![FieldInfo {
            key: Cow::Owned(FieldKey(DEVICE_ON_FIELD.into())),
            name: Cow::Owned(name.into_owned()),
            spec: Cow::Owned(spec),
            value,
            value_type: FieldType::Float,
            control: Control::NumberBox,
            options: Cow::Borrowed(&[]),
            alpha: true,
            threshold: 0.0,
            axis: if stepped {
                Axis::Stepped
            } else {
                Axis::Continuous
            },
            variable: None,
        }],
        output: Cow::Owned(ParameterOutput::default()),
        mapping: None,
        enabled: true,
        spans: Vec::new(),
    }
}

/// What `Project::fit_modulation` did.
pub(crate) struct Fitted {
    /// How many rows went with their controls.
    pub went: usize,
    /// The modulators with a row that changed.
    pub devices: Vec<DeviceId>,
}

impl DeviceKind {
    /// The rows of a modulator; none for any other kind.
    pub fn modulation(&self) -> &[ModulationRow] {
        match self {
            Self::Lfo(lfo) => &lfo.rows,
            _ => &[],
        }
    }

    pub(crate) fn modulation_mut(&mut self) -> Option<&mut Vec<ModulationRow>> {
        match self {
            Self::Lfo(lfo) => Some(&mut lfo.rows),
            _ => None,
        }
    }
}

/// Leaves devices that were copied out of a set with those rows only that move a control copied with them. Any
/// other names its control by ids that mean nothing in another set, where they may be an unrelated control's.
pub fn keep_rows_among(devices: &mut [Device]) {
    let copied: Vec<DeviceId> = devices.iter().map(|device| device.id).collect();
    for rows in devices.iter_mut().filter_map(|d| d.kind.modulation_mut()) {
        rows.retain(|row| {
            let DeviceRef::Chain(device) = row.target.parameter.device;
            copied.contains(&device)
        });
    }
}

impl Project {
    /// Every track, Output and Main.
    pub fn every_strip(&self) -> impl Iterator<Item = &Track> {
        let tracks = self.tracks.iter().chain(&self.outputs);
        tracks.chain([&self.main])
    }

    /// What `target` allows a row that moves it, where a modulator can: a number (`takes_modulation`) of
    /// any device but a modulator. Whether one modulator may move another waits for a rule about circles.
    pub fn modulation_range(&self, target: &FieldRef) -> Option<DepthRange> {
        let ParameterRef { track, device, .. } = &target.parameter;
        let DeviceRef::Chain(device) = device;
        let held = self.track(*track)?.device(*device)?;
        if held.kind.capabilities().role == DeviceRole::Modulator {
            return None;
        }
        let parameter = self.parameter(&target.parameter)?;
        let mut fields = parameter.fields.iter();
        let field = fields.find(|field| *field.key == target.field)?;
        (parameter.takes_modulation(field)).then(|| DepthRange::of(&field.spec))
    }

    /// Whether a modulator can move `target`.
    pub fn is_modulation_target(&self, target: &FieldRef) -> bool {
        self.modulation_range(target).is_some()
    }

    /// Every number of `device`, on `track`, that a modulator can move, in display order, each with the one
    /// name a client shows for it (`ParameterInfo::argument_name`). Read in one pass, for a list of them all.
    pub fn modulation_targets(&self, track: &Track, device: &Device) -> Vec<(FieldRef, String)> {
        if device.kind.capabilities().role == DeviceRole::Modulator {
            return Vec::new();
        }
        let mut targets = Vec::new();
        for parameter in DeviceHost::new(device, &self.definitions).parameters() {
            for field in &parameter.fields {
                if !parameter.takes_modulation(field) {
                    continue;
                }
                let target = FieldRef {
                    parameter: ParameterRef {
                        track: track.id,
                        device: DeviceRef::Chain(device.id),
                        key: parameter.key.clone(),
                    },
                    field: FieldKey::clone(&field.key),
                };
                targets.push((target, parameter.argument_name(field)));
            }
        }
        targets
    }

    /// Every modulator of the set, with the track it is on.
    pub fn modulators(&self) -> impl Iterator<Item = (&Track, &Device)> {
        self.every_strip().flat_map(|track| {
            let devices = track.devices.iter();
            let modulators =
                devices.filter(|d| d.kind.capabilities().role == DeviceRole::Modulator);
            modulators.map(move |device| (track, device))
        })
    }

    /// Fits every row to the control it moves: how far its Depth may go, and the Depth inside that. With the
    /// set as it stood before an edit, a row whose control the edit took away goes. One whose control can't be
    /// moved, or was never there, stays as it is and moves nothing.
    pub(crate) fn fit_modulation(&mut self, before: Option<&Project>) -> Fitted {
        // What a row reads is its control's strip and the definitions its devices use: an edit that left
        // those and the row's own strip shared changed nothing here.
        let same = |id: TrackId| {
            before.is_some_and(|before| {
                let (Some(was), Some(is)) = (before.track(id), self.track(id)) else {
                    return false;
                };
                let definition = |id| match (before.definitions.get(id), self.definitions.get(id)) {
                    (Some(was), Some(is)) => was.ptr_eq(is),
                    _ => false,
                };
                let mut used = is.devices.iter().filter_map(Device::definition_id);
                was.ptr_eq(is) && used.all(definition)
            })
        };
        let mut unchanged: HashMap<TrackId, bool> = HashMap::new();
        let mut fitted = Vec::new();
        let mut went = 0;
        for (track, device) in self.modulators() {
            let own = *unchanged.entry(track.id).or_insert_with(|| same(track.id));
            let mut changed = false;
            let mut rows = Vec::new();
            for row in device.kind.modulation() {
                let at = row.target.parameter.track;
                if own && *unchanged.entry(at).or_insert_with(|| same(at)) {
                    rows.push(row.clone());
                    continue;
                }
                let mut fit = row.clone();
                match self.modulation_range(&row.target) {
                    Some(range) => {
                        fit.range = range;
                        fit.depth = range.hold(row.depth);
                    }
                    None if !self.contains_field(&row.target)
                        && before.is_some_and(|before| before.contains_field(&row.target)) =>
                    {
                        changed = true;
                        went += 1;
                        continue;
                    }
                    None => {}
                }
                changed |= fit != *row;
                rows.push(fit);
            }
            if changed {
                fitted.push((device.id, rows));
            }
        }
        let devices = fitted.iter().map(|(device, _)| *device).collect();
        for (device, rows) in fitted {
            let device = self.device_mut(device).expect("found above");
            *device.kind.modulation_mut().expect("a modulator's rows") = rows;
        }
        Fitted { went, devices }
    }
}

#[cfg(test)]
mod tests;
