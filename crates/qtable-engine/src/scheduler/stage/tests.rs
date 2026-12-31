//! The stage: which processors a message passes and in what order, where each Device On is read,
//! what rides with a message from each producer, and that everything that leaves has passed.
use super::*;
use crate::clock::{InternalClock, TempoClock};
use crate::edit::{self, ProjectEdit};
use crate::model::*;
use crate::scheduler::cluster_sim::*;
use crate::scheduler::same_sends_tests::{INNER, OUTER, Set, cut_mid_frame, set};
use crate::scheduler::stream_sim_tests::{DEVICE, GENERATOR, Load, block, generator_track};
use crate::scheduler::{Planner, SchedulerCommand};
use crate::sent::{Met, place_channel};
use crate::source::Source;
use proptest::prelude::*;
use rosc::OscPacket;
use seen::Seen;
use std::time::Duration;

mod remap;

const MAIN_MONITOR: DeviceId = DeviceId(90);

fn monitor(id: u64) -> Device {
    Device::new(DeviceId(id), DeviceKind::Monitor(MonitorDevice::default()))
}

fn message(address: &str) -> OscMessage {
    OscMessage {
        addr: address.into(),
        args: vec![],
    }
}

/// Track 1 in the inner Group in the outer Group, with a Monitor in each gap round its Surface
/// (device 1), and Monitors on both Groups, Main and Outputs A and B; track 2 in no Group. Main
/// sends too.
fn chains() -> Project {
    let mut own = clip_track(1, A, 0.0, 960, &[]);
    own.devices.insert(0, monitor(10));
    own.devices.extend([monitor(11), monitor(12)]);
    let mut p = project(120.0, &[A, B], vec![own, clip_track(2, A, 0.0, 960, &[])]);
    for (group, member) in [(OUTER, TrackId(1)), (INNER, TrackId(1))] {
        p.insert_group(Track::new_group(group, "group", 1), &[member]);
    }
    p.track_mut(INNER).unwrap().group = Some(OUTER);
    p.main.output = Track::new_output(TrackId(1), "", "127.0.0.1", 9)
        .output
        .clone();
    let main = p.main.id;
    for (track, id) in [(INNER, 20), (OUTER, 30), (main, 90), (A, 40), (B, 50)] {
        p.track_mut(track).unwrap().devices.push(monitor(id));
    }
    p
}

/// The values of `p` as it stands from `at`, nothing playing.
pub(super) fn values(p: &Project, at: Instant) -> Values {
    let planner = Planner::new(p.clone(), MS(20)).unwrap();
    let clock = InternalClock::new(p.tempo, p.time_signature);
    let mut values = Values::default();
    values.sync(&planner, &clock, at);
    values
}

fn chains_of(p: &Project) -> Option<Arc<Chains>> {
    crate::scheduler::parameter_controls::controls(p)
        .chains()
        .cloned()
}

/// The Monitors a message of `source` meets on its way to `output`, in order.
fn way(p: &Project, output: TrackId, source: Source) -> Vec<u64> {
    let (tap, met) = place_channel(64);
    let chains = chains_of(p);
    let mut passage = Passage::of(chains.as_ref(), output, Some(&tap)).unwrap();
    let mark = Mark {
        source,
        kind: MessageKind::Event,
        again: false,
        ends: false,
    };
    let now = Instant::now();
    let (values, mut out) = (values(p, now), Vec::new());
    passage.pass(message("/a"), mark, None, now, now, &values, &mut out);
    assert_eq!(out, [message("/a")], "Monitors change nothing");
    let met: Vec<u64> = met.try_iter().map(|(device, _)| device.0).collect();
    // The project says the same way, for whoever works out what a message has met.
    let said = p.way_out(source.track(), source.device(), output);
    let said = said.iter().map(|device| device.id.0);
    let said: Vec<u64> = said.filter(|id| *id >= 10).collect();
    assert_eq!(said, met);
    met
}

