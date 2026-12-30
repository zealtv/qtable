//! A Send All stands aside for whatever plays and whatever a hand does, for 20 ms at most.
use super::aside::*;
use super::*;
use crate::model::*;
use crate::scheduler::cluster_sim::*;

const DELIVERY: DeviceId = DeviceId(90);
/// Near the longest a Send All was measured to hold the thread.
const TAKES: Duration = Duration::from_millis(5);
/// How late a hit may go beside others of its group: behind a plan and the three hits due with it.
const BESIDE: Duration = Duration::from_micros(80 + 3 * 18 + 10);

/// A command made from the set as the simulated worker holds it.
type Make = fn(&Sim) -> SchedulerCommand;

fn send_all() -> SchedulerCommand {
    SchedulerCommand::SendAll(DELIVERY)
}

/// About one every millisecond at 240 BPM: never 6 ms without a hit.
fn dense() -> Vec<u64> {
    (0..960).map(|n| n * 4).collect()
}

/// Four tracks of `positions` at 240 BPM, 16 values in every frame, a track to press and launch, and a
/// Delivery on Main. A bar takes a second.
fn playing(positions: &[u64]) -> Sim {
    let mut tracks: Vec<_> = (CLIP_DELAYS_MS.iter().zip(1..))
        .map(|(&delay, id)| clip_track(id, A, delay, 3840, positions))
        .collect();
    tracks.extend(every_frame_levels());
    tracks.push(clip_track(30, A, 0.0, 3840, &[]));
    let mut project = project(240.0, &[A], tracks);
    let delivery = DeviceKind::Delivery(DeliveryDevice::default());
    project.main.devices.push(Device::new(DELIVERY, delivery));
    let mut sim = Sim::new(project, MS(20), MS(4)).launched();
    sim.send_all_takes = TAKES;
    sim
}

fn current(sim: &Sim) -> Project {
    (*sim.planner.project).clone()
}

fn pad(sim: &Sim) -> SchedulerCommand {
    let track = sim.planner.project.track(TrackId(30)).unwrap();
    let surface = track.devices[0].surface_view(&sim.planner.project.definitions);
    let event = EventRef {
        device: track.devices[0].id,
        key: surface.unwrap().events()[0].key.clone(),
    };
    SchedulerCommand::FireEvent(TrackId(30), event)
}

fn knob_to(sim: &Sim, value: f64) -> SchedulerCommand {
    let mut project = current(sim);
    project[TrackId(11)].probe_mut().level = value;
    let field = FieldRef::probe_level(TrackId(11));
    SchedulerCommand::UpdateParameters(crate::ingress::ValueEdit::for_test(project, vec![field]))
}

fn knob(sim: &Sim) -> SchedulerCommand {
    knob_to(sim, 0.3)
}

fn launch(_: &Sim) -> SchedulerCommand {
    SchedulerCommand::Launch(TrackId(30), 0)
}

fn edit(sim: &Sim) -> SchedulerCommand {
    SchedulerCommand::UpdateProject(current(sim))
}

fn stop(_: &Sim) -> SchedulerCommand {
    SchedulerCommand::Stop
}

/// The command posted at `posted`, once applied.
fn applied(sim: &Sim, posted: Duration) -> Applied {
    let mut log = sim.log.iter();
    *log.find(|c| c.posted == sim.start + posted).unwrap()
}

/// Every other command goes on to wait as it always has: for hits due within 2 ms of its arrival.
#[test]
fn only_a_send_all_stands_aside() {
    let t0 = Instant::now();
    let sim = playing(&[]);
    let project = crate::ingress::ValidatedProject::validate(current(&sim)).unwrap();
    let prepared =
        parameter_controls::PreparedProject::on_scheduler(project, sim.stages.controls());
    let mut aside = Aside::default();
    for command in [
        pad(&sim),
        knob(&sim),
        launch(&sim),
        edit(&sim),
        stop(&sim),
        SchedulerCommand::UpdateValidatedProject(prepared),
        SchedulerCommand::LaunchScene(SceneId(1)),
        SchedulerCommand::Play,
        SchedulerCommand::SetTempo(Tempo::new(90.0).unwrap()),
        SchedulerCommand::Shutdown,
    ] {
        let name: String = format!("{command:?}").chars().take(30).collect();
        let mut envelope = aside.sort(command.enqueued(t0));
        let mut hold = Hold::default();
        let mut next = |hit| {
            let receive = || Ok(envelope.take().map(|envelope| (envelope, t0)));
            hold.next(Some(hit), |_| false, receive).unwrap().is_some()
        };
        assert!(!next(t0 + COMMAND_WAIT), "{name}");
        assert!(next(t0 + COMMAND_WAIT + Duration::from_nanos(1)), "{name}");
    }
    assert!(!aside.overdue(t0 + MS(1000)));
}

