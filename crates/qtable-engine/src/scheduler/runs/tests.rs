//! A hit's setter lines run once per beat, whatever the outputs, and none is lost to a stall, an
//! edit, a stop, a relaunch or a tempo change.
use super::*;
use crate::clock::TransportChange;
use crate::model::*;
use crate::scheduler::plan_cost_tests::allocations;

/// A setter line under test, and the lane or row it stands in, above what is there.
pub type Line = (HitRef, &'static str);

pub const TRACK: TrackId = TrackId(1);
const OUT: TrackId = TrackId(201);
const OUT_2: TrackId = TrackId(202);
const LIST: DeviceId = DeviceId(90);

const SURFACE: DeviceId = DeviceId(1);

/// The Surface's Gain, which the lines write.
pub fn gain() -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(SURFACE),
        parameter: ParameterKey("gain".into()),
        field: FieldKey("v".into()),
    }
}

pub fn level() -> FieldRef {
    gain().on(TRACK)
}

pub fn message(index: usize) -> HitRef {
    HitRef::Message(MessageKey(format!("m{index}")))
}

pub fn row() -> HitRef {
    HitRef::Event(EventRef {
        device: LIST,
        key: EntryKey("t1".into()),
    })
}

/// `lines` put in their lanes and rows, each above what stands there.
pub fn with_lines(mut p: Project, lines: &[Line]) -> Project {
    let track = &mut p.tracks[0];
    let above = |line: &str, block: &MessageBlock| {
        MessageBlock::parse(&format!("{line}\n{}", block.text())).unwrap()
    };
    for (lane, line) in lines {
        for clip in track.slots.iter_mut().filter_map(|slot| slot.clip.as_mut()) {
            for held in &mut clip.lanes {
                if let Lane::Message(held) = held
                    && HitRef::Message(held.key.clone()) == *lane
                {
                    held.block = above(line, &held.block);
                }
            }
        }
        for list in track.devices.iter_mut().filter_map(Device::triggers_mut) {
            for held in &mut list.entries {
                if lane.event().is_some_and(|event| event.key == held.key) {
                    held.block = above(line, &held.block);
                }
            }
        }
    }
    p
}

pub fn hit(lane: HitRef, tick: u64) -> Event {
    Event {
        position: BeatTime(tick),
        definition: lane,
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    }
}

/// One track at 120 BPM with a Surface's Gain (0 to 1) stored at 0, a Triggers list of one row, and a one-beat clip
/// (500 ms) in each of two slots with message lanes `m1` (`/a`) and `m2` (`/b`), which plays
/// `events`.
pub fn project(looping: bool, events: Vec<Event>) -> Project {
    let mut p = crate::scheduler::tests::project(0.0, looping);
    p.tempo = Tempo::new(120.0).unwrap();
    let track = &mut p.tracks[0];
    let surface = track.first_surface_mut_or_insert(&mut p.definitions, || SURFACE);
    let mut field = FieldDef::new(gain().field, FieldType::Float, true);
    field.range = Some([0.0, 1.0]);
    surface.into_definition().parameters.push(ParameterDef {
        key: EntryKey(gain().parameter.0),
        name: String::new(),
        path: OscAddress::Relative("/gain".into()),
        fields: vec![field],
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    });
    let mut list = TriggersDevice::default();
    list.entries
        .push(TriggerRow::parse(list.fresh_key(), "", "/row 1").unwrap());
    track
        .devices
        .push(Device::new(LIST, DeviceKind::Triggers(list)));
    for slot in &mut track.slots {
        let clip = slot.clip.as_mut().unwrap();
        clip.events = events.clone();
        clip.lanes = [("m1", "/a 1"), ("m2", "/b 1")]
            .map(|(key, text)| {
                Lane::Message(MessageLane::parse(MessageKey(key.into()), text).unwrap())
            })
            .to_vec();
    }
    p.remove_unused_definitions();
    p.seed_values();
    p.validate().unwrap();
    p
}

fn clip_mut(p: &mut Project) -> &mut Clip {
    p.tracks[0].slots[0].clip.as_mut().unwrap()
}