#[test]
fn a_message_passes_its_track_right_of_its_device_then_the_groups_then_main_then_the_output() {
    let p = chains();
    let main = p.main.id;
    let by = |device: Option<u64>| Source::hit(TrackId(1), ClipId(1), 0, device.map(DeviceId));
    // The clip's own message enters at the left; the Surface's at the Surface.
    assert_eq!(way(&p, A, by(None)), [10, 11, 12, 20, 30, 90, 40]);
    assert_eq!(way(&p, A, by(Some(1))), [11, 12, 20, 30, 90, 40]);
    assert_eq!(way(&p, B, by(Some(1))), [11, 12, 20, 30, 90, 50]);
    // Main as the Output: its chain once.
    assert_eq!(way(&p, main, by(Some(1))), [11, 12, 20, 30, 90]);
    // A device deleted since enters at the left, as nothing says where it stood.
    assert_eq!(way(&p, A, by(Some(999))), [10, 11, 12, 20, 30, 90, 40]);
    // A track in no Group, and a send no track stands behind.
    let other = Source::clip(TrackId(2), ClipId(2), 0);
    assert_eq!(way(&p, A, other), [90, 40]);
    assert_eq!(way(&p, A, Source::Output(A)), [90, 40]);
}

#[test]
fn every_kind_the_browser_lists_under_processors_has_a_step_and_no_source_has() {
    for new in NewDevice::ALL {
        let device = new.build(DeviceId(1), &mut Definitions::default());
        let processes = new.role() == DeviceRole::Processor;
        let track = Track::new(TrackId(1), "one", 1);
        let step = Step::of(&track, &device);
        assert_eq!(step.is_some(), processes, "{new:?}");
    }
}

#[test]
fn a_set_without_a_processor_has_no_passage() {
    let mut p = chains();
    assert!(chains_of(&p).is_some());
    let strips = p.tracks.iter_mut().chain(&mut p.outputs);
    for track in strips.chain([&mut p.main]) {
        track
            .devices
            .retain(|device| !matches!(device.kind, DeviceKind::Monitor(_)));
    }
    assert!(chains_of(&p).is_none());
    assert!(Passage::of(None, A, None).is_none());
}

/// Messages with their Outputs, in some fixed order.
type Messages = Vec<(u64, String)>;

/// Every message `datagrams` carry.
fn messages(datagrams: &[Datagram]) -> Messages {
    fn unpack(output: TrackId, packet: OscPacket, into: &mut Messages) {
        match packet {
            OscPacket::Message(message) => into.push((output.0, format!("{message:?}"))),
            OscPacket::Bundle(bundle) => {
                for packet in bundle.content {
                    unpack(output, packet, into);
                }
            }
        }
    }
    let mut messages = Vec::new();
    for sent in datagrams {
        let (_, packet) = rosc::decoder::decode_udp(&sent.bytes).unwrap();
        unpack(sent.output, packet, &mut messages);
    }
    messages.sort();
    messages
}

/// Play `set` with a Monitor on Main alone: what left, and what reached the Monitor.
fn watched_from_main(set: &Set) -> (Messages, Messages) {
    let (tap, met) = place_channel(1 << 16);
    let mut sim = set.play(
        |p| p.main.devices.push(monitor(MAIN_MONITOR.0)),
        |sim| sim.stages.record_places(tap),
        |_| {},
    );
    sim.command(SchedulerCommand::Stop);
    sim.run_until(sim.now + MS(60));
    // A frame still goes after a Stop, late by the delays, with the values as it left them. The Monitor
    // sees a frame as it is built and its packets leave one at a time, so let the last one go whole.
    while sim.stages.sending() || sim.stages.holds_events() {
        sim.pass();
    }
    let reached = |met: &Met| {
        let mut messages: Vec<_> = met
            .try_iter()
            .map(|(device, sent)| {
                assert_eq!(device, MAIN_MONITOR);
                let (addr, args) = (sent.address, sent.args);
                (sent.output.0, format!("{:?}", OscMessage { addr, args }))
            })
            .collect();
        messages.sort();
        messages
    };
    (messages(&sim.datagrams), reached(&met))
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Every message of all three producers passes the stage once: a Monitor on Main shows
    /// exactly what leaves, on every Output.
    #[test]
    fn a_monitor_on_main_shows_exactly_what_leaves(set in set()) {
        let (left, reached) = watched_from_main(&set);
        prop_assert_eq!(left, reached);
    }
}

