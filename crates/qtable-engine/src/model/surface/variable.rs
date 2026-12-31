//! Path variables: values a Surface declares for itself and places in its Target Path with
//! braces (`/{box}`). The value replaces the braces as text before the rest of the address
//! resolves, so no brace reaches the wire. A variable lives on the instance (`SurfaceDevice`),
//! never on the shared definition (decided 2026-12-06, and kept 2026-12-09). A hit may pin a
//! value for each variable; one that pins none takes the Surface's value (`SurfaceView::
//! variable_value`, the one rule every send uses).
use super::*;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// The most names a variable's values hold.
pub const MAX_VARIABLE_NAMES: usize = 256;

/// The most values a set of more than one range, or with a name, holds in all: such a set is
/// listed value by value (a dropdown on the face, in the clip editor's Path field), so it must
/// stay short enough to list. A set of one range is never listed, and spans any whole numbers.
pub const MAX_LISTED_VALUES: u64 = 1024;

/// A variable's key: fixed when it is made, and what hits refer to, as entries and arguments
/// have keys. Its name may change; its key doesn't.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct VariableKey(pub String);

impl VariableKey {
    /// A key made from `name`, unused by `variables`: the name as it is, or with `-2`, `-3`….
    pub fn fresh(variables: &[PathVariable], name: &str) -> Self {
        let taken = |key: &str| variables.iter().any(|v| v.key.0 == key);
        let base = if name.is_empty() { "var" } else { name };
        if !taken(base) {
            return Self(base.to_owned());
        }
        (2..)
            .map(|n| format!("{base}-{n}"))
            .find(|key| !taken(key))
            .map(Self)
            .expect("a free key")
    }
}

/// What a variable puts in the path: a whole number from a range, or a name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PathValue {
    Int(u32),
    String(String),
}

impl PathValue {
    /// The text that replaces the braces: plain digits, or the name.
    pub fn text(&self) -> Cow<'_, str> {
        match self {
            Self::Int(n) => Cow::Owned(n.to_string()),
            Self::String(name) => Cow::Borrowed(name),
        }
    }

    /// What a message reading it as `ty` ([`VariableValues::read_type`]) gets: an Int, stopping at
    /// the largest, or its text.
    pub(crate) fn read_as(&self, ty: ReadType) -> OscArgument {
        let number = match (ty, self) {
            (ReadType::Whole(..), Self::Int(number)) => Some(*number),
            (ReadType::Whole(..), Self::String(name)) => whole_number(name),
            _ => None,
        };
        match number {
            Some(number) => OscArgument::Int(i32::try_from(number).unwrap_or(i32::MAX)),
            None => OscArgument::String(self.text().into_owned()),
        }
    }
}

/// One part of a variable's values: a range of whole numbers, both ends included, listed from
/// the first typed to the second (`48..0` counts down), or a name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValuePart {
    Range(u32, u32),
    Name(String),
}

impl ValuePart {
    /// How many values the part holds.
    pub fn count(&self) -> u64 {
        match self {
            Self::Range(first, last) => u64::from(first.abs_diff(*last)) + 1,
            Self::Name(_) => 1,
        }
    }

    /// The part as the Values field writes it: `0..48`, or the name.
    pub fn text(&self) -> String {
        match self {
            Self::Range(first, last) => format!("{first}..{last}"),
            Self::Name(name) => name.clone(),
        }
    }

    /// The part's value at `index`, counted from its start.
    fn get(&self, index: u64) -> Option<ValueRef<'_>> {
        match self {
            Self::Range(first, last) => {
                let i = u32::try_from(index).ok()?;
                // Counting from the first typed, up or down.
                let n = if last < first {
                    first.checked_sub(i)?
                } else {
                    first.checked_add(i)?
                };
                (*first.min(last)..=*first.max(last))
                    .contains(&n)
                    .then_some(ValueRef::Int(n))
            }
            Self::Name(name) => (index == 0).then_some(ValueRef::Name(name)),
        }
    }

    /// Where `value` sits in the part, counted from its start.
    fn index_of(&self, value: ValueRef<'_>) -> Option<u64> {
        match (self, value) {
            (Self::Range(first, last), ValueRef::Int(n)) => (first.min(last)..=first.max(last))
                .contains(&&n)
                .then(|| u64::from(n.abs_diff(*first))),
            (Self::Name(name), ValueRef::Name(theirs)) => (name == theirs).then_some(0),
            _ => None,
        }
    }
}

/// A value without its allocation, for the lookups the scheduler makes at every send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValueRef<'a> {
    Int(u32),
    Name(&'a str),
}

impl ValueRef<'_> {
    fn owned(self) -> PathValue {
        match self {
            Self::Int(n) => PathValue::Int(n),
            Self::Name(name) => PathValue::String(name.to_owned()),
        }
    }
}

impl ValueRef<'_> {
    /// What an argument of type `ty` that takes the variable sends for this value: the whole number
    /// as an Int (stopping at the largest) or a Float, else its text. A value written as a lone
    /// number (`0..3, 8`) counts as one. None where the type can't send it, which
    /// [`VariableValues::fits`] refuses first.
    pub(crate) fn sent_as(self, ty: FieldType) -> Option<OscArgument> {
        let number = || match self {
            Self::Int(number) => Some(number),
            Self::Name(name) => whole_number(name),
        };
        match ty {
            FieldType::Int => {
                number().map(|n| OscArgument::Int(i32::try_from(n).unwrap_or(i32::MAX)))
            }
            FieldType::Float => number().map(|n| OscArgument::Float(n as f32)),
            FieldType::String => Some(OscArgument::String(match self {
                Self::Int(number) => number.to_string(),
                Self::Name(name) => name.to_owned(),
            })),
            FieldType::Bool | FieldType::Colour => None,
        }
    }
}

impl PathValue {
    /// [`ValueRef::sent_as`].
    pub(crate) fn sent_as(&self, ty: FieldType) -> Option<OscArgument> {
        self.borrowed().sent_as(ty)
    }

    pub(crate) fn borrowed(&self) -> ValueRef<'_> {
        match self {
            Self::Int(n) => ValueRef::Int(*n),
            Self::String(name) => ValueRef::Name(name),
        }
    }
}

/// A variable's values, typed in one Values field as parts separated by commas: `0..49` is a
/// range of whole numbers, both ends included, and any other part a name. `0..49, all, g1`
/// holds 0 to 49, then `all`, then `g1`, in the order written (decided 2026-12-10; before, a
/// set was one range or a list of names). The first value is the default. No free text, Float
/// or Bool: none of them makes a path part. One value standing for several (a fan-out) would be
/// another kind of part; the order, the steps and the pins stay as they are.
///
/// The control steps through the values in order. Its number for a value is the value's index
/// in that order, except in a set of one range, where it is the number itself (`2..5` spans 2
/// to 5): a range there is never listed and may hold billions of values. A range typed high to
/// low (`5..2`) lists the same values downwards and spans the same numbers, turned over
/// (decided 2026-12-16): the control's low end, 2, sends 5, and its high end, 5, sends 2.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct VariableValues(Vec<ValuePart>);

