//! A generator's stream in the synthetic-clock rig (`cluster_sim`), whose pass mirrors the worker's,
//! last-in-line stream step included: no clip event, manual hit or frame is later because of a
//! stream, and a command waits behind one stream packet at most (both decided 2026-12-03), and the `quiet_until` guard, extended to stream packets
//! on 2026-12-03. Blocks are fed by hand the generator thread's lead ahead.
use proptest::prelude::*;

use super::cluster_sim::*;
use super::generators::LEAD;
use super::*;
use crate::generator::{Block, Faults, Message, RunTime, StreamId};
use crate::model::*;

pub(super) const GENERATOR: TrackId = TrackId(900);
pub(super) const DEVICE: DeviceId = DeviceId(900);

/// A track on `output`, delayed `delay_ms`, holding a Pulse generator.
pub(super) fn generator_track(output: TrackId, delay_ms: f64) -> Track {
    let mut track = Track::new(GENERATOR, "generator", 1);
    track.route = Route::single(output);
    track.delay_ms = delay_ms;
    track.devices.push(Device {
        id: DEVICE,
        name: "Pulse".into(),
        active: true,
        expanded: false,
        kind: DeviceKind::Pulse(PulseDevice::default()),
    });
    track
}

/// A stream's load: a tick every `period`, each of `messages` messages, every `events_every`th an
/// event (Pulse's output 1) and the rest values (output 0); `first` is the first tick's run time.
#[derive(Clone, Copy, Debug)]
pub(super) struct Load {
    pub(super) period: Duration,
    pub(super) messages: usize,
    pub(super) events_every: usize,
    pub(super) first: Duration,
}

pub(super) fn block(load: &Load, tick: u64) -> Block {
    let at = load.first + load.period * tick as u32;
    Block {
        stream: StreamId {
            track: GENERATOR,
            device: DEVICE,
        },
        epoch: 0,
        tick,
        at: RunTime::from_duration(at),
        next: RunTime::from_duration(at + load.period),
        messages: (0..load.messages)
            .map(|i| Message {
                output: u8::from(i % load.events_every == 0),
                args: vec![OscArgument::Float(i as f32)],
            })
            .collect(),
        faults: Faults::default(),
        last: false,
    }
}

/// Run the launched `sim` until `until` after the start, posting each of `commands` (after the
/// start) at its time, and feeding `load`'s blocks a lead ahead of their run time (the
/// transport starts with the launch, so run time is the time since the start).
fn run(sim: &mut Sim, until: Duration, load: Option<&Load>, commands: &[Duration]) {
    run_with(sim, until, load, commands, &|_| {
        SchedulerCommand::SetFollowActionsEnabled(true)
    });
}

/// As `run`, posting `command(sim)` for each of `commands`.
fn run_with(
    sim: &mut Sim,
    until: Duration,
    load: Option<&Load>,
    commands: &[Duration],
    command: &dyn Fn(&Sim) -> SchedulerCommand,
) {
    for &at in commands {
        let command = command(sim);
        sim.post_at(command, sim.start + at);
    }
    let mut tick: u32 = 0;
    while sim.now < sim.start + until {
        let elapsed = sim.now.saturating_duration_since(sim.start);
        if let Some(load) = load {
            while load.first + load.period * tick <= elapsed + LEAD
                && sim.blocks.try_send(block(load, u64::from(tick))).is_ok()
            {
                tick += 1;
            }
        }
        sim.run_until((sim.now + US(250)).min(sim.start + until));
    }
}

/// Arm C (four clip tracks of sixteenths, 16 Every Frame levels at 60 Hz on A) with a generator
/// on A.
fn arm_c_with_generator(delay_ms: f64, bundle: bool) -> Project {
    let mut project = Arm::C.project(120.0);
    project.tracks.push(generator_track(A, delay_ms));
    project.outputs[0].output.as_mut().unwrap().stage.bundle = bundle;
    project
}

/// What one stream packet may cost any other send: its datagram and the pass that sent it.
const ONE_PACKET: Duration = Duration::from_micros(18 + 2);

