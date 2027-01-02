//! A sync that keeps what no edit reached gives what one that builds everything gives. Random edits,
//! turns of a control, launches and clock changes are played on the simulated worker twice, once with
//! every sync made to build, and the two must send the same datagrams at the same instants, publish
//! the same values and have every moved control stand in the same place.
//!
//! The set has envelopes of each shape (a ramp, a step, one that stops short, one with a loop of its
//! own) on tracks with delays both ways, a clip whose lines write a control its own envelope drives,
//! a span, and modulators on driven controls and on still ones, one of them an LFO that some of its own
//! lanes play.
use proptest::prelude::*;

use super::cluster_sim::*;
use super::values::sway::Sway;
use super::*;
use crate::edit::{self, DefinitionEdit, ProjectEdit};
use crate::model::*;

mod scripts;

/// Its clip writes; the next two play envelopes; the last holds numbers no lane drives.
const STRIPS: [TrackId; 4] = [TrackId(1), TrackId(2), TrackId(3), TrackId(4)];
const NUMBERS: usize = 6;
/// The last of the numbers' parameters has a second argument, which no lane drives: `argument` numbers it
/// after the rest. On the last strip the two are the ends of a span.
const HIGH: &str = "high";
const LINES: [&str; 3] = [
    "surface.level = 0.7\nsurface.box += 1\n/cue {surface.level}",
    "surface.cue += 1\n/cue {surface.cue}",
    "/cue {surface.level}",
];

#[derive(Clone, Copy, Debug)]
enum Act {
    Rename(usize),
    Mute(usize),
    Solo(usize),
    /// Where the track sends: A, B or both.
    To(usize, usize),
    /// The delay of an Output.
    OutputDelay(usize, f64),
    /// When a parameter sends.
    Mode(usize, usize, usize),
    Delay(usize, f64),
    Expand(usize),
    /// A device's switch, stored.
    Switch(usize),
    /// A stored value, changed by an edit of the set.
    Store(usize, usize, f64),
    /// The same by a hand on the control.
    Turn(usize, usize, f64),
    /// The first point of a lane.
    Point(usize, usize, f64),
    /// Where the step falls.
    Step(usize, u64),
    /// What the first clip's lines write.
    Lines(usize),
    /// The clip's loop: its first half, or all of it.
    Loop(usize, bool),
    /// A lane's own loop, there or gone.
    Unlink(usize, usize),
    /// A clip's hit, moved.
    Hit(u64),
    /// How far a parameter goes, in the definition.
    Range(usize, usize, f64),
    /// A parameter taken out of the definition, with its lane.
    Remove(usize, usize),
    /// The track to the front.
    Move(usize),
    /// The set as it stood this many edits ago.
    Undo(usize),
    Launch(usize),
    StopTrack(usize),
    Stop,
    Play,
    ReEnable,
    Tempo(f64),
    /// What the modulators move from now on: so many controls of a strip, from this one on.
    Modulate(usize, usize, usize),
    /// One of the LFO's own numbers, by a hand on it.
    TurnLfo(usize, f64),
    /// The same, stored by an edit of the set.
    StoreLfo(usize, f64),
    /// The step of the lane on it.
    LaneLfo(usize, f64),
    /// What the LFO keeps time with.
    SyncLfo(usize),
    /// The switch of one of its rows.
    RowLfo(usize),
    /// What the script of a clip says.
    Script(usize, usize),
    /// A lane taken out of its clip.
    Unlane(usize, usize),
    /// Nothing: a set sent again.
    Same,
}

/// The LFO, on the third strip, and its numbers in the order the acts have them. The first two have lanes.
const LFO: DeviceId = DeviceId(60);
const LFO_NUMBERS: [&str; 7] = [
    "depth-1",
    "phase",
    "depth-2",
    "wave",
    "rate",
    "free-rate",
    DEVICE_ON,
];
/// What it moves: a control with a lane that ramps, and one nothing drives.
const LFO_MOVES: [(usize, usize); 2] = [(1, 0), (3, 2)];

fn lfo_number(number: usize) -> ArgumentRef {
    let key = LFO_NUMBERS[number];
    let field = if key == DEVICE_ON {
        DEVICE_ON_FIELD
    } else {
        "value"
    };
    ArgumentRef {
        device: DeviceRef::Chain(LFO),
        parameter: ParameterKey(key.into()),
        field: FieldKey(field.into()),
    }
}