impl VariableValues {
    /// One range, `first..last`.
    pub fn range(first: u32, last: u32) -> Self {
        Self(vec![ValuePart::Range(first, last)])
    }

    /// Names, in order.
    pub fn names<S: Into<String>>(names: impl IntoIterator<Item = S>) -> Self {
        Self(
            names
                .into_iter()
                .map(|n| ValuePart::Name(n.into()))
                .collect(),
        )
    }

    /// The parts as given, unchecked: `validate` says whether they make a set.
    pub fn from_parts(parts: Vec<ValuePart>) -> Self {
        Self(parts)
    }

    pub fn parts(&self) -> &[ValuePart] {
        &self.0
    }

    /// Read the Values field: parts separated by commas, each `a..b` (whole numbers, either way
    /// round: `48..0` lists 48 down to 0) or a name. Spaces around a part are ignored. An error
    /// names the part.
    pub fn parse(text: &str) -> ModelResult<Self> {
        require(
            !text.trim().is_empty(),
            "a variable needs at least one value, like 0..3 or strings, brass",
        )?;
        let values = Self(
            text.split(',')
                .map(parse_part)
                .collect::<ModelResult<_>>()?,
        );
        values.validate()?;
        Ok(values)
    }

    pub fn validate(&self) -> ModelResult {
        require(
            !self.0.is_empty(),
            "a variable needs at least one value, like 0..3 or strings, brass",
        )?;
        let mut names = 0;
        for part in &self.0 {
            match part {
                ValuePart::Range(..) => {}
                ValuePart::Name(name) => {
                    require(!name.is_empty(), "a value between commas is empty")?;
                    require(
                        !name.contains(".."),
                        &format!("{name} isn't a range of whole numbers from 0 up, like 0..48"),
                    )?;
                    validate_address_part(name)
                        .map_err(|e| ModelError(format!("{name} can't be a name: {}", e.0)))?;
                    names += 1;
                }
            }
        }
        require(
            names <= MAX_VARIABLE_NAMES,
            "a variable's values hold at most 256 names",
        )?;
        if !self.is_listed() {
            return Ok(());
        }
        let count = self.len();
        require(
            count <= MAX_LISTED_VALUES,
            &format!(
                "these values hold {count}; values of more than one part are listed one by one, \
                 so they hold at most {MAX_LISTED_VALUES} (one range alone may hold any number)"
            ),
        )?;
        // By the text each value sends: a range holding 5 and the name 5 collide.
        let mut seen = std::collections::HashSet::new();
        for value in self.iter() {
            let text = value.text().into_owned();
            require(
                !seen.contains(&text),
                &format!("{text} appears twice in the values"),
            )?;
            seen.insert(text);
        }
        Ok(())
    }

    /// The one range of a set that holds nothing else.
    fn single_range(&self) -> Option<(u32, u32)> {
        match self.0[..] {
            [ValuePart::Range(first, last)] => Some((first, last)),
            _ => None,
        }
    }

    /// Whether the control lists every value (a dropdown): any set but one range.
    pub fn is_listed(&self) -> bool {
        self.single_range().is_none()
    }

