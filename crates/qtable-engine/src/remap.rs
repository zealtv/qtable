//! What a Remap does to a message that passes it (decided 2026-12-29): each number a row takes leaves
//! in the row's Out range, and the rest of the message as it came, to the address Send As makes of its own. A
//! number whose row has an Address leaves in a message of its own, beneath that.
//!
//! It works on the message alone and remembers nothing, so the scheduler's stage and the face ask the
//! same code. A row's Out Start, Out End and Curve may be moved while it plays (`RemapNumber`), and so may
//! Send As's variable: the caller says how they stand for this message (`Now`).
use rosc::{OscMessage, OscType};

use crate::model::{
    PathVariable, Pick, RemapDevice, RemapNumber, RemapOutside, RemapRow, RemapType, brace_parts,
};

/// How what a lane, a knob or a hand may move stands for one message.
pub trait Now {
    /// The row's Out Start, Out End and Curve; None while it is open, and the number keeps its value. Asked
    /// only for a row that finds a number.
    fn row(&mut self, row: &RemapRow) -> Option<[f64; 3]>;
    /// The step of the variable among its values (`VariableValues::quantised_step`). Asked only where Send As
    /// holds one.
    fn step(&mut self, variable: &PathVariable) -> u32;
}

/// Send As, read once.
#[derive(Clone, Debug, PartialEq)]
struct SendAs {
    /// The text around the braces: one more piece than there are braces.
    texts: Vec<String>,
    /// What each of the braces stands for.
    variable: Option<PathVariable>,
}

impl SendAs {
    /// None where it leaves the address alone.
    fn of(device: &RemapDevice) -> Option<Self> {
        if device.send_as.is_empty() {
            return None;
        }
        // A lone slash puts nothing in the picked part's place.
        let text = device.send_as.trim_end_matches('/');
        let parts = brace_parts(text).ok()?.into_iter();
        Some(Self {
            texts: parts.filter_map(Result::err).map(str::to_owned).collect(),
            variable: device.variable.clone(),
        })
    }

    /// `address` with this in place of its first `picked` bytes. Where nothing is left, a lone slash.
    fn address(&self, address: &str, picked: usize, now: &mut impl Now) -> String {
        let beneath = &address[picked..];
        let own: usize = self.texts.iter().map(String::len).sum();
        let mut to = String::with_capacity(own + 8 * self.texts.len() + beneath.len());
        let variable = self.variable.as_ref();
        let variable = variable.map(|variable| (&variable.values, now.step(variable)));
        for (i, text) in self.texts.iter().enumerate() {
            if let Some((values, step)) = variable.filter(|_| i > 0) {
                values.push_step(step, &mut to);
            }
            to.push_str(text);
        }
        to.push_str(beneath);
        if to.is_empty() {
            to.push('/');
        }
        to
    }
}

/// A Remap made ready for messages: its pick is read once.
#[derive(Clone, Debug, PartialEq)]
pub struct Remapper {
    pick: Pick,
    outside: RemapOutside,
    rows: Vec<RemapRow>,
    send_as: Option<SendAs>,
}

impl Remapper {
    /// None for a pick that doesn't read, which no stored device has.
    pub fn of(device: &RemapDevice) -> Option<Self> {
        Some(Self {
            pick: Pick::parse(&device.messages).ok()?,
            outside: device.outside,
            rows: device.rows.clone(),
            send_as: SendAs::of(device),
        })
    }

    /// The variable Send As holds, if it holds one.
    pub fn variable(&self) -> Option<&PathVariable> {
        self.send_as.as_ref()?.variable.as_ref()
    }

    /// Whether it acts on messages to `address`; every other passes untouched.
    pub fn picks(&self, address: &str) -> bool {
        self.pick.picks(address)
    }

    /// Adds what `message` leaves as to `out`: changed by what stands `now` and split, or as it came where it
    /// doesn't pick it.
    pub fn pass(&self, mut message: OscMessage, now: &mut impl Now, out: &mut Vec<OscMessage>) {
        if self.change(&mut message, now) {
            self.split(message, out);
        } else {
            out.push(message);
        }
    }

