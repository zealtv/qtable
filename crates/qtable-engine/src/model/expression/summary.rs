//! What an expression draws from (or that it reads, for a reference), for a reader to put into words (the GUI's Info View), without
//! opening its parsed form.
use super::{Body, Expression, Function};

/// What one expression draws from at each send.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Summary {
    /// `pick`: one of `count` values, chosen evenly.
    Pick { count: u64 },
    /// `shuffle`: each of `count` values once in a random order, then a new order.
    Shuffle { count: u64 },
    /// `step`: `count` values in the order typed, then from the first again.
    Step { count: u64 },
    /// `rand` of two whole numbers: an Int from `low` to `high`, both included.
    Whole { low: i32, high: i32 },
    /// `rand` with a Float bound: a Float with `low` ≤ x < `high`.
    Float { low: f32, high: f32 },
    /// A reference: no draw; it reads the Target argument it names, which its track resolves.
    Reference,
}

impl Expression {
    /// What it draws from.
    pub fn summary(&self) -> Summary {
        match (&self.body, self.function) {
            (Body::Set { count, .. }, Function::Shuffle) => Summary::Shuffle { count: *count },
            (Body::Set { count, .. }, Function::Step) => Summary::Step { count: *count },
            (Body::Set { count, .. }, _) => Summary::Pick { count: *count },
            (Body::WholeRange(low, high), _) => Summary::Whole {
                low: *low,
                high: *high,
            },
            (Body::FloatRange(low, high), _) => Summary::Float {
                low: *low,
                high: *high,
            },
            (Body::Reference(_), _) => Summary::Reference,
        }
    }
}
