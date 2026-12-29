//! The Remap device: a Processor that moves the numbers of the messages it picks from one range to
//! another (decided 2026-12-29). A row for each number; everything else in a message passes as it is.
//!
//! What it stores is here, and the arithmetic of one number (`RemapRow::sends`). What it does to a whole
//! message is `crate::remap`, which the scheduler's stage and the face share.
//!
//! **Its parameters** are each row's Out Start, Out End and Curve, for a clip's lane, a knob or a hand to
//! move. An Out bound has no range of its own, and a lane is drawn over one, so a row keeps the two as they
//! were last typed (`RemapRow::reach`): automation moves both anywhere between those, and typing sets them
//! anew. Without it a knob that turned Out End down could never turn it up again.
//!
//! **A row is open until its range is set** (`RemapRow::open`, decided 2026-12-30): choosing a message should
//! never break it, and one number that came says little of the next. Every number passes an open row as it
//! came, and its ranges only say what it starts from. Typing any of its numbers sets it, and so does a knob or
//! a hand that moves one. A clip's lane on one does while there is such a lane (`RemapRow::is_open`).
//!
//! **Send As** takes the place of the part of the address that the pick names, and keeps what lies beneath.
//! It may hold one path variable, of a Surface's own kind, which answers under `TARGET_PATH` as a Surface's
//! does. The braces make it: naming one there adds it, another name renames it, and without them it goes.
//!
//! **A row's Address** is a part added to the address the message leaves for, Send As and all. Its number
//! leaves there in a message of its own, and is no longer in the message it came in.
use super::*;
use crate::model::curve_fit::bend;
use std::borrow::Cow;

/// What becomes of a number outside a row's In range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemapOutside {
    /// It stops at the Out end.
    #[default]
    Clamp,
    /// It carries the line on.
    Extend,
}

impl RemapOutside {
    pub const ALL: [Self; 2] = [Self::Clamp, Self::Extend];

    pub fn label(self) -> &'static str {
        match self {
            Self::Clamp => "Clamp",
            Self::Extend => "Extend",
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// The type a row's number leaves as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemapType {
    /// As it came: an Int stays an Int, a Float a Float.
    #[default]
    Same,
    Int,
    Float,
}

impl RemapType {
    pub const ALL: [Self; 3] = [Self::Same, Self::Int, Self::Float];

    pub fn label(self) -> &'static str {
        match self {
            Self::Same => "Same",
            Self::Int => "Int",
            Self::Float => "Float",
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// What a Remap does to one number of a message. A field at its default is left out of the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemapRow {
    /// Which argument it takes, counted from 1. No two rows of a device take the same one.
    pub argument: u8,
    /// What the source calls the number (X, Y); empty shows its place.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// In Start and In End. They may be equal, as they are while someone types.
    #[serde(default = "unit_range", skip_serializing_if = "is_unit_range")]
    pub input: [f64; 2],
    /// Out Start and Out End. Start above End turns the range round.
    #[serde(default = "unit_range", skip_serializing_if = "is_unit_range")]
    pub output: [f64; 2],
    /// Out Start and Out End as they were last typed, once a knob or a hand has moved one: how far
    /// automation moves them (`out_span`). None while they stand as typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<[f64; 2]>,
    /// How the way from In Start to In End bends, as an envelope's segment does: -1 to 1.
    #[serde(default, skip_serializing_if = "is_straight")]
    pub curve: f64,
    #[serde(default, skip_serializing_if = "RemapType::is_default")]
    pub as_type: RemapType,
    /// A part added to the address the message leaves for, where the number then goes alone. Empty leaves it
    /// in the message.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub address: String,
    /// Whether nobody has set its range: Out Start and Out End are then In Start and In End, Curve is 0, and
    /// numbers pass as they came unless a lane moves one of the three.
    #[serde(default, skip_serializing_if = "is_false")]
    pub open: bool,
}

fn unit_range() -> [f64; 2] {
    [0.0, 1.0]
}
fn is_unit_range(range: &[f64; 2]) -> bool {
    *range == unit_range()
}
fn is_straight(curve: &f64) -> bool {
    *curve == 0.0
}

/// One of the numbers of a row that a lane, a knob or a hand may move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RemapNumber {
    OutStart,
    OutEnd,
    Curve,
}

impl RemapNumber {
    /// In the order a row lists them, which is that of the parameter's arguments.
    pub const ALL: [Self; 3] = [Self::OutStart, Self::OutEnd, Self::Curve];

