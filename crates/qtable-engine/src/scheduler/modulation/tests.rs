//! An LFO on the simulated worker. Where nothing else is said the set plays at 120 BPM in 4/4, so a bar
//! lasts two seconds, and the LFO moves a Level that stands at 0.5 by 0.25 either way, one turn a bar.
use std::f64::consts::TAU;

use super::super::cluster_sim::*;
use super::super::*;
use super::*;
use crate::edit::{self, ModulationEdit, ProjectEdit};

const CLIPS: TrackId = TrackId(1);
/// How late B is.
const LATE: u64 = 40;

fn number(key: &str) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track: CLIPS,
            device: DeviceRef::Chain(DeviceId(1)),
            key: ParameterKey(key.into()),
        },
        field: FieldKey("value".into()),
    }
}

/// A track that sends to A and to B, with two empty clips a bar long. Its Surface has a Level from 0 to 1
/// and a Count of whole numbers from 0 to 8. The LFO on Level comes after it.
fn set(change: impl FnOnce(&mut LfoDevice)) -> Project {
    let mut track = clip_track(1, A, 0.0, 3840, &[]);
    edit_built(1, |definition| {
        let entries = [
            ("level", FieldType::Float, 1.0),
            ("count", FieldType::Int, 8.0),
        ];
        definition.parameters = entries
            .map(|(key, kind, most)| ParameterDef {
                key: EntryKey(key.into()),
                name: String::new(),
                path: OscAddress::Relative(format!("/{key}")),
                send_mode: SendMode::Continuous,
                fields: vec![FieldDef {
                    range: Some([0.0, most]),
                    ..FieldDef::new(FieldKey("value".into()), kind, true)
                }],
                description: String::new(),
                source: None,
            })
            .into();
    });
    track.route = Route::Outputs(vec![A, B]);
    let mut second = track.slots[0].clone();
    second.clip.as_mut().unwrap().id = ClipId(2);
    track.slots.push(second);
    let mut p = project(120.0, &[A, B], vec![track]);
    p.scenes.push(Scene {
        id: SceneId(2),
        ..p.scenes[0].clone()
    });
    p.outputs[1].delay_ms = LATE as f64;
    p.global_quantisation = GlobalQuantisation::None;
    let level = number("level");
    p.set_parameter_values(&level.parameter, vec![(level.field.clone(), 0.5)])
        .unwrap();
    apply(
        &mut p,
        ProjectEdit::AddModulator {
            target: level,
            kind: NewDevice::Lfo,
        },
    );
    change(lfo_mut(&mut p));
    p.validate().unwrap();
    p
}

#[track_caller]
fn apply(p: &mut Project, change: ProjectEdit) {
    edit::apply(p, change).unwrap();
}

fn lfo_id(p: &Project) -> DeviceId {
    p.modulators().next().unwrap().1.id
}

fn lfo_mut(p: &mut Project) -> &mut LfoDevice {
    let id = lfo_id(p);
    match &mut p.device_mut(id).unwrap().kind {
        DeviceKind::Lfo(lfo) => lfo,
        _ => panic!(),
    }
}

fn own(p: &Project, key: &str) -> FieldRef {
    let field = if key == DEVICE_ON {
        DEVICE_ON_FIELD
    } else {
        "value"
    };
    FieldRef {
        parameter: ParameterRef {
            track: CLIPS,
            device: DeviceRef::Chain(lfo_id(p)),
            key: ParameterKey(key.into()),
        },
        field: FieldKey(field.into()),
    }
}

fn played(p: &Project) -> Sim {
    Sim::new(p.clone(), MS(20), MS(3)).launched()
}

fn project_of(sim: &Sim) -> Project {
    (*sim.planner.project).clone()
}

/// The set as `change` leaves it, sent as an edit is.
fn edited(sim: &mut Sim, change: impl FnOnce(&mut Project)) {
    let mut p = project_of(sim);
    change(&mut p);
    sim.command(SchedulerCommand::UpdateProject(p));
}

fn turned(sim: &mut Sim, field: &FieldRef, value: f64) {
    let mut p = project_of(sim);
    p.set_parameter_values(&field.parameter, vec![(field.field.clone(), value)])
        .unwrap();
    let edit = crate::ingress::ValueEdit::for_test(p, vec![field.clone()]);
    sim.command(SchedulerCommand::UpdateParameters(edit));
}

