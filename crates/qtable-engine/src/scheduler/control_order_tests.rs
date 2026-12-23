//! Where a control's own message stands among the hits, on the simulated worker (`cluster_sim`):
//! ahead of the lines of the hit that wrote it, on an output that sends on time or late, whatever
//! the pass was doing when they fell due (decided 2026-12-22). The clock moves inside each pass
//! here, so a deadline can fall between its look at the controls and its look at the hits.
use super::carry_sim_tests::{CLIPS, set};
use super::cluster_sim::*;
use super::*;
use crate::model::*;

/// One beat at 120 BPM.
const BEAT: u64 = 500;
const DRIFT: Duration = Duration::from_micros(4);
const COUNT: &str = "/old {surface.cue}\nsurface.cue += 1\n/new {surface.cue}";

/// `p` playing, its clock moving inside each pass, and what its receivers get kept.
fn playing(p: Project, lead: Duration, tweak: impl FnOnce(&mut Sim)) -> Sim {
    let mut sim = Sim::new(p, MS(20), lead);
    sim.drift = DRIFT;
    sim.record_sends = true;
    sim.record_values = true;
    tweak(&mut sim);
    sim.launched()
}

/// What `output`'s receiver got, in order, without the Surface's own Path (`/0`, its box).
fn wire(sim: &Sim, output: TrackId) -> Vec<String> {
    let to = sim.wire.iter().filter(|(to, ..)| *to == output);
    let text = |(_, address, value): &(TrackId, String, f32)| {
        let address = address.strip_prefix("/0").unwrap_or(address);
        format!("{address} {}", (value * 100.0).round() / 100.0)
    };
    to.map(text).collect()
}

/// The hits on `output` that the setter's lane sends, with how late each went.
fn lateness(sim: &Sim, output: TrackId) -> Vec<Duration> {
    let hits = sim.sent.iter().filter(|sent| sent.output == output);
    hits.map(|sent| sent.at.saturating_duration_since(sent.due))
        .collect()
}

/// A setter's hit, beat after beat: the control's message, then the lines, above the setter and
/// below it.
#[test]
fn a_written_controls_message_goes_before_the_lines_of_its_hit() {
    for late in [0.0, 100.0, 700.0] {
        for bundle in [false, true] {
            let mut p = set(&[COUNT], late);
            for output in &mut p.outputs {
                output.output.as_mut().unwrap().stage.bundle = bundle;
            }
            let mut sim = playing(p, Duration::ZERO, |_| {});
            sim.run_until(sim.start + MS(4 * BEAT + late as u64 - 5));
            for output in [A, B] {
                let sent = wire(&sim, output);
                // All but what Play sends again; there a late output's Cue has its first write in it.
                let hits = sent
                    .iter()
                    .filter(|line| *line != "/cue 0" && !line.starts_with("/level"))
                    .take(12);
                let expected = (1..=4).flat_map(|n| {
                    [
                        format!("/cue {n}"),
                        format!("/old {}", n - 1),
                        format!("/new {n}"),
                    ]
                });
                assert!(
                    hits.eq(expected.collect::<Vec<_>>().iter()),
                    "{late} ms late, bundle {bundle}, {output:?}: {sent:?}"
                );
            }
        }
    }
}

/// Every control's value goes again at Play, ahead of the first hit.
#[test]
fn the_values_sent_again_at_play_go_before_the_first_hit() {
    for late in [0.0, 100.0] {
        let mut sim = playing(set(&["/go 1.0"], late), Duration::ZERO, |_| {});
        sim.run_until(sim.start + MS(BEAT + late as u64 - 5));
        for output in [A, B] {
            let sent = wire(&sim, output);
            assert_eq!(
                sent[..3],
                ["/cue 0", "/level 0.2", "/go 1"],
                "{late} ms late"
            );
        }
    }
}

/// Track 1's setter clip on B alone, `late` ms after its beat, with an envelope's 16 messages a
/// frame going to A, and hits to C at the instant B's fall due.
fn beside_a_frame(late: f64) -> Project {
    let mut p = set(&[COUNT], late);
    p.tracks[0].route = Route::single(B);
    p.tracks.push(ramp_track(3840));
    p.outputs.push({
        let mut output = p.outputs[0].clone();
        (output.id, output.name) = (C, "C".into());
        output
    });
    p.tracks.push(clip_track(9, C, late, 960, &[0]));
    adopt_built(&mut p);
    p.validate().unwrap();
    p
}

const C: TrackId = TrackId(1003);