/// Sets one of the LFO's numbers, `place` of the way from its lowest to its highest.
fn set_lfo(p: &mut Project, number: usize, place: f64) -> Option<FieldRef> {
    let field = lfo_number(number).on(STRIPS[2]);
    let spec = p.field(&field)?.spec.into_owned();
    let value = spec.check(spec.min + place * (spec.max - spec.min)).ok()?;
    p.set_parameter_values(&field.parameter, vec![(field.field.clone(), value)])
        .ok()?;
    Some(field)
}

fn lfo(p: &mut Project) -> Option<&mut LfoDevice> {
    match &mut p.device_mut(LFO)?.kind {
        DeviceKind::Lfo(lfo) => Some(lfo),
        _ => None,
    }
}

fn act() -> impl Strategy<Value = Act> {
    let strip = || 0..STRIPS.len();
    let number = || 0..=NUMBERS;
    let value = || 0.0f64..1.0;
    let edits = prop_oneof![
        4 => strip().prop_map(Act::Rename),
        2 => strip().prop_map(Act::Mute),
        2 => strip().prop_map(Act::Solo),
        2 => (strip(), 0usize..3).prop_map(|(on, to)| Act::To(on, to)),
        2 => (0usize..2, -60.0f64..60.0).prop_map(|(on, ms)| Act::OutputDelay(on, ms)),
        1 => (strip(), number(), 0..SendMode::ALL.len()).prop_map(|(on, n, mode)| Act::Mode(on, n, mode)),
        2 => (strip(), -60.0f64..60.0).prop_map(|(on, ms)| Act::Delay(on, ms)),
        1 => strip().prop_map(Act::Expand),
        2 => strip().prop_map(Act::Switch),
        3 => (strip(), number(), value()).prop_map(|(on, n, v)| Act::Store(on, n, v)),
        3 => (strip(), number(), value()).prop_map(|(on, n, v)| Act::Turn(on, n, v)),
        3 => (strip(), number(), value()).prop_map(|(on, n, v)| Act::Point(on, n, v)),
        2 => (strip(), 1u64..479).prop_map(|(on, tick)| Act::Step(on, tick)),
        2 => (0..LINES.len()).prop_map(Act::Lines),
        2 => (strip(), any::<bool>()).prop_map(|(on, half)| Act::Loop(on, half)),
        2 => (strip(), number()).prop_map(|(on, n)| Act::Unlink(on, n)),
        1 => (0u64..960).prop_map(Act::Hit),
        2 => (strip(), number(), 0.3f64..3.0).prop_map(|(on, n, v)| Act::Range(on, n, v)),
        1 => (strip(), number()).prop_map(|(on, n)| Act::Remove(on, n)),
        1 => strip().prop_map(Act::Move),
        3 => (0..LFO_NUMBERS.len(), value()).prop_map(|(n, v)| Act::TurnLfo(n, v)),
        2 => (0..LFO_NUMBERS.len(), value()).prop_map(|(n, v)| Act::StoreLfo(n, v)),
        2 => (0usize..2, value()).prop_map(|(n, v)| Act::LaneLfo(n, v)),
        2 => (0..LfoSync::ALL.len()).prop_map(Act::SyncLfo),
        1 => (0..LFO_MOVES.len()).prop_map(Act::RowLfo),
        3 => (1usize..5).prop_map(Act::Undo),
        3 => Just(Act::Same),
    ];
    let plays = prop_oneof![
        3 => strip().prop_map(Act::Launch),
        2 => strip().prop_map(Act::StopTrack),
        1 => Just(Act::Stop),
        2 => Just(Act::Play),
        2 => Just(Act::ReEnable),
        1 => (60.0f64..180.0).prop_map(Act::Tempo),
        3 => (strip(), number(), 0..=NUMBERS)
            .prop_map(|(on, first, count)| Act::Modulate(on, first, count)),
    ];
    prop_oneof![5 => edits, 2 => plays]
}

/// What happens, and when.
fn acts() -> impl Strategy<Value = Vec<(Duration, Act)>> {
    prop::collection::vec((0u64..900_000, act()), 1..16).prop_map(|acts| {
        let mut acts: Vec<_> = acts.into_iter().map(|(at, act)| (US(at), act)).collect();
        acts.sort_by_key(|(at, _)| *at);
        acts
    })
}

fn argument(strip: usize, number: usize) -> ArgumentRef {
    let (parameter, field) = match strip {
        0 => (["cue", "level"][number % 2].to_owned(), "v"),
        _ if number == NUMBERS => (format!("p{}", NUMBERS - 1), HIGH),
        _ => (format!("p{number}"), "value"),
    };
    ArgumentRef {
        device: DeviceRef::Chain(DeviceId(STRIPS[strip].0)),
        parameter: ParameterKey(parameter),
        field: FieldKey(field.into()),
    }
}