/// Where a moved number stands `at` ms after the start.
fn at(sim: &Sim, key: &str, at: f64) -> f64 {
    let after = Duration::from_secs_f64(at.abs() / 1000.0);
    let at = if at < 0.0 {
        sim.start - after
    } else {
        sim.start + after
    };
    let mut out = Vec::new();
    sim.stages.values().read(&[number(key)], at, &mut out);
    out[0].unwrap()
}

fn level(sim: &Sim, ms: f64) -> f64 {
    at(sim, "level", ms)
}

fn now(sim: &Sim) -> f64 {
    (sim.now - sim.start).as_secs_f64() * 1000.0
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

/// Level `turns` into the default wave.
fn sine(turns: f64) -> f64 {
    0.5 + 0.25 * (turns * TAU).sin()
}

#[test]
fn a_wave_in_clip_time_starts_at_each_launch() {
    let mut sim = played(&set(|_| {}));
    for ms in [0.0, 250.0, 500.0, 1500.0, 1999.0] {
        near(level(&sim, ms), sine(ms / 2000.0));
    }
    sim.run_until(sim.start + MS(700));
    sim.command(SchedulerCommand::Launch(CLIPS, 1));
    let launch = sim
        .planner
        .voices
        .iter()
        .map(|voice| voice.launch)
        .max()
        .unwrap();
    let launch = sim.clock.instant_at(launch).unwrap() - sim.start;
    let launch = launch.as_secs_f64() * 1000.0;
    assert!((699.0..702.0).contains(&launch), "{launch}");
    // From the command on, which finds the launch on the tick before it.
    let command = now(&sim).max(launch);
    near(level(&sim, command), sine((command - launch) / 2000.0));
    near(level(&sim, launch + 500.0), 0.75);
    // It runs on after the clip has stopped, from the same launch.
    sim.run_until(sim.start + MS(1000));
    sim.command(SchedulerCommand::StopTrack(CLIPS));
    sim.run_until(sim.start + MS(1500));
    edited(&mut sim, |p| p.tracks[0].name.push('x'));
    near(level(&sim, launch + 1500.0), 0.25);
}

/// A launch is known before its beat, so a send worked out early has the new wave from the instant on.
#[test]
fn a_launch_that_waits_starts_the_wave_on_its_beat() {
    let mut p = set(|lfo| lfo.rate = LfoRate::TwoBars);
    p.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Bars(1));
    let mut sim = played(&p);
    sim.run_until(sim.start + MS(700));
    sim.command(SchedulerCommand::Launch(CLIPS, 1));
    for ms in [700.0, 1000.0, 1999.0] {
        near(level(&sim, ms), sine(ms / 4000.0));
    }
    for ms in [2000.0, 2001.0, 2500.0] {
        near(level(&sim, ms), sine((ms - 2000.0) / 4000.0));
    }
}

/// Nothing on the track is driven by a lane, so only the wave needs the launch.
#[test]
fn a_follow_action_starts_the_wave_again_on_a_track_with_no_lane() {
    let mut p = set(|lfo| lfo.rate = LfoRate::TwoBars);
    p.follow_actions_enabled = true;
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    assert!(clip.lanes.is_empty());
    clip.follow_actions.actions.enabled = true;
    clip.follow_actions.actions.action_a = FollowAction::PlayAgain;
    clip.follow_actions.linked = false;
    clip.follow_actions.time = BeatTime(3840);
    let mut sim = played(&p);
    for bar in 1..4 {
        let start = 2000.0 * f64::from(bar);
        sim.run_until(sim.start + MS(start as u64 + 100));
        for ms in [0.0, 1.0, 500.0] {
            near(level(&sim, start + ms), sine(ms / 4000.0));
        }
    }
}

#[test]
fn set_time_counts_from_the_first_bar_whatever_is_launched() {
    let mut sim = played(&set(|lfo| {
        lfo.sync = LfoSync::Set;
        lfo.phase = 90.0;
    }));
    near(level(&sim, 0.0), 0.75);
    sim.run_until(sim.start + MS(700));
    sim.command(SchedulerCommand::Launch(CLIPS, 1));
    for ms in [700.0, 900.0, 2400.0] {
        near(level(&sim, ms), sine(ms / 2000.0 + 0.25));
    }
    // In beats, whatever they last.
    sim.run_until(sim.start + MS(1000));
    let mut p = project_of(&sim);
    p.tempo = Tempo::new(60.0).unwrap();
    sim.command(SchedulerCommand::SetTempo(p.tempo));
    let changed = now(&sim);
    let turns = changed / 2000.0 + 0.25;
    assert!((level(&sim, changed + 1000.0) - sine(turns + 0.25)).abs() < 1e-3);
}

