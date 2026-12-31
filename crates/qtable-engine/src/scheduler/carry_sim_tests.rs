//! What a beat that writes sends, on the simulated worker (`cluster_sim`): every output the same
//! values however late it sends, and a carry that lasts as long as a send may want it and no longer.
use super::cluster_sim::*;
use super::*;
use crate::edit::{self, LaneEdit, ProjectEdit, SurfaceEdit};
use crate::model::*;

pub(super) const CLIPS: TrackId = TrackId(1);
const SURFACE: DeviceId = DeviceId(1);
/// One beat at 120 BPM.
const BEAT: u64 = 500;

fn field(key: &str, max: f64) -> ParameterDef {
    let mut field = FieldDef::new(FieldKey("v".into()), FieldType::Float, true);
    field.range = Some([0.0, max]);
    ParameterDef {
        key: EntryKey(key.into()),
        name: String::new(),
        path: OscAddress::Relative(format!("/{key}")),
        fields: vec![field],
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    }
}

fn key(lane: usize) -> MessageKey {
    MessageKey(format!("m{lane}"))
}

/// A track of one looping beat, sent to A on the beat and to B `late` ms after it. `lanes` are its
/// message lanes, top first, each hit on the beat; Cue runs from 0 to 100 and stands at 0, Level
/// from 0 to 1 and stands at 0.2, and the path variable Box takes 0 to 9.
pub(super) fn set(lanes: &[&str], late: f64) -> Project {
    let mut track = clip_track(1, A, 0.0, 960, &[]);
    edit_built(1, |definition| {
        definition.parameters = vec![field("cue", 100.0), field("level", 1.0)];
    });
    track.route = Route::Outputs(vec![A, B]);
    let clip = track.slots[0].clip.as_mut().unwrap();
    for (at, text) in lanes.iter().enumerate() {
        let lane = MessageLane::parse(key(at), text).unwrap();
        clip.lanes.push(Lane::Message(lane));
        clip.events.push(hit(HitRef::Message(key(at)), 0));
    }
    let mut p = project(120.0, &[A, B], vec![track]);
    p.outputs[1].delay_ms = late;
    let variable = SurfaceEdit::AddVariable {
        name: "box".into(),
        values: VariableValues::parse("0..9").unwrap(),
    };
    for edit in [
        ProjectEdit::EditSurface {
            device: SURFACE,
            edit: variable,
        },
        ProjectEdit::SetParameter {
            target: ParameterRef {
                track: CLIPS,
                device: DeviceRef::Chain(SURFACE),
                key: ParameterKey("level".into()),
            },
            values: vec![(FieldKey("v".into()), 0.2)],
        },
    ] {
        edit::apply(&mut p, edit).unwrap();
    }
    p.validate().unwrap();
    p
}

fn hit(definition: HitRef, tick: u64) -> Event {
    Event {
        position: BeatTime(tick),
        definition,
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    }
}

fn started(p: Project) -> Sim {
    let mut sim = Sim::new(p, MS(20), Duration::ZERO);
    sim.record_sends = true;
    sim.launched()
}

/// What `output` heard, in order: each address and its arguments.
fn heard(sim: &Sim, output: TrackId) -> Vec<String> {
    let text = |heard: &Heard| {
        let args = heard.message.args.iter().map(|arg| match arg {
            rosc::OscType::Float(v) => format!(" {}", (v * 100.0).round() / 100.0),
            rosc::OscType::Int(v) => format!(" {v}"),
            other => format!(" {other:?}"),
        });
        std::iter::once(heard.message.addr.clone())
            .chain(args)
            .collect::<String>()
    };
    let to = |heard: &&Heard| heard.output == output;
    sim.heard.iter().filter(to).map(text).collect()
}

/// Run to `beats` beats after the start, and as long again as B needs.
fn finish(sim: &mut Sim, beats: u64, late: f64) {
    sim.run_until(sim.start + MS(beats * BEAT + late.max(0.0) as u64 - 5));
}