fn set() -> Project {
    let mut p = super::carry_sim_tests::set(&[LINES[0]], 40.0);
    p.global_quantisation = GlobalQuantisation::None;
    let point = |time, value| Breakpoint::new(BeatTime(time), value);
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        target: argument(0, 1),
        points: vec![point(0, 0.0), point(960, 1.0)],
        region: None,
    }));
    for (strip, output, delay_ms) in [(1, A, 0.0), (2, B, 30.0), (3, A, 5.0)] {
        let mut track = ramp_track_on(output, STRIPS[strip].0, 1440);
        track.delay_ms = delay_ms;
        let clip = track.slots[0].clip.as_mut().unwrap();
        clip.lanes.truncate(NUMBERS);
        let shapes = [
            vec![point(0, 0.2), point(480, 0.2), point(480, 0.8)],
            vec![point(0, 0.0), point(300, 0.4)],
            vec![point(0, 0.5)],
        ];
        for (lane, points) in clip.lanes[1..].iter_mut().zip(shapes) {
            let Lane::Envelope(envelope) = lane else {
                unreachable!()
            };
            envelope.points = points;
        }
        if strip == 3 {
            track.slots[0].clip = None;
        }
        edit_built(STRIPS[strip].0, |definition| {
            definition.parameters[3].send_mode = SendMode::OnRelease;
            definition.parameters[4].send_mode = SendMode::EveryFrame;
            let fields = &mut definition.parameters[NUMBERS - 1].fields;
            fields.push(FieldDef {
                key: FieldKey(HIGH.into()),
                ..fields[0].clone()
            });
            if strip == 3 {
                fields[0].joint = Some(JointControl::new(JointKind::Span, 2));
            }
        });
        p.tracks.push(track);
    }
    adopt_built(&mut p);
    let mut lfo = Device::new(LFO, DeviceKind::Lfo(LfoDevice::default()));
    *lfo.kind.modulation_mut().unwrap() = (1..)
        .zip(LFO_MOVES)
        .map(|(id, (strip, number))| {
            let target = argument(strip, number).on(STRIPS[strip]);
            let range = p.modulation_range(&target).unwrap();
            ModulationRow::new(id, target, range)
        })
        .collect();
    p.tracks[2].devices.push(lfo);
    let clip = p.tracks[2].slots[0].clip.as_mut().unwrap();
    clip.lanes.extend((0..2).map(|number| {
        let [low, high] = [[0.1, 0.3], [0.0, 90.0]][number];
        Lane::Envelope(AutomationEnvelope {
            target: lfo_number(number),
            points: vec![point(0, low), point(360, low), point(360, high)],
            region: None,
        })
    }));
    p.validate().unwrap();
    p
}

/// The set as its client has it, and as it has been.
struct Client {
    now: Project,
    before: Vec<Project>,
}

impl Client {
    /// Do `act` to `sim`; false for an edit the set refuses, which does nothing.
    fn act(&mut self, act: Act, sim: &mut Sim) -> bool {
        let mut p = self.now.clone();
        let command = match act {
            Act::Turn(strip, number, value) => {
                let field = argument(strip, number).on(STRIPS[strip]);
                let values = vec![(field.field.clone(), value)];
                if p.set_parameter_values(&field.parameter, values).is_err() {
                    return false;
                }
                let edit = crate::ingress::ValueEdit::for_test(p.clone(), vec![field]);
                SchedulerCommand::UpdateParameters(edit)
            }
            Act::TurnLfo(number, place) => {
                let Some(field) = set_lfo(&mut p, number, place) else {
                    return false;
                };
                let edit = crate::ingress::ValueEdit::for_test(p.clone(), vec![field]);
                SchedulerCommand::UpdateParameters(edit)
            }
            Act::Launch(strip) => SchedulerCommand::Launch(STRIPS[strip], 0),
            Act::StopTrack(strip) => SchedulerCommand::StopTrack(STRIPS[strip]),
            Act::Stop => SchedulerCommand::Stop,
            Act::Play => SchedulerCommand::Play,
            Act::ReEnable => SchedulerCommand::ReEnableAutomation(None),
            Act::Tempo(bpm) => {
                p.tempo = Tempo::new(bpm).unwrap();
                SchedulerCommand::SetTempo(p.tempo)
            }
            Act::Modulate(strip, first, count) => {
                let moved = first..(NUMBERS + 1).min(first + count);
                let moved = moved.map(|number| argument(strip, number).on(STRIPS[strip]));
                sim.stages
                    .set_offsets(Sway::new(moved.collect(), 0.2).alone());
                // They count from the next sync on.
                SchedulerCommand::UpdateProject(p.clone())
            }
            Act::Undo(steps) => {
                let Some(place) = self.before.len().checked_sub(steps) else {
                    return false;
                };
                let tempo = p.tempo;
                p = Project {
                    tempo,
                    ..self.before[place].clone()
                };
                SchedulerCommand::UpdateProject(p.clone())
            }
            _ => {
                if edit(&mut p, act).is_none() || p.validate().is_err() {
                    return false;
                }
                SchedulerCommand::UpdateProject(p.clone())
            }
        };
        sim.command(command);
        self.before.push(std::mem::replace(&mut self.now, p));
        true
    }
}

