//! What a script's row does as it falls due: its setters, once, and its messages through each output.
use super::dispatch::{Hit, send_hit};
use super::*;
use crate::activity::ScriptHit;
use crate::model::{MAX_MESSAGE_LINES, Reference, ReferenceError};
use crate::scheduler::output_stage::OutputStages;
use crate::scheduler::scripts::{
    RampSend, Ran, RowHit, ScriptNote, ScriptTrouble, Scripts, run_row,
};
use crate::scheduler::values::Values;
use crate::source::Source;

/// `ScriptHit::sent` has a bit for each line of a row.
const _: () = assert!(MAX_MESSAGE_LINES <= u16::BITS as usize);

/// The lines of the row on `line` that did nothing: each one's place, the part of it to name, and why.
#[derive(Default)]
pub(in crate::scheduler) struct Skipped {
    line: u16,
    places: Vec<(usize, (String, ReferenceError))>,
    /// The controls it sets that lanes of its clip have.
    lanes: Vec<(usize, String)>,
}

/// What a row sends through one output: a packet for each of its messages that has one, by its place.
pub(in crate::scheduler) struct Row {
    pub source: Source,
    pub packets: Vec<(usize, rosc::OscPacket)>,
    skipped: Skipped,
    /// The hit as the Script tab is told of it, with nothing sent yet.
    light: ScriptHit,
}

/// What a row's setters did.
pub(in crate::scheduler) struct Written {
    /// The values they replaced, for another thread to free.
    previous: Arc<Values>,
    skipped: Skipped,
    /// The hit of a row that sets a control and sends nothing. One that sends lights as it does, on each output.
    light: Option<ScriptHit>,
}

fn light(hit: &RowHit, event: &DueEvent, ramp: Option<RampSend>) -> ScriptHit {
    ScriptHit {
        clip: hit.voice.clip,
        text: hit.held.playable.id,
        line: hit.emit.line,
        mark: hit.emit.mark,
        sent: 0,
        begins: ramp.is_none(),
        at: event.at,
    }
}

/// Run the setter lines of the row that `event` names, from the top, and keep what its messages read among them
/// for their sends.
pub(in crate::scheduler) fn set(
    (planner, clock): (&Planner, &InternalClock),
    stages: &mut OutputStages,
    scripts: Option<&mut Scripts>,
    event: &DueEvent,
    ramp: Option<RampSend>,
) -> Option<Written> {
    let hit = planner.script_hit(event, (None, ramp), clock)?;
    let mut ran = Ran::default();
    let previous = stages.write(event.at, |values, at| {
        ran = run_row(planner, &hit, values, at);
    });
    // Only the mark's own messages were held to what their row wrote; a frame's read what stands.
    let keeps = ramp.is_none() && !ran.reads.is_empty();
    if let Some(scripts) = scripts.filter(|_| keeps) {
        scripts.carry(planner, (event.voice, event.cursor), ran.reads, false);
    }
    let sets = hit.block().is_some_and(|block| {
        let idle = ran.skipped.len() + ran.lanes.len();
        block.messages().next().is_none() && idle < block.lines.len()
    });
    let skipped = Skipped {
        line: hit.emit.line,
        places: ran.skipped,
        lanes: ran.lanes,
    };
    Some(Written {
        previous,
        skipped,
        light: sets.then(|| light(&hit, event, ramp)),
    })
}

/// What the row that `event` names sends through `output`, its controls read at its own beat or as its
/// setters left them.
pub(in crate::scheduler) fn row(
    (planner, clock): (&Planner, &InternalClock),
    values: &Values,
    scripts: Option<&Scripts>,
    event: &DueEvent,
    (output, ramp): (TrackId, Option<RampSend>),
) -> Option<Row> {
    let hit = planner.script_hit(event, (Some(output), ramp), clock)?;
    let light = light(&hit, event, ramp);
    let RowHit {
        voice,
        held,
        emit,
        draw,
        turn,
    } = hit;
    let (track, playable) = (voice.track, &held.playable);
    let block = playable.program.line(emit.line)?;
    let source = Source::script((track, voice.clip, voice.slot), emit.line, emit.mark);
    let delay = planner.project.send_delay_ms(track, output);
    let musical = delay::shift(event.at, -delay).unwrap_or(event.at) + turn;
    let scripts = scripts.filter(|_| ramp.is_none());
    let (mut packets, mut places) = (Vec::new(), Vec::new());
    for (place, message) in block.messages() {
        let read = |reference: &Reference| {
            let ran = (event.voice, event.cursor, place);
            match scripts.and_then(|scripts| scripts.carried(ran, (reference, delay < 0.0))) {
                Some(value) => value.clone(),
                None => playable.read(reference, values, musical),
            }
        };
        match planner.script_packet(track, message, draw, &read, output) {
            Ok(packet) => packets.extend(packet.map(|packet| (place, packet))),
            Err(expression) => {
                // One its track hasn't got was told of as the script began.
                let references = expression.references();
                if references.iter().all(|name| read(name).is_some()) {
                    let reference = expression.text().trim().to_owned();
                    let why = ReferenceError::NoValue {
                        reference: reference.clone(),
                    };
                    places.push((place, (reference, why)));
                }
            }
        }
    }
    let line = emit.line;
    Some(Row {
        source,
        packets,
        light,
        skipped: Skipped {
            line,
            places,
            ..Skipped::default()
        },
    })
}

