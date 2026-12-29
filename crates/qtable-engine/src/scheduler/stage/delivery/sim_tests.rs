//! A Delivery in the way of what the worker sends, on its simulated clock: when its memory is kept,
//! when it goes, and where its values are read.
use crate::ingress::ValueEdit;
use crate::model::*;
use crate::scheduler::SchedulerCommand;
use crate::scheduler::cluster_sim::*;
use crate::scheduler::stream_sim_tests::{GENERATOR, Load, block, generator_track};
use crate::source::Source;
use std::time::Duration;

const DELIVERY: DeviceId = DeviceId(90);

fn delivery(change: impl FnOnce(&mut DeliveryDevice)) -> Device {
    let mut delivery = DeliveryDevice {
        pass_again_on: false,
        ..DeliveryDevice::default()
    };
    change(&mut delivery);
    Device::new(DELIVERY, DeviceKind::Delivery(delivery))
}

/// The Delivery in `p`, wherever it stands.
fn held(p: &mut Project) -> &mut DeliveryDevice {
    match &mut p.device_mut(DELIVERY).unwrap().kind {
        DeviceKind::Delivery(delivery) => delivery,
        _ => unreachable!(),
    }
}

/// A generator that says one value every 20 ms, always the same, and a Delivery on Main.
fn stream(change: impl FnOnce(&mut DeliveryDevice)) -> Project {
    let other = clip_track(2, A, 0.0, 960, &[]);
    let mut p = project(120.0, &[A], vec![generator_track(A, 0.0), other]);
    p.main.devices.push(delivery(change));
    p
}

fn whole(p: &mut Project, edit: impl FnOnce(&mut Project)) -> SchedulerCommand {
    edit(p);
    SchedulerCommand::UpdateProject(p.clone())
}

/// `parameter` set to `value`, as a hand's move is posted: the chains aren't built again for it.
fn by_hand(p: &mut Project, parameter: DeliveryParameter, value: f64) -> SchedulerCommand {
    let key = ParameterKey(parameter.key().into());
    let field = FieldKey("value".into());
    held(p).set_values(&key, &[(field.clone(), value)]);
    let parameter = ParameterRef {
        track: p.main.id,
        device: DeviceRef::Chain(DELIVERY),
        key,
    };
    SchedulerCommand::UpdateParameters(ValueEdit::for_test(
        p.clone(),
        vec![FieldRef { parameter, field }],
    ))
}

/// Commands and the times, in ms, they are posted at, made from the project as the rig holds it: it
/// gives its Outputs ports of their own, and an edit that lost them would move the receiver.
type Commands = Vec<(u64, SchedulerCommand)>;

/// Play `p` for 400 ms with what `commands` gives, and give the times, in ms, at which the value
/// left.
fn left(mut p: Project, commands: impl FnOnce(&mut Project) -> Commands) -> (Sim, Vec<i128>) {
    let load = Load {
        period: MS(20),
        messages: 2,
        events_every: 2,
        first: Duration::ZERO,
    };
    p.outputs[0].output.as_mut().unwrap().stage.bundle = false;
    let sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire();
    let mut sim = sim.launched();
    sim.command(SchedulerCommand::Play);
    for (at, command) in commands(&mut (*sim.planner.project).clone()) {
        sim.post_at(command, sim.start + MS(at));
    }
    for tick in 0..20 {
        let _ = sim.blocks.try_send(block(&load, tick));
        sim.run_until(sim.start + MS(20 * tick + 10));
    }
    let named = |bytes: &[u8]| bytes.windows(12).any(|part| part == b"/pulse/level");
    let values = sim.datagrams.iter().filter(|d| named(&d.bytes));
    let times = values.map(|d| d.at / 1_000_000).collect();
    (sim, times)
}

/// The value left at these ticks' times and no others.
#[track_caller]
fn assert_left(times: &[i128], expected: &[i128]) {
    let ticks: Vec<_> = times.iter().map(|at| (at + 5) / 20 * 20).collect();
    assert_eq!(ticks, expected, "{times:?}");
}