/// Whatever is posted while a Send All waits goes when it goes without one, to within the pass that took
/// the Send All in, and a launch starts on the same bar.
#[test]
fn every_other_command_passes_a_send_all_that_waits() {
    // Pressed up to 25 ms before a sixteenth; for the launch it is the bar.
    let kinds: [(&str, u64, Make); 5] = [
        ("a pad", 100, pad),
        ("a knob", 100, knob),
        ("a launch", 975, launch),
        ("an edit", 100, edit),
        ("Stop", 100, stop),
    ];
    for (name, from, command) in kinds {
        let mut passed = 0;
        for (positions, step) in [(sixteenths(), 5), (dense(), 11)] {
            for pressed in (from..from + 25).step_by(step).map(MS) {
                for gap in [1, 4, 15].map(MS) {
                    let then = pressed + gap;
                    let [with, without] = [true, false].map(|pressing| {
                        let mut sim = playing(&positions);
                        if pressing {
                            sim.post_at(send_all(), sim.start + pressed);
                        }
                        let command = command(&sim);
                        sim.post_at(command, sim.start + then);
                        sim.run_until(sim.start + then + MS(30));
                        sim
                    });
                    let [a, b] =
                        [&with, &without].map(|sim| applied(sim, then).applied - sim.start);
                    if applied(&with, pressed).applied < applied(&with, then).applied {
                        continue;
                    }
                    let what = format!("{name}, {gap:?} after a press at {pressed:?}");
                    assert!(a <= b + PLAN + SPIN, "{what}: {a:?}, {b:?} without");
                    let launched = |sim: &Sim| {
                        let voices = sim.planner.voices.iter();
                        let on_30 = voices.filter(|v| v.track == TrackId(30));
                        on_30.map(|v| v.launch).max()
                    };
                    assert_eq!(launched(&with), launched(&without), "{what}");
                    passed += 1;
                }
            }
        }
        assert!(passed >= 10, "{name} passed one {passed} times");
    }
}

/// A Send All that finds its gap makes no hit and no frame late, wherever it is pressed.
#[test]
fn hits_and_frames_beside_a_send_all_keep_their_time() {
    let from = SIXTEENTH;
    let late = |sim: &Sim| {
        let hits = sim.sent.iter().filter(|hit| hit.due >= sim.start + from);
        let frames = sim.frames.iter().filter(|f| f.tick >= sim.start + from);
        (
            hits.map(|hit| hit.at - hit.due).max().unwrap(),
            frames.map(|f| f.start - f.tick).max().unwrap(),
        )
    };
    let mut found = 0;
    for pressed in (0..63).step_by(2).map(|ms| SIXTEENTH * 2 + MS(ms)) {
        let mut sim = playing(&sixteenths());
        sim.post_at(send_all(), sim.start + pressed);
        sim.run_until(sim.start + pressed + MS(60));
        let mut quiet = playing(&sixteenths());
        quiet.run_until(quiet.start + pressed + MS(60));
        let (hits, frames) = late(&sim);
        assert!(hits <= BESIDE, "{pressed:?}: a hit {hits:?} late");
        let wait = applied(&sim, pressed).applied - (sim.start + pressed);
        if wait < SEND_ALL_LIMIT {
            let before = late(&quiet).1;
            assert!(
                frames <= before + PLAN + SPIN,
                "{pressed:?}: {frames:?}, {before:?} without"
            );
            found += 1;
        }
    }
    assert!(found > 25, "{found} found a gap");
}

#[test]
fn dense_hits_hold_a_send_all_back_for_twenty_milliseconds_at_most() {
    for pressed in (200..217).step_by(4).map(MS) {
        let mut sim = playing(&dense());
        sim.post_at(send_all(), sim.start + pressed);
        sim.run_until(sim.start + pressed + MS(60));
        let wait = applied(&sim, pressed).applied - (sim.start + pressed);
        // Behind the last hit due by then (one comes every 1.04 ms), and a frame if one has begun.
        assert!(
            wait >= SEND_ALL_LIMIT - US(1_100) && wait <= SEND_ALL_LIMIT + MS(2),
            "{wait:?}"
        );
    }
}