impl Worker {
    /// Carry out what a script's row does: run its setters once at its own instant, however late it is, or
    /// send its messages through an output.
    pub(super) fn play_script(
        &mut self,
        event: &DueEvent,
        (output, ramp): (Option<TrackId>, Option<RampSend>),
    ) {
        match output {
            Some(output) => self.send_script(event, output, ramp),
            None => self.set_by_script(event, ramp),
        }
    }

    fn set_by_script(&mut self, event: &DueEvent, ramp: Option<RampSend>) {
        let on = (&self.planner, &self.clock);
        let scripts = self.scripts.as_mut();
        let Some(written) = set(on, &mut self.stages, scripts, event, ramp) else {
            return;
        };
        self.io.reaper.retire(written.previous);
        let lights = &self.io.activity.lights;
        if let Some(light) = written.light.filter(|light| lights.watches(light.clip)) {
            lights.hit(&light);
        }
        self.say_skipped(event.voice, written.skipped);
        self.generators
            .publish(self.stages.values(), &self.io.reaper);
    }

    /// Tell of the lines of a row that did nothing, each once a launch. A control its track hasn't got was
    /// told of as the script began.
    fn say_skipped(&mut self, voice: u64, skipped: Skipped) {
        let line = skipped.line;
        for (place, control) in skipped.lanes {
            self.say_once(voice, (line, place), ScriptTrouble::Lane { control });
        }
        for (place, (reference, why)) in skipped.places {
            if matches!(
                why,
                ReferenceError::NoValue { .. }
                    | ReferenceError::NoOption { .. }
                    | ReferenceError::NoResult
            ) {
                let trouble = ScriptTrouble::Skipped {
                    line,
                    reference,
                    why,
                };
                self.say_once(voice, (line, place), trouble);
            }
        }
    }

    #[cold]
    fn say_once(&mut self, voice: u64, (line, place): (u16, usize), trouble: ScriptTrouble) {
        let Planner {
            voices, project, ..
        } = &mut self.planner;
        let Some(voice) = voices.iter_mut().find(|v| v.id == voice) else {
            return;
        };
        let Some(script) = voice.script.as_mut().map(Arc::make_mut) else {
            return;
        };
        let first = match &trouble {
            ScriptTrouble::Lane { control } => script.say_lane(control),
            _ => script.say(line, place),
        };
        if let Some(note) = ScriptNote::of(project, voice, trouble).filter(|_| first) {
            self.io.tx.send(SchedulerEvent::Script(note));
        }
    }

    /// Send a script's due message, each line of its row by itself, or drop it past the bound for late
    /// sends.
    fn send_script(&mut self, event: &DueEvent, output: TrackId, ramp: Option<RampSend>) {
        let late = Instant::now().saturating_duration_since(event.at);
        if self.late_sends.is_stale(late) {
            self.drop_late(event, output, ramp);
            return;
        }
        let planner = &self.planner;
        let Some(to) = planner
            .project
            .destination(output)
            .filter(|to| to.destination().is_some())
        else {
            return;
        };
        let values = self.stages.values();
        if let Some(scripts) = self.scripts.as_mut().filter(|_| ramp.is_none()) {
            let (planner, clock) = (&self.planner, &self.clock);
            let copy = ahead::rehearse_row(planner, clock, values, scripts, (event, output));
            if let Some(copy) = copy {
                self.io.reaper.retire(copy);
            }
        }
        let (on, scripts) = ((planner, &self.clock), self.scripts.as_ref());
        let Some(row) = row(on, values, scripts, event, (output, ramp)) else {
            return;
        };
        let mut sent = 0u16;
        for (place, packet) in &row.packets {
            let hit = Hit {
                sender: &mut self.sender,
                tx: &mut self.io.tx,
                activity: &self.io.activity,
                report_gate: &mut self.report_gate,
            };
            let source = || Some(row.source);
            let took = send_hit(event.at, source, to, packet, &mut self.stages, hit);
            sent |= u16::from(took) << place;
        }
        let lights = &self.io.activity.lights;
        if sent != 0 && lights.watches(row.light.clip) {
            lights.hit(&ScriptHit { sent, ..row.light });
        }
        self.say_skipped(event.voice, row.skipped);
    }

    fn drop_late(&mut self, event: &DueEvent, output: TrackId, ramp: Option<RampSend>) {
        let hit = (self.planner).script_hit(event, (Some(output), ramp), &self.clock);
        let Some(hit) = hit else {
            return;
        };
        let Some(block) = hit.block() else {
            return;
        };
        let (track, count) = (hit.voice.track, block.messages().count() as u64);
        self.late_sends.count(count);
        self.planner.note_late_drop(track, output, count);
        self.flush_late_drops();
    }
}