fn edit(p: &mut Project, act: Act) -> Option<()> {
    let place = |p: &Project, strip: usize| p.tracks.iter().position(|t| t.id == STRIPS[strip]);
    match act {
        Act::Rename(strip) => {
            let at = place(p, strip)?;
            p.tracks[at].name.push('x');
        }
        Act::Mute(strip) => {
            let at = place(p, strip)?;
            let active = &mut p.tracks[at].mixer.active;
            *active = !*active;
        }
        Act::Delay(strip, ms) => {
            let at = place(p, strip)?;
            p.tracks[at].delay_ms = ms;
        }
        Act::Expand(strip) => {
            let at = place(p, strip)?;
            let device = p.tracks[at].devices.first_mut()?;
            device.expanded = !device.expanded;
        }
        Act::Switch(strip) => {
            let at = place(p, strip)?;
            let device = p.tracks[at].devices.first_mut()?;
            device.active = !device.active;
        }
        Act::Store(strip, number, value) => {
            let field = argument(strip, number).on(STRIPS[strip]);
            p.set_parameter_values(&field.parameter, vec![(field.field, value)])
                .ok()?;
        }
        Act::Point(strip, number, value) => {
            let at = place(p, strip)?;
            nth_envelope(p, at, number)?.points[0].value = value;
        }
        Act::Step(strip, tick) => {
            let at = place(p, strip)?;
            let points = &mut nth_envelope(p, at, 1)?.points;
            points[1].time = BeatTime(tick);
            points.get_mut(2)?.time = BeatTime(tick);
        }
        Act::Lines(text) => {
            let at = place(p, 0)?;
            let clip = p.tracks[at].slots[0].clip.as_mut()?;
            let lane = clip
                .lanes
                .iter_mut()
                .find(|lane| lane.message().is_some())?;
            let key = lane.message()?.key.clone();
            *lane = Lane::Message(MessageLane::parse(key, LINES[text]).ok()?);
        }
        Act::Script(strip, text) => scripts::write(p, strip, text)?,
        Act::Unlane(strip, number) => {
            let at = place(p, strip)?;
            let target = nth_envelope(p, at, number)?.target.clone();
            let clip = p.tracks[at].slots[0].clip.as_mut()?;
            let on = |lane: &Lane| lane.envelope().is_some_and(|lane| lane.target == target);
            clip.lanes.retain(|lane| !on(lane));
        }
        Act::Loop(strip, half) => {
            let at = place(p, strip)?;
            let clip = p.tracks[at].slots[0].clip.as_mut()?;
            clip.loop_end = if half { BeatTime(480) } else { clip.end };
        }
        Act::Unlink(strip, number) => {
            let at = place(p, strip)?;
            let mut region = p.tracks[at].slots[0].clip.as_ref()?.region();
            region.loop_end = BeatTime(720).min(region.end);
            let envelope = nth_envelope(p, at, number)?;
            envelope.region = match envelope.region {
                Some(_) => None,
                None => Some(region),
            };
        }
        Act::Hit(tick) => {
            let at = place(p, 0)?;
            let clip = p.tracks[at].slots[0].clip.as_mut()?;
            clip.events.first_mut()?.position = BeatTime(tick);
        }
        Act::Range(strip, number, most) => {
            let target = argument(strip, number);
            let edit = DefinitionEdit::SetFieldRange {
                entry: EntryKey(target.parameter.0),
                field: target.field,
                range: Some([0.0, most]),
            };
            define(p, strip, edit)?;
        }
        Act::Remove(strip, number) => {
            let keys = vec![EntryKey(argument(strip, number).parameter.0)];
            define(p, strip, DefinitionEdit::RemoveEntries { keys })?;
        }
        Act::Mode(strip, number, mode) => {
            let key = EntryKey(argument(strip, number).parameter.0);
            let mode = SendMode::ALL[mode];
            define(p, strip, DefinitionEdit::SetParameterSendMode { key, mode })?;
        }
        Act::Solo(strip) => {
            let at = place(p, strip)?;
            let solo = &mut p.tracks[at].mixer.solo;
            *solo = !*solo;
        }
        Act::To(strip, to) => {
            let at = place(p, strip)?;
            let to = [vec![A], vec![B], vec![A, B]][to].clone();
            p.tracks[at].route = Route::Outputs(to);
        }
        Act::OutputDelay(output, ms) => p.outputs[output].delay_ms = ms,
        Act::Move(strip) => {
            let at = place(p, strip)?;
            let track = p.tracks.remove(at);
            p.tracks.insert(0, track);
        }
        Act::StoreLfo(number, place) => {
            set_lfo(p, number, place)?;
        }
        Act::LaneLfo(number, place) => {
            let spec = p
                .field(&lfo_number(number).on(STRIPS[2]))?
                .spec
                .into_owned();
            let at = p.tracks.iter().position(|t| t.id == STRIPS[2])?;
            let lanes = &mut p.tracks[at].slots[0].clip.as_mut()?.lanes;
            let envelopes = lanes.iter_mut().filter_map(|lane| match lane {
                Lane::Envelope(envelope) => Some(envelope),
                _ => None,
            });
            let mut own = envelopes.filter(|lane| lane.target == lfo_number(number));
            own.next()?.points.last_mut()?.value = spec.min + place * (spec.max - spec.min);
        }
        Act::SyncLfo(sync) => lfo(p)?.sync = LfoSync::ALL[sync],
        Act::RowLfo(row) => {
            let row = lfo(p)?.rows.get_mut(row)?;
            row.on = !row.on;
        }
        Act::Same => {}
        _ => return None,
    }
    Some(())
}