#[test]
fn a_value_said_over_and_over_leaves_once() {
    let (_, times) = left(stream(|d| d.changes_only = false), |_| Vec::new());
    assert_eq!(times.len(), 20, "off, it drops nothing");
    assert_left(&left(stream(|_| ()), |_| Vec::new()).1, &[0]);
}

#[test]
fn it_passes_again_each_time_its_time_has_gone() {
    let p = stream(|d| (d.pass_again_on, d.pass_again) = (true, 0.1));
    assert_left(&left(p, |_| Vec::new()).1, &[0, 100, 200, 300]);
}

/// An edit, and the times at which the value leaves again if it is made at 90 ms and undone at 150 ms.
type Edit = (&'static str, fn(&mut Project), &'static [i128]);

/// `stream`, with its Delivery behind a Monitor in a Group around the source, and the other track in a
/// Group inside that one.
fn grouped() -> Project {
    let mut p = stream(|_| ());
    let mut outer = Track::new_group(TrackId(500), "outer", 1);
    outer.devices = vec![monitor(91), p.main.devices.pop().unwrap()];
    let mut inner = Track::new_group(TrackId(501), "inner", 1);
    inner.group = Some(outer.id);
    let mut other = p.tracks.pop().unwrap();
    other.group = Some(inner.id);
    let mut source = p.tracks.pop().unwrap();
    source.group = Some(outer.id);
    p.tracks = vec![outer, source, inner, other];
    p.validate().unwrap();
    p
}

const PLACES: [Edit; 10] = [
    ("a track renamed", |p| p.tracks[1].name = "b".into(), &[0]),
    ("its Hits", |p| held(p).hits = DeliveryHits::Filter, &[0]),
    (
        "a device added",
        |p| p.tracks[0].devices.push(monitor(95)),
        &[0],
    ),
    (
        "the other device gone",
        |p| drop(p.tracks[0].devices.remove(0)),
        &[0],
    ),
    (
        "a track added",
        |p| p.tracks.push(Track::new(TrackId(600), "new", 1)),
        &[0],
    ),
    // It starts again where it stands now, and so once more when it is moved back.
    (
        "past the other device",
        |p| p.tracks[0].devices.reverse(),
        &[0, 100, 160],
    ),
    (
        "to Main",
        |p| to(p, |p| &mut p.main.devices),
        &[0, 100, 160],
    ),
    (
        "to the source's track",
        |p| to(p, |p| &mut p.tracks[1].devices),
        &[0, 100, 160],
    ),
    // What that one sends now goes by it, perhaps to the same address.
    (
        "another track taken out",
        |p| p.tracks[2].group = None,
        &[0, 100, 160],
    ),
    // The source passes no Delivery then, and what that one held is old.
    (
        "the source taken out",
        |p| {
            p.tracks[1].group = None;
            p.tracks.swap(0, 1);
        },
        &[0, 100, 120, 140, 160],
    ),
];

fn monitor(id: u64) -> Device {
    Device::new(DeviceId(id), DeviceKind::Monitor(MonitorDevice::default()))
}

/// Move the Delivery of `grouped` to the end of another chain.
fn to(p: &mut Project, chain: impl FnOnce(&mut Project) -> &mut Vec<Device>) {
    let device = p.tracks[0].devices.pop().unwrap();
    chain(p).push(device);
}

#[test]
fn it_starts_again_where_it_is_moved_and_an_edit_elsewhere_keeps_what_it_remembers() {
    for (name, edit, expected) in PLACES {
        let edits = |p: &mut Project| {
            let before = p.clone();
            let there = whole(p, edit);
            p.validate().unwrap();
            vec![(90, there), (150, SchedulerCommand::UpdateProject(before))]
        };
        let (_, times) = left(grouped(), edits);
        let ticks: Vec<_> = times.iter().map(|at| (at + 5) / 20 * 20).collect();
        assert_eq!(ticks, expected, "{name}");
    }
}

#[test]
fn while_it_is_off_everything_passes_and_it_comes_back_knowing_nothing() {
    let edits = |p: &mut Project| {
        vec![
            (90, whole(p, |p| p.main.devices[0].active = false)),
            (150, whole(p, |p| p.main.devices[0].active = true)),
        ]
    };
    assert_left(&left(stream(|_| ()), edits).1, &[0, 100, 120, 140, 160]);
}