    /// The key its argument answers to.
    pub fn key(self) -> &'static str {
        match self {
            Self::OutStart => "out-start",
            Self::OutEnd => "out-end",
            Self::Curve => "curve",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|number| number.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OutStart => "Out Start",
            Self::OutEnd => "Out End",
            Self::Curve => "Curve",
        }
    }
}

impl RemapRow {
    /// The largest magnitude a bound may have: as far as a Particles bound goes, and well inside an
    /// OSC float.
    pub const MAX_BOUND: f64 = 1.0e9;

    /// The row for `argument` set from 0 to 1 on both sides.
    pub fn new(argument: u8) -> Self {
        Self {
            argument,
            name: String::new(),
            input: unit_range(),
            output: unit_range(),
            reach: None,
            curve: 0.0,
            as_type: RemapType::default(),
            address: String::new(),
            open: false,
        }
    }

    /// Begins the row's range anew for a number of which its source declares `range`, and which last `came`.
    /// A declared range stands on both sides. Without one the row is open, and shows a range with room for
    /// what came: from 0 to a power of ten, both ways for a number below 0.
    pub fn begin(&mut self, range: Option<[f64; 2]>, came: Option<f64>) {
        let around = |came: f64| {
            let mut most = 1.0;
            while most < came.abs() && most < Self::MAX_BOUND {
                most *= 10.0;
            }
            [if came < 0.0 { -most } else { 0.0 }, most]
        };
        self.input = range.unwrap_or_else(|| around(came.unwrap_or(0.0)));
        self.type_output(self.input);
        self.curve = 0.0;
        self.open = range.is_none();
    }

    /// Whether its range is still as `begin` leaves one, so that beginning anew loses nothing.
    pub fn untouched(&self) -> bool {
        self.output == self.input && self.reach.is_none() && self.curve == 0.0
    }

    /// Whether every number passes it as it came, in `device` of `track`: it is `open`, and no clip has a lane
    /// on one of its numbers.
    pub fn is_open(&self, track: &Track, device: DeviceId) -> bool {
        self.open && !track.has_lane(device, &self.parameter_key())
    }