/// A planner and its values, carried forward by hand as the worker does.
struct Play {
    planner: Planner,
    clock: InternalClock,
    values: Values,
    start: Instant,
    /// Each run that wrote: its beat's instant in ms, and Gain after it.
    wrote: Vec<(u64, f64)>,
    /// Every event in the order it went.
    went: Vec<&'static str>,
}

impl Play {
    fn new(p: Project, lines: &[Line]) -> Self {
        let mut planner = Planner::new(with_lines(p, lines), Duration::from_millis(20)).unwrap();
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
        let mut values = Values::default();
        values.set_targets(&planner.project.setter_targets().into());
        values.sync(&planner, &clock, start);
        Self {
            planner,
            clock,
            values,
            start,
            wrote: vec![],
            went: vec![],
        }
    }

    fn at(&self, ms: u64) -> Instant {
        self.start + Duration::from_millis(ms)
    }

    /// One pass at `ms`: everything due by then goes, first to last.
    fn pass(&mut self, ms: u64) {
        let now = self.at(ms);
        self.planner.settle(&mut self.clock, now);
        while let Some(event) = self
            .planner
            .plan(&self.clock, now)
            .into_iter()
            .next()
            .filter(|event| event.at <= now)
        {
            self.went.push(match &event.action {
                PlannedAction::Run { hits } => {
                    self.planner.run_lines(
                        event.voice,
                        hits,
                        &mut self.values,
                        event.at,
                        &mut Vec::new(),
                        &mut Vec::new(),
                    );
                    if !hits.is_empty() {
                        let ms = event.at.duration_since(self.start).as_millis() as u64;
                        self.wrote.push((ms, self.level(event.at)));
                    }
                    "run"
                }
                PlannedAction::Send { .. } => "send",
                PlannedAction::Automate { .. } => "automate",
                _ => "other",
            });
            self.planner.consume(&event);
            // The worker asks only after a lifecycle event.
            if self.went.last() == Some(&"other")
                && self.values.changes(&self.planner, &self.clock, event.at)
            {
                self.values.sync(&self.planner, &self.clock, event.at);
            }
        }
    }

    /// A pass every millisecond.
    fn play(&mut self, ms: std::ops::RangeInclusive<u64>) {
        for ms in ms {
            self.pass(ms);
        }
    }

    fn level(&self, at: Instant) -> f64 {
        let mut values = [0.0; FieldDef::MAX_ARGUMENTS];
        self.values.in_force(&level().parameter, at, &mut values);
        (values[0] * 1000.0).round() / 1000.0
    }

    fn edit(&mut self, ms: u64, change: impl FnOnce(&mut Project)) {
        let mut project = (*self.planner.project).clone();
        change(&mut project);
        let at = self.at(ms);
        self.planner
            .update_project(project, &self.clock, at)
            .unwrap();
        self.values
            .set_targets(&self.planner.project.setter_targets().into());
        self.values.sync(&self.planner, &self.clock, at);
    }
}

impl Play {
    /// Half or Double Speed on the clip in slot 1, at `ms`.
    fn press(&mut self, ms: u64, change: SpeedChange) {
        let mut project = (*self.planner.project).clone();
        let edit = crate::edit::ProjectEdit::ChangeClipSpeed {
            track: TRACK,
            slot: 0,
            change,
        };
        crate::edit::apply(&mut project, edit).unwrap();
        let speed = crate::ingress::ClipSpeed {
            track: TRACK,
            clip: clip_mut(&mut project).id,
            doublings: change.doublings(),
        };
        let update = crate::ingress::ValidatedProject::from_edit(project).with_speeds(vec![speed]);
        let at = self.at(ms);
        self.planner
            .update_validated_project(update, &self.clock, at)
            .unwrap();
        self.values
            .set_targets(&self.planner.project.setter_targets().into());
        self.values.sync(&self.planner, &self.clock, at);
    }
}

const COUNT: &str = "surface.gain += 0.1";