#[test]
fn another_receiver_is_told_again() {
    let edits = |p: &mut Project| {
        vec![(
            90,
            whole(p, |p| {
                p.outputs[0].destination_mut().unwrap().host = "127.0.0.2".into();
            }),
        )]
    };
    assert_left(&left(stream(|_| ()), edits).1, &[0, 100]);
}

#[test]
fn stop_and_play_leave_its_memory_alone() {
    let commands =
        |_: &mut Project| vec![(90, SchedulerCommand::Stop), (130, SchedulerCommand::Play)];
    let (_, all) = left(stream(|d| d.changes_only = false), commands);
    assert!(all.iter().any(|at| *at > 130), "it goes on: {all:?}");
    assert_left(&left(stream(|_| ()), commands).1, &[0]);
}

#[test]
fn a_hand_on_its_controls_counts_from_the_next_beat() {
    let edits = |p: &mut Project| {
        vec![
            (90, by_hand(p, DeliveryParameter::ChangesOnly, 0.0)),
            (150, by_hand(p, DeliveryParameter::ChangesOnly, 1.0)),
        ]
    };
    assert_left(&left(stream(|_| ()), edits).1, &[0, 100, 120, 140]);
}

#[test]
fn send_all_says_each_value_it_remembers_once_more_and_no_hit() {
    // Stopped by then, and Changes Only off: it remembers all the same.
    let commands = |_: &mut Project| {
        vec![
            (100, SchedulerCommand::Stop),
            (200, SchedulerCommand::SendAll(DELIVERY)),
            (201, SchedulerCommand::SendAll(DELIVERY)),
        ]
    };
    let (sim, times) = left(stream(|d| d.changes_only = false), commands);
    let after: Vec<_> = times.iter().filter(|at| **at >= 200).collect();
    assert_eq!(after.len(), 1, "pressed twice before its frame: {times:?}");
    let late = sim.datagrams.iter().filter(|d| d.at >= 200_000_000);
    assert_eq!(late.count(), 1, "Pulse's hit isn't said again");
}

/// How many values left in each frame from Send All on, where a Delivery remembers 599 of them.
fn owed_frames(budget: Option<u32>) -> Vec<usize> {
    let load = Load {
        period: MS(20),
        messages: 600,
        events_every: 600,
        first: Duration::ZERO,
    };
    let mut p = stream(|d| d.key_arguments = 1);
    p.outputs[0].output.as_mut().unwrap().stage.bundle = false;
    let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire().launched();
    sim.command(SchedulerCommand::Play);
    let _ = sim.blocks.try_send(block(&load, 0));
    sim.run_until(sim.start + MS(100));
    let mut p = (*sim.planner.project).clone();
    let limited = whole(&mut p, |p| {
        let stage = &mut p.outputs[0].output.as_mut().unwrap().stage;
        stage.budget_on = budget.is_some();
        stage.budget = budget.unwrap_or(stage.budget);
    });
    sim.command(limited);
    sim.command(SchedulerCommand::Stop);
    sim.run_until(sim.start + MS(200));
    let before = sim.datagrams.len();
    sim.command(SchedulerCommand::SendAll(DELIVERY));
    sim.run_until(sim.start + MS(2200));
    let mut frames = std::collections::BTreeMap::new();
    for datagram in &sim.datagrams[before..] {
        *frames.entry(datagram.at / 5_000_000).or_insert(0) += 1;
    }
    frames.into_values().collect()
}

#[test]
fn send_all_spreads_a_long_memory_over_frames_and_keeps_to_the_budget() {
    let free = owed_frames(None);
    assert_eq!(free, [256, 256, 87], "all of it, no more than 256 a frame");
    let kept = owed_frames(Some(500));
    assert_eq!(kept.iter().sum::<usize>(), 599, "{kept:?}");
    let most = kept.iter().max().unwrap();
    assert!(*most <= 50 && kept.len() >= 20, "{kept:?}");
}