/// Seconds, whatever the tempo; and a hand on the rate turns the wave from where it is.
#[test]
fn free_time_keeps_its_place_when_its_rate_is_turned() {
    let mut sim = played(&set(|lfo| lfo.sync = LfoSync::Free));
    near(level(&sim, 250.0), 0.75);
    sim.run_until(sim.start + MS(300));
    sim.command(SchedulerCommand::SetTempo(Tempo::new(173.0).unwrap()));
    sim.command(SchedulerCommand::Launch(CLIPS, 1));
    near(level(&sim, 600.0), sine(0.6));
    sim.run_until(sim.start + MS(600));
    let rate = own(&sim.planner.project, "free-rate");
    let turn = now(&sim);
    let before = level(&sim, turn);
    turned(&mut sim, &rate, 2.0);
    near(level(&sim, turn), before);
    near(level(&sim, turn + 100.0), sine(turn / 1000.0 + 0.2));
    // A sync later on loses none of it.
    sim.run_until(sim.start + MS(800));
    edited(&mut sim, |p| p.tracks[0].name.push('x'));
    near(level(&sim, turn + 300.0), sine(turn / 1000.0 + 0.6));
}

/// One stream, shifted: each frame has what the wave gives at its own time, less the output's delay.
#[test]
fn two_outputs_send_the_same_wave_each_in_its_own_time() {
    for sync in LfoSync::ALL {
        let mut sim = Sim::new(set(|lfo| lfo.sync = sync), MS(20), MS(3));
        sim.record_values = true;
        let mut sim = sim.launched();
        sim.run_until(sim.start + MS(1500));
        let turn = if sync == LfoSync::Free {
            1000.0
        } else {
            2000.0
        };
        let mut heard = [0; 2];
        for (frame, values) in sim.frames.iter().zip(&sim.values) {
            let late = if frame.output == B { LATE } else { 0 } as f64;
            let Some(due) = frame.tick.checked_duration_since(sim.start) else {
                continue;
            };
            let musical = due.as_secs_f64() * 1000.0 - late;
            for (_, value) in values.iter().filter(|(to, _)| to.ends_with("/level")) {
                if musical < 0.0 {
                    continue;
                }
                let wave = sine(musical / turn);
                assert!(
                    (f64::from(*value) - wave).abs() < 1e-4,
                    "{sync:?} {musical}: {value} {wave}"
                );
                heard[usize::from(frame.output == B)] += 1;
            }
        }
        assert!(heard.iter().all(|&count| count > 60), "{sync:?}: {heard:?}");
    }
}

/// What each number is at first, and what it becomes.
fn turns() -> [(&'static str, f64, f64); 5] {
    [
        (DEVICE_ON, 1.0, 0.0),
        ("wave", 0.0, 4.0),
        ("rate", 3.0, 5.0),
        ("phase", 0.0, 90.0),
        ("depth-1", 0.25, -0.5),
    ]
}

/// The set with the LFO's `key` stored at `value`.
fn stored(key: &str, value: f64) -> Project {
    let mut p = set(|_| {});
    let field = own(&p, key);
    p.set_parameter_values(&field.parameter, vec![(field.field, value)])
        .unwrap();
    p
}

#[test]
fn a_hand_on_any_number_of_an_lfo_is_heard_at_once() {
    for (key, old, new) in turns() {
        let mut sim = played(&stored(key, old));
        let as_new = played(&stored(key, new));
        sim.run_until(sim.start + MS(330));
        let (field, ms) = (own(&sim.planner.project, key), now(&sim));
        let was = level(&sim, ms);
        turned(&mut sim, &field, new);
        let is = level(&sim, ms);
        near(is, level(&as_new, ms));
        assert!((was - is).abs() > 0.01, "{key} says nothing");
        // Nor does it wait for the next change of anything: a frame is due.
        let next = sim
            .stages
            .values()
            .next_frame(&number("level").parameter, sim.now, 0.0);
        assert!(key == DEVICE_ON || next.is_some(), "{key}");
    }
}

#[test]
fn a_lane_on_any_number_of_an_lfo_is_heard_on_its_tick() {
    for (key, old, new) in turns() {
        let mut p = stored(key, old);
        let field = own(&p, key);
        let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            target: ArgumentRef {
                device: field.parameter.device,
                parameter: field.parameter.key.clone(),
                field: field.field.clone(),
            },
            // The step falls 325 ms in.
            points: [(0, old), (624, old), (624, new)]
                .map(|(at, value)| Breakpoint::new(BeatTime(at), value))
                .into(),
            region: None,
        }));
        p.validate().unwrap();
        let sim = played(&p);
        let (as_old, as_new) = (played(&stored(key, old)), played(&stored(key, new)));
        near(level(&sim, 324.0), level(&as_old, 324.0));
        near(level(&sim, 326.0), level(&as_new, 326.0));
        assert!(
            (level(&sim, 324.0) - level(&sim, 326.0)).abs() > 0.01,
            "{key}"
        );
    }
}