/// The clip's four hits fall every 125 ms, 250 at half speed and 62.5 at double.
#[test]
fn a_change_of_speed_runs_each_hit_once_from_the_same_place_on() {
    let late_and_early = |p: &mut Project| {
        p.outputs
            .push(Track::new_output(OUT_2, "Out 2", "127.0.0.1", 9001));
        p.outputs[0].delay_ms = -40.0;
        p.outputs[1].delay_ms = 300.0;
        p.tracks[0].route = Route::Outputs(vec![OUT, OUT_2]);
    };
    let cases: [(SpeedChange, u64, &[u64]); 4] = [
        (SpeedChange::Half, 300, &[0, 125, 250, 450, 700, 950]),
        (SpeedChange::Double, 300, &[0, 125, 250, 337, 400, 462, 525]),
        // On a hit, which has run.
        (SpeedChange::Half, 250, &[0, 125, 250, 500, 750, 1000]),
        (SpeedChange::Double, 250, &[0, 125, 250, 312, 375, 437, 500]),
    ];
    for outputs in [false, true] {
        for (change, press, wanted) in cases {
            let hits = [0, 240, 480, 720].map(|at| hit(message(1), at)).to_vec();
            let mut p = project(true, hits);
            if outputs {
                late_and_early(&mut p);
            }
            let mut play = Play::new(p, &[(message(1), COUNT)]);
            play.play(0..=press);
            play.press(press, change);
            play.play(press..=wanted[wanted.len() - 1]);
            let ran: Vec<u64> = play.wrote.iter().map(|wrote| wrote.0).collect();
            assert_eq!(ran, wanted, "{change:?} at {press}, {outputs}");
        }
    }
}

#[test]
fn a_hit_writes_once_a_beat_whatever_its_outputs() {
    let two = |p: &mut Project| {
        p.outputs
            .push(Track::new_output(OUT_2, "Out 2", "127.0.0.1", 9001));
        p.outputs[1].delay_ms = 30.0;
        p.tracks[0].route = Route::Outputs(vec![OUT, OUT_2]);
    };
    type Change<'a> = &'a dyn Fn(&mut Project);
    let cases: [(&str, Change); 4] = [
        ("one output", &|_| {}),
        ("two outputs", &two),
        ("no output", &|p| p.tracks[0].route = Route::Outputs(vec![])),
        ("muted", &|p| p.tracks[0].mixer.active = false),
    ];
    for (name, change) in cases {
        let mut p = project(true, vec![hit(message(1), 0)]);
        change(&mut p);
        let mut play = Play::new(p, &[(message(1), COUNT)]);
        play.play(0..=1600);
        assert_eq!(
            play.wrote,
            [(0, 0.1), (500, 0.2), (1000, 0.3), (1500, 0.4)],
            "{name}"
        );
    }
}

#[test]
fn a_beats_hits_write_top_lane_first_after_its_jump_and_before_its_sends() {
    // Added bottom lane first. The row's Set comes before the message's Add.
    let mut p = project(true, vec![hit(message(1), 0), hit(row(), 0)]);
    clip_mut(&mut p)
        .lanes
        .push(Lane::Envelope(AutomationEnvelope {
            region: None,
            target: gain(),
            points: [(0, 0.8), (960, 0.9)]
                .map(|(time, value)| Breakpoint::new(BeatTime(time), value))
                .to_vec(),
        }));
    let mut play = Play::new(p, &[(message(1), COUNT), (row(), "surface.gain = 0.5")]);
    play.pass(0);
    assert_eq!(play.wrote, [(0, 0.6)]);
    assert_eq!(play.went, ["automate", "run", "send", "send"]);
}

#[test]
fn a_hit_its_chance_or_its_device_holds_back_writes_nothing() {
    let mut p = project(true, vec![hit(message(1), 0), hit(row(), 0)]);
    clip_mut(&mut p).events[0].chance = Chance::NEVER;
    let lines = [(message(1), COUNT), (row(), COUNT)];
    let mut play = Play::new(p.clone(), &lines);
    play.play(0..=600);
    assert_eq!(play.wrote, [(0, 0.1), (500, 0.2)], "the row alone");
    p.tracks[0]
        .devices
        .iter_mut()
        .find(|device| device.id == LIST)
        .unwrap()
        .active = false;
    let mut play = Play::new(p, &lines);
    play.play(0..=600);
    assert_eq!(play.level(play.at(600)), 0.0, "and it with its device off");
}