/// The last frame of this set starts less than a millisecond before the 60 ms after its Stop are over.
#[test]
fn a_monitor_on_main_shows_a_frame_part_way_out_at_the_end() {
    let (left, reached) = watched_from_main(&cut_mid_frame());
    assert_eq!(left, reached);
}

/// Play `p` on the simulated worker for `played` ms, from its scene's launch or a Play, with
/// `commands` posted at theirs, and give what passed the stage.
fn passed(p: Project, played: u64, commands: Vec<(u64, SchedulerCommand)>) -> (Sim, Vec<Seen>) {
    seen::take();
    let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire().launched();
    if !sim.clock.is_playing() {
        sim.command(SchedulerCommand::Play);
    }
    for (at, command) in commands {
        sim.post_at(command, sim.start + MS(at));
    }
    sim.run_until(sim.start + MS(played));
    (sim, seen::take())
}

#[test]
fn a_device_on_is_read_at_the_beat_of_the_message_not_at_its_send() {
    // Hits on each quarter of a beat (125 ms), 50 ms late; the Monitor goes off at 270 ms, after
    // the third hit's beat (250 ms) and before its send (300 ms).
    let mut track = clip_track(1, A, 50.0, 960, &[0, 240, 480, 720]);
    track.devices.push(monitor(10));
    let mut p = project(120.0, &[A], vec![track]);
    let main = p.main.id;
    p.track_mut(main).unwrap().devices.push(monitor(90));
    let mut off = p.clone();
    let monitors = [DeviceId(10), DeviceId(90)];
    for device in monitors {
        let devices = vec![device];
        let active = false;
        edit::apply(&mut off, ProjectEdit::SetDevicesActive { devices, active }).unwrap();
    }
    let (tap, met) = place_channel(64);
    let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire();
    sim.stages.record_places(tap);
    let mut sim = sim.launched();
    sim.post_at(SchedulerCommand::UpdateProject(off), sim.start + MS(270));
    sim.run_until(sim.start + MS(460));
    assert_eq!(sim.datagrams.len(), 4, "every hit leaves");
    let met: Vec<_> = met.try_iter().map(|(device, _)| device).collect();
    for device in monitors {
        let shown = met.iter().filter(|met| **met == device).count();
        assert_eq!(
            shown, 3,
            "{device:?} shows the hits of the beats it was on at"
        );
    }
}

/// One Level on track 1, sent to A at 50 Hz, with a Monitor on Main so there is a stage.
fn level(mode: SendMode) -> Project {
    let mut track = Track::new(TrackId(1), "level", 1).with_probe();
    track.route = Route::single(A);
    track.set_probe_on(true);
    track.probe_mut().level_output.send_mode = mode;
    let mut p = project(120.0, &[A], vec![track]);
    p.outputs[0].output.as_mut().unwrap().stage.frame_rate = 50.0;
    p.main.devices.push(monitor(90));
    p
}

fn update(p: &mut Project, change: impl FnOnce(&mut Project)) -> SchedulerCommand {
    change(p);
    SchedulerCommand::UpdateProject(p.clone())
}

/// Whether each value that passed was marked as said again, in order.
fn again(passed: &[Seen]) -> Vec<bool> {
    for seen in passed {
        assert_eq!(seen.mark.kind, MessageKind::Parameter);
        assert_eq!(
            seen.mark.source,
            ParameterRef::probe_level(TrackId(1)).source()
        );
    }
    passed.iter().map(|seen| seen.mark.again).collect()
}

#[test]
fn a_value_is_marked_again_at_play_and_after_a_move_of_its_receiver_and_not_for_a_change() {
    let mut p = level(SendMode::Continuous);
    let edits = vec![
        (
            100,
            update(&mut p, |p| p.tracks[0].probe_mut().level = 0.25),
        ),
        // Another name for the same address.
        (
            200,
            update(&mut p, |p| {
                p.outputs[0].destination_mut().unwrap().host = "127.0.0.2".into();
            }),
        ),
        (
            300,
            update(&mut p, |p| {
                p.tracks[0].probe_mut().level_output.address = "/moved".into();
            }),
        ),
        (390, SchedulerCommand::Stop),
        (400, SchedulerCommand::Play),
    ];
    let (_, passed) = passed(level(SendMode::Continuous), 500, edits);
    // Play, the change, the host, the address, Play.
    assert_eq!(again(&passed), [true, false, true, true, true]);
}