/// Whether `hit` is the one straight behind the plan a command makes the worker run again, and no later
/// than that plan explains: it was due too late for the command to wait for it, nothing went between them,
/// and it went by the instant the command and its plan ended (accepted 2026-12-30; 82 us at most).
fn straight_behind_a_plan(commands: &[Applied], sent: &[Sent], hit: &Sent) -> bool {
    commands.iter().filter(|c| !c.fire).any(|command| {
        let planned = command.applied + PASS + PLAN;
        let between = |other: &Sent| other.at >= command.applied && other.at < hit.at;
        let unprotected = hit.due > command.arrived + commands::COMMAND_WAIT;
        unprotected && hit.due >= command.applied && hit.at <= planned && !sent.iter().any(between)
    })
}

/// Run the project twice, without and with the stream's load, posting the same commands, and
/// return both runs, quiet first, having checked that no clip event is later with it by more than a pass (the rig's step phase; the
/// clearance keeps a stream packet from ever standing in front of one), and that no command waits
/// behind more than one stream packet once the commands before it are applied.
fn keeps_its_pass(
    project: Project,
    load: Load,
    commands: &[Duration],
) -> Result<(Sim, Sim), TestCaseError> {
    keeps_its_time(project, load, commands, &|_| {
        SchedulerCommand::SetFollowActionsEnabled(true)
    })
}