    /// What the row is called where its place alone wouldn't say what it counts.
    pub fn title(&self) -> Cow<'_, str> {
        match self.name.as_str() {
            "" => format!("Number {}", self.argument).into(),
            name => name.into(),
        }
    }

    /// The parameter that holds the row's three numbers.
    pub fn parameter_key(&self) -> ParameterKey {
        ParameterKey(format!("{PARAMETER}{}", self.argument))
    }

    /// Out Start and Out End as they were last typed.
    pub fn typed_output(&self) -> [f64; 2] {
        self.reach.unwrap_or(self.output)
    }

    /// The lowest and highest an Out bound goes under a knob, a hand or a lane: from one typed bound to
    /// the other. Where they are equal, from there to 0, and 0 to 1 where both are 0, so it is never
    /// empty.
    pub fn out_span(&self) -> [f64; 2] {
        let [start, end] = self.typed_output();
        let (low, high) = (start.min(end), start.max(end));
        if low < high {
            [low, high]
        } else if low == 0.0 {
            unit_range()
        } else {
            [low.min(0.0), low.max(0.0)]
        }
    }

    /// Types Out Start and Out End: automation then moves them between these two.
    pub fn type_output(&mut self, output: [f64; 2]) {
        self.output = output;
        self.reach = None;
        self.open = false;
    }

    /// Types In Start or In End.
    pub fn type_input(&mut self, end: RangeEnd, value: f64) {
        self.input[usize::from(end == RangeEnd::Max)] = value;
        self.open = false;
    }

    /// Types Curve.
    pub fn type_curve(&mut self, value: f64) {
        self.curve = value;
        self.open = false;
    }

    /// Types one Out bound and leaves the other as it was typed. The other stays where a knob has moved
    /// it, unless that lies past the new one.
    pub fn type_bound(&mut self, end: RangeEnd, value: f64) {
        let (at, other) = match end {
            RangeEnd::Min => (0, 1),
            RangeEnd::Max => (1, 0),
        };
        let mut typed = self.typed_output();
        typed[at] = value;
        let moved = self.output[other];
        self.type_output(typed);
        let [low, high] = self.out_span();
        self.output[other] = moved.clamp(low, high);
        self.reach = (typed != self.output).then_some(typed);
    }

    pub fn number(&self, number: RemapNumber) -> f64 {
        match number {
            RemapNumber::OutStart => self.output[0],
            RemapNumber::OutEnd => self.output[1],
            RemapNumber::Curve => self.curve,
        }
    }

    /// Moves a number as a knob does: an Out bound inside `out_span`, which stays as it is. One that stands
    /// there already isn't moved, and leaves an open row open.
    pub fn move_number(&mut self, number: RemapNumber, value: f64) {
        if self.number(number) == value {
            return;
        }
        self.open = false;
        let typed = self.typed_output();
        match number {
            RemapNumber::OutStart => self.output[0] = value,
            RemapNumber::OutEnd => self.output[1] = value,
            RemapNumber::Curve => self.curve = value,
        }
        self.reach = (typed != self.output).then_some(typed);
    }

    /// The range of `number`, and what a double-click brings back: a bound as it was last typed.
    pub fn spec(&self, number: RemapNumber) -> ParameterSpec {
        let ([min, max], default) = match number {
            RemapNumber::OutStart => (self.out_span(), self.typed_output()[0]),
            RemapNumber::OutEnd => (self.out_span(), self.typed_output()[1]),
            RemapNumber::Curve => ([-1.0, 1.0], 0.0),
        };
        ParameterSpec {
            name: Cow::Borrowed(number.label()),
            min,
            max,
            default,
            kind: ParameterKind::Continuous,
            unit: Unit::None,
        }
    }

    /// Where `value` leaves for, with Out Start, Out End and Curve as `[start, end, curve]`: the way
    /// from In Start to In End, bent as an envelope's segment is, laid over the way from Out Start to
    /// Out End. Past In Start or In End it stops at the Out end, or, on Extend, goes straight on. Where
    /// In Start equals In End, what lies below it leaves at Out Start and the rest at Out End.
    pub fn sends(&self, value: f64, outside: RemapOutside, [start, end, curve]: [f64; 3]) -> f64 {
        let [from, to] = self.input;
        let way = if from == to {
            f64::from(value >= from)
        } else {
            (value - from) / (to - from)
        };
        let way = match outside {
            RemapOutside::Clamp => way.clamp(0.0, 1.0),
            RemapOutside::Extend => way,
        };
        if (0.0..=1.0).contains(&way) {
            let way = bend(way, curve as f32);
            // Summed so that each end comes out as it was typed.
            start * (1.0 - way) + end * way
        } else {
            // A number far enough out has no finite way.
            start + (end - start) * way.clamp(f64::MIN / 1.0e10, f64::MAX / 1.0e10)
        }
    }

    fn info(&self) -> ParameterInfo<'_> {
        let field = |number: RemapNumber| {
            let spec = self.spec(number);
            FieldInfo {
                key: Cow::Owned(FieldKey(number.key().into())),
                name: spec.name.clone(),
                value: self.number(number),
                spec: Cow::Owned(spec),
                value_type: FieldType::Float,
                control: Control::NumberBox,
                options: Cow::Borrowed(&[]),
                alpha: true,
                threshold: 0.0,
                axis: Axis::Continuous,
                variable: None,
            }
        };
        ParameterInfo {
            key: self.parameter_key(),
            name: self.title(),
            fields: RemapNumber::ALL.map(field).into(),
            // No address: the numbers shape what passes, and send nothing themselves.
            output: Cow::Owned(ParameterOutput::default()),
            mapping: None,
            enabled: true,
            spans: Vec::new(),
        }
    }

    fn validate(&self) -> ModelResult {
        require(self.argument >= 1, "Remap counts arguments from 1")?;
        require(
            self.name.chars().count() <= RemapDevice::MAX_NAME
                && !self.name.chars().any(char::is_control),
            "a Remap row's name is at most 64 characters, with no control characters",
        )?;
        let reach = self.reach.iter().flatten();
        require(
            (self.input.iter().chain(&self.output).chain(reach))
                .all(|bound| bound.abs() <= Self::MAX_BOUND),
            "a Remap row's ranges must be finite and within 1e9",
        )?;
        let [low, high] = self.out_span();
        require(
            self.output.iter().all(|bound| (low..=high).contains(bound)),
            "a Remap row's Out Start and Out End must be inside its reach",
        )?;
        require(
            (-1.0..=1.0).contains(&self.curve),
            "a Remap row's curve is between -1 and 1",
        )?;
        require(
            !self.open || self.untouched(),
            "an open Remap row has one range on both sides, and no curve",
        )?;
        let refused = |error: ModelError| {
            let why = error.0.replace("the Target Path", "Send As");
            ModelError(format!("Address: {why}"))
        };
        require(
            self.address.len() <= RemapDevice::MAX_SEND_AS,
            "Address: the path is too long (255 characters at most)",
        )?;
        Path::validate_text(&self.address, validate_address).map_err(refused)
    }

    /// `typed` as Address is stored: with the leading slash it may lack, without the slashes and spaces it
    /// may end in.
    pub fn tidy_address(typed: &str) -> String {
        Pick::tidy(typed)
    }
}