/// Change the definition of a strip's Surface, as its editor does.
fn define(p: &mut Project, strip: usize, edit: DefinitionEdit) -> Option<()> {
    let definition = DefinitionId(STRIPS[strip].0);
    edit::apply(p, ProjectEdit::EditDefinition { definition, edit }).ok()?;
    Some(())
}

fn nth_envelope(p: &mut Project, track: usize, number: usize) -> Option<&mut AutomationEnvelope> {
    let clip = p.tracks[track].slots[0].clip.as_mut()?;
    let mut envelopes = clip.lanes.iter_mut().filter_map(|lane| match lane {
        Lane::Envelope(envelope) => Some(envelope),
        _ => None,
    });
    envelopes.nth(number)
}

/// What one look finds: the published values, where the moved controls stand, and the exact instants each
/// voice has still to send for.
#[derive(PartialEq)]
struct Look {
    values: Vec<AutomationValue>,
    moved: Vec<(FieldRef, f64)>,
    jumps: Vec<(u64, Arc<jumps::Jumps>)>,
}

fn seen(sim: &Sim) -> Look {
    let mut values = sim.stages.automation_values(sim.now);
    let name = |field: &FieldRef| format!("{field:?}");
    values.sort_by_key(|value| name(&value.field));
    let moved = sim.stages.modulated_values(sim.now);
    let voices = sim.planner.voices.iter();
    Look {
        values,
        moved: moved.fields.iter().cloned().zip(moved.values).collect(),
        jumps: voices.map(|v| (v.id, Arc::clone(&v.jumps))).collect(),
    }
}

/// One play: every datagram, every look, how many syncs kept what they found, and the acts refused.
struct Played {
    datagrams: Vec<Datagram>,
    looks: Vec<Look>,
    kept: usize,
    refused: Vec<Act>,
}

/// Plays `acts`, looking after each and a few times more; with `builds`, every sync builds.
fn played(set: &Project, acts: &[(Duration, Act)], builds: bool) -> Played {
    let sim = Sim::new(set.clone(), MS(20), MS(3)).on_the_wire();
    super::changed::take_all_as_changed(builds);
    let mut sim = sim.launched();
    let mut client = Client {
        now: (*sim.planner.project).clone(),
        before: Vec::new(),
    };
    let (mut looks, mut refused) = (Vec::new(), Vec::new());
    for &(at, act) in acts {
        sim.run_until(sim.start + at);
        if !client.act(act, &mut sim) {
            refused.push(act);
        }
        looks.push(seen(&sim));
        for _ in 0..3 {
            sim.run_until(sim.now + MS(7));
            looks.push(seen(&sim));
        }
    }
    sim.run_until(sim.start + MS(1200));
    looks.push(seen(&sim));
    super::changed::take_all_as_changed(false);
    Played {
        kept: sim.stages.values().syncs_kept(),
        datagrams: sim.datagrams,
        looks,
        refused,
    }
}

