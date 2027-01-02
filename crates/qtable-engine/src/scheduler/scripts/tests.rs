//! Scripts beside the clip's hits, a millisecond at a time: what goes, to which output and when, as the
//! tempo changes and clips are launched, stopped and edited. The thread is the real one; the clock isn't.
use super::*;
use crate::model::*;
use crate::scheduler::{DueEvent, PlannedAction};
use crate::script::{Emit, Hit, Mistake, Named, Program, Script, Turn, What};

mod edits;
mod launches;
mod places;
mod ramps;
mod runs;

pub const TRACK: TrackId = TrackId(1);
pub const OUT: TrackId = TrackId(201);
const LATE: TrackId = TrackId(202);
const EARLY: TrackId = TrackId(203);
const FIRST: ClipId = ClipId(1);
const SECOND: ClipId = ClipId(2);
const BEAT: u64 = TICKS_PER_BEAT;
/// A beat at 120 BPM, in ms.
const MS: u64 = 500;

/// What `text` plays as, in rows.
pub fn rows(text: &str) -> Arc<Playable> {
    let program = crate::script::read(text).unwrap_or_else(|mistakes| panic!("{mistakes:?}"));
    let p = project();
    let playable = Playable::new(text, program, &p.definitions, &p.tracks[0]);
    Arc::new(playable)
}

/// One track at 120 BPM with a looping clip of four beats and a hit, `/hit`, on each, in both slots.
pub fn project() -> Project {
    let mut p = crate::scheduler::tests::project(0.0, true);
    p.global_quantisation = GlobalQuantisation::None;
    let track = &mut p.tracks[0];
    let hits: Vec<_> = (0..4)
        .map(|beat| {
            let path = OscAddress::Absolute("/hit".into());
            let at = BeatTime(beat * BEAT);
            track.hit(&mut p.definitions, at, path, vec![], || DeviceId(1))
        })
        .collect();
    for slot in &mut track.slots {
        let clip = slot.clip.as_mut().unwrap();
        (clip.end, clip.loop_end) = (BeatTime(4 * BEAT), BeatTime(4 * BEAT));
        clip.events = hits.clone();
    }
    p.remove_unused_definitions();
    p
}

/// `p` with two more outputs, one 30 ms late and one 200 ms early.
fn spread(mut p: Project) -> Project {
    for (id, delay) in [(LATE, 30.0), (EARLY, -200.0)] {
        let mut output = Track::new_output(id, format!("{id:?}"), "127.0.0.1", 9999);
        output.delay_ms = delay;
        p.outputs.push(output);
    }
    p.tracks[0].route = Route::Outputs(vec![OUT, LATE, EARLY]);
    p
}

/// What went: when, in ms, where, and the message, a clip's hit as `/hit`.
type Went = (u64, TrackId, String);

struct Play {
    planner: Planner,
    clock: InternalClock,
    scripts: Scripts,
    values: Arc<Values>,
    start: Instant,
    now: u64,
    went: Vec<Went>,
}

impl Play {
    fn new(project: Project, texts: &[(ClipId, &str)]) -> Self {
        Self::with(
            project,
            texts.iter().map(|(clip, text)| (*clip, rows(text))),
        )
    }

    fn with(project: Project, programs: impl Iterator<Item = (ClipId, Arc<Playable>)>) -> Self {
        project.validate().unwrap();
        let mut planner = Planner::new(project, Duration::from_millis(12)).unwrap();
        planner.programs = programs.collect();
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        planner.frames_from = start;
        Self {
            planner,
            clock,
            scripts: Scripts::spawn().unwrap(),
            values: Arc::default(),
            start,
            now: 0,
            went: Vec::new(),
        }
    }

    fn launched(project: Project, text: &str) -> Self {
        let mut play = Self::new(project, &[(FIRST, text)]);
        play.launch(0, 0);
        play
    }