/// The hits fall due while another output's frame is part-way out. The control's message still goes
/// first, the lines wait for that one message and not for the rest of the frame, and a third
/// output's hit doesn't wait for it.
#[test]
fn a_frame_part_way_out_on_another_output_changes_nothing() {
    let packet = US(200);
    for late in [0.0, 100.0] {
        // A tick 1.5 ms before B's second beat, so the frame's 3.2 ms run past it.
        let due = MS(BEAT + late as u64);
        let mut sim = playing(beside_a_frame(late), lead_for(due - US(1500)), |sim| {
            (sim.resumable, sim.live_timing) = (true, true);
            sim.frame_packet = packet;
        });
        sim.run_until(sim.start + due + MS(20));
        let at = sim.start + due;
        let frame = sim
            .frames
            .iter()
            .find(|f| f.output == A && f.start < at && at < f.end);
        let frame = frame.expect("a frame part-way out as the hits fall due");
        let sent = wire(&sim, B);
        let from = sent.iter().position(|line| line == "/cue 2");
        let from = from.unwrap_or_else(|| panic!("{late} ms late: {sent:?}"));
        assert_eq!(
            sent[from..],
            ["/cue 2", "/old 1", "/new 2"],
            "{late} ms late"
        );
        let went = |output| {
            let hit = sim
                .sent
                .iter()
                .find(|s| s.output == output && within(s.due, at, US(5)));
            hit.unwrap().at
        };
        assert!(
            went(B) < frame.end,
            "{late} ms late: behind the whole frame"
        );
        // The packet under way, the control's message, C's hit, and the passes between.
        let most = packet * 2 + DATAGRAM + PASS * 6;
        assert!(went(B) - at < most, "{late} ms late: {:?}", went(B) - at);
        let most = packet + DATAGRAM + PASS * 4;
        assert!(went(C) - at < most, "{late} ms late, C: {:?}", went(C) - at);
    }
}

/// A Triggers row pressed as a clip's setter falls due: the clip goes first, and the row's write is
/// stamped after it, later than the press. On a late output the control's message is still ahead
/// of the row's lines, which go on their own time.
#[test]
fn a_pressed_rows_lines_follow_its_controls_message() {
    for late in [0.0, 100.0] {
        let mut p = set(&["surface.cue += 1"], late);
        let mut list = TriggersDevice::default();
        let key = list.fresh_key();
        let row = "surface.cue += 10\n/row {surface.cue}";
        list.entries
            .push(TriggerRow::parse(key.clone(), "", row).unwrap());
        let device = DeviceId(90);
        p.tracks[0]
            .devices
            .push(Device::new(device, DeviceKind::Triggers(list)));
        p.validate().unwrap();
        let mut sim = playing(p, Duration::ZERO, |_| {});
        let pressed = sim.start + MS(BEAT) - US(1500);
        let fire = SchedulerCommand::FireEvent(CLIPS, EventRef { device, key });
        sim.run_until(pressed - MS(5));
        sim.post_at(fire, pressed);
        sim.run_until(sim.start + MS(BEAT + late as u64 + 20));
        for output in [A, B] {
            let sent = wire(&sim, output);
            let row = sent.iter().position(|line| line == "/row 12").unwrap();
            let control = sent.iter().position(|line| line == "/cue 12");
            assert!(
                control.is_some_and(|at| at < row),
                "{late} ms late: {sent:?}"
            );
        }
        // No later for it on the late output than one datagram.
        if late > 0.0 {
            let shot = sim.sent.iter().find(|s| s.manual && s.output == B).unwrap();
            assert!(shot.at - shot.due < DATAGRAM * 2 + PASS * 4, "{shot:?}");
        }
    }
}

/// A Budget with room for one message, and a hit that writes two controls: one control's
/// message goes ahead, the other waits for the frames, and the lines go on time.
#[test]
fn a_budget_holds_a_controls_message_and_not_the_lines() {
    let lane = "surface.level = 1 - surface.level\nsurface.cue += 1\n/new {surface.cue}";
    let mut p = set(&[lane], 100.0);
    let stage = &mut p.outputs[1].output.as_mut().unwrap().stage;
    (stage.budget_on, stage.budget) = (true, 10);
    let mut sim = playing(p, Duration::ZERO, |_| {});
    sim.run_until(sim.start + MS(2 * BEAT + 50));
    let sent = wire(&sim, B);
    let from = sent.iter().position(|line| line == "/new 1").unwrap() + 1;
    let beat = &sent[from..];
    let lines = beat.iter().position(|line| line == "/new 2");
    assert_eq!((beat.len(), lines), (3, Some(1)), "{sent:?}");
    let controls = [&beat[0], &beat[2]];
    for control in ["/cue 2", "/level 0.2"] {
        assert!(controls.iter().any(|sent| *sent == control), "{sent:?}");
    }
    let late = lateness(&sim, B);
    assert!(late[1] < DATAGRAM * 2 + PASS * 4, "{late:?}");
}