/// As `keeps_its_pass`, posting `command(sim)` for each of `commands`; also checks that no frame
/// and no manual hit waits behind a stream packet.
fn keeps_its_time(
    project: Project,
    load: Load,
    commands: &[Duration],
    command: &dyn Fn(&Sim) -> SchedulerCommand,
) -> Result<(Sim, Sim), TestCaseError> {
    let until = MS(600);
    let mut quiet = Sim::new(project.clone(), MS(20), Duration::ZERO).launched();
    run_with(&mut quiet, until, None, commands, command);
    let mut loaded = Sim::new(project, MS(20), Duration::ZERO).launched();
    run_with(&mut loaded, until, Some(&load), commands, command);
    prop_assert!(quiet.stream_sent.is_empty());
    prop_assert!(!loaded.stream_sent.is_empty(), "the stream sent");
    prop_assert_eq!(quiet.sent.len(), loaded.sent.len());
    // Clip events in due order; manual hits by their own lateness, as each run stamps a hit's
    // due time from its own arrival.
    let (q_clips, l_clips): (Vec<_>, Vec<_>) = (
        quiet.sent.iter().filter(|s| !s.manual).collect(),
        loaded.sent.iter().filter(|s| !s.manual).collect(),
    );
    prop_assert_eq!(q_clips.len(), l_clips.len());
    let (q_hits, l_hits): (Vec<_>, Vec<_>) = (
        quiet.sent.iter().filter(|s| s.manual).collect(),
        loaded.sent.iter().filter(|s| s.manual).collect(),
    );
    prop_assert_eq!(q_hits.len(), l_hits.len());
    if matches!(command(&quiet), SchedulerCommand::FireEvent(..)) {
        prop_assert!(!l_hits.is_empty(), "the hits went");
    }
    // Frames well inside the run, so one near its end can't be in one run and not the other.
    let frames = |sim: &Sim| -> Vec<_> {
        let end = sim.start + until - MS(50);
        sim.frames
            .iter()
            .filter(|f| f.tick < end)
            .cloned()
            .collect()
    };
    let (q_frames, l_frames) = (frames(&quiet), frames(&loaded));
    prop_assert_eq!(q_frames.len(), l_frames.len());
    // A frame or manual hit waits behind no stream packet: none is on the wire between the
    // instant it fell due and the instant it went. (Comparing its lateness with the quiet run's
    // instead would measure the rig's pass phase, which the stream shifts.)
    let in_the_way = |due: Instant, at: Instant| {
        loaded
            .stream_sent
            .iter()
            .find(|&&(sent, ..)| sent < at && sent + DATAGRAM > due)
            .map(|&(sent, ..)| sent - loaded.start)
    };
    // A hit exists from its fire's application: before that the fire is a command, which `Hold`
    // may keep behind clip events due soon (stream packets may go meanwhile, outside the
    // clearance), and the command check below measures that wait.
    let fires: Vec<_> = loaded.log.iter().filter(|applied| applied.fire).collect();
    if !fires.is_empty() {
        prop_assert_eq!(fires.len(), l_hits.len());
    }
    for (i, hit) in l_hits.iter().enumerate() {
        let from = fires
            .get(i)
            .map_or(hit.due, |fire| hit.due.max(fire.applied));
        let packet = in_the_way(from, hit.at);
        prop_assert!(
            packet.is_none(),
            "a manual hit due {:?} went at {:?} behind a stream packet at {:?}",
            hit.due - loaded.start,
            hit.at - loaded.start,
            packet
        );
    }
    for frame in &l_frames {
        let packet = in_the_way(frame.tick, frame.start);
        prop_assert!(
            packet.is_none(),
            "a frame for {:?} started at {:?} behind a stream packet at {:?}",
            frame.tick - loaded.start,
            frame.start - loaded.start,
            packet
        );
    }
    // A clip event goes where it went without the stream, to within a pass, and behind no stream
    // packet. A fire's hit is stamped from its arrival, which a stream packet on the wire at its
    // posting may put up to a packet later (the bound below), so a hit can stand in front of a clip
    // event in one run and not the other: a clip event later than that is allowed only behind a
    // manual hit on the wire when it fell due. So it is a command that the stream moved into the gap
    // before the event: that one waits behind the command's plan.
    let hit_in_the_way = |due: Instant, at: Instant| {
        l_hits
            .iter()
            .any(|hit| hit.at < at && hit.at + DATAGRAM > due)
    };
    for (q, l) in q_clips.iter().zip(&l_clips) {
        prop_assert_eq!(q.due - quiet.start, l.due - loaded.start);
        prop_assert_eq!(q.output, l.output);
        let packet = in_the_way(l.due, l.at);
        prop_assert!(
            packet.is_none(),
            "a clip event due {:?} went at {:?} behind a stream packet at {:?}",
            l.due - loaded.start,
            l.at - loaded.start,
            packet
        );
        let (q_late, l_late) = (q.at - q.due, l.at - l.due);
        prop_assert!(
            l_late <= q_late + PASS
                || hit_in_the_way(l.due, l.at)
                || straight_behind_a_plan(&loaded.log, &loaded.sent, l),
            "a clip event due {:?} went {:?} late with the stream, {:?} without",
            q.due - quiet.start,
            l_late,
            q_late
        );
    }
    prop_assert_eq!(quiet.log.len(), commands.len());
    prop_assert_eq!(loaded.log.len(), commands.len());
    // A command waits behind one stream packet at most: the one on the wire when it was posted,
    // or the one that ends the pass it was posted in (a pass sends at most one, last in line, and
    // the next takes the command first). From arrival to application it waits only in `Hold`,
    // which ignores streams, for clip events and owed frames, which the checks above keep clear
    // of packets. (Comparing its wait with the quiet run's instead measured the rig's pass phase,
    // which the stream shifts: a command posted just after a pass began, behind a plan or a frame
    // going whole, was taken a plan or a frame later in one run than the other.)
    // The worker takes no command while it holds one, so a command waits for the one before it
    // first, and only a packet after that one's application is in its own way.
    let mut free = loaded.start;
    for command in &loaded.log {
        let from = command.posted.max(free);
        free = command.applied;
        let packets: Vec<_> = loaded
            .stream_sent
            .iter()
            .filter(|&&(sent, ..)| sent + DATAGRAM > from && sent < command.arrived)
            .map(|&(sent, ..)| sent - loaded.start)
            .collect();
        prop_assert!(
            packets.len() <= 1,
            "a command posted at {:?}, with the queue free from {:?}, arrived at {:?} behind stream packets at {:?}",
            command.posted - loaded.start,
            from - loaded.start,
            command.arrived - loaded.start,
            packets
        );
    }
    Ok((quiet, loaded))
}

