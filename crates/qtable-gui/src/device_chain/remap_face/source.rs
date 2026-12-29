//! What the source of a message says about its numbers: the name and the range a Remap's rows begin with.
use qtable_engine::edit::PickedNumber;
use qtable_engine::model::{Project, RemapDevice, RemapRow};
use qtable_engine::sent::{OscType, Passing};

/// An argument of which nothing has passed.
pub(super) fn unknown(argument: u8) -> PickedNumber {
    PickedNumber {
        argument,
        name: String::new(),
        range: None,
        came: None,
    }
}

/// Each number of `passed`, with what its source calls it and the range it declares. A device before this
/// one may have changed the number, so a range that doesn't hold it says nothing of what arrives here, and
/// is left out.
pub(super) fn numbers(project: &Project, passed: &Passing) -> Vec<PickedNumber> {
    let arguments = (1..=u8::MAX).zip(&passed.args);
    let numbers = arguments.filter_map(|(argument, value)| {
        let value = match value {
            OscType::Int(value) => f64::from(*value),
            OscType::Float(value) => f64::from(*value),
            _ => return None,
        };
        let at = usize::from(argument) - 1;
        let said = crate::meter_kinds::described(project, passed.source, &passed.address, at);
        let (name, range) = said.unwrap_or_default();
        Some(PickedNumber {
            argument,
            name: name.chars().take(RemapDevice::MAX_NAME).collect(),
            range: range.filter(|range| holds(*range, value)),
            came: Some(value),
        })
    });
    numbers.take(RemapDevice::MAX_ROWS).collect()
}

/// Whether `value`, which came as an OSC float, lies in `range`, which a row can store.
fn holds([low, high]: [f64; 2], value: f64) -> bool {
    let near = (high - low).abs() * 1.0e-6;
    low < high
        && low >= -RemapRow::MAX_BOUND
        && high <= RemapRow::MAX_BOUND
        && (low - near..=high + near).contains(&value)
}