/// Run to `until`, failing where the clock stands still: a hit asking for ever for a message that
/// never goes.
fn run_moving(sim: &mut Sim, until: Instant) {
    let mut still = 0;
    while sim.now < until {
        let before = sim.now;
        sim.pass();
        still = if sim.now == before { still + 1 } else { 0 };
        let at = sim.now.saturating_duration_since(sim.start);
        assert!(still < 100, "stuck at {at:?}");
    }
}

/// The lines of the hits `output` was sent, and the most any was late.
fn lines_and_latest(sim: &Sim, output: TrackId) -> (Vec<String>, Duration) {
    let mut lines = wire(sim, output);
    lines.retain(|line| line.starts_with("/new"));
    (lines, lateness(sim, output).into_iter().max().unwrap())
}

/// The most a hit is late behind a plan and the datagrams due with it: far less than a frame, which
/// is what it would wait for with its control's message.
const PROMPT: Duration = Duration::from_millis(1);

/// Each beat writes a change under the control's Threshold: the lines go on time and the control's
/// message follows when it settles.
#[test]
fn a_threshold_holds_a_controls_message_and_not_the_lines() {
    for late in [0.0, 100.0] {
        for resumable in [false, true] {
            let mut p = set(&["surface.cue += 0.3\n/new {surface.cue}"], late);
            let definition = p.definitions.entry_mut(DefinitionId(1)).unwrap();
            definition.make_mut().parameters[0].fields[0].threshold = 1.0;
            p.validate().unwrap();
            let mut sim = playing(p, Duration::ZERO, |sim| sim.resumable = resumable);
            let until = sim.start + MS(3 * BEAT + late as u64 - 5);
            run_moving(&mut sim, until);
            for output in [A, B] {
                let sent = wire(&sim, output);
                let from = sent.iter().position(|line| line == "/new 0.6");
                let from = from.unwrap_or_else(|| panic!("{late} ms late: {sent:?}"));
                let expected = ["/new 0.6", "/cue 0.6", "/new 0.9", "/cue 0.9"];
                assert_eq!(sent[from..from + 4], expected, "{late} ms late, {output:?}");
                let (_, latest) = lines_and_latest(&sim, output);
                assert!(latest < PROMPT, "{late} ms late, {output:?}: {latest:?}");
            }
        }
    }
}

/// The hit writes a control of a device that is off at the beat: its message is dropped, and the
/// lines go on time.
#[test]
fn a_device_off_at_the_beat_drops_the_controls_message_and_not_the_lines() {
    for late in [0.0, 100.0] {
        for resumable in [false, true] {
            let mut p = set(&["surface.cue += 1\n/new {surface.cue}"], late);
            p.tracks[0].device_mut(DeviceId(1)).unwrap().active = false;
            let mut sim = playing(p, Duration::ZERO, |sim| sim.resumable = resumable);
            let until = sim.start + MS(3 * BEAT + late as u64 - 5);
            run_moving(&mut sim, until);
            for output in [A, B] {
                let sent = wire(&sim, output);
                let (lines, latest) = lines_and_latest(&sim, output);
                assert_eq!(lines[..3], ["/new 1", "/new 2", "/new 3"], "{late} ms late");
                assert_eq!(sent, lines, "{late} ms late: only the lines");
                assert!(latest < PROMPT, "{late} ms late, {output:?}: {latest:?}");
            }
        }
    }
}

/// A late output's address goes, or the output does, while a hit waits: before its control's
/// message is built, or built and not yet sent. The hits left go on their own time, and the other
/// output hears no difference.
#[test]
fn a_hit_waiting_on_an_output_that_goes_is_not_held() {
    const LATE: u64 = 100;
    for removed in [false, true] {
        for built in [false, true] {
            let what = format!("removed {removed}, message built {built}");
            let p = set(&[COUNT], LATE as f64);
            let mut sim = playing(p, Duration::ZERO, |sim| {
                (sim.resumable, sim.live_timing) = (true, true);
            });
            let due = sim.start + MS(BEAT + LATE);
            run_moving(&mut sim, due - MS(20));
            if built {
                while !sim.stages.sending_to(B) {
                    assert!(sim.now < due + MS(1), "{what}: no message built");
                    sim.pass();
                }
            }
            let mut p = (*sim.planner.project).clone();
            if removed {
                p.tracks[0].route = Route::single(A);
                p.outputs.retain(|output| output.id != B);
            } else {
                // No address of the socket's family, so it stays unresolved.
                p.outputs[1].destination_mut().unwrap().host = "::1".into();
            }
            p.validate().unwrap();
            sim.command(SchedulerCommand::UpdateProject(p));
            let until = sim.start + MS(3 * BEAT - 5);
            run_moving(&mut sim, until);
            assert!(!sim.stages.sending(), "{what}");
            let (lines, _) = lines_and_latest(&sim, A);
            assert_eq!(lines, ["/new 1", "/new 2", "/new 3"], "{what}");
            let (lines, latest) = lines_and_latest(&sim, B);
            let expected: &[&str] = if removed {
                &["/new 1"]
            } else {
                &["/new 1", "/new 2", "/new 3"]
            };
            assert_eq!(lines, expected, "{what}");
            assert!(latest < PROMPT, "{what}: {latest:?}");
        }
    }
}