    /// The values in order. A set of one range may hold billions: list only a listed set.
    pub fn iter(&self) -> impl Iterator<Item = PathValue> + '_ {
        self.0.iter().flat_map(|part| match part {
            ValuePart::Range(first, last) if last < first => {
                Box::new((*last..=*first).rev().map(PathValue::Int)) as Box<dyn Iterator<Item = _>>
            }
            ValuePart::Range(first, last) => Box::new((*first..=*last).map(PathValue::Int)),
            ValuePart::Name(name) => Box::new(std::iter::once(PathValue::String(name.clone()))),
        })
    }

    /// The value at `index` in the order the parts give.
    fn get(&self, mut index: u64) -> Option<ValueRef<'_>> {
        for part in &self.0 {
            let count = part.count();
            if index < count {
                return part.get(index);
            }
            index -= count;
        }
        None
    }

    /// Where `value` sits in the order the parts give.
    fn index_of(&self, value: ValueRef<'_>) -> Option<u64> {
        let mut start = 0;
        for part in &self.0 {
            if let Some(i) = part.index_of(value) {
                return Some(start + i);
            }
            start += part.count();
        }
        None
    }

    /// The first value without its allocation.
    fn first_ref(&self) -> Option<ValueRef<'_>> {
        self.get(0)
    }

    /// The first value: what a hit that pins none takes in this build, and the default.
    pub fn first(&self) -> PathValue {
        self.first_ref()
            .expect("a set holds at least one value")
            .owned()
    }

    pub fn contains(&self, value: &PathValue) -> bool {
        self.index_of(value.borrowed()).is_some()
    }

    /// How many values the set holds.
    pub fn len(&self) -> u64 {
        self.0.iter().map(ValuePart::count).sum()
    }

    /// Never true: a set holds at least one value.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The control's span: a lone range's ends, lower first (`48..0` spans 0 to 48, as `0..48`
    /// does), else the first and last index.
    pub fn bounds(&self) -> (f64, f64) {
        match self.single_range() {
            Some((first, last)) => (f64::from(first.min(last)), f64::from(first.max(last))),
            None => (0.0, self.len().saturating_sub(1) as f64),
        }
    }

    /// The control number that holds `value`: the number itself in a lone range, else its
    /// index. None for a value outside the set.
    pub fn number(&self, value: &PathValue) -> Option<f64> {
        self.step_of(value.borrowed()).map(f64::from)
    }

    /// `value`'s control number as a step; None outside the set. Allocates nothing.
    fn step_of(&self, value: ValueRef<'_>) -> Option<u32> {
        match (self.single_range(), value) {
            (Some((first, last)), ValueRef::Int(n)) => {
                let (low, high) = (first.min(last), first.max(last));
                (low..=high)
                    .contains(&n)
                    .then(|| if last < first { low + (high - n) } else { n })
            }
            (Some(_), ValueRef::Name(_)) => None,
            // A listed set holds at most MAX_LISTED_VALUES, so an index fits.
            (None, _) => self.index_of(value).and_then(|i| u32::try_from(i).ok()),
        }
    }

    /// The value at control step `step`; None past the set's end.
    fn at_step(&self, step: u32) -> Option<ValueRef<'_>> {
        match self.single_range() {
            Some((first, last)) => {
                let (low, high) = (first.min(last), first.max(last));
                (low..=high).contains(&step).then(|| {
                    ValueRef::Int(if last < first {
                        low + (high - step)
                    } else {
                        step
                    })
                })
            }
            None => self.get(u64::from(step)),
        }
    }

    /// The value a control number reads to: clamped to the set, then rounded to the nearest
    /// step, so a listed set reads to the nearest index (decided 2026-12-09; the one place the
    /// modulators' rule for a stepped parameter can change). A path can't hold `/2.37`.
    pub fn quantise(&self, number: f64) -> PathValue {
        self.at_step(self.quantised_step(number))
            .expect("a quantised step is in its set")
            .owned()
    }

    /// The value `quantise` reads a control number to, as its step: the whole number itself in
    /// a lone range, else the index. It allocates nothing, so the scheduler can resolve an
    /// address at every send.
    pub fn quantised_step(&self, number: f64) -> u32 {
        let (low, high) = self.bounds();
        let step = if number.is_finite() {
            number.clamp(low, high).round()
        } else {
            low
        };
        step as u32
    }

    /// The number on `new`, what this set became, for the control number `number` here: that of the
    /// value it reads to where `new` holds it, else the nearest step of `new`. The one rule for what
    /// stands on a variable when its values change: a lane's points and a value playback holds.
    pub(crate) fn followed(&self, number: f64, new: &Self) -> f64 {
        new.number(&self.quantise(number))
            .unwrap_or_else(|| f64::from(new.quantised_step(number)))
    }

    /// `value`'s step (`quantised_step`); None for a value outside the set.
    pub(crate) fn step(&self, value: &PathValue) -> Option<u32> {
        self.step_of(value.borrowed())
    }

    /// The step in `other`, perhaps another edition of this set, of the value at `step`; None where
    /// `other` holds none that reads the same in an address: the 1 of `0..3` is the name of `all, 1`.
    /// Allocates nothing.
    pub(crate) fn step_in(&self, step: u32, other: &Self) -> Option<u32> {
        let value = self.at_step(step)?;
        // The number whose digits a name is.
        let number = |name: &str| {
            let plain = name == "0" || !name.starts_with(['0', '+']);
            name.parse::<u32>().ok().filter(|_| plain)
        };
        other.step_of(value).or_else(|| match value {
            ValueRef::Name(name) => other.step_of(ValueRef::Int(number(name)?)),
            ValueRef::Int(n) => other.0.iter().find_map(|part| match part {
                ValuePart::Name(name) if number(name) == Some(n) => {
                    other.step_of(ValueRef::Name(name))
                }
                _ => None,
            }),
        })
    }

    /// Whether `other` holds the value at any of `steps`, as `step_in` finds it. A lone range may
    /// span any numbers, so none is counted through: two of them meet where one holds an end of
    /// the other.
    pub(crate) fn any_in(&self, steps: std::ops::RangeInclusive<u32>, other: &Self) -> bool {
        let here = |step| {
            let step = other.step_in(step, self);
            step.is_some_and(|step| steps.contains(&step))
        };
        let there = |step| self.step_in(step, other).is_some();
        if other.is_listed() {
            (0..other.len() as u32).any(here)
        } else if self.is_listed() {
            steps.clone().any(there)
        } else {
            there(*steps.start()) || there(*steps.end()) || here(other.quantised_step(0.0))
        }
    }

    /// Append the text of the value at `step` to `out`: its digits, or its name. A step past
    /// the set's end appends nothing. Allocates only when `out` must grow.
    pub(crate) fn push_step(&self, step: u32, out: &mut String) {
        use std::fmt::Write;
        match self.at_step(step) {
            Some(ValueRef::Int(n)) => {
                let _ = write!(out, "{n}");
            }
            Some(ValueRef::Name(name)) => out.push_str(name),
            None => {}
        }
    }

    /// What an argument of type `ty` sends for the value at `step` ([`ValueRef::sent_as`]). A
    /// number allocates nothing.
    pub(crate) fn argument_at_step(&self, step: u32, ty: FieldType) -> Option<OscArgument> {
        self.at_step(step)?.sent_as(ty)
    }

    /// The value whose text is `text` (spaces around it ignored): a number in a range, else a
    /// name. None when the set holds neither.
    pub fn value_of(&self, text: &str) -> Option<PathValue> {
        let text = text.trim();
        whole_number(text)
            .map(PathValue::Int)
            .filter(|v| self.contains(v))
            .or_else(|| Some(PathValue::String(text.to_owned())).filter(|v| self.contains(v)))
    }

    /// What a message reading the variable gets (decided 2026-12-22): whole numbers where every
    /// value is one, however the set is typed (`0..3, 8`), names where none is, else a mix. This
    /// isn't the control's type (`PathVariable::value_type`), which calls any listed set text.
    pub fn read_type(&self) -> ReadType {
        let mut span: Option<(u32, u32)> = None;
        let mut names = false;
        for part in &self.0 {
            let (low, high) = match part {
                ValuePart::Range(first, last) => (*first.min(last), *first.max(last)),
                ValuePart::Name(name) => match whole_number(name) {
                    Some(number) => (number, number),
                    None => {
                        names = true;
                        continue;
                    }
                },
            };
            span = Some(span.map_or((low, high), |(l, h)| (l.min(low), h.max(high))));
        }
        match span {
            Some(_) if names => ReadType::Mixed,
            Some((low, high)) => ReadType::Whole(low, high),
            None => ReadType::Names,
        }
    }

    /// Whether an argument of type `ty` can send every value here, with the reason when it can't:
    /// a String sends any as its text, a number whole numbers alone, an Int none past the largest
    /// it holds, and a Bool or a Colour takes no variable.
    pub fn fits(&self, ty: FieldType) -> ModelResult {
        match (ty, self.read_type()) {
            (FieldType::String, _) | (FieldType::Float, ReadType::Whole(..)) => Ok(()),
            (FieldType::Int, ReadType::Whole(_, high)) => require(
                i32::try_from(high).is_ok(),
                "its values go past 2147483647, the largest Int",
            ),
            (FieldType::Bool, _) => Err(ModelError("a Bool argument takes no variable".into())),
            (FieldType::Colour, _) => Err(ModelError("a Colour argument takes no variable".into())),
            (FieldType::Int | FieldType::Float, _) => Err(ModelError(
                "a number argument takes whole numbers, and its values hold names".into(),
            )),
        }
    }

    /// The Values field's text, as `parse` reads it back.
    pub fn text(&self) -> String {
        self.0
            .iter()
            .map(ValuePart::text)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The whole number `text` writes, when it writes one the way a range's values are written: a
/// lone number in a set is kept as a name (`0..3, 8`), and `08` is one.
fn whole_number(text: &str) -> Option<u32> {
    text.parse::<u32>().ok().filter(|n| n.to_string() == text)
}

/// One part of the Values field: `a..b`, or a name (checked by `validate`).
fn parse_part(part: &str) -> ModelResult<ValuePart> {
    let part = part.trim();
    let Some((first, last)) = part.split_once("..") else {
        return Ok(ValuePart::Name(part.to_owned()));
    };
    let end = |n: &str| {
        n.trim().parse::<u32>().map_err(|_| {
            ModelError(format!(
                "{part} isn't a range of whole numbers from 0 up, like 0..48"
            ))
        })
    };
    Ok(ValuePart::Range(end(first)?, end(last)?))
}

/// One path variable a Surface declares.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathVariable {
    pub key: VariableKey,
    /// What the braces in the Target Path say: `/{box}`.
    pub name: String,
    pub values: VariableValues,
    /// The variable's control value (the face control, `TARGET_PATH` in the parameter seam);
    /// None at the first value. What a hit that pins none and the bang take while no automation
    /// holds the variable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<PathValue>,
}

