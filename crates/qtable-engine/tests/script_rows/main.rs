//! Texts in rows, read and played through the script contract alone, as a host would: the limits, the
//! chances, whose a draw is, what is dropped, and damaged texts. The notation itself is held to its cases beside the
//! reader (`src/script/rows/cases_tests.rs`).
use qtable_engine::model::{BeatTime, Draw, OscArgument};
use qtable_engine::script::{Emit, Outputs, Program, Run, Stretch, Turn, read};
use std::sync::Arc;

mod draws;
mod limits;
mod playing;

const BEAT: u64 = 960;

const ONE_OUTPUT: Outputs = Outputs {
    count: 1,
    frames: 30.0,
};

/// One launch of a text, played in stretches of `step` ticks.
struct Launch {
    /// The set's beat it is launched on, in ticks.
    origin: u64,
    session: u64,
    step: u64,
    tempo: f64,
    controls: Vec<Option<OscArgument>>,
    outputs: Outputs,
}

impl Default for Launch {
    fn default() -> Self {
        Self {
            origin: 0,
            session: 1,
            step: 240,
            tempo: 120.0,
            controls: Vec::new(),
            outputs: ONE_OUTPUT,
        }
    }
}

impl Launch {
    fn play(&self, program: &Arc<dyn Program>, beats: u64) -> (Vec<Emit>, u32) {
        let mut script = program.start(BeatTime(4 * BEAT));
        let draw = Draw {
            seed: 7,
            session: self.session,
            beat: BeatTime(self.origin),
            ..Draw::default()
        };
        let mut run = Run::new(&draw);
        let (mut all, mut dropped) = (Vec::new(), 0);
        for from in (0..beats * BEAT).step_by(self.step as usize) {
            let stretch = Stretch {
                from: BeatTime(from),
                to: BeatTime((from + self.step).min(beats * BEAT)),
                place: None,
                seconds: from as f64 / BEAT as f64 * 60.0 / self.tempo,
                tempo: self.tempo,
            };
            let mut turn = Turn::new(
                &**program,
                stretch,
                &self.controls,
                draw,
                self.outputs,
                &mut run,
            );
            script.render(&mut turn);
            let (emits, lost) = turn.finish();
            all.extend(emits);
            dropped += lost;
        }
        (all, dropped)
    }
}

fn program(text: &str) -> Arc<dyn Program> {
    read(text).unwrap_or_else(|mistakes| panic!("{text}\n{mistakes:?}"))
}