fn load() -> impl Strategy<Value = Load> {
    (25u32..=60, 1usize..=64, 1usize..8, 0u64..17).prop_map(
        |(rate, messages, events_every, first)| Load {
            period: Duration::from_secs(1) / rate,
            messages,
            events_every,
            first: MS(first),
        },
    )
}

/// 32 cases a property, or `QTABLE_SIM_CASES` (to run them at a raised count).
fn cases() -> u32 {
    std::env::var("QTABLE_SIM_CASES")
        .ok()
        .and_then(|cases| cases.parse().ok())
        .unwrap_or(32)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Any stream load leaves every clip event's dispatch where it was without the
    /// stream, to within a pass, Bundle Off and On, at any delay.
    #[test]
    fn clip_events_keep_their_pass(
        load in load(),
        delay_ms in 0.0f64..50.0,
        bundle in any::<bool>(),
    ) {
        keeps_its_pass(arm_c_with_generator(delay_ms, bundle), load, &[])?;
    }

    /// The same for manual hits and frames: no hit fired from a manual track while the stream runs,
    /// and no frame, waits behind a stream packet.
    #[test]
    fn frames_and_manual_hits_keep_their_time(
        load in load(),
        bundle in any::<bool>(),
        hit_delay_ms in 0.0f64..5.0,
        hits in prop::collection::vec(0u64..550_000, 1..12),
    ) {
        let mut project = arm_c_with_generator(0.0, bundle);
        project.tracks.push(clip_track(30, A, hit_delay_ms, 3840, &[]));
        let mut hits: Vec<_> = hits.into_iter().map(US).collect();
        hits.sort();
        keeps_its_time(project, load, &hits, &fire)?;
    }

    /// A command waits behind one stream packet at most.
    #[test]
    fn commands_keep_their_pass(
        load in load(),
        bundle in any::<bool>(),
        commands in prop::collection::vec(0u64..550_000, 1..12),
    ) {
        let mut commands: Vec<_> = commands.into_iter().map(US).collect();
        commands.sort();
        keeps_its_pass(arm_c_with_generator(0.0, bundle), load, &commands)?;
    }
}

/// A fire for a manual track, as `frames_and_manual_hits_keep_their_time` posts it.
fn fire(sim: &Sim) -> SchedulerCommand {
    let track = sim.planner.project.track(TrackId(30)).unwrap();
    let target = track.devices[0]
        .surface_view(&sim.planner.project.definitions)
        .unwrap();
    SchedulerCommand::FireEvent(
        TrackId(30),
        EventRef {
            device: track.devices[0].id,
            key: target.events()[0].key.clone(),
        },
    )
}

/// How soon a command held behind a frame going whole, or posted while it goes, is applied after
/// it: the worker passes again at once (spinning while it holds one), plans, and takes it.
const AFTER_FRAME: Duration = Duration::from_micros(10 + 80 + 2);

/// The frame `sim` sent for the 60 Hz tick at `tick` after the start.
fn frame_for(sim: &Sim, tick: Duration) -> Frame {
    *sim.frames
        .iter()
        .find(|f| near(f.tick, sim.start + tick))
        .unwrap()
}