impl PathVariable {
    pub fn new(key: VariableKey, name: impl Into<String>, values: VariableValues) -> Self {
        Self {
            key,
            name: name.into(),
            values,
            value: None,
        }
    }

    /// The control's value: the stored one, else the first.
    pub fn current(&self) -> PathValue {
        self.value.clone().unwrap_or_else(|| self.values.first())
    }

    /// `current` as the control's number (`VariableValues::number`).
    pub fn control_number(&self) -> f64 {
        self.value
            .as_ref()
            .and_then(|v| self.values.number(v))
            .unwrap_or_else(|| self.values.bounds().0)
    }

    /// The step `current` takes in `values`, which may be another edition of this variable's
    /// set (`VariableValues::step`); None where `values` doesn't hold it. Allocates nothing.
    pub(crate) fn current_step_in(&self, values: &VariableValues) -> Option<u32> {
        match &self.value {
            Some(value) => values.step(value),
            None => self
                .values
                .first_ref()
                .and_then(|first| values.step_of(first)),
        }
    }

    /// Set the control's value, stored as None at the first value so one value has one form.
    pub fn set_current(&mut self, value: PathValue) {
        self.value = (value != self.values.first()).then_some(value);
    }

    /// The argument key this variable answers to under `TARGET_PATH`: its own key.
    pub fn field_key(&self) -> FieldKey {
        FieldKey(self.key.0.clone())
    }

    /// The control: a number box for a lone range, a dropdown listing the values otherwise.
    pub fn control(&self) -> Control {
        if self.values.is_listed() {
            Control::Enum
        } else {
            Control::NumberBox
        }
    }

    /// Int for a lone range; a listed set's values are text, digits included.
    pub fn value_type(&self) -> FieldType {
        if self.values.is_listed() {
            FieldType::String
        } else {
            FieldType::Int
        }
    }

    /// A stepped axis for a lone range, a choice for a listed set: how an envelope lane on it
    /// draws.
    pub fn axis(&self) -> Axis {
        if self.values.is_listed() {
            Axis::Discrete
        } else {
            Axis::Stepped
        }
    }

    /// The control's spec: whole steps over `bounds`, starting at the first value.
    pub fn spec(&self) -> ParameterSpec {
        let (min, max) = self.values.bounds();
        ParameterSpec {
            name: self.name.clone().into(),
            min,
            max,
            default: min,
            kind: ParameterKind::Quantised { step: 1.0 },
            unit: Unit::None,
        }
    }

    /// A listed set's values, in order, as a dropdown's options; none for a lone range, which
    /// is never listed (it may hold billions of values).
    pub fn options(&self) -> Vec<EnumOption> {
        if !self.values.is_listed() {
            return Vec::new();
        }
        self.values
            .iter()
            .map(|value| {
                let text = value.text().into_owned();
                EnumOption {
                    label: text.clone(),
                    value: OscArgument::String(text),
                }
            })
            .collect()
    }

    /// The control as an argument, for a client that draws arguments: a whole-number Number box
    /// over a lone range, or an Enum of the values, defaulting to the first. Its spec is
    /// `spec`'s.
    pub fn field_def(&self) -> FieldDef {
        let (min, max) = self.values.bounds();
        let listed = self.values.is_listed();
        FieldDef {
            name: self.name.clone(),
            control: self.control(),
            range: (!listed).then_some([min, max]),
            options: self.options(),
            default: match self.values.first() {
                // The control number of the first value: the lower end, whichever way round
                // the range was typed.
                PathValue::Int(_) if !listed => {
                    OscArgument::Int(i32::try_from(min as u32).unwrap_or(i32::MAX))
                }
                first => OscArgument::String(first.text().into_owned()),
            },
            ..FieldDef::new(self.field_key(), self.value_type(), true)
        }
    }

    pub fn validate(&self) -> ModelResult {
        require(
            is_variable_name(&self.key.0),
            "a variable's key must be lowercase [a-z0-9_-]+",
        )?;
        validate_variable_name(&self.name)?;
        self.values.validate()?;
        require(
            self.value.as_ref().is_none_or(|v| self.values.contains(v)),
            "a variable's value must be one of its values",
        )
    }
}

fn is_variable_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
}

/// A name takes lower-case letters, digits, `_` and `-`.
pub fn validate_variable_name(name: &str) -> ModelResult {
    require(
        is_variable_name(name),
        "a variable's name takes lower-case letters, digits, _ and -",
    )
}

/// The values a hit pins, by variable key; empty when it follows the Surface for all of them.
pub type PathValues = BTreeMap<VariableKey, PathValue>;

/// The empty `PathValues`, for sends that pin nothing (the bang, parameters).
pub static NO_PINS: PathValues = PathValues::new();

/// A Target Path's text split at its braces: `Ok(name)` for each brace, `Err(text)` for the
/// literal text between them. Refuses an unclosed `{`, a `{` inside braces and a stray `}`.
pub(crate) fn parts(path: &str) -> ModelResult<Vec<Result<&str, &str>>> {
    let mut parts = Vec::new();
    let mut rest = path;
    while let Some(open) = rest.find(['{', '}']) {
        require(
            rest.as_bytes()[open] == b'{',
            "a '}' in the Target Path closes no variable",
        )?;
        let (text, after) = (&rest[..open], &rest[open + 1..]);
        let close = after
            .find(['{', '}'])
            .filter(|&i| after.as_bytes()[i] == b'}')
            .ok_or_else(|| ModelError("a '{' in the Target Path isn't closed".into()))?;
        parts.push(Err(text));
        parts.push(Ok(&after[..close]));
        rest = &after[close + 1..];
    }
    parts.push(Err(rest));
    Ok(parts)
}

/// The Target Path with each brace replaced by its name, for the literal path rules: each brace
/// must name a variable in `variables`.
pub(super) fn literal_target_path(path: &str, variables: &[PathVariable]) -> ModelResult<String> {
    let mut literal = String::with_capacity(path.len());
    for part in parts(path)? {
        match part {
            Err(text) => literal.push_str(text),
            Ok(name) => {
                require(
                    !name.is_empty(),
                    "empty braces in the Target Path name no variable",
                )?;
                require(
                    variables.iter().any(|v| v.name == name),
                    &format!("no variable named {name} on this Surface"),
                )?;
                literal.push_str(name);
            }
        }
    }
    Ok(literal)
}