/// Plays `acts` both ways, compares the two, and gives the play that keeps.
fn agree(set: &Project, acts: &[(Duration, Act)]) -> Result<Played, TestCaseError> {
    let built = played(set, acts, true);
    let kept = played(set, acts, false);
    for (look, (a, b)) in built.looks.iter().zip(&kept.looks).enumerate() {
        prop_assert_eq!(&a.values, &b.values, "values at look {}", look);
        prop_assert_eq!(&a.moved, &b.moved, "moved at look {}", look);
        prop_assert!(a.jumps == b.jumps, "jumps at look {}", look);
    }
    for (at, (a, b)) in built.datagrams.iter().zip(&kept.datagrams).enumerate() {
        prop_assert_eq!(a, b, "datagram {}", at);
    }
    prop_assert_eq!(built.datagrams.len(), kept.datagrams.len());
    Ok(kept)
}

/// The same for acts that are each to be taken.
fn all_agree(set: &Project, acts: &[(Duration, Act)]) -> Played {
    let played = agree(set, acts).unwrap_or_else(|error| panic!("{acts:?}: {error}"));
    assert!(played.refused.is_empty(), "refused {:?}", played.refused);
    played
}

/// How many random plays: a few each time, and as many as `QTABLE_KEPT_CASES` says for a longer look.
fn cases() -> u32 {
    let asked = std::env::var("QTABLE_KEPT_CASES").ok();
    asked.and_then(|count| count.parse().ok()).unwrap_or(16)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: cases(),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn a_sync_that_keeps_sends_and_publishes_what_one_that_builds_does(acts in acts()) {
        agree(&set(), &acts)?;
    }
}

/// A launch's exact step on a late output, just after a tick whose frame waited for the hits around it:
/// the frame goes all the same, with a ramp beside the step, whether an edit came before it or not.
#[test]
fn a_frame_a_step_overtakes_still_goes() {
    let mut acts = vec![
        (US(0), Act::Lines(1)),
        (US(407), Act::ReEnable),
        (US(576_923), Act::Launch(2)),
    ];
    let level = |play: &Played| {
        let sent = play.datagrams.iter();
        let sent = sent.filter(|d| d.output == B && d.bytes.starts_with(b"/0/level\0"));
        sent.filter(|d| (640_000_000..656_000_000).contains(&d.at))
            .count()
    };
    assert_eq!(level(&all_agree(&set(), &acts)), 1);
    acts.push((US(638_739), Act::Rename(1)));
    assert_eq!(level(&all_agree(&set(), &acts)), 1);
}

/// A line wrote Level, its clip stopped, and a hand has moved it since: Re-Enable Automation, whose own
/// sync keeps what it finds, leaves it at the hand's value and not at the line's.
#[test]
fn a_control_re_enabled_with_no_clip_playing_stays_where_the_hand_put_it() {
    let acts = [
        Act::StopTrack(0),
        // The first sync past the stop, which finds the clip gone; the next can keep what it built.
        Act::Same,
        Act::Turn(0, 1, 0.0),
        Act::ReEnable,
    ];
    let played = all_agree(&set(), &each(&acts));
    assert!(played.kept > 0);
    let level = argument(0, 1).on(STRIPS[0]);
    let last = &played.looks.last().unwrap().values;
    let level = last.iter().find(|value| value.field == level).unwrap();
    assert_eq!(level.value, 0.0);
}

/// A late output has an edit's change still to come when a command that changes nothing is taken.
#[test]
fn a_change_still_on_its_way_to_a_late_output_is_sampled_when_it_comes() {
    let acts = [
        (US(176_807), Act::Stop),
        (US(243_406), Act::Step(2, 1)),
        (US(290_721), Act::Launch(1)),
        (US(295_658), Act::StopTrack(0)),
    ];
    all_agree(&set(), &acts);
}