/// A Remap's stored settings. A field at its default is left out of the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RemapDevice {
    /// The messages it acts on (`Pick`); every other passes. Empty is all of them.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub messages: String,
    #[serde(skip_serializing_if = "RemapOutside::is_default")]
    pub outside: RemapOutside,
    /// What takes the place of the picked part of the address, in front of what lies beneath it. Empty
    /// leaves the address alone, and `/` takes the picked part away. `{t}` in it is `variable`'s value.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub send_as: String,
    /// The variable whose braces `send_as` holds; None where it holds none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variable: Option<PathVariable>,
    /// In the order the face shows them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<RemapRow>,
}

impl RemapDevice {
    /// The most rows a device holds: as many as a parameter has arguments.
    pub const MAX_ROWS: usize = FieldDef::MAX_ARGUMENTS;
    /// The longest name of a row, in characters.
    pub const MAX_NAME: usize = 64;

    pub fn validate(&self) -> ModelResult {
        Pick::parse(&self.messages)?;
        let placed = Self::validate_send_as(&self.send_as)?;
        require(
            placed
                == self
                    .variable
                    .as_ref()
                    .map(|variable| variable.name.as_str()),
            "a Remap's variable and the braces in its Send As must have one name",
        )?;
        if let Some(variable) = &self.variable {
            variable.validate()?;
        }
        require(
            self.rows.len() <= Self::MAX_ROWS,
            "Remap takes at most 16 rows",
        )?;
        for (i, row) in self.rows.iter().enumerate() {
            row.validate()?;
            require(
                !self.rows[..i].iter().any(|r| r.argument == row.argument),
                "two rows of a Remap take the same argument",
            )?;
        }
        Ok(())
    }
}

impl RemapDevice {
    /// The longest text of Send As and of a row's Address, in bytes: a pick's.
    pub const MAX_SEND_AS: usize = crate::model::MAX_PICK;

    /// `typed` as Send As is stored: with the leading slash it may lack, without the slashes and spaces it
    /// may end in. A lone slash stays, since it takes the picked part away.
    pub fn tidy_send_as(typed: &str) -> String {
        let typed = typed.trim();
        match typed.trim_end_matches('/') {
            "" if !typed.is_empty() => "/".into(),
            path => lead_with_slash(path.to_owned()),
        }
    }

    /// The variable `send_as` names in braces, however often, where the text is one Send As takes.
    fn validate_send_as(send_as: &str) -> ModelResult<Option<&str>> {
        let refused = |error: ModelError| {
            ModelError(format!(
                "Send As: {}",
                error.0.replace(" in the Target Path", "")
            ))
        };
        require(
            send_as.len() <= Self::MAX_SEND_AS,
            "Send As: the path is too long (255 characters at most)",
        )?;
        let mut name = None;
        let mut literal = String::with_capacity(send_as.len());
        for part in brace_parts(send_as).map_err(refused)? {
            match part {
                Err(text) => literal.push_str(text),
                Ok(held) => {
                    validate_variable_name(held).map_err(refused)?;
                    require(
                        name.is_none_or(|name| name == held),
                        "Send As: it takes one variable",
                    )?;
                    name = Some(held);
                    literal.push_str(held);
                }
            }
        }
        if literal != "/" {
            Path::validate_text(&literal, validate_address).map_err(refused)?;
        }
        Ok(name)
    }