#[test]
fn a_stall_drops_no_run_and_keeps_their_order_and_their_beats() {
    let p = project(true, vec![hit(message(1), 0), hit(message(2), 480)]);
    let mut late = late::LateSends::new(&p);
    let mut play = Play::new(p, &[(message(1), COUNT), (message(2), "surface.gain = 0")]);
    play.pass(0);
    // Nothing for over two seconds. The sends too late to go are skipped, as the worker does.
    let now = play.at(2300);
    late.skip_stale(&mut play.planner, &play.clock, now, &Default::default());
    play.pass(2300);
    let expected: Vec<_> = (0..10)
        .map(|half| (half * 250, if half % 2 == 0 { 0.1 } else { 0.0 }))
        .collect();
    assert_eq!(play.wrote, expected);
    assert!(play.went.iter().filter(|went| **went == "send").count() < 4);
    // Each stands at its own beat, for a late output's read.
    assert_eq!(play.level(play.at(2010)), 0.1);
    assert_eq!(play.level(play.at(2260)), 0.0);
}

#[test]
fn an_edit_runs_no_beat_twice_and_none_behind_the_playhead() {
    let p = project(true, vec![hit(message(1), 480)]);
    let mut play = Play::new(p, &[(message(1), COUNT), (message(2), COUNT)]);
    play.play(0..=300);
    assert_eq!(play.wrote, [(250, 0.1)]);
    // An unrelated edit, then a hit added behind the playhead and one ahead of it.
    play.edit(300, |p| p.tracks[0].name = "renamed".into());
    play.edit(300, |p| {
        clip_mut(p).events.push(hit(message(2), 96));
        clip_mut(p).events.push(hit(message(2), 768));
    });
    play.play(300..=499);
    assert_eq!(play.wrote[1..], [(400, 0.2)]);
    play.play(500..=799);
    assert_eq!(play.wrote[2..], [(550, 0.3), (750, 0.4)]);
    // Its lanes in another order: the same beats, none again.
    play.edit(800, |p| clip_mut(p).lanes.reverse());
    play.play(800..=999);
    assert_eq!(play.wrote[4..], [(900, 0.5)]);
}

#[test]
fn a_lane_that_starts_to_write_mid_play_writes_from_the_playhead_on() {
    let p = project(true, vec![hit(message(1), 0), hit(message(1), 720)]);
    let mut play = Play::new(p, &[]);
    play.play(0..=200);
    play.edit(200, |p| *p = with_lines(p.clone(), &[(message(1), COUNT)]));
    play.play(200..=600);
    assert_eq!(play.wrote, [(375, 0.1), (500, 0.2)]);
}

/// A Triggers row's lines live on the track, not in the clip, and it starts to write as a lane does:
/// alone, and where a lane writes already on other beats.
#[test]
fn a_row_that_starts_to_write_mid_play_writes_from_the_playhead_on() {
    let p = project(true, vec![hit(row(), 0), hit(row(), 720)]);
    let mut play = Play::new(p, &[]);
    play.play(0..=200);
    play.edit(200, |p| *p = with_lines(p.clone(), &[(row(), COUNT)]));
    play.play(200..=600);
    assert_eq!(play.wrote, [(375, 0.1), (500, 0.2)]);

    let p = project(true, vec![hit(message(1), 0), hit(row(), 480)]);
    let mut play = Play::new(p, &[(message(1), COUNT)]);
    play.play(0..=200);
    play.edit(200, |p| *p = with_lines(p.clone(), &[(row(), COUNT)]));
    play.play(200..=800);
    let wrote = [(0, 0.1), (250, 0.2), (500, 0.3), (750, 0.4)];
    assert_eq!(play.wrote, wrote);
}