/// The first `count` lines each output heard, which are the same.
fn both(sim: &Sim, count: usize) -> Vec<String> {
    let (mut on_time, mut late) = (heard(sim, A), heard(sim, B));
    assert!(
        on_time.len() >= count && late.len() >= count,
        "{on_time:?} {late:?}"
    );
    on_time.truncate(count);
    late.truncate(count);
    assert_eq!(on_time, late, "the late output hears what the other does");
    assert!(
        sim.uncarried.is_empty(),
        "read behind the run: {:?}",
        sim.uncarried
    );
    on_time
}

/// The four blocks, on time and 100 ms late, and with more than a beat inside the delay.
#[test]
fn a_block_reads_as_it_is_written_on_every_output() {
    let blocks: [(&str, &[&str]); 4] = [
        (
            "surface.cue += 1\n/cue {surface.cue}",
            &["/cue 1", "/cue 2", "/cue 3"],
        ),
        (
            "/cue {surface.cue}\nsurface.cue += 1",
            &["/cue 0", "/cue 1", "/cue 2"],
        ),
        (
            "/from {surface.level}\nsurface.level = 0.9\n/to {surface.level}",
            &["/from 0.2", "/to 0.9", "/from 0.9", "/to 0.9"],
        ),
        (
            "surface.cue += 1\nsurface.cue += 1\n/cue {surface.cue}",
            &["/cue 2", "/cue 4"],
        ),
    ];
    for (block, expected) in blocks {
        for late in [0.0, 100.0, 900.0, -100.0, -900.0] {
            let mut sim = started(set(&[block], late));
            finish(&mut sim, 3, late);
            assert_eq!(
                both(&sim, expected.len()),
                expected,
                "{late} ms late: {block}"
            );
        }
    }
}

/// One rule across lanes: a lane above the setter's sends the value from before it, a lane below the
/// value after it, a worked expression and an address as a plain read.
#[test]
fn a_lane_above_a_setters_sends_the_old_value_and_one_below_the_new() {
    let lanes = [
        "/above {surface.cue * 10}",
        "surface.cue += 1\npath.box += 1",
        "/below/{path.box} {surface.cue}",
    ];
    for late in [0.0, 100.0, 700.0, -100.0, -700.0] {
        let mut sim = started(set(&lanes, late));
        finish(&mut sim, 2, late);
        let expected = ["/above 0", "/below/1 1", "/above 10", "/below/2 2"];
        assert_eq!(both(&sim, 4), expected, "{late} ms late");
    }
}

/// Two hits of one lane on a tick are two hits: each runs the block, and sends what it read itself.
#[test]
fn two_hits_of_a_lane_on_one_tick_each_send_their_own() {
    let mut p = set(&["/n {surface.cue}\nsurface.cue += 1"], 100.0);
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    // One its chance always passes over stands between them, and counts as a hit all the same.
    let mut passed_over = hit(HitRef::Message(key(0)), 0);
    passed_over.chance = Chance::NEVER;
    clip.events.push(passed_over);
    clip.events.push(hit(HitRef::Message(key(0)), 0));
    p.validate().unwrap();
    let mut sim = started(p);
    finish(&mut sim, 2, 100.0);
    assert_eq!(both(&sim, 4), ["/n 0", "/n 1", "/n 2", "/n 3"]);
}

/// A Surface's hit sends the values it holds itself, and goes to the address its path variables gave
/// when its lane's turn came.
#[test]
fn a_surface_hit_keeps_its_own_values_and_the_address_from_before_the_write() {
    let mut p = set(&["path.box += 1"], 100.0);
    let event = p.surface_view(SURFACE).unwrap().events()[0].key.clone();
    let mut own = hit(
        EventRef {
            device: SURFACE,
            key: event,
        }
        .into(),
        0,
    );
    let mut fields = FieldDef::new(FieldKey("n".into()), FieldType::Int, true);
    fields.range = None;
    let mut definition: DefinitionData =
        p.definitions.iter().map(|d| (**d).clone()).next().unwrap();
    definition.events[0].fields = vec![fields];
    p.definitions = Definitions::kept(vec![definition]);
    own.arguments = vec![OscArgument::Int(7)];
    p.tracks[0].slots[0].clip.as_mut().unwrap().events.push(own);
    p.seed_values();
    p.validate().unwrap();
    let mut sim = started(p);
    finish(&mut sim, 3, 100.0);
    assert_eq!(
        both(&sim, 3),
        ["/0/clip/t1 7", "/1/clip/t1 7", "/2/clip/t1 7"]
    );
}