/// An early output sends its lines ahead of the beat, and the control's message on it.
#[test]
fn an_early_output_still_sends_the_controls_message_on_the_beat() {
    let mut sim = playing(set(&[COUNT], -100.0), Duration::ZERO, |_| {});
    sim.run_until(sim.start + MS(2 * BEAT - 5));
    let sent = wire(&sim, B);
    let from = sent.iter().position(|line| line == "/old 1").unwrap();
    assert_eq!(sent[from..from + 3], ["/old 1", "/new 2", "/cue 2"]);
}

/// A frame due just before the beat waits for the hits, and goes after them. It sends nothing old
/// for a control written in between.
#[test]
fn a_frame_held_back_past_the_beat_sends_no_value_from_before_it() {
    for late in [0.0, 100.0] {
        let mut p = set(&[COUNT], late);
        // Something for every frame to send.
        let mut ramp = ramp_track(3840);
        ramp.route = Route::Outputs(vec![A, B]);
        p.tracks.push(ramp);
        adopt_built(&mut p);
        p.validate().unwrap();
        for before in [US(300), US(900), MS(2)] {
            let due = MS(BEAT + late as u64);
            let mut sim = playing(p.clone(), lead_for(due - before), |sim| {
                (sim.resumable, sim.live_timing) = (true, true);
            });
            sim.run_until(sim.start + due + MS(100));
            for output in [A, B] {
                let cue = wire(&sim, output);
                let cue: Vec<_> = cue
                    .iter()
                    .filter(|l| l.starts_with("/cue") && *l != "/cue 0")
                    .collect();
                assert_eq!(cue, ["/cue 1", "/cue 2"], "{late} ms late, {before:?}");
            }
        }
    }
}

/// A hand moves another control just before the beat, and the frame that carries it is held back
/// for the hits: it goes after them with the hand's value, and nothing old for the control the hit
/// wrote.
#[test]
fn a_hands_move_held_back_past_the_beat_brings_no_old_value_with_it() {
    for late in [0.0, 100.0] {
        for before in [US(300), US(900)] {
            let due = MS(BEAT + late as u64);
            let p = set(&[COUNT], late);
            let mut sim = playing(p, lead_for(due - before), |sim| {
                (sim.resumable, sim.live_timing) = (true, true);
            });
            sim.run_until(sim.start + due - MS(12) - MS(late as u64));
            let mut p = (*sim.planner.project).clone();
            let level = ParameterRef {
                track: CLIPS,
                device: DeviceRef::Chain(DeviceId(1)),
                key: ParameterKey("level".into()),
            };
            let values = vec![(FieldKey("v".into()), 0.7)];
            let edit = crate::edit::ProjectEdit::SetParameter {
                target: level.clone(),
                values,
            };
            crate::edit::apply(&mut p, edit).unwrap();
            let field = FieldRef {
                parameter: level,
                field: FieldKey("v".into()),
            };
            let edit = crate::ingress::ValueEdit::for_test(p, vec![field]);
            let moved = sim.start + due - before - MS(3) - MS(late as u64);
            sim.post_at(SchedulerCommand::UpdateParameters(edit), moved);
            sim.run_until(sim.start + due + MS(100));
            for output in [A, B] {
                let sent = wire(&sim, output);
                let cue = sent
                    .iter()
                    .filter(|l| l.starts_with("/cue") && *l != "/cue 0");
                let cue: Vec<_> = cue.collect();
                assert_eq!(
                    cue,
                    ["/cue 1", "/cue 2"],
                    "{late}, {before:?}, {output:?}: {sent:?}"
                );
                assert!(sent.contains(&"/level 0.7".into()), "{sent:?}");
            }
        }
    }
}