/// An edit on the very tick of a hit that has just gone: its old message went, so its new lines
/// don't run for it. A hit put on a tick where nothing went still plays, and so runs.
#[test]
fn an_edit_on_the_tick_of_a_hit_that_went_runs_nothing_for_it() {
    let p = project(true, vec![hit(message(1), 480)]);
    let mut play = Play::new(p.clone(), &[]);
    play.play(0..=250);
    assert_eq!(play.went, ["send"], "the hit went on the edit's tick");
    play.edit(250, |p| *p = with_lines(p.clone(), &[(message(1), COUNT)]));
    play.play(250..=800);
    assert_eq!(play.wrote, [(750, 0.1)]);

    let mut play = Play::new(p, &[(message(2), COUNT)]);
    play.play(0..=200);
    play.edit(200, |p| clip_mut(p).events.push(hit(message(2), 384)));
    play.play(200..=600);
    assert_eq!(play.wrote, [(200, 0.1)]);
}

/// A run carried out late writes after whatever has been set since its beat, and its messages read
/// there too: each sees the lines above it, and not those below.
#[test]
fn a_late_run_reads_where_its_own_writes_stand() {
    let mut p = project(true, vec![hit(message(1), 480)]);
    let Lane::Message(lane) = &mut clip_mut(&mut p).lanes[0] else {
        panic!("a message lane")
    };
    let block = "/a {surface.gain}\nsurface.gain += 0.1\n/a {surface.gain}";
    lane.block = MessageBlock::parse(block).unwrap();
    let mut play = Play::new(p, &[]);
    play.play(0..=200);
    // The values are taken in again 50 ms after the beat, before its run.
    let late = play.at(300);
    play.values.sync(&play.planner, &play.clock, late);
    let run = play.planner.plan(&play.clock, late).remove(0);
    let PlannedAction::Run { hits } = &run.action else {
        panic!("the beat's run goes first: {run:?}")
    };
    assert_eq!(run.at, play.at(250));
    let mut read = Vec::new();
    play.planner.run_lines(
        run.voice,
        hits,
        &mut play.values,
        run.at,
        &mut read,
        &mut Vec::new(),
    );
    assert_eq!(read, [Some(0.0), Some(f64::from(0.1_f32))]);
}

/// An output that sends early sends a beat's hit before the beat runs, so what it sent doesn't make
/// the beat over: an edit on the beat's tick neither loses its write nor makes a second.
#[test]
fn an_edit_on_a_beat_an_early_output_has_sent_keeps_its_run() {
    for ran in [false, true] {
        let mut p = project(true, vec![hit(message(1), 480)]);
        p.tracks[0].delay_ms = -100.0;
        let mut play = Play::new(p, &[(message(1), COUNT), (message(2), COUNT)]);
        play.play(0..=if ran { 250 } else { 249 });
        assert_eq!(play.went.contains(&"run"), ran);
        assert!(play.went.contains(&"send"), "the hit went early");
        // Another hit that writes, so the runs are rebuilt.
        play.edit(250, |p| clip_mut(p).events.push(hit(message(2), 720)));
        play.play(250..=800);
        assert_eq!(play.wrote, [(250, 0.1), (375, 0.2), (750, 0.3)], "{ran}");
    }
}

/// With a delay the ended voice stays for its late sends, and still runs nothing from its end on.
#[test]
fn a_stop_ends_the_runs_at_its_beat_and_a_relaunch_begins_them_again() {
    for delay in [0.0, 300.0] {
        let mut p = project(true, vec![hit(message(1), 0), hit(message(1), 480)]);
        p.tracks[0].delay_ms = delay;
        let mut play = Play::new(p, &[(message(1), COUNT)]);
        play.play(0..=400);
        // Relaunched on beat 1, where the first launch would have run too.
        play.planner.launch_at(TRACK, 0, BeatTime(960)).unwrap();
        play.play(401..=1100);
        let expected = [(0, 0.1), (250, 0.2), (500, 0.3), (750, 0.4), (1000, 0.5)];
        assert_eq!(play.wrote, expected, "{delay} ms late");
        // Stopped on beat 3, with that beat's hit not run. The value stays.
        play.planner.stops.insert(
            TRACK,
            planner::PendingStop {
                beat: BeatTime(3 * 960),
                scene: None,
                left: false,
                followed: None,
            },
        );
        play.play(1101..=2500);
        assert_eq!(play.wrote[5..], [(1250, 0.6)], "{delay} ms late");
        assert!(play.planner.voices.is_empty());
        assert_eq!(play.level(play.at(2500)), 0.6);
    }
}