fn edited(sim: &Sim, change: ProjectEdit) -> SchedulerCommand {
    let mut p = (*sim.planner.project).clone();
    edit::apply(&mut p, change).unwrap();
    SchedulerCommand::UpdateProject(p)
}

fn lane(edit: LaneEdit) -> ProjectEdit {
    ProjectEdit::EditLane {
        track: CLIPS,
        slot: 0,
        edit,
    }
}

const OLD_THEN_NEW: &str = "/old {surface.cue}\nsurface.cue += 1\n/new {surface.cue}";

/// Whatever happens between a beat and its late sends, they say what the beat read.
#[test]
fn a_carry_outlives_what_happens_in_the_delay_window() {
    type Change = (&'static str, fn(&Sim) -> SchedulerCommand);
    let changes: [Change; 7] = [
        ("an unrelated edit", |sim| {
            let rename = ProjectEdit::RenameClip {
                track: CLIPS,
                slot: 0,
                name: "Renamed".into(),
            };
            edited(sim, rename)
        }),
        ("another lane's hits change", |sim| {
            let mut p = (*sim.planner.project).clone();
            let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
            clip.events.insert(0, hit(HitRef::Message(key(1)), 480));
            SchedulerCommand::UpdateProject(p)
        }),
        ("the clip stops", |_| SchedulerCommand::StopTrack(CLIPS)),
        ("the transport stops", |_| SchedulerCommand::Stop),
        ("the clip is launched again", |_| {
            SchedulerCommand::Launch(CLIPS, 0)
        }),
        ("a faster tempo", |_| {
            SchedulerCommand::SetTempo(Tempo::new(240.0).unwrap())
        }),
        ("another lane loses its setter", |sim| {
            let typed = LaneEdit::SetMessage {
                lane: key(1),
                text: "/other 1".into(),
            };
            edited(sim, lane(typed))
        }),
    ];
    for (what, command) in changes {
        let mut sim = started(set(&[OLD_THEN_NEW, "surface.level = 0.5"], 300.0));
        // After beat 1, while its late sends wait.
        sim.run_until(sim.start + MS(BEAT + 100));
        let posted = command(&sim);
        sim.command(posted);
        sim.run_until(sim.start + MS(BEAT + 310));
        let expected = ["/old 0", "/new 1", "/old 1", "/new 2"];
        assert_eq!(heard(&sim, B)[..4], expected, "{what}");
        assert!(sim.uncarried.is_empty(), "{what}");
    }
}

/// The set of `OLD_THEN_NEW` 300 ms late, with `change` made 100 ms after beat 1, run until that
/// beat's late sends have gone.
fn changed(change: impl FnOnce(&mut Project)) -> Sim {
    let mut sim = started(set(&[OLD_THEN_NEW, "/other 1"], 300.0));
    sim.run_until(sim.start + MS(BEAT + 100));
    let mut p = (*sim.planner.project).clone();
    change(&mut p);
    p.validate().unwrap();
    sim.command(SchedulerCommand::UpdateProject(p));
    sim.run_until(sim.start + MS(BEAT + 310));
    sim
}

/// The number is carried, not the argument, so the control as edited converts it.
#[test]
fn a_range_edited_in_the_window_converts_what_was_read() {
    let sim = changed(|p| {
        let mut definition = (**p.definitions.iter().next().unwrap()).clone();
        definition.parameters[0].fields[0].range = Some([0.0, 1.5]);
        p.definitions = Definitions::kept(vec![definition]);
        p.seed_values();
    });
    let late = heard(&sim, B);
    assert!(late.contains(&"/old 1".into()), "{late:?}");
    assert!(
        late.contains(&"/new 1.5".into()),
        "2, in its new range: {late:?}"
    );
}

/// A line the edit puts behind the run read nothing as the beat ran, so it takes the value after the
/// whole beat.
#[test]
fn a_line_added_behind_the_run_reads_the_value_after_the_beat() {
    let sim = changed(|p| {
        let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
        let held = clip.lanes.iter_mut().find_map(|lane| match lane {
            Lane::Message(lane) if lane.key == key(0) => Some(lane),
            _ => None,
        });
        held.unwrap().block =
            MessageBlock::parse("-- a comment\n/first {surface.cue}\nsurface.cue += 1").unwrap();
    });
    let late = heard(&sim, B);
    assert!(late.contains(&"/first 2".into()), "{late:?}");
}

/// Muted, or its clip gone, a track has no send to come, so nothing is held for it, then or later.
#[test]
fn a_track_that_sends_nothing_holds_nothing() {
    let mute: fn(&mut Project) = |p| p.tracks[0].mixer.active = false;
    let empty: fn(&mut Project) = |p| p.tracks[0].slots[0].clip = None;
    let route: fn(&mut Project) = |p| p.tracks[0].route = Route::Outputs(vec![]);
    for (what, change) in [("muted", mute), ("deleted", empty), ("no output", route)] {
        let mut sim = changed(change);
        assert_eq!(sim.carries.beats().count(), 0, "{what}");
        finish(&mut sim, 4, 300.0);
        assert_eq!(sim.carries.beats().count(), 0, "{what}, a while on");
        if what == "deleted" {
            continue;
        }
        // It goes on writing all the same: beats 0 to 4.
        assert_eq!(sim.ran.len(), 5, "{what}");
    }
}

/// A stall over several beats runs each in order before its own sends, on time or late.
#[test]
fn a_stall_carries_each_beat_its_own_values() {
    let mut sim = started(set(&[OLD_THEN_NEW], 100.0));
    sim.run_until(sim.start + MS(200));
    sim.now += MS(3 * BEAT);
    finish(&mut sim, 5, 100.0);
    let expected = [
        "/old 0", "/new 1", "/old 1", "/new 2", "/old 2", "/new 3", "/old 3", "/new 4",
    ];
    assert_eq!(both(&sim, 8), expected);
}

/// Several beats wait at once while the delay is longer than a beat, and none once the clip is over.
#[test]
fn no_more_is_held_than_the_delay_spans_and_nothing_at_the_end() {
    let mut sim = started(set(&[OLD_THEN_NEW], 900.0));
    let mut most = 0;
    while sim.now < sim.start + MS(6 * BEAT) {
        sim.pass();
        most = most.max(sim.carries.beats().count());
    }
    assert!((2..=3).contains(&most), "{most} beats held at once");
    sim.command(SchedulerCommand::StopTrack(CLIPS));
    // It stops at the bar, on beat 8.
    sim.run_until(sim.start + MS(8 * BEAT + 1000));
    assert!(sim.planner.voices.is_empty());
    assert_eq!(sim.carries.beats().count(), 0);
}

/// A set without setters runs, holds and looks up nothing.
#[test]
fn a_set_without_setters_holds_nothing() {
    let mut sim = started(set(&["/cue {surface.cue}", "/b {path.box}"], 300.0));
    while sim.now < sim.start + MS(3 * BEAT) {
        sim.pass();
        assert_eq!(sim.carries.beats().count(), 0);
    }
    assert!(sim.ran.is_empty());
}

/// Once warm, holding a beat's reads and letting them go allocates nothing.
#[test]
fn a_warm_pool_allocates_nothing() {
    let mut sim = started(set(&[OLD_THEN_NEW], 300.0));
    sim.run_until(sim.start + MS(3 * BEAT + 50));
    let voice = sim.planner.voices[0].clone();
    let hits = sim.planner.run_hits(&voice, BeatTime(960), &sim.clock);
    let (carries, planner) = (&mut sim.carries, &sim.planner);
    let counted = plan_cost_tests::allocations(|| {
        for beat in 100..200 {
            let mut numbers = carries.buffer();
            numbers.extend(hits.iter().flat_map(|hit| hit.reads()).map(|_| Some(1.0)));
            carries.hold((u64::MAX, BeatTime(beat)), &hits, numbers, false);
            carries.release(planner);
        }
    });
    assert_eq!(counted, 0);
}

const COUNT: &str = "surface.cue += 1\n/cue {surface.cue}";

fn cue(value: f64) -> ProjectEdit {
    ProjectEdit::SetParameter {
        target: ParameterRef {
            track: CLIPS,
            device: DeviceRef::Chain(SURFACE),
            key: ParameterKey("cue".into()),
        },
        values: vec![(FieldKey("v".into()), value)],
    }
}

/// The cue turned to 50, by its knob or as an edit of the set.
fn turned(sim: &Sim, knob: bool) -> SchedulerCommand {
    let edit = edited(sim, cue(50.0));
    match edit {
        SchedulerCommand::UpdateProject(p) if knob => {
            let parameter = ParameterRef {
                track: CLIPS,
                device: DeviceRef::Chain(SURFACE),
                key: ParameterKey("cue".into()),
            };
            let field = FieldKey("v".into());
            let edit = crate::ingress::ValueEdit::for_test(p, vec![FieldRef { parameter, field }]);
            SchedulerCommand::UpdateParameters(edit)
        }
        edit => edit,
    }
}

/// What is rehearsed for an early output is never written: a hand's move after it went counts for the
/// beat itself, and for the early output from its next beat on.
#[test]
fn a_hand_between_an_early_send_and_its_beat_is_heard_by_the_beat() {
    // By the knob, which plans nothing again, and as an edit of the set.
    for knob in [true, false] {
        let mut sim = started(set(&[COUNT], -100.0));
        // An edit lets go of the beats already sent, so only beat 2 is held: first as it was
        // rehearsed, then as it ran.
        sim.run_until(sim.start + MS(2 * BEAT - 150));
        let same = SchedulerCommand::UpdateProject((*sim.planner.project).clone());
        sim.command(same);
        // B has heard beat 2; the beat itself is 50 ms away.
        sim.run_until(sim.start + MS(2 * BEAT - 50));
        assert_eq!(heard(&sim, B), ["/cue 1", "/cue 2", "/cue 3"]);
        let hand = turned(&sim, knob);
        sim.command(hand);
        finish(&mut sim, 4, 0.0);
        let on_time = heard(&sim, A);
        assert_eq!(
            on_time,
            ["/cue 1", "/cue 2", "/cue 51", "/cue 52"],
            "{knob}"
        );
        let early = heard(&sim, B);
        assert_eq!(
            early[..4],
            ["/cue 1", "/cue 2", "/cue 3", "/cue 52"],
            "{knob}"
        );
    }
}

/// A hand between two early outputs' sends of one beat, by the knob or as an edit: the second sends
/// what the beat will now write, as the beat itself does.
#[test]
fn a_hand_between_two_early_sends_is_heard_by_the_second() {
    for knob in [true, false] {
        let mut p = set(&[COUNT], -100.0);
        p.outputs[0].delay_ms = -300.0;
        let mut sim = started(p);
        sim.run_until(sim.start + MS(2 * BEAT - 200));
        let hand = turned(&sim, knob);
        sim.command(hand);
        finish(&mut sim, 3, 0.0);
        let (first, second) = (heard(&sim, A), heard(&sim, B));
        let expected = ["/cue 1", "/cue 2", "/cue 3", "/cue 52"];
        assert_eq!(first[..4], expected, "{knob}");
        let expected = ["/cue 1", "/cue 2", "/cue 51", "/cue 52"];
        assert_eq!(second[..4], expected, "{knob}");
    }
}

/// A setter edited between two early outputs' sends of one beat: the second sends what the beat will
/// now write.
#[test]
fn an_edit_between_two_early_sends_is_heard_by_the_second() {
    let mut p = set(&[COUNT], -100.0);
    p.outputs[0].delay_ms = -300.0;
    let mut sim = started(p);
    sim.run_until(sim.start + MS(2 * BEAT - 200));
    let mut p = (*sim.planner.project).clone();
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    for lane in &mut clip.lanes {
        if let Lane::Message(lane) = lane {
            lane.block = MessageBlock::parse("surface.cue += 10\n/cue {surface.cue}").unwrap();
        }
    }
    sim.command(SchedulerCommand::UpdateProject(p));
    finish(&mut sim, 3, 0.0);
    assert_eq!(
        heard(&sim, A)[..4],
        ["/cue 1", "/cue 2", "/cue 3", "/cue 22"]
    );
    assert_eq!(
        heard(&sim, B)[..4],
        ["/cue 1", "/cue 2", "/cue 12", "/cue 22"]
    );
}

/// A beat that an early output has sent and a stop then takes away has written nothing.
#[test]
fn a_stop_before_the_beat_leaves_the_count_where_it_was() {
    let mut sim = started(set(&[COUNT], -100.0));
    sim.run_until(sim.start + MS(2 * BEAT - 50));
    sim.command(SchedulerCommand::Stop);
    sim.run_until(sim.start + MS(3 * BEAT));
    assert_eq!(heard(&sim, B).last().unwrap(), "/cue 3");
    sim.heard.clear();
    sim.command(SchedulerCommand::Launch(CLIPS, 0));
    sim.run_until(sim.now + MS(100));
    assert_eq!(
        heard(&sim, A),
        ["/cue 3"],
        "2 before it, so the stopped beat wrote nothing"
    );
}

/// Every early output hears one rehearsal of a beat.
#[test]
fn early_outputs_hear_the_same_beat() {
    let mut p = set(&[COUNT], -100.0);
    p.outputs[0].delay_ms = -300.0;
    let mut sim = started(p);
    let rehearsed = carry::REHEARSALS.get();
    finish(&mut sim, 4, 0.0);
    let (first, second) = (heard(&sim, A), heard(&sim, B));
    assert_eq!(first[..4], ["/cue 1", "/cue 2", "/cue 3", "/cue 4"]);
    assert_eq!(second[..4], first[..4]);
    assert_eq!(
        carry::REHEARSALS.get() - rehearsed,
        first.len(),
        "one for each beat"
    );
}

/// A clip that writes nothing itself, launched over one that does: its early sends hear the write
/// still to come in the clip before it.
#[test]
fn an_early_send_hears_the_last_write_of_the_clip_before_it() {
    let mut p = set(&[COUNT], -700.0);
    let mut next = p.tracks[0].slots[0].clip.clone().unwrap();
    next.id = ClipId(77);
    let Some(Lane::Message(lane)) = next.lanes.first_mut() else {
        panic!("a message lane")
    };
    lane.block = MessageBlock::parse("/next {surface.cue}").unwrap();
    p.tracks[0].slots.push(Default::default());
    p.scenes.push(Scene {
        id: SceneId(2),
        ..p.scenes[0].clone()
    });
    p.tracks[0].slots[1].clip = Some(next);
    p.validate().unwrap();
    let mut sim = started(p);
    sim.run_until(sim.start + MS(BEAT));
    // Launched for the bar, on beat 4: beats 0 to 3 count to 4 first.
    sim.command(SchedulerCommand::Launch(CLIPS, 1));
    sim.run_until(sim.start + MS(5 * BEAT - 5));
    let next = |output| {
        let heard = heard(&sim, output).into_iter();
        heard
            .filter(|line| line.starts_with("/next"))
            .collect::<Vec<_>>()
    };
    assert_eq!(next(A), ["/next 4"]);
    assert_eq!(next(B)[0], "/next 4");
}

/// The rehearsal is bypassed unless a track has both a setter and an output that sends early: no
/// send asks for one, none is made or held, and deciding it at an edit allocates nothing. Where a
/// set has both, its on-time output asks for none either.
#[test]
fn nothing_is_rehearsed_where_nothing_needs_it() {
    let cases: [(&str, &str, f64, bool); 5] = [
        ("setters, no early output", COUNT, 0.0, false),
        ("setters, a late output", COUNT, 100.0, false),
        (
            "an early output, no setter",
            "/cue {surface.cue}",
            -100.0,
            false,
        ),
        (
            "both, but nothing reads",
            "surface.cue += 1\n/cue 1\n/b 2",
            -100.0,
            false,
        ),
        ("both", COUNT, -100.0, true),
    ];
    for (what, block, late, needed) in cases {
        let before = carry::REHEARSALS.get();
        let mut sim = started(set(&[block], late));
        while sim.now < sim.start + MS(3 * BEAT) {
            sim.pass();
            for event in &sim.pending {
                if let PlannedAction::Send {
                    output, rehearsed, ..
                } = &event.action
                {
                    assert_eq!(*rehearsed, needed && *output == B, "{what}");
                }
            }
            assert!(needed || sim.carries.rehearsed() == 0, "{what}");
        }
        assert_eq!(carry::REHEARSALS.get() > before, needed, "{what}");
        // The track is marked only where it has both a setter and an early output.
        let marked = sim.planner.voices.iter().any(|voice| voice.runs.early);
        assert_eq!(marked, block.contains("+=") && late < 0.0, "{what}");
        let planner = &mut sim.planner;
        let counted = plan_cost_tests::allocations(|| planner.mark_early());
        assert_eq!(counted, 0, "{what}");
    }
}

/// Half or Double Speed pressed while a late output owes hits and an early one has sent some ahead: each hit
/// that writes and reads says the same on every output, its chance and its count among them.
#[test]
fn a_change_of_speed_leaves_every_output_the_same_reads() {
    let block = "surface.cue += 1\n/n/{hit.n} {surface.cue}";
    // A sixteenth is 125 ms: four hits are owed, and as many sent ahead.
    for (change, late, chance) in [SpeedChange::Half, SpeedChange::Double]
        .into_iter()
        .flat_map(|change| [500.0, -500.0].map(|late| (change, late)))
        .flat_map(|(change, late)| [100, 50].map(|chance| (change, late, chance)))
    {
        for alone in [false, true] {
            let mut p = set(&[block], late);
            if alone {
                p.tracks[0].route = Route::single(B);
            }
            let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
            let first = clip.events[0].clone();
            clip.events = (0..4)
                .map(|n| Event {
                    position: BeatTime(n * 240),
                    chance: Chance::new(chance).unwrap(),
                    ..first.clone()
                })
                .collect();
            let mut sim = started(p);
            sim.run_until(sim.start + MS(1010));
            let mut p = (*sim.planner.project).clone();
            let press = ProjectEdit::ChangeClipSpeed {
                track: CLIPS,
                slot: 0,
                change,
            };
            edit::apply(&mut p, press).unwrap();
            let speed = crate::ingress::ClipSpeed {
                track: CLIPS,
                clip: p.tracks[0].slots[0].clip.as_ref().unwrap().id,
                doublings: change.doublings(),
            };
            let update = crate::ingress::ValidatedProject::from_edit(p).with_speeds(vec![speed]);
            let prepared =
                parameter_controls::PreparedProject::on_scheduler(update, sim.stages.controls());
            sim.command(SchedulerCommand::UpdateValidatedProject(prepared));
            sim.run_until(sim.start + MS(4000));
            let case = format!("{change:?}, {late} ms late, chance {chance}, alone {alone}");
            let sent = heard(&sim, B);
            assert!(sent.len() > 6, "{case}: {sent:?}");
            if !alone {
                let on_time = heard(&sim, A);
                let both = on_time.len().min(sent.len());
                assert_eq!(on_time[..both], sent[..both], "{case}");
            }
            // Each writes one more than the hit before it that went, whatever went ahead of its beat.
            for (n, line) in sent.iter().enumerate() {
                let cue = line.rsplit(' ').next().unwrap();
                assert_eq!(cue, (n + 1).to_string(), "{case}: {sent:?}");
            }
            assert!(sim.uncarried.is_empty(), "{case}");
        }
    }
}