/// What a message's line writes is heard as a hand is, by a read of its own time.
#[test]
fn a_write_to_any_number_of_an_lfo_is_heard_at_its_instant() {
    for (key, old, new) in turns() {
        let mut sim = played(&stored(key, old));
        let as_new = played(&stored(key, new));
        sim.run_until(sim.start + MS(330));
        let (field, written, ms) = (own(&sim.planner.project, key), sim.now, now(&sim));
        let before = level(&sim, ms - 5.0);
        // A set names what its lines may write as it is synced.
        let targets = Arc::from([field.clone()]);
        sim.stages
            .write(written, |values, _| values.set_targets(&targets));
        (sim.stages).sync_automation(&sim.planner, &sim.clock, written);
        sim.stages.write(written, |values, at| {
            assert!(values.write(&field, new, at));
        });
        near(level(&sim, ms + 1.0), level(&as_new, ms + 1.0));
        near(level(&sim, ms - 5.0), before);
    }
}

/// Decided 2026-12-31: a control joined to a modulator while the transport is stopped doesn't move until
/// it starts.
#[test]
fn a_stop_holds_what_moved_and_nothing_new_moves_until_play() {
    let p = set(|_| {});
    // Before the first Play.
    let mut sim = Sim::new(p, MS(20), MS(3));
    near(level(&sim, -50.0), 0.5);
    sim = sim.launched();
    sim.run_until(sim.start + MS(500));
    sim.command(SchedulerCommand::Stop);
    let ms = now(&sim);
    let held = level(&sim, ms);
    assert!((held - 0.75).abs() < 1e-3, "{held}");
    let later = |sim: &mut Sim| {
        sim.run_until(sim.now + MS(100));
        now(sim)
    };
    let ms = later(&mut sim);
    near(level(&sim, ms), held);
    // Its Phase, turned, moves nothing yet; nor does an edit that changes nothing here.
    let phase = own(&sim.planner.project, "phase");
    turned(&mut sim, &phase, 180.0);
    edited(&mut sim, |p| p.tracks[0].name.push('x'));
    let ms = later(&mut sim);
    near(level(&sim, ms), held);
    // A hand moves the control under what is held.
    turned(&mut sim, &number("level"), 0.4);
    near(level(&sim, now(&sim)), held - 0.1);
    turned(&mut sim, &number("level"), 0.5);
    // A new row, and a new LFO.
    let id = lfo_id(&sim.planner.project);
    let row = ModulationEdit::AddRow(number("count"));
    edited(&mut sim, |p| {
        lfo_mut(p).phase = 90.0;
        apply(
            p,
            ProjectEdit::EditModulation {
                device: id,
                edit: row,
            },
        );
        let target = number("level");
        apply(
            p,
            ProjectEdit::AddModulator {
                target,
                kind: NewDevice::Lfo,
            },
        );
    });
    let ms = later(&mut sim);
    near(level(&sim, ms), held);
    near(at(&sim, "count", ms), 0.0);
    // Play starts all of them, from the top.
    sim.command(SchedulerCommand::Play);
    let start = now(&sim);
    assert!((level(&sim, start + 1.0) - 0.75).abs() < 0.01);
    near(at(&sim, "count", start + 1.0), 2.0);
}

#[test]
fn what_is_switched_off_or_deleted_while_stopped_lets_go_for_good() {
    let stopped = || {
        let mut sim = played(&set(|_| {}));
        sim.run_until(sim.start + MS(500));
        sim.command(SchedulerCommand::Stop);
        assert!(level(&sim, now(&sim)) > 0.74);
        sim
    };
    // The LFO's switch, by a hand and by an edit.
    for by_hand in [true, false] {
        let mut sim = stopped();
        let on = own(&sim.planner.project, DEVICE_ON);
        for (value, name) in [(0.0, "off"), (1.0, "on again")] {
            if by_hand {
                turned(&mut sim, &on, value);
            } else {
                edited(&mut sim, |p| {
                    let id = lfo_id(p);
                    p.device_mut(id).unwrap().active = value > 0.5;
                });
            }
            assert_eq!(level(&sim, now(&sim)), 0.5, "{name}, by hand {by_hand}");
        }
    }
    // One row's switch, the row, and the LFO, each put back.
    let row_off: fn(&mut Project) = |p| lfo_mut(p).rows[0].on = false;
    let row_gone: fn(&mut Project) = |p| lfo_mut(p).rows.clear();
    let lfo_gone: fn(&mut Project) = |p| {
        let devices = vec![lfo_id(p)];
        apply(p, ProjectEdit::RemoveDevices { devices });
    };
    for (name, change) in [("row off", row_off), ("row", row_gone), ("LFO", lfo_gone)] {
        let mut sim = stopped();
        let before = project_of(&sim);
        edited(&mut sim, change);
        assert_eq!(level(&sim, now(&sim)), 0.5, "{name}");
        edited(&mut sim, |p| *p = before);
        assert_eq!(level(&sim, now(&sim)), 0.5, "{name}, put back");
    }
}