#[test]
fn send_all_of_a_device_that_is_off_says_nothing() {
    let commands = |p: &mut Project| {
        vec![
            (90, whole(p, |p| p.main.devices[0].active = false)),
            (95, SchedulerCommand::Stop),
            (200, SchedulerCommand::SendAll(DELIVERY)),
        ]
    };
    let (_, times) = left(stream(|_| ()), commands);
    assert!(times.iter().all(|at| *at < 200), "{times:?}");
}

#[test]
fn what_send_all_says_passes_a_delivery_after_it() {
    let mut p = stream(|_| ());
    let mut second = delivery(|_| ());
    second.id = DeviceId(91);
    p.outputs[0].devices.push(second);
    let commands = |_: &mut Project| vec![(210, SchedulerCommand::SendAll(DELIVERY))];
    assert_left(&left(p, commands).1, &[0, 220]);
}

#[test]
fn a_memory_nothing_needs_any_more_is_handed_over_to_be_freed() {
    let (mut sim, _) = left(stream(|_| ()), |_| Vec::new());
    let mut p = (*sim.planner.project).clone();
    p.tracks[1].name = "other".into();
    let now = sim.now;
    sim.stages.update_project(&p, now);
    assert!(sim.stages.take_forgotten().is_none(), "it is still held");
    p.main.devices.clear();
    sim.stages.update_project(&p, now);
    assert_eq!(sim.stages.take_forgotten().map(|gone| gone.len()), Some(1));
    assert!(sim.stages.take_forgotten().is_none());
}

#[test]
fn it_tells_what_it_met_and_what_it_let_go_on() {
    let (_tap, mut log) = crate::sent::channel(64);
    let places = log.places(1 << 10);
    let mut p = stream(|_| ());
    p.outputs[0].output.as_mut().unwrap().stage.bundle = false;
    let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire();
    sim.stages.record_places(places);
    let mut sim = sim.launched();
    sim.command(SchedulerCommand::Play);
    let load = Load {
        period: MS(20),
        messages: 2,
        events_every: 2,
        first: Duration::ZERO,
    };
    // A hit a tick, which passes untouched, and a value that is always the same, which goes on once.
    for tick in 0..5 {
        let _ = sim.blocks.try_send(block(&load, tick));
        sim.run_until(sim.start + MS(20 * tick + 10));
    }
    log.drain();
    let flow = log.flow(DELIVERY, sim.now).unwrap();
    assert_eq!((flow.came_in, flow.went_out), (10, 6));
    assert_eq!(log.passing(DELIVERY).len(), 2, "what its pick can list");
}

/// Resend on a Delivery at Main, with frames every 20 ms: a copy is due 40 ms after what it repeats, and
/// leaves with the first frame from then on.
fn resending(change: impl FnOnce(&mut DeliveryDevice)) -> Project {
    let mut p = stream(|d| {
        d.resend = true;
        change(d);
    });
    let stage = &mut p.outputs[0].output.as_mut().unwrap().stage;
    stage.frame_rate = 50.0;
    p
}

/// Each time after the first a Gap or more after the one before, and no more than a frame late.
#[track_caller]
fn assert_a_gap_apart(times: &[i128], count: usize) {
    assert_eq!(times.len(), count, "{times:?}");
    for pair in times.windows(2) {
        assert!((40..=61).contains(&(pair[1] - pair[0])), "{times:?}");
    }
}

#[test]
fn a_value_that_stands_is_said_as_often_as_sent_says() {
    for sent in 2..=4 {
        let (sim, times) = left(resending(|d| d.sent = sent), |_| Vec::new());
        assert_a_gap_apart(&times, usize::from(sent));
        // Pulse's hit goes with every tick, and once each time.
        assert_eq!(sim.datagrams.len() - times.len(), 20);
    }
}

#[test]
fn copies_go_on_after_a_stop() {
    let stop = |_: &mut Project| vec![(20, SchedulerCommand::Stop)];
    assert_a_gap_apart(&left(resending(|_| ()), stop).1, 3);
}