#[test]
fn a_reopened_track_says_its_value_unmarked() {
    // The receiver missed nothing it was told: a processor compares it with what last got through.
    let mut p = level(SendMode::Continuous);
    let edits = vec![
        (100, update(&mut p, |p| p.tracks[0].mixer.active = false)),
        (200, update(&mut p, |p| p.tracks[0].mixer.active = true)),
    ];
    let (_, passed) = passed(level(SendMode::Continuous), 300, edits);
    assert_eq!(again(&passed), [true, false]);
}

#[test]
fn a_refresh_is_marked_again_and_every_frame_is_not() {
    let every = |refresh: bool, mode| {
        let mut p = level(mode);
        let stage = &mut p.outputs[0].output.as_mut().unwrap().stage;
        stage.refresh_on = refresh;
        stage.refresh = 0.1;
        again(&passed(p, 330, Vec::new()).1)
    };
    let refreshed = every(true, SendMode::Continuous);
    assert!(refreshed.len() >= 3, "{refreshed:?}");
    assert!(refreshed.iter().all(|again| *again), "{refreshed:?}");
    let streamed = every(false, SendMode::EveryFrame);
    assert!(streamed.len() > 10, "{streamed:?}");
    assert_eq!(streamed.iter().filter(|again| **again).count(), 1, "Play's");
    // Both on: only the frames a Refresh step falls on are marked.
    let both = every(true, SendMode::EveryFrame);
    let marked = both.iter().filter(|again| **again).count();
    assert!((3..=5).contains(&marked), "{both:?}");
}

#[test]
fn an_exact_jump_passes_as_a_value_and_a_clips_hit_as_a_hit() {
    let mut tracks = vec![ramp_track_on(A, 1, 480), clip_track(2, A, 0.0, 480, &[0])];
    tracks[1].devices.push(monitor(10));
    let (sim, passed) = passed(project(120.0, &[A], tracks), 600, Vec::new());
    let jumps = sim.frames.iter().filter(|f| f.profile.jump.is_some());
    assert!(
        jumps.count() >= 1,
        "the envelopes jump where the clip wraps"
    );
    let mut hits = 0;
    for seen in &passed {
        let hit = seen.mark.source.track() == Some(TrackId(2));
        hits += usize::from(hit);
        let kind = match hit {
            true => MessageKind::Event,
            false => MessageKind::Parameter,
        };
        assert_eq!(seen.mark.kind, kind, "{seen:?}");
        // Play's resend aside, nothing here is said again: a jump is a value of its own.
        let after_play = seen.beat > sim.start;
        assert!(!(after_play && seen.mark.again), "{seen:?}");
    }
    assert!(hits >= 2);
}

/// Play `p` for `played` ms with a tick of its generator every 20 ms, `messages` in each (the first
/// an event, the rest values), and `edit` made at `at` ms; give the run and what reached Monitors.
fn streamed(
    p: Project,
    length: (u64, usize),
    at: u64,
    edit: impl FnOnce(&mut Project),
) -> (Sim, Vec<(DeviceId, SentMessage)>) {
    streamed_as(p, length, at, edit, |_| {})
}

/// `streamed`, with each block of the generator's as `shape` makes it.
fn streamed_as(
    mut p: Project,
    (played, messages): (u64, usize),
    at: u64,
    edit: impl FnOnce(&mut Project),
    shape: impl Fn(&mut crate::generator::Block),
) -> (Sim, Vec<(DeviceId, SentMessage)>) {
    let load = Load {
        period: MS(20),
        messages,
        events_every: messages,
        first: Duration::ZERO,
    };
    let (tap, met) = place_channel(1 << 12);
    let mut sim = Sim::new(p.clone(), MS(20), Duration::ZERO).on_the_wire();
    sim.stages.record_places(tap);
    let mut sim = sim.launched();
    sim.command(SchedulerCommand::Play);
    // What the rig gave its Outputs, ports included, stays through the edit.
    p.outputs = sim.planner.project.outputs.clone();
    sim.post_at(update(&mut p, edit), sim.start + MS(at));
    for tick in 0..=played / 20 {
        // The queue refuses nothing here; a stream that has gone refuses the block.
        let mut block = block(&load, tick);
        shape(&mut block);
        let _ = sim.blocks.try_send(block);
        sim.run_until(sim.start + MS(20 * tick));
    }
    (sim, met.try_iter().collect())
}