/// `path` with each `{name}` replaced by `value(name)`. A brace `value` doesn't know, or one
/// left malformed, is dropped with its text: no brace reaches the wire (validation refuses both
/// first).
pub(super) fn expand<'p>(
    path: &'p str,
    mut value: impl FnMut(&str) -> Option<PathValue>,
) -> Cow<'p, str> {
    if !path.contains(['{', '}']) {
        return Cow::Borrowed(path);
    }
    let Ok(parts) = parts(path) else {
        return Cow::Owned(path.replace(['{', '}'], ""));
    };
    let mut out = String::with_capacity(path.len());
    for part in parts {
        match part {
            Err(text) => out.push_str(text),
            Ok(name) => {
                if let Some(v) = value(name) {
                    out.push_str(&v.text());
                }
            }
        }
    }
    Cow::Owned(out)
}

/// `path` with every `{old}` written `{new}`: a rename.
pub(crate) fn rename_braces(path: &str, old: &str, new: &str) -> String {
    path.replace(&format!("{{{old}}}"), &format!("{{{new}}}"))
}

/// `path` without `{name}`: a segment the removal empties goes with its slash
/// (`/kites/{box}/in` gives `/kites/in`, `/{box}{box}` and `/{box}` an empty path); within a
/// segment the brace alone goes (`/box{n}` gives `/box`).
pub(crate) fn remove_braces(path: &str, name: &str) -> String {
    let brace = format!("{{{name}}}");
    if !path.contains(&brace) {
        return path.to_owned();
    }
    path.split('/')
        .enumerate()
        .filter_map(|(i, segment)| {
            let kept = segment.replace(&brace, "");
            // A segment the removal empties goes with its slash; one empty before stays.
            (i == 0 || kept.len() == segment.len() || !kept.is_empty()).then_some(kept)
        })
        .collect::<Vec<_>>()
        .join("/")
}

impl SurfaceDevice {
    pub fn variable(&self, key: &VariableKey) -> Option<&PathVariable> {
        self.variables.iter().find(|v| &v.key == key)
    }

    /// The variable the Target Path, messages and arguments know as `name`.
    pub fn variable_named(&self, name: &str) -> Option<&PathVariable> {
        self.variables.iter().find(|v| v.name == name)
    }

    /// The instance's variables and its Target Path: each variable valid, keys and names
    /// unique, and each brace naming one of them, with the rest of the path following the
    /// literal rules of `address` (`validate_address` for an edit; loading keeps the older,
    /// looser rules so a set can be repaired).
    pub fn validate_path(&self, address: fn(&str) -> ModelResult) -> ModelResult {
        // The variables answer as one parameter's arguments, which the scheduler holds in a
        // fixed array of this size.
        require(
            self.variables.len() <= FieldDef::MAX_ARGUMENTS,
            "a Surface takes at most 16 variables",
        )?;
        for (i, variable) in self.variables.iter().enumerate() {
            variable.validate()?;
            let earlier = &self.variables[..i];
            require(
                !earlier.iter().any(|v| v.key == variable.key),
                "two variables share a key",
            )?;
            require(
                !earlier.iter().any(|v| v.name == variable.name),
                "two variables share a name",
            )?;
        }
        let literal = literal_target_path(self.path.as_str(), &self.variables)?;
        Path::validate_text(&literal, address)
    }

    /// Each argument of `definition` that takes a variable names one this Surface declares, with
    /// values it can send. Checked per instance: Surfaces sharing a definition each declare their
    /// own variable of that name.
    pub(in crate::model) fn validate_argument_variables(
        &self,
        definition: &DefinitionData,
    ) -> ModelResult {
        let events = definition.events.iter();
        let events = events.map(|e| (e.display_name(), &e.fields));
        let parameters = definition.parameters.iter();
        let parameters = parameters.map(|p| (p.display_name(), &p.fields));
        for (entry, fields) in events.chain(parameters) {
            for (position, field) in fields.iter().enumerate() {
                let Some(name) = &field.variable else {
                    continue;
                };
                // Built only for a refusal: a set's every argument passes here on load.
                let refusal = |reason: &str| {
                    ModelError(format!(
                        "argument {:?} of {entry:?} takes the variable {name}: {reason}",
                        field.display_name(position),
                    ))
                };
                let variable = self
                    .variable_named(name)
                    .ok_or_else(|| refusal("this Surface declares none of that name"))?;
                variable
                    .values
                    .fits(field.value_type)
                    .map_err(|reason| refusal(&reason.0))?;
            }
        }
        Ok(())
    }

    /// Whether `pins` fit this Surface: each key declared, each value in its variable's set.
    pub fn pins_fit(&self, pins: &PathValues) -> bool {
        pins.iter()
            .all(|(key, value)| self.variable(key).is_some_and(|v| v.values.contains(value)))
    }

    /// `pins` less any that don't fit this Surface; true when one went.
    pub fn conform_pins(&self, pins: &mut PathValues) -> bool {
        let before = pins.len();
        pins.retain(|key, value| self.variable(key).is_some_and(|v| v.values.contains(value)));
        pins.len() != before
    }
}

