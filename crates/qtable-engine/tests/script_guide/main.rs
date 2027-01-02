//! What ships to learn rows from: the scripts in the Browser, the guide, `docs/scripts.md`, and the example set,
//! `examples/scripts.qtable`. Each is read by the real reader, and plays what is said of it.
use qtable_engine::model::{
    BeatTime, Draw, FieldType, MessageLine, OscAddress, OscArgument, ReadValue, Reference,
};
use qtable_engine::script::{Outputs, Place, Program, Run, Stretch, Turn, read};

mod example;
mod guide;
mod reference;
mod shipped;

const BEAT: u64 = 960;

/// One line of a text as it goes out: its beat from the launch, and the message or the set. A ramp is its two
/// ends.
type Sent = (f64, String);

fn shown(value: &OscArgument) -> String {
    match value {
        OscArgument::Int(value) => value.to_string(),
        OscArgument::Float(value) => format!("{:?}", (f64::from(*value) * 1000.0).round() / 1000.0),
        OscArgument::Bool(value) => value.to_string(),
        OscArgument::String(value) => value.clone(),
        OscArgument::Colour(value) => format!("{value:?}"),
    }
}

/// What a read gives on a track that has none of the controls: the text's own default.
fn default(program: &dyn Program, name: &Reference) -> Option<OscArgument> {
    // A variable has no default: one that a track might hold.
    if name.is_variable() {
        return Some(OscArgument::Int(1));
    }
    let named = program.reads().iter().find(|named| named.name == *name)?;
    let control = &program.controls()[usize::from(named.control?)];
    let text = name.text();
    control.default(text.split('.').nth(2))
}

/// A launch of `text` at 120 BPM in 4/4, in a clip of one bar, on a track with no control: everything it sends before `beats`.
fn play(text: &str, beats: u64) -> Vec<Sent> {
    let program = read(text).unwrap_or_else(|mistakes| panic!("{text}\n{mistakes:?}"));
    let program = &*program;
    let controls: Vec<_> = program
        .reads()
        .iter()
        .map(|named| default(program, &named.name))
        .collect();
    let launch = Draw {
        seed: 7,
        session: 1,
        ..Draw::default()
    };
    let (mut script, mut run) = (program.start(BeatTime(4 * BEAT)), Run::new(&launch));
    let outputs = Outputs {
        count: 1,
        frames: 30.0,
    };
    let mut all = Vec::new();
    for from in (0..beats * BEAT).step_by(240) {
        let stretch = Stretch {
            from: BeatTime(from),
            to: BeatTime(from + 240),
            place: Some(Place {
                at: BeatTime(from % (4 * BEAT)),
                length: BeatTime(4 * BEAT),
            }),
            seconds: from as f64 / BEAT as f64 / 2.0,
            tempo: 120.0,
        };
        let mut turn = Turn::new(program, stretch, &controls, launch, outputs, &mut run);
        script.render(&mut turn);
        let (emits, dropped) = turn.finish();
        assert_eq!(dropped, 0, "{text}");
        for emit in emits {
            let beat = emit.at.0 as f64 / BEAT as f64;
            let mut send = |beat, through| {
                let draw = Draw {
                    row: emit.hit.read(through),
                    ..stretch.draw(launch, emit.at, &emit.hit)
                };
                let block = program.line(emit.line).unwrap();
                let lines = block
                    .lines
                    .iter()
                    .filter_map(|line| sent(program, line, &draw));
                all.extend(lines.map(|line| (beat, line)));
            };
            send(beat, 0.0);
            if emit.hit.ramp.is_some() {
                send(beat + emit.hit.length, 1.0);
            }
        }
    }
    all.sort_by(|(a, _), (b, _)| a.total_cmp(b));
    all
}

fn sent(program: &dyn Program, line: &MessageLine, draw: &Draw) -> Option<String> {
    let read = |name: &Reference| {
        let value = default(program, name)?;
        Some(ReadValue {
            ty: FieldType::of(&value),
            value: Some(value),
        })
    };
    match line {
        MessageLine::Message(message) => {
            let address = if message.path.is_constant() {
                message.path.address().clone()
            } else {
                message.path.evaluate(draw, &read).expect("an address")
            };
            let mut text = match address {
                OscAddress::Absolute(address) => format!("abs {address}"),
                OscAddress::Relative(address) => address,
            };
            for argument in &message.arguments {
                text += " ";
                text += &shown(&argument.evaluate(draw, &read).expect("a value"));
            }
            Some(text)
        }
        MessageLine::Setter(setter) => {
            let value = setter.value().evaluate(draw, &read).expect("a value");
            let (target, assign) = (setter.target().text(), setter.assign().text());
            Some(format!("{target} {assign} {}", shown(&value)))
        }
        MessageLine::Comment(_) => None,
    }
}

/// What of `all` starts with `address`, as its beats.
fn beats(all: &[Sent], address: &str) -> Vec<f64> {
    let of = all.iter().filter(|(_, text)| text.starts_with(address));
    of.map(|(beat, _)| *beat).collect()
}

/// The first number that each message to `address` carries.
fn firsts(all: &[Sent], address: &str) -> Vec<f64> {
    let of = all
        .iter()
        .filter_map(|(_, text)| text.strip_prefix(address)?.strip_prefix(' '));
    of.map(|rest| rest.split(' ').next().unwrap().parse().unwrap())
        .collect()
}