/// The path under test is taken: an edit that reaches nothing driven, moved or written keeps it all.
#[test]
fn a_rename_a_mute_and_a_moved_hit_keep_what_plays() {
    let quiet = [
        Act::Rename(1),
        Act::Mute(2),
        Act::Solo(1),
        Act::To(1, 2),
        Act::OutputDelay(1, 10.0),
        Act::Hit(480),
        Act::Delay(1, 20.0),
        Act::Same,
    ];
    let played = all_agree(&set(), &each(&quiet));
    assert!(played.kept >= quiet.len(), "{} kept", played.kept);
    assert!(played.datagrams.len() > 100);
}

/// An edit that does reach a driven control takes effect at once, not at the next change of its lane.
#[test]
fn an_edited_envelope_takes_effect_at_once() {
    let mut sim = Sim::new(set(), MS(20), MS(3)).on_the_wire().launched();
    let mut client = Client {
        now: (*sim.planner.project).clone(),
        before: Vec::new(),
    };
    // A lane of one point, which nothing would look at again by itself.
    let field = argument(1, 3).on(STRIPS[1]);
    let stands = |sim: &Sim| {
        let values = sim.stages.automation_values(sim.now);
        let own = values.iter().find(|value| value.field == field);
        own.expect("a driven control").value
    };
    sim.run_until(sim.start + MS(300));
    assert_eq!(stands(&sim), 0.5);
    let sent = sim.datagrams.len();
    assert!(client.act(Act::Point(1, 3, 0.9), &mut sim));
    assert_eq!(stands(&sim), 0.9);
    // It goes with the next frame.
    let edited = sim.now;
    sim.run_until(edited + MS(20));
    let new = 0.9f32.to_be_bytes();
    let says = |sent: &Datagram| sent.bytes.windows(4).any(|bytes| bytes == new);
    assert!(sim.datagrams[sent..].iter().any(says));
}

/// Each act 100 ms after the one before it.
fn each(acts: &[Act]) -> Vec<(Duration, Act)> {
    (0..)
        .map(|n| MS(200 + 100 * n))
        .zip(acts.iter().copied())
        .collect()
}

/// Edits that reach something a sync built: were it kept, each would leave a control where it stood.
#[test]
fn an_edit_that_reaches_something_kept_has_it_built_again() {
    let set = set();
    for acts in [
        // The one control a modulator moves goes, and comes back.
        &[
            Act::Modulate(3, 0, 1),
            Act::Remove(3, 0),
            Act::Undo(1),
            Act::Same,
        ][..],
        // An end of a span pushes the other, which the edit doesn't name.
        &[
            Act::Modulate(3, 5, 1),
            Act::Turn(3, 5, 0.9),
            Act::Same,
            Act::Same,
        ],
        // How far a moved control may go.
        &[
            Act::Store(3, 0, 0.9),
            Act::Modulate(3, 0, 1),
            Act::Range(3, 0, 2.0),
            Act::Same,
        ],
        // The argument beside a driven one, which goes in the same message.
        &[Act::Store(1, NUMBERS, 0.9), Act::Same],
        // Lines that write a control nothing drove.
        &[
            Act::Lines(2),
            Act::Same,
            Act::Lines(1),
            Act::Same,
            Act::Same,
        ],
        // The stored value under what a stopped clip left.
        &[
            Act::StopTrack(1),
            Act::Same,
            Act::Store(1, 0, 0.9),
            Act::Same,
        ],
        // The same clip again, and one that stops.
        &[Act::Launch(1), Act::Same, Act::StopTrack(2), Act::Same],
        // A step that falls sooner, and a shorter loop.
        &[Act::Step(1, 300), Act::Same],
        &[Act::Loop(1, true), Act::Same],
        // Another tempo.
        &[Act::Tempo(90.0), Act::Same],
        // Each of an LFO's own numbers, by a hand and by an edit, what it counts from, a row and a lane.
        &[
            Act::TurnLfo(2, 0.9),
            Act::Same,
            Act::StoreLfo(2, 0.1),
            Act::Same,
        ],
        &[
            Act::TurnLfo(1, 0.6),
            Act::Same,
            Act::StoreLfo(3, 0.9),
            Act::Same,
        ],
        &[
            Act::TurnLfo(4, 0.9),
            Act::Same,
            Act::StoreLfo(6, 0.0),
            Act::Same,
        ],
        &[
            Act::LaneLfo(0, 0.9),
            Act::Same,
            Act::LaneLfo(1, 0.9),
            Act::Same,
        ],
        &[
            Act::SyncLfo(1),
            Act::Same,
            Act::RowLfo(1),
            Act::Same,
            Act::RowLfo(1),
        ],
        // A place in seconds, kept through a change of its rate, and another start for one in beats.
        &[
            Act::SyncLfo(2),
            Act::TurnLfo(5, 0.2),
            Act::Same,
            Act::Launch(2),
            Act::SyncLfo(0),
            Act::Launch(2),
            Act::Same,
        ],
        // What it holds while the transport is stopped, and lets go of.
        &[
            Act::Stop,
            Act::TurnLfo(6, 0.0),
            Act::Same,
            Act::TurnLfo(6, 1.0),
            Act::Same,
            Act::Play,
            Act::Same,
        ],
    ] {
        all_agree(&set, &each(acts));
    }
}