    /// Sets Send As to `typed`, with the variable its braces name: the one it has, under that name, or a new
    /// one from 0 to 3, as a Surface's starts.
    pub fn set_send_as(&mut self, typed: &str) -> ModelResult {
        let send_as = Self::tidy_send_as(typed);
        let name = Self::validate_send_as(&send_as)?.map(str::to_owned);
        self.variable = name.map(|name| match self.variable.take() {
            Some(held) => PathVariable { name, ..held },
            None => {
                let key = VariableKey::fresh(&[], &name);
                PathVariable::new(key, name, VariableValues::range(0, 3))
            }
        });
        self.send_as = send_as;
        Ok(())
    }
}

impl Track {
    /// Whether one of its clips has a lane on a number of the parameter `key` of `device`.
    pub fn has_lane(&self, device: DeviceId, key: &ParameterKey) -> bool {
        let clips = self.slots.iter().filter_map(|slot| slot.clip.as_ref());
        let mut envelopes = clips
            .flat_map(|clip| &clip.lanes)
            .filter_map(Lane::envelope);
        envelopes.any(|envelope| {
            let target = &envelope.target;
            target.device == DeviceRef::Chain(device) && target.parameter == *key
        })
    }
}

impl Project {
    /// Whether `parameter` holds the numbers of a Remap's row that is stored as open.
    pub(crate) fn is_open_row(&self, parameter: &ParameterRef) -> bool {
        let DeviceRef::Chain(device) = parameter.device;
        let track = self.track(parameter.track);
        let held = track.and_then(|track| track.device(device));
        held.is_some_and(|device| match &device.kind {
            DeviceKind::Remap(remap) => remap.row_of(&parameter.key).is_some_and(|row| row.open),
            _ => false,
        })
    }
}

/// What a row's parameter key begins with, before the argument the row takes.
const PARAMETER: &str = "number-";

impl RemapDevice {
    /// The row that takes `argument`.
    pub fn row(&self, argument: u8) -> Option<&RemapRow> {
        self.rows.iter().find(|row| row.argument == argument)
    }

    /// The row whose numbers the parameter `key` holds.
    pub fn row_of(&self, key: &ParameterKey) -> Option<&RemapRow> {
        self.row(argument_of(key)?)
    }

    /// The first argument no row takes, after those they do; None once there are as many as may be.
    pub fn next_argument(&self) -> Option<u8> {
        if self.rows.len() >= Self::MAX_ROWS {
            return None;
        }
        let last = self.rows.iter().map(|row| row.argument).max().unwrap_or(0);
        last.checked_add(1).or_else(|| {
            let mut free = 1..=u8::MAX;
            free.find(|argument| self.row(*argument).is_none())
        })
    }
}

fn argument_of(key: &ParameterKey) -> Option<u8> {
    let digits = key.0.strip_prefix(PARAMETER)?;
    // One row has one key: no sign, and no zero in front.
    let plain = !digits.starts_with(['+', '0']);
    digits.parse().ok().filter(|_| plain)
}