/// A failing input of `commands_keep_their_pass` (2026-12-03, "waited 1.448ms with the
/// stream, 80us without"). The stream's one packet moves the idle passes' plans about 100 us
/// later, so a command posted 24 us before the tick at 16.667 ms arrives after it, behind a plan,
/// and `Hold` keeps it behind that frame, owed first; no packet is near. Two faults of the
/// simulated worker made that 1.448 ms: it waited up to 1 ms while it held the command, where the
/// worker never blocks, and in the quiet run it posted the command only once the frame had gone,
/// so that wait was measured from 17.012 ms. Both runs now post it at 16.643 ms and apply it just
/// after the frame.
#[test]
fn a_command_posted_just_before_a_frame_tick_waits_no_longer_with_a_stream() {
    let load = Load {
        period: MS(40),
        messages: 1,
        events_every: 1,
        first: Duration::ZERO,
    };
    let (quiet, loaded) =
        keeps_its_pass(arm_c_with_generator(0.0, false), load, &[US(16_643)]).unwrap();
    for sim in [&quiet, &loaded] {
        let (command, frame) = (sim.log[0], frame_for(sim, PERIOD));
        assert_eq!(command.posted, sim.start + US(16_643));
        assert!(command.arrived > frame.tick, "held behind the frame");
        assert!(
            command.applied <= frame.end + AFTER_FRAME,
            "applied {:?} after the frame's end",
            command.applied - frame.end
        );
    }
}

/// A failing input of `commands_keep_their_pass` (2026-12-30, "went 54us late with the stream"). The
/// stream's packet moves a command's arrival by 17 us, so its 2 ms end between the third and the fourth of
/// four hits due within 0.3 ms: it starts there, and the fourth waits behind the plan after it.
#[test]
fn a_command_moved_into_a_cluster_delays_the_next_hit_by_its_plan_alone() {
    let load = Load {
        period: Duration::from_nanos(30_303_030),
        messages: 9,
        events_every: 1,
        first: MS(2),
    };
    let (_, loaded) =
        keeps_its_pass(arm_c_with_generator(0.0, false), load, &[US(123_357)]).unwrap();
    let command = loaded.log[0];
    let behind = |hit: &&Sent| straight_behind_a_plan(&loaded.log, &loaded.sent, hit);
    let hits: Vec<_> = loaded.sent.iter().filter(behind).collect();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].at, command.applied + PASS + PLAN);

    // The allowance is no wider: not for a hit any later, nor for one already due when the command
    // started, nor for the next hit after one that went.
    let allowed = |change: &dyn Fn(&mut Sent), others: &[Sent]| {
        let mut hit = *hits[0];
        change(&mut hit);
        straight_behind_a_plan(&loaded.log, others, &hit)
    };
    let none = |_: &mut Sent| {};
    assert!(allowed(&none, &[]));
    assert!(!allowed(&|hit| hit.at += Duration::from_nanos(1), &[]));
    assert!(!allowed(
        &|hit| hit.due = command.applied - Duration::from_nanos(1),
        &[]
    ));
    // Nor for one the command should have waited for: due no more than 2 ms after its arrival.
    let mut sooner = command;
    sooner.arrived = hits[0].due - commands::COMMAND_WAIT;
    assert!(!straight_behind_a_plan(&[sooner], &[], hits[0]));
    let mut before = *hits[0];
    before.at -= US(1);
    assert!(!allowed(&none, &[before]));
}

/// A failing input of `frames_and_manual_hits_keep_their_time` (2026-12-03, at 2000 cases): a fire posted 2 ms before a sixteenth's clip events waits in `Hold` until they go, and
/// stream packets go meanwhile, outside the clearance. Its hit goes at the same instant with and
/// without the stream; the packets went before the hit existed, which the check counted.
#[test]
fn a_manual_hit_fired_behind_a_clip_cluster_waits_behind_no_stream_packet() {
    let load = Load {
        period: Duration::from_secs(1) / 58,
        messages: 2,
        events_every: 2,
        first: MS(8),
    };
    let mut project = arm_c_with_generator(0.0, false);
    project.tracks.push(clip_track(30, A, 0.0, 3840, &[]));
    keeps_its_time(project, load, &[US(248_137)], &fire).unwrap();
}