/// A late output doesn't play on what a control did before it was removed and brought back.
#[test]
fn a_control_that_went_and_came_back_starts_anew_on_a_late_output() {
    let acts = [
        (200, Act::Delay(1, 60.0)),
        (300, Act::Remove(1, 0)),
        (320, Act::Undo(1)),
        (340, Act::Same),
    ];
    all_agree(&set(), &acts.map(|(at, act)| (MS(at), act)));
}

/// One strip of the set, sending early, with these envelopes on its first controls and nothing that asks for
/// every frame, so that a frame goes only where something moves.
fn early(delay_ms: f64, stored: f64, envelopes: &[&[(u64, f64)]]) -> Project {
    let mut p = set();
    p.tracks.retain(|track| track.id == STRIPS[1]);
    p.tracks[0].delay_ms = delay_ms;
    let clip = p.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.lanes.truncate(envelopes.len());
    for (at, points) in envelopes.iter().enumerate() {
        let points = points
            .iter()
            .map(|&(time, value)| Breakpoint::new(BeatTime(time), value));
        nth_envelope(&mut p, 0, at).unwrap().points = points.collect();
    }
    let first = argument(1, 0).on(STRIPS[1]);
    p.set_parameter_values(&first.parameter, vec![(first.field, stored)])
        .unwrap();
    let own = |definition: &&Definition| definition.id.0 == STRIPS[1].0;
    let own: Vec<_> = p.definitions.iter().filter(own).cloned().collect();
    p.definitions = Definitions::kept(own.iter().map(|definition| {
        let mut definition = DefinitionData::clone(definition);
        definition.parameters[4].send_mode = SendMode::Continuous;
        definition
    }));
    p.validate().unwrap();
    p
}

/// An output that sends early has said a ramp to its end when its delay changes to one that hasn't
/// come to it: the edit itself has to say where the control stands, as nothing moves there yet.
#[test]
fn a_delay_that_changes_has_what_it_shifts_sampled_again() {
    // From 240 to 250 ms. The set stores where it ends, so that the edit's own value is no news.
    let p = early(-100.0, 0.8, &[&[(0, 0.2), (461, 0.2), (480, 0.8)]]);
    for at in [168, 170, 172] {
        let played = all_agree(&p, &[(MS(at), Act::Delay(1, -20.0))]);
        assert!(played.kept > 0);
    }
}

/// A ramp that ends after the last frame and just before another control's step, which goes off the
/// grid: the next frame is looked for from the step on, where the ramp's control moves no more, so a
/// sync has to sample it again though no value changed.
#[test]
fn a_sample_older_than_the_last_jump_is_taken_again() {
    // The ends are spread over a frame.
    for end in (480..=512).step_by(8) {
        let step = end + 6;
        let steps = [(0, 0.2), (step, 0.2), (step, 0.7)];
        let p = early(-60.0, 0.0, &[&[(0, 0.0), (end, 0.8)], &steps]);
        let stepped = Duration::from_secs_f64(step as f64 / 1920.0) - MS(60);
        let played = all_agree(&p, &[(stepped + US(1500), Act::Same)]);
        assert!(played.kept > 0);
    }
}

/// The same with no edit at all: the end of the ramp is sent, wherever it falls between two frames.
#[test]
fn a_ramp_that_ends_just_before_a_step_says_its_end() {
    for end in (480..=512).step_by(2) {
        let step = end + 6;
        let steps = [(0, 0.2), (step, 0.2), (step, 0.7)];
        let p = early(-60.0, 0.0, &[&[(0, 0.0), (end, 0.8)], &steps]);
        let played = all_agree(&p, &[]);
        let end_of_ramp = 0.8f32.to_be_bytes();
        let says = |d: &&Datagram| {
            d.bytes.starts_with(b"/parameter/p0\0") && d.bytes.ends_with(&end_of_ramp)
        };
        assert!(played.datagrams.iter().any(|d| says(&d)), "ends at {end}");
    }
}