    fn instant(&self) -> Instant {
        self.start + Duration::from_millis(self.now)
    }

    fn launch(&mut self, slot: usize, beat: u64) {
        let at = BeatTime(beat * BEAT);
        self.planner.launch_at(TRACK, slot, at).unwrap();
        self.scripts.changed();
    }

    /// Stop the track at `beat`.
    fn stop(&mut self, beat: u64) {
        let stop = crate::scheduler::PendingStop {
            beat: BeatTime(beat * BEAT),
            scene: None,
            left: false,
            followed: None,
        };
        self.planner.stops.insert(TRACK, stop);
    }

    /// Ask, and wait for every answer.
    fn ask(&mut self) {
        let now = self.instant();
        let (planner, clock) = (&mut self.planner, &self.clock);
        self.scripts
            .ask_and_wait(planner, clock, &self.values, (now, None));
    }

    /// Carry out what is due by now.
    fn send(&mut self) {
        let now = self.instant();
        loop {
            let plan = self.planner.plan(&self.clock, now);
            let Some(event) = plan.into_iter().next().filter(|event| event.at <= now) else {
                break;
            };
            let at = event.at.saturating_duration_since(self.start);
            let at = (at.as_secs_f64() * 1000.0).round() as u64;
            let went = self.messages(&event);
            self.went
                .extend(went.into_iter().map(|(to, text)| (at, to, text)));
            self.planner.consume(&event);
        }
        self.planner.settle(&mut self.clock, now);
    }

    fn messages(&self, event: &DueEvent) -> Vec<(TrackId, String)> {
        let (output, ramp) = match &event.action {
            PlannedAction::Send { output, .. } => return vec![(*output, "/hit".into())],
            PlannedAction::Script {
                output: Some(output),
                ramp,
            } => (*output, *ramp),
            _ => return Vec::new(),
        };
        let hit = (self.planner).script_hit(event, (Some(output), ramp), &self.clock);
        let Some(super::RowHit {
            held, emit, draw, ..
        }) = hit
        else {
            assert!(ramp.is_some(), "a mark has its message");
            return Vec::new();
        };
        let block = held.playable.program.line(emit.line).unwrap();
        let sends = block.messages().filter_map(|(_, line)| {
            let packet = self
                .planner
                .script_packet(TRACK, line, draw, &no_references, output)
                .ok()??;
            let rosc::OscPacket::Message(message) = packet else {
                return None;
            };
            let args = message.args.iter().map(|arg| match arg {
                rosc::OscType::Int(value) => format!(" {value}"),
                rosc::OscType::Float(value) => format!(" {value}"),
                other => format!(" {other:?}"),
            });
            Some((output, message.addr + &args.collect::<String>()))
        });
        sends.collect()
    }

    fn play_to(&mut self, ms: u64) {
        while self.now < ms {
            self.ask();
            self.send();
            self.now += 1;
        }
    }

    /// When each message to `output` but the clip's hits went, and which.
    fn sent(&self, output: TrackId) -> Vec<(u64, &str)> {
        let went = self.went.iter();
        went.filter(|(_, to, text)| *to == output && text != "/hit")
            .map(|(at, _, text)| (*at, text.as_str()))
            .collect()
    }

    fn times(&self, output: TrackId) -> Vec<u64> {
        self.sent(output).iter().map(|(at, _)| *at).collect()
    }

    fn edit(&mut self, change: impl FnOnce(&mut Project)) {
        let mut project = (*self.planner.project).clone();
        change(&mut project);
        let now = self.instant();
        self.planner
            .update_project(project, &self.clock, now)
            .unwrap();
        self.scripts.changed();
    }