fn switch_off(p: &mut Project, device: u64) {
    let track = p.device(DeviceId(device)).unwrap().0.id;
    let devices = &mut p.track_mut(track).unwrap().devices;
    let device = devices.iter_mut().find(|d| d.id.0 == device).unwrap();
    device.active = false;
}

#[test]
fn a_streams_message_reads_device_on_at_its_beat() {
    let mut track = generator_track(A, 50.0);
    track.devices.push(monitor(10));
    let p = project(120.0, &[A], vec![track]);
    let (sim, met) = streamed(p, (440, 1), 270, |p| switch_off(p, 10));
    assert!(sim.datagrams.len() >= 18, "the stream goes on");
    // Ticks at 0, 20 … 260 ms, the last of them sent at 310 ms.
    assert_eq!(met.len(), 14);
}

#[test]
fn a_value_reads_device_on_at_its_beat() {
    let mut track = ramp_track_on(A, 1, 1920);
    track.delay_ms = 50.0;
    track.devices.push(monitor(10));
    let mut p = project(120.0, &[A], vec![track]);
    p.outputs[0].output.as_mut().unwrap().stage.frame_rate = 50.0;
    let (tap, met) = place_channel(1 << 12);
    let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire();
    sim.stages.record_places(tap);
    let mut sim = sim.launched();
    let mut off = (*sim.planner.project).clone();
    switch_off(&mut off, 10);
    sim.post_at(SchedulerCommand::UpdateProject(off), sim.start + MS(265));
    sim.run_until(sim.start + MS(450));
    let by = |ms: u64| {
        let at = MS(ms).as_nanos() as i128;
        sim.datagrams.iter().filter(|sent| sent.at < at).count()
    };
    // What leaves by 315 ms, 50 ms after the switch, belongs to beats before it.
    assert!(by(315) > by(265) && by(315) < sim.datagrams.len());
    assert_eq!(met.try_iter().count(), by(315));
}

#[test]
fn a_streams_values_and_events_pass_as_what_they_are_from_the_output_that_sent_them() {
    let mut p = project(120.0, &[A], vec![generator_track(A, 0.0)]);
    p.main.devices.push(monitor(90));
    let declared = p.tracks[0].devices[0].kind.stream().unwrap().outputs;
    seen::take();
    streamed(p, (100, 2), 90, |_| {});
    let seen = seen::take();
    // Pulse's first output is of class Value, its second of class Event.
    for (output, kind) in declared
        .iter()
        .zip([MessageKind::Parameter, MessageKind::Event])
    {
        let source = Source::generator(GENERATOR, DEVICE, &output.key);
        let mark = Mark {
            source,
            kind,
            again: false,
            ends: false,
        };
        let from = seen.iter().filter(|seen| seen.mark == mark).count();
        assert!(from >= 4, "{:?}: {seen:?}", output.name);
    }
    assert!(
        seen.iter()
            .all(|seen| seen.mark.source.device() == Some(DEVICE))
    );
}