/// Off when the transport stopped, on since: nothing until Play.
#[test]
fn what_was_off_at_the_stop_adds_nothing_when_switched_on() {
    let mut p = set(|_| {});
    let id = lfo_id(&p);
    p.device_mut(id).unwrap().active = false;
    let mut sim = played(&p);
    sim.run_until(sim.start + MS(500));
    sim.command(SchedulerCommand::Stop);
    turned(&mut sim, &own(&p, DEVICE_ON), 1.0);
    assert_eq!(level(&sim, now(&sim)), 0.5);
    sim.command(SchedulerCommand::Play);
    let start = now(&sim);
    assert!((level(&sim, start + 500.0) - 0.75).abs() < 0.01);
}

/// What A is sent for `key`, and the frames it took, over the first two seconds.
fn sent(p: &Project, key: &str) -> (Vec<f32>, usize) {
    let mut sim = Sim::new(p.clone(), MS(20), MS(3));
    sim.record_values = true;
    let mut sim = sim.launched();
    sim.run_until(sim.start + MS(1990));
    let frames = sim
        .frames
        .iter()
        .zip(&sim.values)
        .filter(|(frame, _)| frame.output == A);
    let after = frames.filter(|(frame, _)| frame.tick >= sim.start);
    let (mut values, mut count) = (Vec::new(), 0);
    for (_, sent) in after {
        count += 1;
        let own = sent.iter().filter(|(to, _)| to.ends_with(key));
        values.extend(own.map(|(_, value)| *value));
    }
    (values, count)
}

/// 120 frames pass in the time.
#[test]
fn a_square_asks_for_a_frame_at_its_edges_only() {
    let p = set(|lfo| {
        lfo.wave = LfoWave::Square;
        lfo.rate = LfoRate::Quarter;
    });
    let (values, frames) = sent(&p, "/level");
    let edges: Vec<f32> = (0..8)
        .map(|edge| if edge % 2 == 0 { 0.75 } else { 0.25 })
        .collect();
    let from = values.iter().position(|value| *value == 0.75).unwrap();
    assert_eq!(values[from..], edges);
    assert!(frames <= 12, "{frames} frames");
}