    /// Half or Double Speed on the clip in slot 1.
    fn speed(&mut self, change: SpeedChange) {
        let mut project = (*self.planner.project).clone();
        let edit = crate::edit::ProjectEdit::ChangeClipSpeed {
            track: TRACK,
            slot: 0,
            change,
        };
        crate::edit::apply(&mut project, edit).unwrap();
        let speeds = vec![crate::ingress::ClipSpeed {
            track: TRACK,
            clip: FIRST,
            doublings: change.doublings(),
        }];
        let update = crate::ingress::ValidatedProject::from_edit(project).with_speeds(speeds);
        let now = self.instant();
        self.planner
            .update_validated_project(update, &self.clock, now)
            .unwrap();
        self.scripts.changed();
    }

    /// Give the clip in `slot` the text, as the engine's edit does.
    fn write(&mut self, slot: usize, text: &str) {
        self.edit(|p| p.clip_mut(TRACK, slot).unwrap().script = text.into());
        let now = self.instant();
        let programs = self.planner.programs.rebuild(&self.planner.project);
        self.planner.take_programs(programs, &self.clock, now);
        self.scripts.changed();
    }

    fn tempo(&mut self, bpm: f64) {
        let now = self.instant();
        let tempo = Tempo::new(bpm).unwrap();
        assert!(self.planner.set_tempo(&mut self.clock, tempo, now));
        self.scripts.changed();
    }
}

/// A program that isn't rows: what it does in each stretch.
struct Made<F>(Arc<F>, MessageBlock);