#[test]
fn an_edit_elsewhere_leaves_the_copies_and_what_ends_them_ends_them_all() {
    let elsewhere = |p: &mut Project| vec![(20, whole(p, |p| p.tracks[1].name = "b".into()))];
    assert_a_gap_apart(&left(resending(|_| ()), elsewhere).1, 3);
    // Changes Only stays on, so what leaves after the first is a copy or the value to a new receiver.
    let off = |p: &mut Project| vec![(20, by_hand(p, DeliveryParameter::Resend, 0.0))];
    assert_left(&left(resending(|_| ()), off).1, &[0]);
    let narrower = |p: &mut Project| vec![(20, whole(p, |p| held(p).messages = "/x".into()))];
    let (_, times) = left(resending(|_| ()), narrower);
    let steady = times.windows(2).all(|pair| pair[1] - pair[0] < 25);
    assert!(steady && times.len() <= 20, "each value once: {times:?}");
}

#[test]
fn no_copy_goes_to_another_receiver() {
    let moved = |p: &mut Project| {
        let edit = |p: &mut Project| {
            p.outputs[0].destination_mut().unwrap().host = "127.0.0.2".into();
        };
        vec![
            (30, whole(p, edit)),
            (31, by_hand(p, DeliveryParameter::Resend, 0.0)),
        ]
    };
    assert_left(&left(resending(|_| ()), moved).1, &[0, 40]);
}

#[test]
fn a_delivery_after_it_lets_the_copies_by_and_makes_none_of_them() {
    let mut p = resending(|_| ());
    let mut second = delivery(|d| d.resend = true);
    second.id = DeviceId(91);
    p.outputs[0].devices.push(second);
    let (_, times) = left(p, |_| Vec::new());
    // Its own two of the first, and the two that the Delivery on Main makes.
    assert_eq!(times.len(), 5, "{times:?}");
}

#[test]
fn a_copy_the_budget_has_no_room_for_is_skipped() {
    let skipped = |resend| {
        // From 10 ms on, fifty hits a second against ten tokens. The stream's own values are refused then
        // too, and count as skipped.
        let tighter = |p: &mut Project| {
            let edit = |p: &mut Project| {
                let stage = &mut p.outputs[0].output.as_mut().unwrap().stage;
                (stage.budget_on, stage.budget) = (true, 10);
            };
            vec![(10, whole(p, edit))]
        };
        let (sim, times) = left(resending(|d| d.resend = resend), tighter);
        assert_left(&times, &[0]);
        sim.stages.counts(A).unwrap().skipped
    };
    assert_eq!(skipped(true) - skipped(false), 2, "both, and not kept");
}