#[test]
fn a_number_with_steps_asks_for_a_frame_as_it_changes_only() {
    let mut p = set(|lfo| lfo.rows.clear());
    let device = lfo_id(&p);
    let edit = ModulationEdit::AddRow(number("count"));
    apply(&mut p, ProjectEdit::EditModulation { device, edit });
    let lfo = lfo_mut(&mut p);
    lfo.wave = LfoWave::SawUp;
    lfo.rows[0].polarity = Polarity::OneWay;
    lfo.rows[0].depth = 8.0;
    let (values, frames) = sent(&p, "/count");
    let from = values.iter().position(|value| *value == 1.0).unwrap();
    assert_eq!(values[from..], [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    assert!(frames <= 24, "{frames} frames");
}

/// The control goes back to where the hand has it, and says so.
#[test]
fn a_wave_switched_off_returns_its_control_on_every_output() {
    let mut sim = Sim::new(set(|_| {}), MS(20), MS(3));
    sim.record_values = true;
    let mut sim = sim.launched();
    sim.run_until(sim.start + MS(500));
    let on = own(&sim.planner.project, DEVICE_ON);
    turned(&mut sim, &on, 0.0);
    sim.run_until(sim.start + MS(700));
    for output in [A, B] {
        let mut frames = sim.frames.iter().zip(&sim.values).rev();
        let last = frames.find_map(|(frame, values)| {
            let mut own = values.iter().filter(|(to, _)| to.ends_with("/level"));
            own.next_back()
                .filter(|_| frame.output == output)
                .map(|(_, value)| *value)
        });
        assert_eq!(last, Some(0.5));
    }
}

/// Two on one control add, and the sum stays in its range.
#[test]
fn the_offsets_of_two_lfos_add() {
    let mut p = set(|_| {});
    apply(
        &mut p,
        ProjectEdit::AddModulator {
            target: number("level"),
            kind: NewDevice::Lfo,
        },
    );
    let sim = played(&p);
    near(level(&sim, 250.0), 0.5 + 2.0 * (sine(0.125) - 0.5));
    near(level(&sim, 500.0), 1.0);
}

/// A modulator's own numbers are moved by none, even where a set edited by hand says so.
#[test]
fn a_row_on_another_modulator_moves_nothing() {
    let mut p = set(|_| {});
    let target = own(&p, "depth-1");
    let first = lfo_id(&p);
    apply(
        &mut p,
        ProjectEdit::AddModulator {
            target: number("count"),
            kind: NewDevice::Lfo,
        },
    );
    let other = p.modulators().find(|(_, d)| d.id != first).unwrap().1.id;
    let DeviceKind::Lfo(lfo) = &mut p.device_mut(other).unwrap().kind else {
        panic!()
    };
    lfo.rows[0].target = target.clone();
    let sim = played(&p);
    near(level(&sim, 500.0), 0.75);
    // Nor is it said to stand anywhere else than it does.
    let moved = sim.stages.modulated_values(sim.now);
    assert_eq!(moved.get(&target), None);
    assert!(moved.get(&number("level")).is_some());
}

/// Where the LFO's wave is said to stand `ms` after the start; None where nothing is said of it.
fn place(sim: &Sim, ms: f64) -> Option<f64> {
    let at = sim.start + Duration::from_secs_f64(ms / 1000.0);
    let lfo = lfo_id(&sim.planner.project);
    let places = sim.stages.wave_places(at);
    let own = places.iter().find(|place| place.device == lfo);
    own.map(|place| place.place)
}

/// Its face draws a dot there, so it is the place the rows are worked out from, in every Sync.
#[test]
fn the_wave_stands_where_its_rows_say_it_does() {
    for sync in LfoSync::ALL {
        let mut sim = played(&set(|lfo| {
            lfo.sync = sync;
            lfo.phase = 90.0;
        }));
        sim.run_until(sim.start + MS(700));
        sim.command(SchedulerCommand::Launch(CLIPS, 1));
        sim.run_until(sim.start + MS(900));
        let mut stood = Vec::new();
        for ms in [900.0, 1100.0, 1700.0, 2300.0] {
            let place = place(&sim, ms).unwrap();
            assert!((0.0..1.0).contains(&place), "{sync:?}: {place}");
            near(level(&sim, ms), sine(place));
            stood.push(place);
        }
        assert!(stood.windows(2).all(|two| two[0] != two[1]), "{sync:?}");
    }
    // Set time, from the first bar, with a quarter of a turn of Phase.
    let sim = played(&set(|lfo| {
        lfo.sync = LfoSync::Set;
        lfo.phase = 90.0;
    }));
    near(place(&sim, 500.0).unwrap(), 0.5);
}

#[test]
fn a_stop_holds_the_wave_where_it_stands() {
    for sync in LfoSync::ALL {
        let mut sim = Sim::new(set(|lfo| lfo.sync = sync), MS(20), MS(3));
        assert_eq!(sim.stages.wave_places(sim.now), [], "{sync:?}, not played");
        sim = sim.launched();
        sim.run_until(sim.start + MS(500));
        sim.command(SchedulerCommand::Stop);
        let held = place(&sim, now(&sim)).unwrap();
        let turn = if sync == LfoSync::Free { 1.0 } else { 2.0 };
        assert!((held - 0.5 / turn).abs() < 0.01, "{sync:?}: {held}");
        // Time passes, its Phase is turned, something else is edited, and Stop is pressed again.
        let phase = own(&sim.planner.project, "phase");
        turned(&mut sim, &phase, 180.0);
        edited(&mut sim, |p| p.tracks[0].name.push('x'));
        sim.run_until(sim.now + MS(300));
        assert_eq!(place(&sim, now(&sim)), Some(held), "{sync:?}");
        sim.command(SchedulerCommand::Stop);
        assert_eq!(place(&sim, now(&sim)), Some(held), "{sync:?}");
        sim.command(SchedulerCommand::Play);
        let start = now(&sim);
        assert!((place(&sim, start + 1.0).unwrap() - 0.5).abs() < 0.01);
    }
}

/// One with nothing to move yet shows its wave too, and what it is then given joins that wave.
#[test]
fn an_lfo_with_no_rows_keeps_its_place() {
    let mut sim = played(&set(|lfo| lfo.rows.clear()));
    sim.run_until(sim.start + MS(700));
    sim.command(SchedulerCommand::Launch(CLIPS, 1));
    let launch = sim.planner.voices.iter().map(|voice| voice.launch).max();
    let launch = sim.clock.instant_at(launch.unwrap()).unwrap() - sim.start;
    let launch = launch.as_secs_f64() * 1000.0;
    near(place(&sim, 1200.0).unwrap(), (1200.0 - launch) / 2000.0);
    assert_eq!(sim.stages.modulated_values(sim.now), Default::default());
    // The clip is over before the row comes, so only the LFO remembers the launch.
    sim.run_until(sim.start + MS(1000));
    sim.command(SchedulerCommand::StopTrack(CLIPS));
    sim.run_until(sim.start + MS(1500));
    edited(&mut sim, |p| {
        let device = lfo_id(p);
        let edit = ModulationEdit::AddRow(number("level"));
        apply(p, ProjectEdit::EditModulation { device, edit });
    });
    near(level(&sim, 1700.0), sine((1700.0 - launch) / 2000.0));
}

/// A set with no modulator is told of none, and nothing is set aside for the telling.
#[test]
fn a_set_with_no_lfo_has_no_wave_to_tell_of() {
    let mut p = set(|_| {});
    let devices = vec![lfo_id(&p)];
    apply(&mut p, ProjectEdit::RemoveDevices { devices });
    let mut sim = played(&p);
    for stop in [false, true] {
        if stop {
            sim.command(SchedulerCommand::Stop);
        }
        sim.run_until(sim.now + MS(300));
        assert_eq!(sim.stages.wave_places(sim.now).capacity(), 0);
    }
}

/// `count` numbers from 0 to 1 on one Surface, all moved by one LFO.
fn many(count: usize) -> (Project, Vec<FieldRef>) {
    let mut p = set(|_| {});
    let (_, surface) = p.device(DeviceId(1)).unwrap();
    let id = surface.definition_id().unwrap();
    let definition = p.definitions.get_mut(id).unwrap();
    let level = definition.parameters[0].clone();
    let keys: Vec<_> = (0..count).map(|number| format!("more-{number}")).collect();
    let more = keys.iter().map(|key| ParameterDef {
        key: EntryKey(key.clone()),
        path: OscAddress::Relative(format!("/{key}")),
        ..level.clone()
    });
    definition.parameters.extend(more);
    p.seed_values();
    let fields: Vec<_> = keys.iter().map(|key| number(key)).collect();
    let device = lfo_id(&p);
    let edit = ModulationEdit::AddRows(fields.clone());
    apply(&mut p, ProjectEdit::EditModulation { device, edit });
    p.validate().unwrap();
    (p, fields)
}

/// A row looks at the LFO's own numbers and at its own Depth, not at every other row's.
#[test]
fn planning_a_frame_asks_as_much_for_each_row_however_many_there_are() {
    for count in [1, 16, 128] {
        let (p, fields) = many(count);
        let mut sim = played(&p);
        sim.run_until(sim.start + MS(330));
        automation::Automation::take_inputs_asked();
        for field in &fields {
            let next = (sim.stages.values()).next_frame(&field.parameter, sim.now, 0.0);
            assert_eq!(next, Some(sim.now));
        }
        let asked = automation::Automation::take_inputs_asked();
        assert_eq!(asked, count * (DEPTHS + 1));
    }
}

/// With no Depth a row moves nothing, until a lane gives it one: a frame is due then, for that row alone.
#[test]
fn a_lane_on_a_depth_asks_for_a_frame_of_its_own_row() {
    let (mut p, fields) = many(3);
    let rows: Vec<_> = lfo_mut(&mut p).rows.iter().map(|row| row.id).collect();
    for row in &rows {
        let depth = own(&p, &format!("depth-{row}"));
        p.set_parameter_values(&depth.parameter, vec![(depth.field, 0.0)])
            .unwrap();
    }
    // The first row is Level's.
    let depth = own(&p, &format!("depth-{}", rows[2]));
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: ArgumentRef {
            device: depth.parameter.device,
            parameter: depth.parameter.key,
            field: depth.field,
        },
        // The step falls 325 ms in.
        points: [(0, 0.0), (624, 0.0), (624, 0.25)]
            .map(|(at, value)| Breakpoint::new(BeatTime(at), value))
            .into(),
        region: None,
    }));
    p.validate().unwrap();
    let sim = played(&p);
    let next = |field: &FieldRef| {
        let from = sim.start + MS(100);
        sim.stages.values().next_frame(&field.parameter, from, 0.0)
    };
    assert_eq!(next(&fields[1]), Some(sim.start + MS(325)));
    assert_eq!([next(&fields[0]), next(&fields[2])], [None; 2]);
}