impl<F: Fn(&mut Turn<'_>) + Send + Sync + 'static> Made<F> {
    fn playable(render: F) -> Arc<Playable> {
        let block = MessageBlock::parse("/made 1").unwrap();
        let program = Arc::new(Self(Arc::new(render), block));
        let p = project();
        let playable = Playable::new("made", program, &p.definitions, &p.tracks[0]);
        Arc::new(playable)
    }
}

impl<F: Fn(&mut Turn<'_>) + Send + Sync + 'static> Program for Made<F> {
    fn controls(&self) -> &[crate::script::ControlLine] {
        &[]
    }
    fn reads(&self) -> &[Named] {
        &[]
    }
    fn notices(&self) -> &[Mistake] {
        &[]
    }
    fn line(&self, _: u16) -> Option<&MessageBlock> {
        Some(&self.1)
    }
    fn mark(&self, _: u16, _: u16) -> Option<crate::script::Marked> {
        None
    }
    fn message(&self, _: u16, _: usize) -> Option<crate::script::Spot> {
        None
    }
    fn reached(&self, _: BeatTime, _: BeatTime) -> Vec<crate::script::Spot> {
        Vec::new()
    }
    fn start(&self, _: BeatTime) -> Box<dyn Script> {
        Box::new(Making(Arc::clone(&self.0)))
    }
}

struct Making<F>(Arc<F>);

impl<F: Fn(&mut Turn<'_>) + Send + Sync> Script for Making<F> {
    fn render(&mut self, turn: &mut Turn<'_>) {
        (self.0)(turn);
    }
}

fn emit(at: BeatTime) -> Emit {
    Emit {
        at,
        line: 1,
        mark: 0,
        hit: Hit::default(),
        what: What::Line,
    }
}

// ---- what goes when ----

#[test]
fn rows_go_on_their_beats_and_after_a_hit_at_the_same_instant() {
    let text = "x... .x.. /a {hit.note}\n1 . in 2  key c major /b {hit.note}";
    let text = text.replace("/a {hit.note}", "/a 1");
    let mut play = Play::launched(project(), &text);
    play.play_to(4 * MS);
    let went: Vec<_> = play.went.iter().map(|w| (w.0, w.2.as_str())).collect();
    assert_eq!(
        went,
        [
            (0, "/hit"),
            (0, "/a 1"),
            (0, "/b 60"),
            (500, "/hit"),
            (1000, "/hit"),
            (1000, "/b 60"),
            (1250, "/a 1"),
            (1500, "/hit"),
        ]
    );
}

#[test]
fn each_output_gets_every_message_once_shifted_by_its_delay() {
    let mut play = Play::new(spread(project()), &[(FIRST, "x in 1/2 /a 1")]);
    play.launch(0, 1);
    play.play_to(4 * MS);
    let on: Vec<u64> = (0..).map(|n| 500 + 250 * n).take(20).collect();
    let by = |shift: i64| {
        let shifted = on.iter().map(|at| at.saturating_add_signed(shift));
        shifted.take_while(|at| *at < 4 * MS).collect::<Vec<_>>()
    };
    assert_eq!(play.times(OUT), by(0));
    assert_eq!(play.times(LATE), by(30));
    assert_eq!(play.times(EARLY), by(-200));
}

/// A plan made again and again sends nothing twice, and every output's draw is the same.
#[test]
fn a_draw_in_a_message_is_the_same_for_every_output() {
    let text = "x*4 in 1 /a {rand(0, 1000000)}";
    let mut play = Play::new(spread(project()), &[(FIRST, text)]);
    play.launch(0, 1);
    play.play_to(4 * MS);
    let drawn = |output| {
        let sent = play.sent(output).into_iter();
        sent.map(|(_, text)| text.to_owned()).take(8).collect()
    };
    let first: Vec<String> = drawn(OUT);
    assert_eq!(first.len(), 8);
    let distinct: std::collections::BTreeSet<_> = first.iter().collect();
    assert!(distinct.len() > 6, "{first:?}");
    assert_eq!(first, drawn(LATE) as Vec<String>);
    assert_eq!(first, drawn(EARLY) as Vec<String>);
}

#[test]
fn a_change_of_tempo_drops_repeats_and_misplaces_nothing() {
    let mut play = Play::new(spread(project()), &[(FIRST, "x in 1/8 /a {hit.length}")]);
    play.launch(0, 1);
    let mut bpm = 120.0;
    while play.now < 3000 {
        let to = play.now + 37;
        play.play_to(to);
        bpm = if bpm > 200.0 { 70.0 } else { bpm + 23.0 };
        play.tempo(bpm);
    }
    play.play_to(play.now + 250);
    let counts = [OUT, LATE, EARLY].map(|output| play.times(output).len());
    // The late one is 30 ms of messages behind, the early one 200 ms ahead.
    assert!(
        counts[1] <= counts[0] && counts[0] < counts[2],
        "{counts:?}"
    );
    for output in [OUT, LATE, EARLY] {
        let times = play.times(output);
        let gaps = times.windows(2).map(|pair| pair[1].checked_sub(pair[0]));
        for gap in gaps {
            let gap = gap.unwrap_or_else(|| panic!("out of order: {times:?}"));
            // An eighth of a beat lasts 107 ms at 70 BPM and 37 at 201. A tempo taken while an early
            // output is ahead of the beat bunches or parts what it sends, by what it is ahead.
            let most = if output == EARLY { 520 } else { 110 };
            assert!(gap <= most, "{gap} in {times:?}");
        }
    }
    // What the late output sends keeps the instant its beat had, whatever the tempo did since.
    let (on, late) = (play.times(OUT), play.times(LATE));
    for (on, late) in on.iter().zip(&late) {
        assert!(late.abs_diff(on + 30) <= 1, "{on} and {late}");
    }
}

// ---- what a set without one pays ----

#[test]
fn a_clip_without_a_script_holds_none_and_looks_at_none() {
    let mut planner = Planner::new(project(), Duration::from_secs(4)).unwrap();
    let start = Instant::now();
    let mut clock = InternalClock::default();
    clock.play(start);
    planner.launch_at(TRACK, 0, BeatTime::ZERO).unwrap();
    LOOKS.set(0);
    let plan = planner.plan(&clock, start);
    assert!(plan.len() > 8);
    assert_eq!(LOOKS.get(), 0);
    assert!(planner.voices[0].script.is_none());
    let none: Programs = std::iter::empty().collect();
    assert!(none.get(FIRST).is_none());
}