#[test]
fn a_stream_that_goes_leaves_by_the_way_it_came_in() {
    // Its last messages, still on their way when its device or its whole track goes, pass what its
    // first did: the Monitor to its right, the Group's, Main's and the Output's.
    let mut track = generator_track(A, 100.0);
    track.devices.insert(0, monitor(10));
    track.devices.push(monitor(11));
    let mut p = project(120.0, &[A], vec![track, clip_track(2, A, 0.0, 960, &[])]);
    p.insert_group(
        Track::new_group(INNER, "group", 1),
        &[GENERATOR, TrackId(2)],
    );
    let main = p.main.id;
    for (track, id) in [(INNER, 20), (main, 90), (A, 40)] {
        p.track_mut(track).unwrap().devices.push(monitor(id));
    }
    let edits: [fn(&mut Project); 3] = [
        |p| {
            let devices = &mut p.track_mut(GENERATOR).unwrap().devices;
            devices.retain(|device| device.id != DEVICE);
        },
        |p| p.tracks.retain(|track| track.id != GENERATOR),
        // Its way out stays as it was too: with the Group's Monitor gone in the same edit.
        |p| {
            p.tracks.retain(|track| track.id != GENERATOR);
            p.track_mut(INNER).unwrap().devices.clear();
        },
    ];
    for (n, edit) in edits.into_iter().enumerate() {
        let (sim, met) = streamed(p.clone(), (300, 1), 150, edit);
        let edited = MS(150);
        let after = |at: i128| at > edited.as_nanos() as i128;
        let left = sim.datagrams.iter().filter(|sent| after(sent.at)).count();
        assert!(left >= 4, "edit {n}: the tail still leaves");
        let way: Vec<_> = met
            .iter()
            .filter(|(_, sent)| sent.at > sim.start + edited)
            .map(|(device, _)| device.0)
            .collect();
        assert_eq!(way, [11, 20, 90, 40].repeat(left), "edit {n}");
    }
}

#[test]
fn a_processor_that_comes_in_is_off_for_the_beats_before_it() {
    // Hits 50 ms late; at 270 ms two Monitors come in, one of them off. The hit of 250 ms leaves at
    // 300 ms, when neither had been there on its beat.
    let p = project(
        120.0,
        &[A],
        vec![clip_track(1, A, 50.0, 960, &[0, 240, 480, 720])],
    );
    let (tap, met) = place_channel(64);
    let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire();
    sim.stages.record_places(tap);
    let mut sim = sim.launched();
    let mut with = (*sim.planner.project).clone();
    with.tracks[0].devices.extend([monitor(10), monitor(11)]);
    switch_off(&mut with, 10);
    sim.post_at(SchedulerCommand::UpdateProject(with), sim.start + MS(270));
    sim.run_until(sim.start + MS(460));
    assert_eq!(sim.datagrams.len(), 4, "every hit leaves");
    let met: Vec<_> = met.try_iter().map(|(device, _)| device.0).collect();
    assert_eq!(met, [11], "the hit of 375 ms, past the one that is on");
}

/// A Probe to run a script (`scripted`). It says its own Level once as it starts, which goes the same
/// way as the rest.
fn probe(id: u64) -> Device {
    let probe = ProbeDevice {
        level_only: true,
        ..ProbeDevice::default()
    };
    Device::new(DeviceId(id), DeviceKind::Probe(probe))
}

/// Every message `datagrams` carry, in the order they left.
fn in_order(datagrams: &[Datagram]) -> Vec<String> {
    fn unpack(packet: OscPacket, into: &mut Vec<String>) {
        match packet {
            OscPacket::Message(message) => into.push(format!("{message:?}")),
            OscPacket::Bundle(bundle) => bundle.content.into_iter().for_each(|p| unpack(p, into)),
        }
    }
    let mut messages = Vec::new();
    for sent in datagrams {
        let (_, packet) = rosc::decoder::decode_udp(&sent.bytes).unwrap();
        unpack(packet, &mut messages);
    }
    messages
}

