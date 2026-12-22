//! What a beat that writes costs the scheduler, on a clip that hits every sixteenth: to plan a pass,
//! to carry out one run with everything it does on the worker, and to make one send. Printed for a
//! paired run of two builds; `carry_out` and `send` are all that differ between builds.
use super::output_stage::OutputStages;
use super::runs::tests::{TRACK, hit, message, project};
use super::*;
use crate::model::*;

struct Rig {
    planner: Planner,
    clock: InternalClock,
    stages: OutputStages,
    carries: carry::Carries,
    start: Instant,
}

/// One run, as the worker carries it out.
fn carry_out(rig: &mut Rig, event: &DueEvent, hits: &Arc<[runs::RunHit]>) {
    let (planner, stages) = (&rig.planner, &mut rig.stages);
    std::hint::black_box(carry::run(planner, stages, &mut rig.carries, event, hits));
}

/// What the worker works out for one send.
fn send(rig: &mut Rig, event: &DueEvent) {
    let PlannedAction::Send {
        output,
        packet: Some(packet),
        follows,
        refers,
        rehearsed,
        ..
    } = &event.action
    else {
        return;
    };
    if *rehearsed {
        let (values, carries) = (rig.stages.values(), &mut rig.carries);
        carry::rehearse(&rig.planner, &rig.clock, values, carries, event);
    }
    let line = |planned: &rosc::OscPacket, refers: Option<&Refers>| {
        let from = (&**rig.stages.values(), &rig.carries);
        let line = (follows.as_ref(), refers);
        let sent = rig.planner.sent_line(from, event, *output, planned, line);
        let _ = std::hint::black_box(sent.is_ok());
    };
    match (packet, refers) {
        (rosc::OscPacket::Bundle(bundle), Some(Refers::Block(refers))) => {
            for (planned, refers) in bundle.content.iter().zip(refers.iter()) {
                line(planned, refers.as_ref());
            }
        }
        _ => line(packet, refers.as_ref()),
    }
}

/// `block` on every sixteenth of a one-beat clip, through an output `delay` ms late.
fn rig(block: &str, delay: f64) -> Rig {
    let mut p = project(true, (0..4).map(|n| hit(message(1), n * 240)).collect());
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    let Lane::Message(lane) = &mut clip.lanes[0] else {
        panic!("a message lane")
    };
    lane.block = MessageBlock::parse(block).unwrap();
    p.outputs[0].delay_ms = delay;
    p.validate().unwrap();
    let start = Instant::now();
    let mut planner = Planner::new(p, Duration::from_millis(20)).unwrap();
    let mut clock = InternalClock::default();
    clock.play(start);
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    let controls = parameter_controls::controls(&planner.project);
    let mut stages = OutputStages::new(&planner.project, controls, start);
    stages.sync_automation(&planner, &clock, start);
    Rig {
        planner,
        clock,
        stages,
        carries: Default::default(),
        start,
    }
}

#[test]
#[ignore = "paired cost measurement"]
fn carry_cost_probe() {
    let setters = |count: usize| "surface.gain += 0.01\n".repeat(count);
    let cases = [
        ("no setter", "/a {surface.gain}".to_string(), 0.0),
        ("no setter early", "/a {surface.gain}".to_string(), -100.0),
        (
            "one setter",
            format!("{}/a {{surface.gain}}", setters(1)),
            0.0,
        ),
        (
            "fifteen setters",
            format!("{}/a {{surface.gain}}", setters(15)),
            0.0,
        ),
        (
            "one setter late",
            format!("{}/a {{surface.gain}}", setters(1)),
            100.0,
        ),
        (
            "one setter early",
            format!("{}/a {{surface.gain}}", setters(1)),
            -100.0,
        ),
        (
            "fifteen setters early",
            format!("{}/a {{surface.gain}}", setters(15)),
            -100.0,
        ),
        // Seven sixteenths wait inside the window.
        (
            "one setter very early",
            format!("{}/a {{surface.gain}}", setters(1)),
            -900.0,
        ),
    ];
    for (name, block, delay) in cases {
        let mut rig = rig(&block, delay);
        let (mut plan, mut run, mut sent) = (vec![], vec![], vec![]);
        let us = |start: Instant| start.elapsed().as_secs_f64() * 1e6;
        for step in 0..3_000 {
            let now = rig.start + Duration::from_micros(62_500) * step;
            let began = Instant::now();
            let planned = rig.planner.plan(&rig.clock, now);
            plan.push(us(began));
            for event in planned.into_iter().filter(|event| event.at <= now) {
                let began = Instant::now();
                match &event.action {
                    PlannedAction::Run { hits } => {
                        carry_out(&mut rig, &event, hits);
                        run.push(us(began));
                    }
                    PlannedAction::Send { .. } => {
                        send(&mut rig, &event);
                        sent.push(us(began));
                    }
                    _ => {}
                }
                rig.planner.consume(&event);
            }
        }
        let median = |samples: &mut Vec<f64>| {
            samples.sort_by(f64::total_cmp);
            samples.get(samples.len() / 2).copied().unwrap_or(0.0)
        };
        println!(
            "carry_cost {name}: plan {:.3} us, run {:.3} us, send {:.3} us, n {} {}",
            median(&mut plan),
            median(&mut run),
            median(&mut sent),
            run.len(),
            sent.len()
        );
    }
}