/// Nor can commands: at its limit it goes before the next one is taken, though behind one held already.
#[test]
fn a_send_all_past_its_limit_goes_before_the_next_command() {
    let mut sim = playing(&[]);
    sim.post_at(send_all(), sim.start + MS(200));
    for _ in 0..1000 {
        let command = SchedulerCommand::SetFollowActionsEnabled(true);
        sim.post_at(command, sim.start + MS(200));
    }
    sim.run_until(sim.start + MS(400));
    let pressed = sim.start + MS(200);
    let took = sim
        .log
        .windows(2)
        .position(|c| c[1].applied - c[0].applied >= TAKES);
    let wait = sim.log[took.unwrap()].applied - pressed;
    assert_eq!(sim.log.len(), 1001);
    assert!(
        wait >= SEND_ALL_LIMIT && wait <= SEND_ALL_LIMIT + MS(1),
        "{wait:?}"
    );

    let mut sim = playing(&dense());
    let pressed = MS(200);
    let then = pressed + SEND_ALL_LIMIT - US(500);
    sim.post_at(send_all(), sim.start + pressed);
    let pad = pad(&sim);
    sim.post_at(pad, sim.start + then);
    sim.run_until(sim.start + MS(260));
    let [send_all, pad] = [pressed, then].map(|posted| applied(&sim, posted));
    assert!(pad.arrived < sim.start + pressed + SEND_ALL_LIMIT && pad.applied < send_all.applied);
}

/// Past the limit a hit already due still goes first, whenever it fell due, and so do all due with it; one
/// still to come, and a frame, no longer keep the Send All.
#[test]
fn the_limit_never_parts_hits_due_together() {
    let t0 = Instant::now();
    let mut aside = Aside::default();
    assert!(aside.sort(send_all().enqueued(t0)).is_none());
    let limit = t0 + SEND_ALL_LIMIT;
    let now = limit + US(300);
    assert!(aside.overdue(now));
    for due in [limit, limit + US(100), now] {
        assert!(aside.next(now, Some(due), None).is_none());
    }
    let to_come = now + Duration::from_nanos(1);
    assert!(aside.next(now, Some(to_come), Some(limit)).is_some());
}

/// The hits one Send All made late go before the next, so none is late by two of them.
#[test]
fn two_send_alls_past_their_limit_let_the_hits_between_them_go() {
    for pressed in (200..217).step_by(4).map(MS) {
        let mut sim = playing(&dense());
        sim.post_at(send_all(), sim.start + pressed);
        let other = SchedulerCommand::SendAll(DeviceId(91));
        sim.post_at(other, sim.start + pressed + US(100));
        sim.run_until(sim.start + pressed + MS(60));
        assert_eq!(sim.log.len(), 2);
        let from = sim.start + pressed;
        let hits = sim.sent.iter().filter(|hit| hit.due >= from);
        let latest = hits.map(|hit| hit.at - hit.due).max().unwrap();
        assert!(latest <= TAKES + MS(1), "{pressed:?}: {latest:?}");
    }
}

/// While a frame to A is part-way out, a hit to A waits for it and the one to B due with it is gathered in
/// B's bundle. A Send All whose limit has passed by then waits for both (`Sim::apply` refuses one that
/// starts under a held bundle).
#[test]
fn a_send_all_past_its_limit_waits_for_a_bundle_half_gathered() {
    let (mut inside, mut passed_over) = (0, vec![]);
    for pressed in (0..68).map(|n| MS(200) + US(250) * n) {
        let mut tracks = vec![
            clip_track(1, A, 0.0, 3840, &dense()),
            clip_track(2, B, 0.0, 3840, &dense()),
        ];
        tracks.extend(every_frame_levels());
        let mut project = project(240.0, &[A, B], tracks);
        project.outputs[1].output.as_mut().unwrap().stage.bundle = true;
        let mut sim = Sim::new(project, MS(20), MS(4)).on_the_wire().launched();
        // A frame of 16 packets takes 1.6 ms, and a hit comes every 1.04.
        (sim.resumable, sim.frame_packet, sim.send_all_takes) = (true, US(100), TAKES);
        sim.post_at(send_all(), sim.start + pressed);
        sim.run_until(sim.start + pressed + MS(40));
        let ran = applied(&sim, pressed).applied;
        let over = sim
            .sent
            .iter()
            .filter(|hit| hit.due <= ran && hit.at >= ran);
        passed_over.extend(over.map(|hit| (pressed, hit.output, ran - hit.due)));
        let limit = sim.start + pressed + SEND_ALL_LIMIT;
        inside += usize::from(sim.frames.iter().any(|frame| {
            let due_in_it = |hit: &Sent| hit.output == B && hit.due > limit && hit.at < frame.end;
            frame.output == A
                && (frame.start..frame.end).contains(&limit)
                && sim.sent.iter().any(due_in_it)
        }));
    }
    // After the loop, so that a start under a bundle shows first.
    assert!(passed_over.is_empty(), "{passed_over:?}");
    assert!(inside > 0, "no limit passed inside a frame before a hit");
}