/// One project for each producer: a clip's hits, a parameter's values, and a generator's stream of
/// ticks of 40 messages.
fn producers() -> [(&'static str, Project); 3] {
    let hits: Vec<u64> = (0..16).map(|n| n * 60).collect();
    // Each project takes the definitions of the tracks built before it, so one is made at a time.
    let of = |track| project(120.0, &[A], vec![track]);
    [
        ("hits", of(clip_track(1, A, 0.0, 960, &hits))),
        ("values", of(ramp_track_on(A, 1, 1920))),
        ("stream", of(generator_track(A, 0.0))),
    ]
}

/// Play `p` past a Probe on Main that does `script`, and give what it was handed, what it let out,
/// and the datagrams.
fn scripted_run(
    mut p: Project,
    bundle: bool,
    mut script: impl FnMut(usize, OscMessage, &mut Vec<OscMessage>) + 'static,
) -> (usize, Vec<String>, Vec<Datagram>) {
    use std::{cell::RefCell, rc::Rc};
    let log = Rc::new(RefCell::new((0, Vec::new())));
    let writes = Rc::clone(&log);
    scripted::set(move |_, message, out| {
        let mut log = writes.borrow_mut();
        let before = out.len();
        script(log.0, message, out);
        log.0 += 1;
        let made = out[before..].iter().map(|message| format!("{message:?}"));
        log.1.extend(made);
    });
    p.main.devices.push(probe(90));
    p.outputs[0].output.as_mut().unwrap().stage.bundle = bundle;
    let (mut sim, _) = streamed(p, (400, 40), 390, |_| {});
    // Nothing new after this: what waits for a later packet has the time to go.
    sim.run_until(sim.start + MS(419));
    let (handed, made) = log.take();
    (handed, made, sim.datagrams)
}

#[test]
fn whatever_a_processor_makes_of_a_message_is_what_leaves_in_order() {
    for (producer, p) in producers() {
        for bundle in [false, true] {
            // By turns: changed, three in its place (one of them too long for its packet to have
            // been sized for), and dropped.
            let (handed, made, datagrams) =
                scripted_run(p.clone(), bundle, |n, mut message, out| match n % 3 {
                    0 => {
                        message.addr = format!("/changed/{n}");
                        out.push(message);
                    }
                    1 => {
                        for part in ["/a", "/b", "/c"] {
                            let mut message = message.clone();
                            message.addr = format!("{part}/{}", "x".repeat(200));
                            out.push(message);
                        }
                    }
                    _ => {}
                });
            let shown = format!("{producer}, Bundle {bundle}");
            assert!(handed >= 6, "{shown}: {handed}");
            assert_eq!(in_order(&datagrams), made, "{shown}");
            for sent in &datagrams {
                assert!(sent.bytes.len() <= 1472, "{shown}: {}", sent.bytes.len());
            }
        }
    }
}

#[test]
fn what_a_processor_drops_sends_nothing_at_all() {
    for (producer, p) in producers() {
        for bundle in [false, true] {
            let (handed, made, datagrams) = scripted_run(p.clone(), bundle, |_, _, _| {});
            assert!(handed >= 6, "{producer}: {handed}");
            assert!(made.is_empty() && datagrams.is_empty(), "{producer}");
        }
    }
}

#[test]
fn the_next_processor_meets_what_the_last_one_made() {
    // Probe 90 makes two of each message and Probe 91 drops the first of them, with a Monitor after
    // each.
    scripted::set(|device, message, out| {
        if device.0 == 90 {
            for part in ["one", "two"] {
                let mut message = message.clone();
                message.addr = format!("{}/{part}", message.addr);
                out.push(message);
            }
        } else if !message.addr.ends_with("/one") {
            out.push(message);
        }
    });
    let mut p = project(120.0, &[A], vec![clip_track(1, A, 0.0, 960, &[0, 240])]);
    p.main.devices = vec![probe(90), monitor(10), probe(91), monitor(11)];
    let (sim, met) = streamed(p, (200, 1), 190, |_| {});
    // The clip's two hits; the Probes' own Levels go the same way.
    let hits = |device: u64| -> Vec<&str> {
        met.iter()
            .filter(|(met, message)| met.0 == device && message.address.starts_with("/clip/"))
            .map(|(_, message)| message.address.as_str())
            .collect()
    };
    let [one, two] = ["/clip/t1/one", "/clip/t1/two"];
    assert_eq!(hits(10), [one, two, one, two]);
    assert_eq!(hits(11), [two, two]);
    let left = in_order(&sim.datagrams);
    assert_eq!(left.iter().filter(|m| m.contains("/clip/")).count(), 2);
    assert!(left.iter().all(|m| !m.contains("/one")), "{left:?}");
}

#[test]
fn a_tick_that_grew_past_its_packet_leaves_before_the_next_tick() {
    // Forty messages a tick, each made long enough that six fill a datagram: the rest wait at the
    // front of the route and go in the packets after, whole and once.
    let (_, p) = producers().into_iter().nth(2).unwrap();
    let (handed, made, datagrams) = scripted_run(p, true, |n, mut message, out| {
        message.addr = format!("/{n}/{}", "x".repeat(200));
        out.push(message);
    });
    assert_eq!(made.len(), handed);
    assert_eq!(in_order(&datagrams), made);
    assert!(datagrams.len() >= handed / 7, "{}", datagrams.len());
}
