//! What an expression draws from (or that it reads, for a reference, or what it can reach, for
//! arithmetic), for a reader to put into words (the GUI's Info View), without opening its parsed
//! form.
use super::{Body, Expression, Function, Node, Reach, Root, TimeRead, Type, reach};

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
    /// `chance` of a percentage typed as numbers alone, held between 0 and 100: `true` that
    /// often.
    Chance { percent: f32 },
    /// `hit.n` alone: the count of its lane's hits since the launch, or of a fired row's fires.
    HitCount,
    /// A time read alone: `clip.phase`, `clip.beat`, `set.beat` or `set.tempo`.
    Time(TimeRead),
    /// A reference: no draw; it reads the Surface argument it names, which its track resolves.
    Reference,
    /// Arithmetic, worked out at each send: what it can give.
    Worked(Reach),
}

impl Expression {
    /// What it draws from.
    pub fn summary(&self) -> Summary {
        if let Root::Reference(_) = self.root {
            return Summary::Reference;
        }
        match self.root {
            Root::Node(Node::HitCount) => return Summary::HitCount,
            Root::Node(Node::Time(read)) => return Summary::Time(read),
            _ => {}
        }
        let Some(call) = self.call() else {
            return Summary::Worked(self.reach().unwrap_or(Reach::AnyFloat));
        };
        match (&call.body, call.function) {
            (Body::Set { count, .. }, Function::Shuffle) => Summary::Shuffle { count: *count },
            (Body::Set { count, .. }, Function::Step) => Summary::Step { count: *count },
            (Body::Set { count, .. }, _) => Summary::Pick { count: *count },
            (Body::WholeRange(low, high), _) => Summary::Whole {
                low: *low,
                high: *high,
            },
            // `rand` with a bound worked out at each send: what it can reach.
            (Body::Between(between), _) => Summary::Worked(reach(between.ty, call.body_span())),
            // A percentage worked out at each send: what it can reach.
            (Body::Chance(percent), _) => match percent.as_ref() {
                Node::Int(value) => Summary::Chance {
                    percent: (*value).clamp(0, 100) as f32,
                },
                Node::Float(value) => Summary::Chance {
                    percent: value.clamp(0.0, 100.0),
                },
                Node::Bool(value) => Summary::Chance {
                    percent: f32::from(u8::from(*value)),
                },
                _ => Summary::Worked(reach(Type::Bool, call.body_span())),
            },
            (Body::FloatRange(low, high), _) => Summary::Float {
                low: *low,
                high: *high,
            },
        }
    }
}