impl<'a> SurfaceView<'a> {
    /// The path variables this Surface declares, in the order they were added.
    pub fn variables(&self) -> &'a [PathVariable] {
        &self.instance.variables
    }

    pub fn variable(&self, key: &VariableKey) -> Option<&'a PathVariable> {
        self.instance.variable(key)
    }

    /// The Surface's own value for `variable`: what a hit that pins none takes, and what the bang
    /// sends to: the control's stored value. Playback samples automation on the scheduler and
    /// passes the sampled value as a pin, so this never reads a time.
    pub fn surface_value(&self, variable: &PathVariable) -> PathValue {
        variable.current()
    }

    /// The value `variable` takes for a send that pins `pins`: the pinned value, else the
    /// Surface's. The one resolution rule, for hits and the bang alike.
    pub fn variable_value(&self, variable: &PathVariable, pins: &PathValues) -> PathValue {
        pins.get(&variable.key)
            .filter(|v| variable.values.contains(v))
            .cloned()
            .unwrap_or_else(|| self.surface_value(variable))
    }

    /// The Target Path with each brace replaced by the value `pins` resolves to.
    pub fn resolved_path(&self, pins: &PathValues) -> Cow<'a, str> {
        self.expanded_path(|variable| self.variable_value(variable, pins))
    }

    fn expanded_path(&self, value: impl Fn(&PathVariable) -> PathValue) -> Cow<'a, str> {
        let path = self.path().as_str();
        if self.instance.variables.is_empty() {
            return Cow::Borrowed(path);
        }
        expand(path, |name| {
            let variable = self.instance.variables.iter().find(|v| v.name == name)?;
            Some(value(variable))
        })
    }

    /// The variables whose braces the Target Path holds, in the order they were declared. A
    /// variable whose braces were removed by hand stays declared and unused, and is left out.
    pub fn placed_variables(&self) -> Vec<&'a PathVariable> {
        let path = self.path().as_str();
        if self.instance.variables.is_empty() || !path.contains('{') {
            return Vec::new();
        }
        let names: Vec<&str> = parts(path)
            .map(|parts| parts.into_iter().filter_map(Result::ok).collect())
            .unwrap_or_default();
        self.instance
            .variables
            .iter()
            .filter(|v| names.contains(&v.name.as_str()))
            .collect()
    }

    /// The variables a send of the entry at `path` with the arguments `fields` takes, and so those
    /// a hit of it may pin, in the order they were declared: the placed ones for a relative entry
    /// (an absolute one ignores the Target Path), and those its arguments use.
    pub fn entry_variables(&self, path: &OscAddress, fields: &[FieldDef]) -> Vec<&'a PathVariable> {
        let placed = match path {
            OscAddress::Relative(_) => self.placed_variables(),
            OscAddress::Absolute(_) => Vec::new(),
        };
        let own = self.argument_variables(fields);
        if own.is_empty() {
            return placed;
        }
        let takes = |list: &[&PathVariable], v: &PathVariable| list.iter().any(|p| p.key == v.key);
        self.variables()
            .iter()
            .filter(|v| takes(&placed, v) || takes(&own, v))
            .collect()
    }

    /// The variables the arguments `fields` take, in the order they were declared: those an entry
    /// uses itself, whatever the Target Path it shares with the others holds. Empty, and allocates
    /// nothing, where no argument takes one.
    pub fn argument_variables(&self, fields: &[FieldDef]) -> Vec<&'a PathVariable> {
        if fields.iter().all(|field| field.variable.is_none()) {
            return Vec::new();
        }
        self.variables()
            .iter()
            .filter(|v| fields.iter().any(|f| f.variable.as_ref() == Some(&v.name)))
            .collect()
    }

    /// Whether a send of `event` pinning `pins` takes any variable from the Surface, in its address
    /// or an argument: then playback samples the variable when it sends.
    pub fn follows(&self, event: &EventDef, pins: &PathValues) -> bool {
        let variables = &self.instance.variables;
        if variables.is_empty() {
            return false;
        }
        let unpinned = |variable: &PathVariable| !pins.contains_key(&variable.key);
        (matches!(event.path, OscAddress::Relative(_)) && variables.iter().any(unpinned))
            || event
                .fields
                .iter()
                .filter_map(|field| self.instance.variable_named(field.variable.as_ref()?))
                .any(unpinned)
    }

    /// What each argument of `fields` that takes a variable sends, by its place among them, for a
    /// send that pins `pins`. The one place that decides it for a hit and a Bang: the variable's
    /// value, pinned or the Surface's, whatever number the hit or the Surface stores for the
    /// argument itself, which stays stored for when the argument has a control again (decided
    /// 2026-12-23). Empty, and allocates nothing, where no argument takes one.
    pub fn variable_arguments(
        &self,
        fields: &[FieldDef],
        pins: &PathValues,
    ) -> Vec<(usize, OscArgument)> {
        fields
            .iter()
            .enumerate()
            .filter_map(|(position, field)| {
                let variable = self.instance.variable_named(field.variable.as_ref()?)?;
                let value = self
                    .variable_value(variable, pins)
                    .sent_as(field.value_type)?;
                Some((position, value))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> VariableValues {
        VariableValues::names(list.iter().copied())
    }

    #[test]
    fn values_parse_a_range_or_a_list_of_names() {
        assert_eq!(
            VariableValues::parse("0..48").unwrap(),
            VariableValues::range(0, 48)
        );
        assert_eq!(
            VariableValues::parse(" 2 .. 5 ").unwrap(),
            VariableValues::range(2, 5)
        );
        assert_eq!(
            VariableValues::parse("strings, brass,all").unwrap(),
            names(&["strings", "brass", "all"])
        );
        assert_eq!(VariableValues::parse("solo").unwrap(), names(&["solo"]));
        for (text, back) in [("0..48", "0..48"), ("a,b", "a, b")] {
            assert_eq!(VariableValues::parse(text).unwrap().text(), back);
        }
        assert_eq!(VariableValues::range(0, 48).len(), 49);
    }

    #[test]
    fn values_refuse_what_makes_no_path_part() {
        for bad in [
            "", "-1..4", "0..x", "0.5..2", "a,,b", "a, a", "a b", "a/b", "{a}",
        ] {
            assert!(VariableValues::parse(bad).is_err(), "{bad:?}");
        }
        let many = (0..=MAX_VARIABLE_NAMES)
            .map(|n| format!("n{n}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(VariableValues::parse(&many).is_err());
    }

    #[test]
    fn a_value_fits_only_its_own_kind_of_set() {
        let range = VariableValues::range(0, 3);
        assert!(range.contains(&PathValue::Int(3)));
        assert!(!range.contains(&PathValue::Int(4)));
        assert!(!range.contains(&PathValue::String("0".into())));
        assert!(names(&["a"]).contains(&PathValue::String("a".into())));
        assert!(!names(&["a"]).contains(&PathValue::Int(0)));
    }

    fn variables() -> Vec<PathVariable> {
        vec![PathVariable::new(
            VariableKey("box".into()),
            "box",
            VariableValues::range(0, 3),
        )]
    }

    #[test]
    fn braces_must_close_and_name_a_declared_variable() {
        let declared = variables();
        assert_eq!(
            literal_target_path("/kites/{box}/in", &declared).unwrap(),
            "/kites/box/in"
        );
        assert_eq!(literal_target_path("/b{box}", &declared).unwrap(), "/bbox");
        for (bad, why) in [
            ("/{boxx}", "no variable named boxx on this Surface"),
            ("/{}", "empty braces"),
            ("/{box", "isn't closed"),
            ("/{b{box}}", "isn't closed"),
            ("/box}", "closes no variable"),
        ] {
            let error = literal_target_path(bad, &declared).unwrap_err().0;
            assert!(error.contains(why), "{bad}: {error}");
        }
    }

    #[test]
    fn expansion_replaces_every_brace_and_leaves_none() {
        let value = |name: &str| (name == "box").then_some(PathValue::Int(2));
        assert_eq!(expand("/k/{box}/{box}", value), "/k/2/2");
        assert_eq!(expand("/plain", value), "/plain");
        assert_eq!(expand("/{gone}/x", value), "//x");
        assert_eq!(expand("/{box", value), "/box");
    }

    #[test]
    fn rename_and_remove_rewrite_only_the_named_braces() {
        assert_eq!(
            rename_braces("/{box}/{boxes}", "box", "seat"),
            "/{seat}/{boxes}"
        );
        for (path, removed) in [
            ("/kites/{box}/in", "/kites/in"),
            ("/{box}", ""),
            ("/kites/{box}", "/kites"),
            ("/box{box}", "/box"),
            ("/{box}{box}", ""),
            ("/k/{box}{box}/in", "/k/in"),
            ("/{boxes}", "/{boxes}"),
        ] {
            assert_eq!(remove_braces(path, "box"), removed, "{path}");
        }
    }

    #[test]
    fn the_variable_reads_to_the_nearest_step_clamped_to_its_set() {
        let range = VariableValues::range(2, 5);
        for (number, value) in [
            (3.4, 3),
            (3.5, 4),
            (3.6, 4),
            (-7.0, 2),
            (99.0, 5),
            (f64::NAN, 2),
        ] {
            assert_eq!(range.quantise(number), PathValue::Int(value), "{number}");
        }
        let list = names(&["a", "b", "c"]);
        for (number, name) in [(0.49, "a"), (0.5, "b"), (1.7, "c"), (9.0, "c"), (-1.0, "a")] {
            assert_eq!(
                list.quantise(number),
                PathValue::String(name.into()),
                "{number}"
            );
        }
        assert_eq!(list.number(&PathValue::String("c".into())), Some(2.0));
        assert_eq!(range.number(&PathValue::Int(6)), None);
        // The control drawn as an argument has the same span and steps.
        for values in [range, list] {
            let variable = PathVariable::new(VariableKey("v".into()), "v", values);
            let spec = variable.field_def().spec();
            assert_eq!((spec.min, spec.max), variable.values.bounds());
            assert_eq!(spec.kind, variable.spec().kind);
            assert_eq!(variable.field_def().default_value(), spec.min);
        }
    }

    /// Decided 2026-12-16: a range typed high to low lists its values downwards.
    #[test]
    fn a_range_typed_high_to_low_lists_its_values_downwards() {
        let down = VariableValues::parse("48..0").unwrap();
        assert_eq!(down.parts(), [ValuePart::Range(48, 0)]);
        assert_eq!(down.text(), "48..0");
        assert_eq!(VariableValues::parse(&down.text()).unwrap(), down);
        assert_eq!(down.first(), PathValue::Int(48));
        assert_eq!(down.len(), 49);
        assert_eq!(down.bounds(), (0.0, 48.0));
        assert!(!down.is_listed());
        assert!(down.contains(&PathValue::Int(0)) && down.contains(&PathValue::Int(48)));
        assert!(!down.contains(&PathValue::Int(49)));
        assert_eq!(VariableValues::parse("5..5").unwrap().len(), 1);

        // The control turns over: its low end sends the first value typed, its high end the last.
        assert_eq!(down.quantise(0.0), PathValue::Int(48));
        assert_eq!(down.quantise(48.0), PathValue::Int(0));
        assert_eq!(down.quantise(12.0), PathValue::Int(36));
        assert_eq!(down.quantise(f64::NAN), PathValue::Int(48));
        assert_eq!(down.quantise(-9.0), PathValue::Int(48));
        assert_eq!(down.quantise(99.0), PathValue::Int(0));
        assert_eq!(down.number(&PathValue::Int(48)), Some(0.0));
        assert_eq!(down.number(&PathValue::Int(36)), Some(12.0));
        assert_eq!(down.number(&PathValue::Int(49)), None);
        // A range not starting at 0 spans the numbers its forwards twin does, turned over.
        let down = VariableValues::parse("5..2").unwrap();
        assert_eq!(down.bounds(), (2.0, 5.0));
        for (number, value) in [(2.0, 5), (3.0, 4), (4.0, 3), (5.0, 2)] {
            assert_eq!(down.quantise(number), PathValue::Int(value), "{number}");
            assert_eq!(down.number(&PathValue::Int(value)), Some(number));
        }
        let mut push = String::new();
        down.push_step(2, &mut push);
        assert_eq!(push, "5");

        // The control drawn as an argument starts at the control number of the first value.
        let variable = PathVariable::new(VariableKey("v".into()), "v", down);
        assert_eq!(variable.control_number(), 2.0);
        assert_eq!(variable.field_def().default_value(), 2.0);
        assert_eq!(variable.current(), PathValue::Int(5));
        assert_eq!(variable.spec().default, 2.0);
    }

    #[test]
    fn a_backwards_range_among_other_parts_lists_in_the_order_written() {
        let values = VariableValues::parse("3..0, all").unwrap();
        assert!(values.is_listed());
        assert_eq!(values.len(), 5);
        let texts: Vec<_> = values.iter().map(|v| v.text().into_owned()).collect();
        assert_eq!(texts, ["3", "2", "1", "0", "all"]);
        assert_eq!(values.text(), "3..0, all");
        assert_eq!(values.first(), PathValue::Int(3));
        // The control number counts that order: 0 sends /3, 3 sends /0, 4 sends /all.
        let mut push = String::new();
        values.push_step(0, &mut push);
        assert_eq!(push, "3");
        assert_eq!(values.quantise(3.0), PathValue::Int(0));
        assert_eq!(values.number(&PathValue::Int(1)), Some(2.0));
        assert_eq!(values.number(&PathValue::String("all".into())), Some(4.0));
        assert_eq!(values.bounds(), (0.0, 4.0));
        // Repeats are seen by value, whichever way a range runs.
        assert!(VariableValues::parse("3..0, 2").is_err());
        assert!(VariableValues::parse("0..3, 5..2").is_err());
    }

    fn mixed() -> VariableValues {
        VariableValues::parse("0..3, all, g1").unwrap()
    }

    #[test]
    fn ranges_and_names_mix_and_expand_in_the_order_written() {
        let values = mixed();
        assert_eq!(
            values.parts(),
            [
                ValuePart::Range(0, 3),
                ValuePart::Name("all".into()),
                ValuePart::Name("g1".into())
            ]
        );
        assert_eq!(values.len(), 6);
        let texts: Vec<_> = values.iter().map(|v| v.text().into_owned()).collect();
        assert_eq!(texts, ["0", "1", "2", "3", "all", "g1"]);
        assert_eq!(values.first(), PathValue::Int(0));
        assert_eq!(values.text(), "0..3, all, g1");
        assert_eq!(VariableValues::parse(&values.text()).unwrap(), values);
        // Names first, ranges after, two ranges, spaces anywhere around a part.
        let values = VariableValues::parse(" all ,0 .. 1,  5..6").unwrap();
        let texts: Vec<_> = values.iter().map(|v| v.text().into_owned()).collect();
        assert_eq!(texts, ["all", "0", "1", "5", "6"]);
        assert_eq!(values.first(), PathValue::String("all".into()));
        // A name of digits is a name, and fits only as a name: `007` beside a range holding 7.
        let values = VariableValues::parse("0..9, 007").unwrap();
        assert!(values.contains(&PathValue::String("007".into())));
        assert!(!values.contains(&PathValue::String("7".into())));
        assert_eq!(
            values.value_of("007"),
            Some(PathValue::String("007".into()))
        );
        assert_eq!(values.value_of(" 7 "), Some(PathValue::Int(7)));
        assert_eq!(values.value_of("10"), None);
    }

    #[test]
    fn a_mixed_set_steps_by_index_and_a_lone_range_by_its_numbers() {
        let values = mixed();
        assert_eq!(values.bounds(), (0.0, 5.0));
        assert!(values.is_listed());
        for (number, value) in [
            (0.0, PathValue::Int(0)),
            (2.4, PathValue::Int(2)),
            (4.0, PathValue::String("all".into())),
            (4.6, PathValue::String("g1".into())),
            (99.0, PathValue::String("g1".into())),
        ] {
            assert_eq!(values.quantise(number), value, "{number}");
            assert_eq!(values.number(&value), Some(number.clamp(0.0, 5.0).round()));
        }
        // Two ranges step through both, the second's numbers by index.
        let gapped = VariableValues::parse("0..1, 10..11").unwrap();
        assert_eq!(gapped.quantise(2.0), PathValue::Int(10));
        assert_eq!(gapped.number(&PathValue::Int(11)), Some(3.0));
        let mut out = String::new();
        for step in 0..6 {
            values.push_step(step, &mut out);
            out.push('/');
        }
        values.push_step(6, &mut out);
        assert_eq!(out, "0/1/2/3/all/g1/");
        // A lone range keeps its numbers: 2..5 spans 2 to 5.
        let range = VariableValues::range(2, 5);
        assert!(!range.is_listed());
        assert_eq!(range.bounds(), (2.0, 5.0));
        assert_eq!(range.number(&PathValue::Int(3)), Some(3.0));
        // The control: a dropdown of every value in order for a mixed set.
        let variable = PathVariable::new(VariableKey("box".into()), "box", values);
        assert_eq!(variable.control(), Control::Enum);
        assert_eq!(variable.axis(), Axis::Discrete);
        let labels: Vec<_> = variable.options().into_iter().map(|o| o.label).collect();
        assert_eq!(labels, ["0", "1", "2", "3", "all", "g1"]);
        let field = variable.field_def();
        assert_eq!(field.default_value(), 0.0);
        assert_eq!((field.spec().min, field.spec().max), (0.0, 5.0));
    }

    #[test]
    fn a_stored_value_keeps_its_step_across_sets_that_hold_it() {
        let mut variable = PathVariable::new(VariableKey("box".into()), "box", mixed());
        assert_eq!(variable.current_step_in(&mixed()), Some(0));
        variable.set_current(PathValue::String("all".into()));
        assert_eq!(variable.current_step_in(&mixed()), Some(4));
        let names = VariableValues::parse("g1, all").unwrap();
        assert_eq!(variable.current_step_in(&names), Some(1));
        assert_eq!(variable.current_step_in(&VariableValues::range(0, 9)), None);
        variable.set_current(PathValue::Int(0));
        assert_eq!(variable.value, None, "the first value is stored as none");
        assert_eq!(
            variable.current_step_in(&VariableValues::range(0, 9)),
            Some(0)
        );
    }

    #[test]
    fn duplicates_and_malformed_parts_are_refused_by_name() {
        for (bad, named) in [
            ("0..3, 2", "2 appears twice"),
            ("0..3, 2..5", "2 appears twice"),
            ("a, 0..1, a", "a appears twice"),
            ("0..3, all, x..y", "x..y isn't a range"),
            ("0..3, 5..2", "3 appears twice"),
            ("3..0, 2", "2 appears twice"),
            ("0..3, -1..4", "-1..4 isn't a range"),
            ("0..3, 0.5..2", "0.5..2 isn't a range"),
            ("0..3, a b", "a b can't be a name"),
            ("all, a/b", "a/b can't be a name"),
            ("0..3, {a}", "{a} can't be a name"),
            ("0..3,, all", "a value between commas is empty"),
            ("0..3, all,", "a value between commas is empty"),
            (" ", "at least one value"),
        ] {
            let error = VariableValues::parse(bad).unwrap_err().0;
            assert!(error.contains(named), "{bad:?}: {error}");
        }
        // Stored sets are checked the same way.
        let stored =
            VariableValues::from_parts(vec![ValuePart::Range(0, 3), ValuePart::Name("3".into())]);
        assert!(stored.validate().unwrap_err().0.contains("3 appears twice"));
        assert!(VariableValues::from_parts(vec![]).validate().is_err());
    }

    #[test]
    fn a_listed_set_holds_at_most_1024_values_and_a_lone_range_any() {
        assert!(VariableValues::parse("0..1022, all").is_ok());
        let error = VariableValues::parse("0..1023, all").unwrap_err().0;
        assert!(error.contains("hold 1025"), "{error}");
        assert!(VariableValues::parse("0..1023, 2000..2000").is_err());
        assert!(VariableValues::parse(&format!("0..{}", u32::MAX)).is_ok());
        let names = |n: usize| {
            (0..n)
                .map(|i| format!("n{i}"))
                .collect::<Vec<_>>()
                .join(",")
        };
        assert!(VariableValues::parse(&format!("0..9, {}", names(256))).is_ok());
        let error = VariableValues::parse(&format!("0..9, {}", names(257)))
            .unwrap_err()
            .0;
        assert!(error.contains("256 names"), "{error}");
    }

    #[test]
    fn a_fresh_key_skips_the_keys_in_use() {
        let declared = variables();
        assert_eq!(VariableKey::fresh(&declared, "box").0, "box-2");
        assert_eq!(VariableKey::fresh(&declared, "seat").0, "seat");
        assert_eq!(VariableKey::fresh(&[], "").0, "var");
    }

    #[test]
    fn an_argument_takes_the_values_its_type_can_send() {
        let fits = |ty, text: &str| VariableValues::parse(text).unwrap().fits(ty).is_ok();
        for (text, int, float) in [
            ("0..999", true, true),
            // A lone number in a list is a whole number, though a list keeps it as a name.
            ("0..3, 8", true, true),
            ("0..2147483647", true, true),
            ("0..2147483648", false, true),
            ("0..3, all", false, false),
            ("strings, brass", false, false),
        ] {
            assert_eq!(fits(FieldType::Int, text), int, "Int {text}");
            assert_eq!(fits(FieldType::Float, text), float, "Float {text}");
            assert!(fits(FieldType::String, text), "String {text}");
            assert!(!fits(FieldType::Bool, text), "Bool {text}");
        }
    }
}