/// A row's Out Start, Out End and Curve, and Send As's variable; Device On is `DeviceHost`'s, as every
/// device's.
impl ParameterHost for RemapDevice {
    fn host_name(&self) -> Cow<'_, str> {
        "Remap".into()
    }
    fn parameters(&self) -> Vec<ParameterInfo<'_>> {
        let rows = self.rows.iter().map(RemapRow::info);
        rows.chain(path_info(self.variable.as_slice())).collect()
    }
    fn parameter(&self, key: &ParameterKey) -> Option<ParameterInfo<'_>> {
        if key.0 == TARGET_PATH {
            return path_info(self.variable.as_slice());
        }
        self.row_of(key).map(RemapRow::info)
    }
    fn set_values(&mut self, key: &ParameterKey, checked: &[(FieldKey, f64)]) {
        if key.0 == TARGET_PATH {
            return set_variables(self.variable.as_mut_slice(), checked);
        }
        let row = argument_of(key)
            .and_then(|argument| self.rows.iter_mut().find(|row| row.argument == argument));
        let Some(row) = row else { return };
        for (field, value) in checked {
            if let Some(number) = RemapNumber::from_key(&field.0) {
                row.move_number(number, *value);
            }
        }
    }
    fn address_piece(&self, _: &ParameterKey) -> Option<OscAddress> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(change: impl Fn(&mut RemapDevice)) -> ModelResult {
        let mut device = RemapDevice {
            rows: vec![RemapRow::new(1), RemapRow::new(3)],
            ..RemapDevice::default()
        };
        change(&mut device);
        device.validate()
    }

    #[test]
    fn a_new_remap_and_a_new_row_store_no_default() {
        assert_eq!(ron::to_string(&RemapDevice::default()).unwrap(), "()");
        assert_eq!(ron::to_string(&RemapRow::new(2)).unwrap(), "(argument:2)");
        let read: RemapRow = ron::from_str("(argument: 2)").unwrap();
        assert_eq!(read, RemapRow::new(2));
    }

    #[test]
    fn a_row_begins_with_the_range_its_source_says_or_open_with_room_for_what_came() {
        let begun = |range, came| {
            let mut row = RemapRow::new(1);
            row.begin(range, came);
            assert!(row.untouched());
            assert_eq!(row.input, row.output);
            (row.open, row.input)
        };
        assert_eq!(
            begun(Some([20.0, 200.0]), Some(50.0)),
            (false, [20.0, 200.0])
        );
        for (came, range) in [
            (None, [0.0, 1.0]),
            (Some(0.0), [0.0, 1.0]),
            (Some(0.3), [0.0, 1.0]),
            (Some(5.0), [0.0, 10.0]),
            (Some(10.0), [0.0, 10.0]),
            (Some(440.0), [0.0, 1000.0]),
            (Some(-3.0), [-10.0, 10.0]),
            (Some(f64::from(f32::MAX)), [0.0, 1.0e9]),
        ] {
            assert_eq!(begun(None, came), (true, range), "{came:?}");
        }
    }

    #[test]
    fn typing_any_number_of_an_open_row_sets_it_with_what_was_shown() {
        let mut open = RemapRow::new(1);
        open.begin(None, Some(440.0));
        let typed = |change: fn(&mut RemapRow)| {
            let mut row = open.clone();
            change(&mut row);
            assert!(!row.open);
            (row.input, row.output, row.curve)
        };
        let shown = [0.0, 1000.0];
        let bound = |r: &mut RemapRow| r.type_bound(RangeEnd::Max, 1.0);
        assert_eq!(typed(bound), (shown, [0.0, 1.0], 0.0));
        // Also the number that was shown.
        let same = |r: &mut RemapRow| r.type_bound(RangeEnd::Max, 1000.0);
        assert_eq!(typed(same), (shown, shown, 0.0));
        let from = |r: &mut RemapRow| r.type_input(RangeEnd::Min, 20.0);
        assert_eq!(typed(from), ([20.0, 1000.0], shown, 0.0));
        assert_eq!(typed(|r| r.type_curve(0.5)), (shown, shown, 0.5));
        assert_eq!(typed(|r| r.type_curve(0.0)), (shown, shown, 0.0));
    }

    #[test]
    fn an_open_row_is_stored_as_one_and_holds_one_range() {
        let mut row = RemapRow::new(2);
        row.begin(None, None);
        let text = ron::to_string(&row).unwrap();
        assert_eq!(text, "(argument:2,open:true)");
        assert_eq!(ron::from_str::<RemapRow>(&text).unwrap(), row);
        let open = |change: fn(&mut RemapRow)| {
            with(|d| {
                d.rows[0].open = true;
                change(&mut d.rows[0]);
            })
        };
        assert!(open(|_| ()).is_ok());
        assert!(open(|r| r.input = [0.0, 2.0]).is_err());
        assert!(open(|r| r.curve = 0.5).is_err());
        assert!(open(|r| r.reach = Some([0.0, 2.0])).is_err());
    }

    #[test]
    fn rows_hold_ranges_either_way_round_and_no_argument_twice() {
        assert!(with(|_| ()).is_ok());
        assert!(with(|d| d.rows[0].output = [1080.0, 0.0]).is_ok());
        assert!(with(|d| d.rows[0].input = [1.0, 1.0]).is_ok());
        assert!(with(|d| d.rows[0].input[0] = f64::INFINITY).is_err());
        assert!(with(|d| d.rows[1].output[1] = f64::NAN).is_err());
        assert!(with(|d| d.rows[0].curve = -1.0).is_ok());
        assert!(with(|d| d.rows[0].curve = 1.1).is_err());
        assert!(with(|d| d.rows[0].argument = 0).is_err());
        assert!(with(|d| d.rows[0].argument = 3).is_err());
        assert!(with(|d| d.messages = "pad".into()).is_err());
        let many = |count: u8| with(|d| d.rows = (1..=count).map(RemapRow::new).collect());
        assert!(many(16).is_ok());
        assert!(many(17).is_err());
    }

    #[test]
    fn a_knob_moves_a_bound_between_the_two_typed_and_can_bring_it_back() {
        let mut row = RemapRow::new(1);
        row.type_output([1080.0, 0.0]);
        assert_eq!((row.reach, row.out_span()), (None, [0.0, 1080.0]));
        row.move_number(RemapNumber::OutStart, 300.0);
        row.move_number(RemapNumber::OutStart, 200.0);
        assert_eq!(row.output, [200.0, 0.0]);
        assert_eq!(
            (row.reach, row.out_span()),
            (Some([1080.0, 0.0]), [0.0, 1080.0])
        );
        assert_eq!(row.spec(RemapNumber::OutStart).default, 1080.0);
        assert_eq!(row.spec(RemapNumber::OutEnd).default, 0.0);
        // Back where it was typed, there is nothing more to keep.
        row.move_number(RemapNumber::OutStart, 1080.0);
        assert_eq!(row.reach, None);
        // Typing sets how far it goes anew.
        row.move_number(RemapNumber::OutStart, 300.0);
        row.type_output([300.0, 100.0]);
        assert_eq!((row.reach, row.out_span()), (None, [100.0, 300.0]));
        row.move_number(RemapNumber::Curve, 0.5);
        assert_eq!((row.reach, row.curve), (None, 0.5));
    }

    #[test]
    fn two_equal_bounds_still_leave_a_knob_somewhere_to_go() {
        for (both, span) in [(0.0, [0.0, 1.0]), (7.0, [0.0, 7.0]), (-7.0, [-7.0, 0.0])] {
            let mut row = RemapRow::new(1);
            row.type_output([both, both]);
            assert_eq!(row.out_span(), span);
            // A knob that brings one bound onto the other keeps the span they were typed with.
            row.type_output([both, both + 1.0]);
            row.move_number(RemapNumber::OutEnd, both);
            assert_eq!(row.out_span(), [both, both + 1.0]);
        }
    }

    #[test]
    fn a_bound_outside_its_reach_or_too_large_is_refused() {
        assert!(with(|d| d.rows[0].reach = Some([0.0, 10.0])).is_ok());
        assert!(with(|d| d.rows[0].reach = Some([0.0, 0.5])).is_err());
        assert!(with(|d| d.rows[0].reach = Some([0.0, f64::NAN])).is_err());
        assert!(with(|d| d.rows[0].output = [0.0, 1.0e9]).is_ok());
        assert!(with(|d| d.rows[0].output = [0.0, 1.1e9]).is_err());
        assert!(with(|d| d.rows[0].input = [0.0, 1.1e9]).is_err());
    }

    #[test]
    fn a_rows_parameter_is_keyed_by_the_argument_it_takes() {
        let mut device = RemapDevice {
            rows: vec![RemapRow::new(3), RemapRow::new(12)],
            ..RemapDevice::default()
        };
        device.rows[0].name = "X".into();
        let names: Vec<_> = device
            .parameters()
            .iter()
            .map(|p| p.name.to_string())
            .collect();
        assert_eq!(names, ["X", "Number 12"]);
        for row in &device.rows {
            assert_eq!(device.row_of(&row.parameter_key()), Some(row));
        }
        for key in [
            "number-1",
            "number-03",
            "number-+3",
            "number-",
            "3",
            "device_on",
        ] {
            assert_eq!(device.row_of(&ParameterKey(key.into())), None, "{key}");
        }
        assert_eq!(device.next_argument(), Some(13));
        device.rows[1].argument = u8::MAX;
        assert_eq!(device.next_argument(), Some(1));
        device.rows = (1..=16).map(RemapRow::new).collect();
        assert_eq!(device.next_argument(), None);
    }

    #[test]
    fn a_rows_address_is_a_plain_path() {
        for (typed, stored) in [("x", "/x"), (" /pos/x/ ", "/pos/x"), ("/", ""), ("", "")] {
            assert_eq!(RemapRow::tidy_address(typed), stored, "{typed:?}");
            assert!(with(|d| d.rows[1].address = stored.into()).is_ok());
        }
        // Two rows may share one.
        assert!(with(|d| d.rows.iter_mut().for_each(|row| row.address = "/x".into())).is_ok());
        for refused in ["x", "/x/", "/a b", "/*", "/{t}"] {
            let text = with(|d| d.rows[1].address = refused.into()).unwrap_err().0;
            assert!(text.starts_with("Address: "), "{text}");
            assert!(!text.contains("Target Path"), "{text}");
        }
    }

    #[test]
    fn send_as_keeps_a_lone_slash_and_tidies_the_rest() {
        for (typed, stored) in [
            ("", ""),
            ("  ", ""),
            ("/", "/"),
            (" // ", "/"),
            ("3", "/3"),
            ("/3/", "/3"),
            (" /{t}/layer ", "/{t}/layer"),
        ] {
            assert_eq!(RemapDevice::tidy_send_as(typed), stored, "{typed:?}");
            let mut device = RemapDevice::default();
            device.set_send_as(typed).unwrap();
            assert_eq!(device.send_as, stored);
            device.validate().unwrap();
        }
    }

    #[test]
    fn the_braces_in_send_as_make_its_variable_rename_it_and_take_it_away() {
        let mut device = RemapDevice::default();
        device.set_send_as("/{t}/pos").unwrap();
        let mut made = device.variable.clone().unwrap();
        assert_eq!(
            (made.name.as_str(), made.values.text().as_str()),
            ("t", "0..3")
        );
        made.set_current(PathValue::Int(2));
        device.variable = Some(made.clone());
        // Typed again with the same name, it is the same variable, wherever and however often it stands.
        device.set_send_as("/a{t}/{t}").unwrap();
        assert_eq!(device.variable.as_ref(), Some(&made));
        device.set_send_as("/{layer}").unwrap();
        let renamed = device.variable.clone().unwrap();
        assert_eq!(renamed.name, "layer");
        assert_eq!(
            (&renamed.key, renamed.current()),
            (&made.key, PathValue::Int(2))
        );
        device.validate().unwrap();
        device.set_send_as("/3").unwrap();
        assert_eq!(device.variable, None);
    }

    #[test]
    fn a_send_as_that_is_no_path_is_refused_and_changes_nothing() {
        let mut device = RemapDevice::default();
        device.set_send_as("/{t}").unwrap();
        let before = device.clone();
        for typed in [
            "/a b", "/{t", "/t}", "/{}", "/{T}", "/{a}/{b}", "/*", "/a//",
        ] {
            let result = device.set_send_as(typed);
            if typed == "/a//" {
                // The slashes at the end are only tidied away.
                assert!(result.is_ok());
                device = before.clone();
                continue;
            }
            let text = result.unwrap_err().0;
            assert!(text.starts_with("Send As: "), "{text}");
            assert!(!text.contains("Target Path"), "{text}");
            assert_eq!(device, before, "{typed}");
        }
        // A stored one is held to the same, and to its variable.
        assert!(with(|d| d.send_as = "/a b".into()).is_err());
        assert!(with(|d| d.send_as = "/{t}".into()).is_err());
        assert!(with(|d| d.variable = before.variable.clone()).is_err());
    }
}