/// An edit that closes the way from the generator's track to the first Output, by its name.
type Close = (&'static str, fn(&mut Project));

const B: TrackId = TrackId(A.0 + 1);

const CLOSES: [Close; 6] = [
    ("the device deleted", |p| p.tracks[0].devices.clear()),
    ("the track muted", |p| p.tracks[0].mixer.active = false),
    ("another track soloed", |p| p.tracks[1].mixer.solo = true),
    ("no route", |p| p.tracks[0].route = Route::empty()),
    ("another route", |p| p.tracks[0].route = Route::single(B)),
    ("the Output off", |p| p.outputs[0].mixer.active = false),
];

/// `p`, with a second Output for a route to go to.
fn with_second(mut p: Project) -> Project {
    p.outputs.push(Track::new_output(B, "b", "127.0.0.1", 9001));
    assert_eq!(p.tracks[0].id, GENERATOR);
    p
}

/// The times, in ms, at which the value left by the first Output.
fn by_the_first(p: Project, commands: impl FnOnce(&mut Project) -> Commands) -> Vec<i128> {
    let (sim, _) = left(with_second(p), commands);
    let named = |bytes: &[u8]| bytes.windows(12).any(|part| part == b"/pulse/level");
    let values = sim.datagrams.iter();
    let values = values.filter(|d| d.output == A && named(&d.bytes));
    values.map(|d| d.at / 1_000_000).collect()
}

#[test]
fn send_all_says_nothing_of_a_track_that_may_not_send_there_now() {
    let press = SchedulerCommand::SendAll(DELIVERY);
    for (name, close) in CLOSES {
        let pressed = press.clone();
        let times = by_the_first(stream(|_| ()), |p| {
            let open = p.clone();
            vec![
                (90, whole(p, close)),
                (150, pressed),
                (250, SchedulerCommand::UpdateProject(open)),
            ]
        });
        // Nor in a burst once the way is open again.
        assert_left(&times, &[0]);
        // One pressed while it was open, and still waiting for its frame.
        let pressed = press.clone();
        let times = by_the_first(resending(|d| d.resend = false), |p| {
            let open = p.clone();
            vec![
                (201, pressed),
                (202, whole(p, close)),
                (203, SchedulerCommand::UpdateProject(open)),
            ]
        });
        assert_left(&times, &[0]);
        assert_eq!(times.len(), 1, "{name}");
    }
    let times = by_the_first(stream(|_| ()), |_| vec![(150, press)]);
    assert_eq!(times.len(), 2, "with the way open it does: {times:?}");
}

#[test]
fn a_copy_of_a_track_that_may_not_send_there_now_is_dropped_for_good() {
    for (name, close) in CLOSES {
        let shut = |p: &mut Project| vec![(20, whole(p, close))];
        let times = by_the_first(resending(|_| ()), shut);
        assert_eq!(times.len(), 1, "{name}: {times:?}");
        let for_a_moment = |p: &mut Project| {
            let open = p.clone();
            vec![
                (20, whole(p, close)),
                (22, SchedulerCommand::UpdateProject(open)),
            ]
        };
        let times = by_the_first(resending(|_| ()), for_a_moment);
        assert_eq!(times.len(), 1, "{name}, for a moment: {times:?}");
    }
    assert_a_gap_apart(&by_the_first(resending(|_| ()), |_| Vec::new()), 3);
}

#[test]
fn neither_copies_nor_send_all_say_the_values_of_a_device_that_is_off() {
    let off = |p: &mut Project| p.tracks[0].devices[0].active = false;
    let copies = |p: &mut Project| vec![(20, whole(p, off))];
    assert_left(&left(resending(|_| ()), copies).1, &[0]);
    let press = |p: &mut Project| {
        let open = p.clone();
        vec![
            (90, whole(p, off)),
            (150, SchedulerCommand::SendAll(DELIVERY)),
            (250, SchedulerCommand::UpdateProject(open)),
        ]
    };
    assert_left(&left(stream(|_| ()), press).1, &[0]);
}

#[test]
fn a_host_that_stands_for_another_machine_is_told_again() {
    let other = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let other = other.local_addr().unwrap();
    for (elsewhere, expected) in [(true, &[0, 100][..]), (false, &[0])] {
        let resolved = |p: &mut Project| {
            let output = p.outputs[0].clone();
            let port = output.destination().unwrap().port;
            let same = std::net::SocketAddr::from(([127, 0, 0, 1], port));
            let address = if elsewhere { other } else { same };
            vec![(90, SchedulerCommand::Resolved(output, address))]
        };
        assert_left(&left(stream(|_| ()), resolved).1, expected);
    }
}

/// A track whose Level leaves by the first Output at `/quiet/level`.
fn level_track(mode: SendMode) -> Track {
    let mut track = Track::new(TrackId(700), "quiet", 1).with_probe();
    track.set_probe_on(true);
    track.route = Route::single(A);
    let output = &mut track.probe_mut().level_output;
    (output.address, output.send_mode) = ("/quiet/level".into(), mode);
    track
}

fn level(p: &mut Project, value: f64) -> SchedulerCommand {
    let parameter = ParameterRef::probe_level(TrackId(700));
    let field = FieldKey("value".into());
    p.set_parameter_values(&parameter, vec![(field.clone(), value)])
        .unwrap();
    let fields = vec![FieldRef { parameter, field }];
    SchedulerCommand::UpdateParameters(ValueEdit::for_test(p.clone(), fields))
}

fn named(sim: &Sim, address: &str) -> Vec<i128> {
    let holds = |bytes: &[u8]| {
        bytes
            .windows(address.len())
            .any(|b| b == address.as_bytes())
    };
    let named = sim.datagrams.iter().filter(|d| holds(&d.bytes));
    named.map(|d| d.at / 1_000_000).collect()
}

#[test]
fn a_frame_whose_send_failed_told_nobody() {
    // It repeats itself, and the first repeat that leaves is not dropped.
    for (mode, resend) in [
        (SendMode::EveryFrame, false),
        // It changes once, and a copy repairs it.
        (SendMode::Continuous, true),
    ] {
        let mut p = resending(|d| d.resend = resend);
        p.tracks.push(level_track(mode));
        let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire().launched();
        sim.command(SchedulerCommand::Play);
        sim.run_until(sim.start + MS(300));
        let before = named(&sim, "/quiet/level").len();
        sim.sender.fails = true;
        let edit = level(&mut (*sim.planner.project).clone(), 0.75);
        sim.command(edit);
        sim.run_until(sim.start + MS(330));
        sim.sender.fails = false;
        sim.run_until(sim.start + MS(500));
        let after = &named(&sim, "/quiet/level")[before..];
        assert!(!after.is_empty() && after[0] < 385, "{mode:?}: {after:?}");
        assert!(after.len() <= 3, "{mode:?}: {after:?}");
    }
}

#[test]
fn a_streams_packet_whose_send_failed_told_nobody() {
    let load = Load {
        period: MS(20),
        messages: 2,
        events_every: 2,
        first: Duration::ZERO,
    };
    let mut p = stream(|_| ());
    p.outputs[0].output.as_mut().unwrap().stage.bundle = false;
    let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire().launched();
    sim.command(SchedulerCommand::Play);
    sim.run_until(sim.start + MS(30));
    let mut dispatched = |tick, fails| {
        sim.blocks.try_send(block(&load, tick)).unwrap();
        sim.streams.receive(sim.now);
        sim.sender.fails = fails;
        let mut packets = 0;
        while sim.streams.dispatch(
            sim.now,
            &sim.planner.project,
            &mut sim.stages,
            &mut sim.sender,
            &sim.activity,
            &mut sim.tx,
        ) {
            packets += 1;
        }
        packets
    };
    // A hit and a value; then the value again, since nobody heard it; and then the hit alone.
    assert_eq!(dispatched(0, true), 2);
    assert_eq!(dispatched(1, false), 2);
    assert_eq!(dispatched(1, false), 1);
}

#[test]
fn a_hit_whose_send_failed_told_nobody() {
    use rosc::{OscMessage, OscPacket, OscType};
    let packet = OscPacket::Message(OscMessage {
        addr: "/gain".into(),
        args: vec![OscType::Float(0.5)],
    });
    for bundle in [false, true] {
        let mut p = stream(|d| d.hits = DeliveryHits::Filter);
        p.outputs[0].output.as_mut().unwrap().stage.bundle = bundle;
        let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire().launched();
        let mut hit = |fails| {
            let before = sim.sender.wire.as_ref().unwrap().len();
            let project = sim.planner.project.clone();
            let output = project.destination(A).unwrap();
            sim.sender.fails = fails;
            let (sender, tx, now) = (&mut sim.sender, &mut sim.tx, sim.now);
            let source = || Some(Source::hit(GENERATOR, ClipId(1), 0, None));
            let stages = &mut sim.stages;
            let _ = stages.event(sender, tx, output, &packet, now, now, &source);
            stages.flush_events(&project, sender, tx, None);
            sender.wire.as_ref().unwrap().len() > before
        };
        assert!(!hit(true));
        assert!(hit(false), "nobody heard the first, Bundle {bundle}");
        assert!(!hit(false), "and this is a repeat");
    }
}

/// 64 values ten times a second under a Budget of 1,000 messages a second, for two seconds, while
/// `press` says when Send All is pressed: how many messages the stream sent, and how many left in all.
fn beside_a_stream(change: fn(&mut DeliveryDevice), press: &[u64]) -> (usize, usize) {
    let load = Load {
        period: MS(100),
        messages: 65,
        events_every: 65,
        first: Duration::ZERO,
    };
    let mut p = resending(|d| {
        (d.key_arguments, d.changes_only) = (1, false);
        change(d);
    });
    let stage = &mut p.outputs[0].output.as_mut().unwrap().stage;
    (stage.budget_on, stage.budget, stage.frame_rate) = (true, 1000, 30.0);
    let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire().launched();
    sim.command(SchedulerCommand::Play);
    for at in press {
        sim.post_at(SchedulerCommand::SendAll(DELIVERY), sim.start + MS(*at));
    }
    for tick in 0..20 {
        sim.blocks.try_send(block(&load, tick)).unwrap();
        sim.run_until(sim.start + MS(100 * tick + 90));
    }
    let of_the_stream = sim.stream_sent.iter().map(|(.., count)| count).sum();
    (of_the_stream, sim.datagrams.len())
}

#[test]
fn copies_and_send_all_leave_a_streams_next_tick_its_room_in_the_budget() {
    let presses: Vec<_> = (0..20).map(|n| n * 100 + 10).collect();
    for (name, change, press) in [
        ("copies", (|_| ()) as fn(&mut DeliveryDevice), &[][..]),
        ("Send All", |d| d.resend = false, &presses),
    ] {
        let (stream, all) = beside_a_stream(change, press);
        assert_eq!(stream, 20 * 65, "{name}: every tick whole");
        // Some 100 tokens come in a tick, of which the stream takes 65.
        assert!(all - stream > 20 * 15, "{name}: {}", all - stream);
    }
}

#[test]
fn a_pass_looks_at_no_more_than_its_share_of_what_is_dropped() {
    use crate::scheduler::streams::LOOKED_AT_A_PASS;
    let load = Load {
        period: MS(20),
        messages: 600,
        events_every: 600,
        first: Duration::ZERO,
    };
    let mut p = stream(|d| d.key_arguments = 1);
    p.outputs[0].output.as_mut().unwrap().stage.bundle = false;
    let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire().launched();
    sim.command(SchedulerCommand::Play);
    let _ = sim.blocks.try_send(block(&load, 0));
    sim.run_until(sim.start + MS(100));
    let _ = sim.blocks.try_send(block(&load, 1));
    sim.streams.receive(sim.now);
    super::super::seen::take();
    let (mut packets, mut looked) = (0, Vec::new());
    loop {
        let project = &sim.planner.project;
        let packet = (sim.streams).next_packet(sim.now, project, &mut sim.stages, &|_| true);
        packets += usize::from(packet.is_some());
        looked.push(super::super::seen::take().len());
        if packet.is_none() && !sim.streams.unfinished {
            break;
        }
    }
    assert_eq!((packets, looked.iter().sum::<usize>()), (1, 600));
    assert!(looked.iter().all(|n| *n <= LOOKED_AT_A_PASS), "{looked:?}");
}

#[test]
fn send_all_keeps_its_share_of_a_frame_beside_copies() {
    let load = Load {
        period: MS(20),
        messages: 401,
        events_every: 401,
        first: Duration::ZERO,
    };
    // 400 values each 20 ms, each due again 5 ms later: more than a frame says, in every one.
    let mut p = resending(|d| {
        (d.key_arguments, d.changes_only, d.gap_ms) = (1, false, 5.0);
    });
    p.tracks.push(level_track(SendMode::Continuous));
    let mut sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire().launched();
    let edit = level(&mut (*sim.planner.project).clone(), 0.75);
    sim.command(edit);
    sim.command(SchedulerCommand::Play);
    sim.run_until(sim.start + MS(100));
    // The transport's run time began with it.
    for tick in 5..25 {
        let _ = sim.blocks.try_send(block(&load, tick));
        sim.run_until(sim.start + MS(20 * tick + 10));
    }
    let before = named(&sim, "/quiet/level").len();
    sim.command(SchedulerCommand::SendAll(DELIVERY));
    for tick in 25..30 {
        let _ = sim.blocks.try_send(block(&load, tick));
        sim.run_until(sim.start + MS(20 * tick + 10));
    }
    let after = named(&sim, "/quiet/level").len() - before;
    assert_eq!(after, 1, "said in one of the next frames");
}
