//! The thread the scripts run on. It holds each run's script and its limits, and answers what it is asked
//! in turn. It knows nothing of the planner, and a script that panics ends its own run and no other.
use super::Playable;
use super::pool::{Pool, Share, Spare};
use crate::model::{BeatTime, Draw};
use crate::scheduler::values::Values;
use crate::script::{Emit, Outputs, Run, Script, Stretch, Turn};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
use std::time::Instant;

/// What the scheduler asks of the thread.
pub(super) enum Ask {
    Start {
        run: u64,
        playable: Arc<Playable>,
        /// For a row that gives no length.
        bar: BeatTime,
        /// The launch's keys, for its draws.
        launch: Draw,
    },
    Render {
        run: u64,
        /// As the track has its controls now.
        playable: Arc<Playable>,
        stretch: Stretch,
        /// When it was asked, which the set's limit goes by.
        asked: Instant,
        /// The musical instant of the stretch's first beat, to read the controls at.
        at: Instant,
        /// Where they have changed since the last that was sent, and the script names one.
        values: Option<Arc<Values>>,
        outputs: Outputs,
    },
    End {
        run: u64,
    },
}

pub(super) struct Answer {
    pub run: u64,
    pub stretch: Stretch,
    /// None where the script failed, which ended its run.
    pub rendered: Option<Rendered>,
}

pub(super) struct Rendered {
    /// In the order of time.
    pub emits: Vec<Emit>,
    pub dropped: Dropped,
}

/// How many messages and sets passed a limit: the script's own, and the set's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Dropped {
    pub own: u32,
    pub set: u32,
}

struct Hosted {
    run: u64,
    playable: Arc<Playable>,
    /// Begun at its first stretch, inside the guard against its panics.
    script: Option<Box<dyn Script>>,
    bar: BeatTime,
    launch: Draw,
    memory: Run,
    share: Share,
}

impl Hosted {
    fn render(
        &mut self,
        stretch: Stretch,
        (values, at): (Option<&Values>, Instant),
        outputs: Outputs,
        (pool, mut spare, others, asked): (&mut Pool, Spare, f64, Instant),
    ) -> Rendered {
        let controls = values.map(|values| self.playable.standing(values, at));
        let controls = controls.as_deref().unwrap_or_default();
        let program = &*self.playable.program;
        let script = self.script.get_or_insert_with(|| program.start(self.bar));
        let (launch, memory) = (self.launch, &mut self.memory);
        let mut turn = Turn::new(program, stretch, controls, launch, outputs, memory);
        script.render(&mut turn);
        let mut dropped = Dropped::default();
        let share = &mut self.share;
        let (emits, own) = turn.finish_within(|charge| {
            let fits = pool.charge(share, (&mut spare, others), charge, asked);
            dropped.set += u32::from(!fits);
            fits
        });
        dropped.own = own;
        Rendered { emits, dropped }
    }
}

/// Answer until the scheduler lets go of its end of the queue.
pub(super) fn run(asks: &Receiver<Ask>, answers: &SyncSender<Answer>) {
    let mut hosted: Vec<Hosted> = Vec::new();
    let mut latest: Option<Arc<Values>> = None;
    let mut pool = Pool::new();
    while let Ok(ask) = asks.recv() {
        match ask {
            Ask::Start {
                run,
                playable,
                bar,
                launch,
            } => hosted.push(Hosted {
                run,
                playable,
                script: None,
                bar,
                launch,
                memory: Run::new(&launch),
                share: Share::default(),
            }),
            Ask::End { run } => hosted.retain(|hosted| hosted.run != run),
            Ask::Render {
                run,
                playable,
                stretch,
                asked,
                at,
                values,
                outputs,
            } => {
                latest = values.or(latest);
                // Each ask has its answer, and the scheduler has no more asks out than the queue holds.
                let index = hosted.iter().position(|hosted| hosted.run == run);
                let shares = hosted.iter_mut().map(|hosted| &mut hosted.share);
                let spare = pool.fill(asked, shares, index.unwrap_or(usize::MAX));
                let others = hosted.iter().filter(|hosted| hosted.run != run);
                let others = others.map(|hosted| hosted.memory.ramping()).sum();
                let rendered = index.and_then(|index| {
                    let to = &mut hosted[index];
                    to.playable = playable;
                    let values = (latest.as_deref(), at);
                    let render = AssertUnwindSafe(|| {
                        to.render(stretch, values, outputs, (&mut pool, spare, others, asked))
                    });
                    let rendered = catch_unwind(render).ok();
                    if rendered.is_none() {
                        hosted.remove(index);
                    }
                    rendered
                });
                let answer = Answer {
                    run,
                    stretch,
                    rendered,
                };
                if let Err(TrySendError::Disconnected(_)) = answers.try_send(answer) {
                    return;
                }
            }
        }
    }
}