#[test]
fn a_scenes_tempo_change_during_a_stall_keeps_the_runs_before_it() {
    let p = project(true, vec![hit(message(1), 0), hit(message(1), 480)]);
    let mut play = Play::new(p, &[(message(1), COUNT)]);
    play.pass(0);
    // From beat 1 (500 ms) at 60 BPM. The worker stalls past it, so the clock re-anchors there
    // before the run of 250 ms has gone.
    play.clock.schedule(TransportChange {
        beat: BeatTime(960),
        tempo: Some(Tempo::new(60.0).unwrap()),
        signature: None,
    });
    play.pass(700);
    assert_eq!(play.wrote, [(0, 0.1), (250, 0.2), (500, 0.3)]);
    play.play(701..=1100);
    assert_eq!(play.wrote[3..], [(1000, 0.4)]);
    assert!(play.planner.run_deadlines.is_empty());
}

#[test]
fn an_ended_voice_stays_until_its_last_run_has_gone() {
    let mut p = project(false, vec![hit(message(1), 480)]);
    p.tracks[0].route = Route::Outputs(vec![]);
    let mut play = Play::new(p, &[(message(1), COUNT)]);
    // The clip's end taken before its last hit has run.
    let silent = DueEvent {
        at: play.at(500),
        action: PlannedAction::TrackSilent(TRACK),
        voice: play.planner.voices[0].id,
        cursor: 0,
    };
    play.planner.consume(&silent);
    assert_eq!(play.planner.voices.len(), 1);
    play.pass(600);
    assert_eq!(play.wrote, [(250, 0.1)]);
    assert!(play.planner.voices.is_empty());
}

#[test]
fn a_one_shot_clip_on_a_muted_track_runs_its_last_hit() {
    let mut p = project(false, vec![hit(message(1), 0), hit(message(1), 959)]);
    p.tracks[0].mixer.active = false;
    let mut play = Play::new(p, &[(message(1), COUNT)]);
    play.pass(900);
    assert_eq!(play.wrote, [(0, 0.1), (499, 0.2)]);
}

#[test]
fn the_look_ahead_writes_nothing() {
    let p = project(true, vec![hit(message(1), 0)]);
    let mut play = Play::new(p, &[(message(1), COUNT)]);
    play.planner.lookahead = Duration::from_secs(3);
    let runs = |play: &Play| {
        let plan = play.planner.plan(&play.clock, play.start);
        let is_run = |event: &&DueEvent| matches!(event.action, PlannedAction::Run { .. });
        plan.iter().filter(is_run).count()
    };
    // Rebuilt ten times over, it plans the same runs and carries out none.
    for _ in 0..10 {
        assert_eq!(runs(&play), 7);
    }
    assert_eq!(play.level(play.at(3000)), 0.0);
    play.pass(0);
    assert_eq!(play.wrote, [(0, 0.1)], "one write for the beat now due");
}

/// With no setter in the set, or none that this clip hits, nothing looks for a run past one empty
/// check, and planning allocates what it does where the voice holds none at all.
#[test]
fn a_set_without_setters_plans_no_run_and_allocates_nothing_more() {
    let p = project(true, vec![hit(message(1), 0), hit(message(2), 480)]);
    let plan = |lines: &[Line]| {
        let mut play = Play::new(p.clone(), lines);
        play.planner.lookahead = Duration::from_secs(2);
        LOOKUPS.set(0);
        let mut planned = vec![];
        let count = allocations(|| planned = play.planner.plan(&play.clock, play.start));
        let runs = planned
            .iter()
            .filter(|event| matches!(event.action, PlannedAction::Run { .. }))
            .count();
        let held = play.planner.voices[0].runs.order.capacity();
        (count, runs, LOOKUPS.get(), held)
    };
    let (none, runs, lookups, held) = plan(&[]);
    assert_eq!((runs, lookups, held), (0, 0, 0));
    assert_eq!(
        plan(&[(row(), COUNT)]),
        (none, 0, 0, 0),
        "a lane it doesn't hit"
    );
    let (some, runs, lookups, held) = plan(&[(message(1), COUNT)]);
    assert!(some > none && runs == 5 && lookups > 0 && held > 0);
}

