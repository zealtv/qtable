//! One tick as a generator sees it: its window, the parameter values in force, the stream's random
//! source and the emitter. The emitter enforces the limits, so nothing a generator emits can hurt
//! the scheduler: a message past a limit is dropped and counted, never sent.
use super::{Fault, Faults, Random, Window};
use crate::model::OscArgument;

/// The most messages one tick may emit. 64 points, each with a start, an update and an end, take
/// 192.
pub const MAX_MESSAGES: usize = 256;
/// The most arguments one message may carry. A frame of 64 points with seven fields each, after a
/// count, takes 449.
pub const MAX_ARGS: usize = 512;
/// The most outputs a stream may declare; a message names its output in one byte.
pub const MAX_OUTPUTS: usize = 256;

/// One emitted message: the declared output it goes to, by index, and its arguments. The
/// scheduler resolves the address from the output when it sends, so a route or path edit reaches
/// the very next packet.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub output: u8,
    pub args: Vec<OscArgument>,
}

/// One tick of one generator.
pub struct Tick<'a> {
    window: Window,
    values: &'a [f64],
    random: &'a mut Random,
    outputs: usize,
    messages: Vec<Message>,
    /// Spent messages whose argument lists an emit refills before it allocates a new one.
    spare: Option<&'a mut Vec<Message>>,
    faults: Faults,
}

impl<'a> Tick<'a> {
    /// A tick over `window`, reading `values` (one per value slot, `super::value_slots`), drawing
    /// from `random`, for a stream that declares `outputs` outputs. For a host or a driver.
    pub fn new(window: Window, values: &'a [f64], random: &'a mut Random, outputs: usize) -> Self {
        Self {
            window,
            values,
            random,
            outputs: outputs.min(MAX_OUTPUTS),
            messages: Vec::new(),
            spare: None,
            faults: Faults::default(),
        }
    }

    /// As [`Tick::new`], but emitting into `messages` (emptied first; its capacity kept) and
    /// refilling messages from `spare` before allocating any: a host that hands spent blocks'
    /// messages back here renders without allocating once its buffers have grown.
    pub fn reusing(
        window: Window,
        values: &'a [f64],
        random: &'a mut Random,
        outputs: usize,
        mut messages: Vec<Message>,
        spare: &'a mut Vec<Message>,
    ) -> Self {
        spare.append(&mut messages);
        Self {
            messages,
            spare: Some(spare),
            ..Self::new(window, values, random, outputs)
        }
    }

    /// The span of run time this tick covers; everything it emits falls due at its end.
    pub fn window(&self) -> Window {
        self.window
    }

    /// The effective value of value slot `index` at the window's end, in control units: the
    /// stored value, or the envelope, override or modulation in force there. An index past the
    /// device's slots is a bug in the generator and panics, which its host catches.
    pub fn value(&self, index: usize) -> f64 {
        self.values[index]
    }

    /// The next number in `[0, 1)` from the stream's seeded source.
    pub fn random(&mut self) -> f64 {
        self.random.next_f64()
    }

    /// Emit a message to declared output `output`. Messages keep the order they are emitted in.
    /// One that names an undeclared output, carries more than [`MAX_ARGS`] arguments or a
    /// non-finite float, or comes after [`MAX_MESSAGES`] others is dropped and counted as a fault,
    /// the first that applies in that order.
    pub fn emit(&mut self, output: usize, args: &[OscArgument]) {
        let fault = if output >= self.outputs {
            Some(Fault::UndeclaredOutput)
        } else if args.len() > MAX_ARGS {
            Some(Fault::TooManyArgs)
        } else if args.iter().any(is_non_finite) {
            Some(Fault::NonFinite)
        } else if self.messages.len() >= MAX_MESSAGES {
            Some(Fault::Flood)
        } else {
            None
        };
        if let Some(fault) = fault {
            self.faults.add(fault);
            return;
        }
        let message = match self.spare.as_mut().and_then(|spare| spare.pop()) {
            Some(mut message) => {
                message.output = output as u8;
                message.args.clear();
                message.args.extend_from_slice(args);
                message
            }
            None => Message {
                output: output as u8,
                args: args.to_vec(),
            },
        };
        self.messages.push(message);
    }

    /// What the tick emitted, in order, and the faults the emitter counted. For a host or a driver.
    pub fn finish(self) -> (Vec<Message>, Faults) {
        (self.messages, self.faults)
    }
}

fn is_non_finite(arg: &OscArgument) -> bool {
    matches!(arg, OscArgument::Float(value) if !value.is_finite())
}