/// Pressed again while it waits, it is said once and waits no longer; another Delivery's looks for a
/// gap of its own.
#[test]
fn presses_in_a_row_run_once_for_each_delivery() {
    let other = || SchedulerCommand::SendAll(DeviceId(91));
    // Just before a sixteenth's hits, so both wait for them.
    let pressed = SIXTEENTH * 4 - MS(3);
    let mut sim = playing(&sixteenths());
    for (n, press) in [send_all(), other(), send_all(), other()]
        .into_iter()
        .enumerate()
    {
        sim.post_at(press, sim.start + pressed + US(100) * n as u32);
    }
    sim.run_until(sim.start + pressed + MS(60));
    let posted: Vec<_> = sim.log.iter().map(|c| c.posted - sim.start).collect();
    assert_eq!(posted, [pressed, pressed + US(100)]);
    let latest = sim
        .sent
        .iter()
        .filter(|hit| hit.due >= sim.start + SIXTEENTH);
    let latest = latest.map(|hit| hit.at - hit.due).max().unwrap();
    assert!(latest <= BESIDE, "{latest:?}");
    // Once it has run, a press is a new one.
    let again = sim.now - sim.start;
    sim.send(send_all());
    sim.run_until(sim.start + again + MS(60));
    assert_eq!(sim.log.len(), 3);
}

/// What track 11's knob said from `from` on, with a Send All pressed at 200 ms over dense hits and
/// `then` posted 5 ms after it.
fn said(then: Make) -> Vec<f32> {
    let mut tracks = vec![clip_track(1, A, 0.0, 3840, &dense())];
    tracks.extend(every_frame_levels().take(1));
    let output = &mut tracks[1].probe_mut().level_output;
    (output.address, output.send_mode) = ("/knob".into(), SendMode::Continuous);
    let mut project = project(240.0, &[A], tracks);
    let delivery = DeviceKind::Delivery(DeliveryDevice::default());
    project.main.devices.push(Device::new(DELIVERY, delivery));
    let sim = Sim::new(project, MS(20), MS(4)).on_the_wire();
    let mut sim = sim.launched();
    let before = knob_to(&sim, 0.3);
    sim.post_at(before, sim.start + MS(50));
    sim.run_until(sim.start + MS(150));
    let (pressed, then_at) = (MS(200), MS(205));
    let then = then(&sim);
    sim.post_at(send_all(), sim.start + pressed);
    sim.post_at(then, sim.start + then_at);
    sim.run_until(sim.start + MS(400));
    assert!(applied(&sim, then_at).applied < applied(&sim, pressed).applied);
    let from = pressed.as_nanos() as i128;
    let sent = sim.datagrams.iter().filter(|d| d.at >= from);
    sent.filter_map(|d| match rosc::decoder::decode_udp(&d.bytes).unwrap().1 {
        OscPacket::Message(m) if m.addr.ends_with("/knob") => m.args[0].clone().float(),
        _ => None,
    })
    .collect()
}

#[test]
fn a_send_all_says_what_stands_once_others_have_passed_it() {
    // The knob's own message, and Send All's: the old value never goes again.
    assert_eq!(said(|sim| knob_to(sim, 0.8)), [0.8, 0.8]);
    assert_eq!(said(stop), [0.3]);
    assert_eq!(
        said(|sim| {
            let mut project = current(sim);
            project.main.devices.clear();
            SchedulerCommand::UpdateProject(project)
        }),
        [0.0f32; 0],
        "its Delivery has gone"
    );
    assert_eq!(
        said(|sim| {
            let mut project = current(sim);
            project.tracks.remove(1);
            SchedulerCommand::UpdateProject(project)
        }),
        [0.0f32; 0],
        "what it remembered has gone"
    );
}