/// A failing input of `frames_and_manual_hits_keep_their_time` (2026-12-03, at 2000
/// cases, "waited 1.367ms with the stream, 31us without"). With the stream, a pass that began
/// 1 us before the fire's posting sends the 16.667 ms frame whole, so the fire is taken after
/// it, and after a plan; without, it's taken before the frame. That is the pass phase, not a
/// packet (the last went at 14.4 ms). The simulated worker also waited up to 1 ms before taking
/// a command posted during a pass, where the worker's `recv_timeout` returns at once.
#[test]
fn a_fire_posted_while_a_frame_goes_whole_is_taken_once_it_has_gone() {
    let load = Load {
        period: MS(40),
        messages: 25,
        events_every: 2,
        first: MS(14),
    };
    let mut project = arm_c_with_generator(0.0, false);
    project.tracks.push(clip_track(30, A, 0.0, 3840, &[]));
    let (_, loaded) = keeps_its_time(project, load, &[US(16_691)], &fire).unwrap();
    let (command, frame) = (loaded.log[0], frame_for(&loaded, PERIOD));
    assert_eq!(command.posted, loaded.start + US(16_691));
    assert!(frame.start < command.posted, "posted while the frame went");
    assert!(
        command.arrived <= frame.end + AFTER_FRAME,
        "taken {:?} after the frame's end",
        command.arrived - frame.end
    );
}

/// An input of `commands_keep_their_pass` (2026-12-03) that failed a stricter check written with
/// these tests: a command posted while the 350 ms frame goes whole waits behind the one
/// stream packet that ends that pass, then is taken first in the next. One packet is the bound.
#[test]
fn a_command_posted_during_a_frame_waits_behind_one_packet_at_most() {
    let load = Load {
        period: Duration::from_secs(1) / 36,
        messages: 25,
        events_every: 1,
        first: MS(16),
    };
    let (_, loaded) =
        keeps_its_pass(arm_c_with_generator(0.0, false), load, &[US(350_002)]).unwrap();
    let command = loaded.log[0];
    let between = loaded
        .stream_sent
        .iter()
        .filter(|&&(sent, ..)| sent >= command.posted && sent < command.arrived)
        .count();
    assert_eq!(between, 1, "the packet ending the frame's pass");
}

/// A failing input of `frames_and_manual_hits_keep_their_time` (2026-12-03, at 2000
/// cases under load): a fire posted while a stream packet is on the wire arrives a packet later,
/// so its hit, 2.2 ms on, falls due 17 us later and goes just ahead of the sixteenth's first clip
/// event, which waits a datagram behind the hit, not behind a packet. Without the stream the hit
/// went 20 us earlier and was out of the way.
#[test]
fn a_clip_event_behind_a_hit_a_packet_moved_waits_behind_no_packet() {
    let load = Load {
        period: Duration::from_secs(1) / 33,
        messages: 40,
        events_every: 1,
        first: MS(1),
    };
    let mut project = arm_c_with_generator(0.0, false);
    project
        .tracks
        .push(clip_track(30, A, 2.2024702575000235, 3840, &[]));
    let (_, loaded) = keeps_its_time(project, load, &[US(122_915)], &fire).unwrap();
    let event = |manual| {
        *loaded
            .sent
            .iter()
            .find(|s| s.manual == manual && s.due > loaded.start + MS(125))
            .unwrap()
    };
    let (hit, clip) = (event(true), event(false));
    assert!(
        hit.at < clip.at && hit.at + DATAGRAM > clip.due,
        "the hit stood in front"
    );
}