fn planned(at: Instant, voice: u64, action: PlannedAction) -> DueEvent {
    DueEvent {
        at,
        action,
        voice,
        cursor: 0,
    }
}

fn run() -> PlannedAction {
    PlannedAction::Run { hits: [].into() }
}

fn send(output: TrackId) -> PlannedAction {
    PlannedAction::Send {
        output,
        packet: None,
        follows: None,
        switch: None,
        refers: None,
        rehearsed: false,
    }
}

fn automate(output: TrackId) -> PlannedAction {
    PlannedAction::Automate {
        output,
        fields: vec![],
    }
}

/// While output 201 is part-way through a frame.
#[test]
fn a_run_takes_a_turn_past_held_sends_but_not_past_a_jump_or_its_own_voice() {
    let now = Instant::now();
    let turn =
        |events: Vec<DueEvent>| turns::turn_index(&events.into(), now, |output| output == OUT);
    assert_eq!(turn(vec![planned(now, 1, run())]), Some(0));
    let held = |voice| planned(now, voice, send(OUT));
    assert_eq!(turn(vec![held(2), planned(now, 1, run())]), Some(1));
    assert_eq!(turn(vec![held(1), planned(now, 1, run())]), None);
    let jump = planned(now, 3, automate(OUT));
    assert_eq!(turn(vec![held(2), jump, planned(now, 1, run())]), None);
}

/// As it waits for a due send.
#[test]
fn a_command_waits_for_a_due_run() {
    let now = Instant::now();
    let pending = [planned(now, 1, run())].into();
    assert_eq!(worker::next_send(&pending), Some(now));
}

/// Microseconds a clip that hits every sixteenth costs a pass, its lane holding fifteen setters above
/// a message or the message alone: to plan it, and to carry out one beat's lines. The two take
/// turns, so what the machine does meanwhile falls on both. Printed for reference.
#[test]
#[ignore = "paired cost measurement"]
fn setter_heavy_clip_cost_probe() {
    let events = || (0..4).map(|n| hit(message(1), n * 240)).collect();
    let mut heavy = project(true, events());
    let block = format!("{}/a {{surface.gain}}", "surface.gain += 0.01\n".repeat(15));
    let Lane::Message(lane) = &mut clip_mut(&mut heavy).lanes[0] else {
        panic!("a message lane")
    };
    lane.block = MessageBlock::parse(&block).unwrap();
    let mut plays = [project(true, events()), heavy].map(|p| Play::new(p, &[]));
    let mut plan = [vec![], vec![]];
    let mut carry = vec![];
    for round in 0..20_000 {
        for side in [round % 2, 1 - round % 2] {
            let play = &mut plays[side];
            let start = Instant::now();
            let planned = play.planner.plan(&play.clock, play.start);
            plan[side].push(start.elapsed().as_secs_f64() * 1e6);
            for event in planned {
                if let PlannedAction::Run { hits } = &event.action {
                    let start = Instant::now();
                    let values = &mut play.values;
                    let unwritten = play.planner.run_lines(
                        event.voice,
                        hits,
                        values,
                        event.at,
                        &mut Vec::new(),
                        &mut Vec::new(),
                    );
                    carry.push(start.elapsed().as_secs_f64() * 1e6);
                    assert!(unwritten.is_empty());
                    // A fresh log, as each beat finds once the last one's writes are taken in.
                    play.edit(0, |_| {});
                }
            }
        }
    }
    let median = |samples: &mut Vec<f64>| {
        samples.sort_by(f64::total_cmp);
        samples[samples.len() / 2]
    };
    let [plain, heavy] = &mut plan;
    println!(
        "setter_cost plan plain {:.2} us, setters {:.2} us, fifteen lines {:.2} us, n {}",
        median(plain),
        median(heavy),
        median(&mut carry),
        carry.len()
    );
}