    /// Changes the numbers and the address of `message` by what stands `now`, all still in one, and says
    /// whether it picks it. Allocates only the address Send As makes.
    pub fn change(&self, message: &mut OscMessage, now: &mut impl Now) -> bool {
        let Some(picked) = self.pick.picked(&message.addr) else {
            return false;
        };
        for row in &self.rows {
            let argument = message.args.get_mut(usize::from(row.argument) - 1);
            // Text, a colour, a Boolean and anything else that is no number is left alone.
            let Some((argument, value)) = argument.and_then(|a| number(a).map(|value| (a, value)))
            else {
                continue;
            };
            let sent = match now.row(row) {
                Some(numbers) => row.sends(value, self.outside, numbers),
                None => value,
            };
            *argument = typed(sent, argument, row.as_type);
        }
        if let Some(send_as) = &self.send_as {
            message.addr = send_as.address(&message.addr, picked, now);
        }
        true
    }

    /// Adds a changed `message` to `out`, less the numbers whose rows have an Address, and after it each of
    /// those in a message of its own, in the rows' order. A message with nothing left in it stays behind.
    pub fn split(&self, mut message: OscMessage, out: &mut Vec<OscMessage>) {
        let first = out.len();
        for row in &self.rows {
            if let Some(number) = leaves_alone(row, &message) {
                out.push(OscMessage {
                    addr: part_address(&message.addr, row),
                    args: vec![number.clone()],
                });
            }
        }
        if out.len() > first {
            let mut at = 0;
            message.args.retain(|argument| {
                at += 1;
                let mut rows = self.rows.iter();
                !rows.any(|row| usize::from(row.argument) == at && takes_out(row, argument))
            });
            if message.args.is_empty() {
                return;
            }
        }
        out.insert(first, message);
    }
}

fn takes_out(row: &RemapRow, argument: &OscType) -> bool {
    !row.address.is_empty() && number(argument).is_some()
}

/// The number of a changed `message` that leaves at the address of `row`, if the row has one and finds a
/// number.
pub fn leaves_alone<'a>(row: &RemapRow, message: &'a OscMessage) -> Option<&'a OscType> {
    let argument = message.args.get(usize::from(row.argument) - 1)?;
    takes_out(row, argument).then_some(argument)
}

/// Where the number of `row` leaves for alone, from a message to `address`. A lone slash is no part.
pub fn part_address(address: &str, row: &RemapRow) -> String {
    [address.trim_end_matches('/'), row.address.as_str()].concat()
}

/// Everything as it is stored, and no lane on a row.
pub struct Stored;

impl Now for Stored {
    fn row(&mut self, row: &RemapRow) -> Option<[f64; 3]> {
        (!row.open).then(|| stored(row))
    }
    fn step(&mut self, variable: &PathVariable) -> u32 {
        variable.values.quantised_step(variable.control_number())
    }
}

/// The row's numbers as they are stored.
pub fn stored(row: &RemapRow) -> [f64; 3] {
    RemapNumber::ALL.map(|number| row.number(number))
}

/// The number an argument holds; None for one that holds none, or none to reckon with.
pub fn number(argument: &OscType) -> Option<f64> {
    match argument {
        OscType::Int(value) => Some(f64::from(*value)),
        OscType::Float(value) => Some(f64::from(*value)).filter(|value| value.is_finite()),
        _ => None,
    }
}

/// `value` as the argument `was` leaves. Whole numbers round to the nearest, halves away from 0, and a
/// number past the end of its type stops there.
fn typed(value: f64, was: &OscType, as_type: RemapType) -> OscType {
    let whole = match as_type {
        RemapType::Same => matches!(was, OscType::Int(_)),
        RemapType::Int => true,
        RemapType::Float => false,
    };
    if whole {
        OscType::Int(value.round() as i32)
    } else {
        OscType::Float((value as f32).clamp(f32::MIN, f32::MAX))
    }
}

#[cfg(test)]
mod tests;