/// A failing input of `frames_and_manual_hits_keep_their_time` (2026-12-24, "behind stream packets at
/// [124.279ms, 124.297ms]"): two fires posted together 1.9 ms before a sixteenth's clip events. `Hold` keeps the
/// first behind them, and the second waits in the queue until the first is applied. Two stream packets go
/// meanwhile, outside the clearance, and both hits go when they go without the stream, to within a pass. The check
/// counted the packets against the second fire, which waited for the first and not for them.
#[test]
fn a_fire_queued_behind_a_held_one_waits_behind_no_stream_packet() {
    let load = Load {
        period: Duration::from_secs(1) / 43,
        messages: 2,
        events_every: 1,
        first: MS(8),
    };
    let mut project = arm_c_with_generator(0.0, false);
    project.tracks.push(clip_track(30, A, 0.0, 3840, &[]));
    let posted = US(123_137);
    let (quiet, loaded) = keeps_its_time(project, load, &[posted, posted], &fire).unwrap();
    let hits = |sim: &Sim| -> Vec<_> {
        let hits = sim.sent.iter().filter(|s| s.manual);
        hits.map(|hit| hit.at - sim.start).collect()
    };
    let (quiet_hits, loaded_hits) = (hits(&quiet), hits(&loaded));
    assert_eq!((quiet_hits.len(), loaded_hits.len()), (2, 2));
    for (q, l) in quiet_hits.into_iter().zip(loaded_hits) {
        assert!(l.abs_diff(q) <= PASS, "{l:?} against {q:?}");
    }
    let (first, second) = (loaded.log[0], loaded.log[1]);
    assert!(second.arrived >= first.applied, "queued behind the first");
    let meanwhile = |&&(sent, ..): &&(Instant, _, _)| sent > second.posted && sent < first.applied;
    let packets = loaded.stream_sent.iter().filter(meanwhile).count();
    assert_eq!(packets, 2, "while the first was held");
}

/// One case of `commands_keep_their_pass`: a command posted while a 64-message tick's packets are due applies on the
/// pass it would have without them.
#[test]
fn a_command_with_stream_packets_pending_applies_on_its_pass() {
    let project = || {
        let mut project = project(120.0, &[A], vec![clip_track(1, A, 0.0, 3840, &[0])]);
        project.tracks.push(generator_track(A, 0.0));
        project
    };
    let load = Load {
        period: MS(40),
        messages: 64,
        events_every: 1000,
        first: MS(100),
    };
    // The tick at 100 ms takes about 1.3 ms to send; the command lands in the middle of it.
    let commands = [US(100_500)];
    let mut quiet = Sim::new(project(), MS(20), Duration::ZERO).launched();
    run(&mut quiet, MS(150), None, &commands);
    let mut loaded = Sim::new(project(), MS(20), Duration::ZERO).launched();
    run(&mut loaded, MS(150), Some(&load), &commands);
    let pending_at = |sim: &Sim| {
        sim.stream_sent
            .iter()
            .filter(|(at, ..)| *at > sim.start + US(100_500))
            .count()
    };
    assert!(pending_at(&loaded) > 0, "stream packets were still due");
    let (q, l) = (&quiet.log[0], &loaded.log[0]);
    let (q_wait, l_wait) = (q.applied - q.posted, l.applied - l.posted);
    assert!(
        l_wait <= q_wait + ONE_PACKET,
        "{l_wait:?} against {q_wait:?}"
    );
}

/// The `quiet_until` guard for stream packets: over one 64-message Bundle Off tick with no clip event
/// due, the worker plans at most once (an empty plan before every packet cost ~40 us), and a clip
/// event falling due mid-tick still goes on time.
#[test]
fn a_tick_of_stream_packets_repeats_no_empty_plan_and_a_clip_event_mid_tick_keeps_its_time() {
    // One hit at the start and one on beat 2 (500 ms at 120 BPM).
    let project = || {
        let mut project = project(120.0, &[A], vec![clip_track(1, A, 0.0, 3840, &[0, 960])]);
        project.tracks.push(generator_track(A, 0.0));
        project
    };
    for (first, hit) in [(MS(250), None), (US(499_500), Some(MS(500)))] {
        let load = Load {
            period: MS(1000),
            messages: 64,
            events_every: 1000,
            first,
        };
        let mut quiet = Sim::new(project(), MS(20), Duration::ZERO).launched();
        run(&mut quiet, MS(600), None, &[]);
        let mut loaded = Sim::new(project(), MS(20), Duration::ZERO).launched();
        run(&mut loaded, MS(600), Some(&load), &[]);
        let sent: Vec<_> = loaded
            .stream_sent
            .iter()
            .filter(|(at, ..)| *at >= loaded.start + first)
            .collect();
        assert_eq!(sent.len(), 64, "one packet per message, Bundle Off");
        let (began, ended) = (sent[0].0, sent.last().unwrap().0);
        match hit {
            None => {
                let plans = loaded
                    .plans
                    .iter()
                    .filter(|(at, _)| (began..=ended).contains(at))
                    .count();
                assert!(plans <= 1, "{plans} plans over the tick's 64 packets");
            }
            Some(hit) => {
                assert!(
                    began < loaded.start + hit && ended > loaded.start + hit,
                    "mid-tick"
                );
                let late = |sim: &Sim| {
                    let event = sim.sent.iter().find(|s| s.due == sim.start + hit).unwrap();
                    event.at - event.due
                };
                assert!(
                    late(&loaded) <= late(&quiet) + PASS,
                    "the hit went {:?} late with the stream, {:?} without",
                    late(&loaded),
                    late(&quiet)
                );
            }
        }
    }
}