/// A scene that changes the signature changes how long a bar-long turn is, from its beat on. Each output has looked
/// for the wave's next edge before then, by the old bar, and looks again at the change.
#[test]
fn a_square_s_edges_follow_a_scene_s_signature_on_every_output() {
    let mut p = set(|lfo| {
        lfo.wave = LfoWave::Square;
        lfo.sync = LfoSync::Clip;
        lfo.rate = LfoRate::Bar;
    });
    p.outputs[1].delay_ms = 200.0;
    p.global_quantisation = GlobalQuantisation::Value(QuantisationValue::Bars(1));
    p.tracks[0].slots[0].clip.as_mut().unwrap().quantisation = LaunchQuantisation::None;
    p.tracks[0].slots[1] = Slot {
        clip: None,
        has_stop_button: false,
    };
    p.scenes[1].time_signature = Some(TimeSignature::new(3, 4).unwrap());
    let mut sim = Sim::new(p, MS(20), MS(3));
    sim.record_values = true;
    let mut sim = sim.launched();
    // Half a beat in, so that no edge falls on the bar: of four beats they fall on 2.5 and 4.5.
    sim.run_until(sim.start + MS(250));
    sim.command(SchedulerCommand::Launch(CLIPS, 0));
    sim.run_until(sim.start + MS(1000));
    sim.command(SchedulerCommand::LaunchScene(SceneId(2)));
    sim.run_until(sim.start + MS(4300));
    let edges = |output, late: f64| {
        let frames = sim.frames.iter().zip(&sim.values);
        let of = frames.filter(|(frame, _)| frame.output == output);
        let mut edges: Vec<(f32, f64)> = Vec::new();
        for (frame, values) in of {
            let Some(due) = frame.tick.checked_duration_since(sim.start) else {
                continue;
            };
            let level = values.iter().rfind(|(to, _)| to.ends_with("/level"));
            if let Some((_, value)) = level
                && edges.last().is_none_or(|(last, _)| last != value)
            {
                edges.push((*value, due.as_secs_f64() * 1000.0 - late));
            }
        }
        edges.retain(|(_, at)| (1000.0..4000.0).contains(at));
        edges
    };
    for (output, late) in [(A, 0.0), (B, 200.0)] {
        // On the bar, 3.5 beats in, a turn of three beats has begun again; the next edges are 4.5 and 6 in.
        let (edges, expected) = (
            edges(output, late),
            [1250.0, 2000.0, 2500.0, 3250.0, 4000.0],
        );
        assert!(edges.len() >= 4, "{late}: {edges:?}");
        for ((value, at), (n, beat)) in edges.iter().zip(expected.iter().enumerate()) {
            assert_eq!(
                *value,
                if n % 2 == 0 { 0.25 } else { 0.75 },
                "{late}: {edges:?}"
            );
            assert!((0.0..35.0).contains(&(at - beat)), "{late}: {edges:?}");
        }
    }
}

/// A late output goes on with a clip that has ended, and a Play that comes meanwhile begins the beats again: the
/// clip's launch was on the old ones, and starts no wave on these.
#[test]
fn a_clip_that_ended_before_play_starts_no_wave_after_it() {
    let mut p = set(|lfo| lfo.rate = LfoRate::EightBars);
    p.outputs[1].delay_ms = 200.0;
    let mut sim = played(&p);
    sim.run_until(sim.start + MS(50));
    sim.command(SchedulerCommand::Launch(CLIPS, 1));
    sim.run_until(sim.start + MS(80));
    sim.command(SchedulerCommand::StopTrack(CLIPS));
    sim.run_until(sim.start + MS(90));
    sim.command(SchedulerCommand::Stop);
    sim.command(SchedulerCommand::Play);
    let again = now(&sim);
    let ended = |voice: &Voice| voice.cutoff_deadline.is_some_and(|end| end <= sim.now);
    assert!(sim.planner.voices.iter().any(ended), "B still has one");
    // Eight bars are sixteen seconds. The launch would have begun the wave some way in.
    for ms in [10.0, 300.0, 700.0] {
        near(level(&sim, again + ms), sine(ms / 16000.0));
    }
}