/// The 2026-12-03 addition, on the real worker: on shutdown a generator's final block still goes
/// out through its routes, its events once, and the worker waits a bounded time for it. The
/// blocks are fed by hand, so the generator thread builds no generator for the device.
#[test]
fn shutdown_sends_a_generators_final_events_once() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let mut project = project(120.0, &[A], vec![generator_track(A, 0.0)]);
    project.outputs[0].output.as_mut().unwrap().destination.port = receiver.addr().port();
    let handle = worker::spawn_hosting(
        project,
        Duration::from_millis(20),
        measurements::Diagnostics::packets(false),
        |_, _| None,
    )
    .unwrap();
    let blocks = handle.blocks();
    handle.send(SchedulerCommand::Play).unwrap();
    let load = Load {
        period: MS(10),
        messages: 1,
        events_every: 1,
        first: Duration::ZERO,
    };
    // The route is live: a first event arrives (resolution may take a moment, so retry).
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    let mut tick = 0;
    loop {
        blocks.send(block(&load, tick)).unwrap();
        tick += 1;
        if receiver.wait_for_messages(1, MS(20)).is_ok() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "no stream event arrived"
        );
    }
    while receiver.wait_for_messages(1, MS(30)).is_ok() {}
    handle.send(SchedulerCommand::Shutdown).unwrap();
    std::thread::sleep(MS(10));
    let mut last = block(&load, tick);
    last.messages = vec![
        Message {
            output: 1,
            args: vec![OscArgument::Float(-1.0)],
        },
        Message {
            output: 0,
            args: vec![OscArgument::Float(-2.0)],
        },
    ];
    last.last = true;
    blocks.send(last).unwrap();
    drop(handle);
    let mut ends = vec![];
    while let Ok(mut got) = receiver.wait_for_messages(1, MS(100)) {
        ends.append(&mut got);
    }
    let args: Vec<_> = ends
        .iter()
        .map(|(_, message)| message.args.clone())
        .collect();
    assert_eq!(
        args,
        [vec![rosc::OscType::Float(-1.0)]],
        "the End once, no value"
    );
}

/// Housekeeping forced every `HOUSEKEEP_EVERY` while a stream exists waits, as a stream packet
/// does, while a clip event, manual hit or frame falls due within `STREAM_CLEARANCE`; a quiet
/// pass runs it whatever, and one not yet overdue near a send doesn't.
#[test]
fn overdue_stream_housekeeping_waits_out_the_clearance_before_a_clip_event() {
    let now = Instant::now();
    let clear = |next: Duration, frame: Option<Duration>| {
        worker::stream_clear(false, Some(now + next), frame.map(|f| now + f), now)
    };
    assert!(
        !worker::housekeeps(true, true, || clear(US(100), None)),
        "a clip event 100 µs away"
    );
    assert!(
        !worker::housekeeps(true, true, || clear(MS(1), Some(US(200)))),
        "a frame 200 µs away"
    );
    assert!(worker::housekeeps(true, true, || clear(US(300), None)));
    assert!(
        !worker::housekeeps(true, false, || unreachable!()),
        "not overdue"
    );
    assert!(
        worker::housekeeps(false, false, || unreachable!()),
        "a quiet pass"
    );
}
