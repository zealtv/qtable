//! The promise of the stage every message passes: with no processor in the set, the same bytes
//! leave at the same instants (decided 2026-12-29). Random sets are played on the simulated
//! worker (`cluster_sim`), which puts every datagram on a logged wire with its instant: clip hits
//! and blocks of lines, manual hits, envelopes and their jumps, Every Frame, Refresh, Budget,
//! Bundle and a generator's stream, on tracks, in Groups, to Outputs and Main, under edits.
//!
//! Two checks hold it. A set with a Monitor in every gap of every chain, which changes nothing,
//! must send what the bare set sends. And two builds are compared by the digests of a fixed list
//! of sets, the old way against the new:
//!
//! `QTABLE_SENDS_WRITE=<file> cargo test -p qtable-engine --lib same_sends` on the one, then
//! `QTABLE_SENDS_READ=<file> cargo test …` on the other, on one machine (the sends hold sampled
//! curves, whose last bits may differ between platforms).
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

use super::cluster_sim::*;
use super::generators::LEAD;
use super::stream_sim_tests::{Load, block, generator_track};
use super::*;
use crate::model::*;

/// The Group that holds `INNER` and its own tracks.
pub(super) const OUTER: TrackId = TrackId(700);
pub(super) const INNER: TrackId = TrackId(701);
/// How long each set plays from the transport's start.
const PLAYED: Duration = Duration::from_millis(700);

/// What one track sends.
#[derive(Clone, Debug)]
enum Plays {
    /// A Surface's hits, at each sixteenth given.
    Hits(Vec<u64>),
    /// Hits of a message of the clip's own, a block of lines with typed arguments.
    Lines(Vec<u64>),
    /// Sixteen envelopes that jump where the clip wraps.
    Ramp(u64),
    /// One Level.
    Level(SendMode),
}

#[derive(Clone, Debug)]
struct Strip {
    plays: Plays,
    delay_ms: f64,
    /// Which of A, B and Main it is routed to; none: its Group's (or Main's).
    to: [bool; 3],
    /// 0: in no Group. 1: in the outer one. 2: in the one inside it.
    depth: u8,
}

#[derive(Clone, Debug)]
struct Out {
    frame_rate: f64,
    budget: Option<u32>,
    refresh: Option<f64>,
    bundle: bool,
    delay_ms: f64,
}

/// Something a hand does while the set plays, to the strip numbered.
#[derive(Clone, Copy, Debug)]
enum Act {
    Stop,
    Play,
    Launch,
    Fire(usize),
    Level(usize, f64),
    Mute(usize),
    Delay(usize, f64),
    Switch(usize),
    Host(usize),
}

/// One random set and what happens to it.
#[derive(Clone, Debug)]
pub(super) struct Set {
    strips: Vec<Strip>,
    outs: [Out; 3],
    main_sends: bool,
    /// The generator's load, its delay and its depth.
    stream: Option<(Load, f64, u8)>,
    acts: Vec<(Duration, Act)>,
    /// Frames leave a packet a pass and the stages keep live timing, as in the worker; otherwise
    /// each frame goes whole.
    as_the_worker: bool,
}

fn steps() -> impl Strategy<Value = Vec<u64>> {
    prop::collection::btree_set(0u64..16, 1..8).prop_map(|steps| steps.into_iter().collect())
}

fn strip() -> impl Strategy<Value = Strip> {
    let plays = prop_oneof![
        3 => steps().prop_map(Plays::Hits),
        2 => steps().prop_map(Plays::Lines),
        2 => (1u64..5).prop_map(|beats| Plays::Ramp(beats * 480)),
        1 => Just(Plays::Level(SendMode::EveryFrame)),
        1 => Just(Plays::Level(SendMode::Continuous)),
    ];
    let delay = prop_oneof![Just(0.0), -8.0f64..30.0];
    (plays, delay, any::<[bool; 3]>(), 0u8..3).prop_map(|(plays, delay_ms, to, depth)| Strip {
        plays,
        delay_ms,
        to,
        depth,
    })
}

fn out() -> impl Strategy<Value = Out> {
    (
        prop_oneof![Just(30.0), Just(60.0), 5.0f64..60.0],
        prop::option::weighted(0.3, 40u32..800),
        prop::option::weighted(0.4, 0.1f64..1.0),
        any::<bool>(),
        prop_oneof![Just(0.0), -4.0f64..12.0],
    )
        .prop_map(|(frame_rate, budget, refresh, bundle, delay_ms)| Out {
            frame_rate,
            budget,
            refresh,
            bundle,
            delay_ms,
        })
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        1 => Just(Act::Stop),
        1 => Just(Act::Play),
        1 => Just(Act::Launch),
        3 => (0usize..6).prop_map(Act::Fire),
        3 => (0usize..6, 0.0f64..1.0).prop_map(|(strip, level)| Act::Level(strip, level)),
        1 => (0usize..6).prop_map(Act::Mute),
        1 => (0usize..6, -5.0f64..20.0).prop_map(|(strip, ms)| Act::Delay(strip, ms)),
        1 => (0usize..6).prop_map(Act::Switch),
        1 => (0usize..2).prop_map(Act::Host),
    ]
}

pub(super) fn set() -> impl Strategy<Value = Set> {
    let load = (25u32..=60, 1usize..=40, 1usize..8, 0u64..40).prop_map(
        |(rate, messages, events_every, first)| Load {
            period: Duration::from_secs(1) / rate,
            messages,
            events_every,
            first: MS(first),
        },
    );
    (
        prop::collection::vec(strip(), 1..7),
        [out(), out(), out()],
        any::<bool>(),
        prop::option::weighted(0.7, (load, 0.0f64..20.0, 0u8..3)),
        prop::collection::vec((0u64..650_000, act()), 0..7),
        any::<bool>(),
    )
        .prop_map(|(strips, outs, main_sends, stream, acts, as_the_worker)| {
            let mut acts: Vec<_> = acts.into_iter().map(|(at, act)| (US(at), act)).collect();
            acts.sort_by_key(|(at, _)| *at);
            Set {
                strips,
                outs,
                main_sends,
                stream,
                acts,
                as_the_worker,
            }
        })
}

fn id(strip: usize) -> TrackId {
    TrackId(strip as u64 + 1)
}

impl Strip {
    fn track(&self, strip: usize) -> Track {
        let id = strip as u64 + 1;
        let ticks = |steps: &[u64]| steps.iter().map(|step| step * 240).collect::<Vec<_>>();
        let mut track = match &self.plays {
            Plays::Hits(steps) => clip_track(id, A, 0.0, 1920, &ticks(steps)),
            Plays::Lines(steps) => {
                let mut track = clip_track(id, A, 0.0, 1920, &[]);
                let clip = track.slots[0].clip.as_mut().unwrap();
                let key = MessageKey("m0".into());
                let text = format!("/own/{id} 1 0.5 word\n/own/{id}/second {{rand(0, 9)}}\n/go");
                let lane = MessageLane::parse(key.clone(), &text).unwrap();
                clip.lanes.push(Lane::Message(lane));
                clip.events = ticks(steps)
                    .into_iter()
                    .map(|tick| Event {
                        position: BeatTime(tick),
                        definition: HitRef::Message(key.clone()),
                        arguments: vec![],
                        variables: Default::default(),
                        chance: Default::default(),
                    })
                    .collect();
                track
            }
            Plays::Ramp(length) => ramp_track_on(A, id, *length),
            Plays::Level(mode) => {
                let mut track = Track::new(TrackId(id), "level", 1).with_probe();
                track.set_probe_on(true);
                track.probe_mut().level_output.address = format!("/level/{id}");
                track.probe_mut().level_output.send_mode = *mode;
                track
            }
        };
        track.delay_ms = self.delay_ms;
        track.route = route(self.to);
        track
    }
}

fn route(to: [bool; 3]) -> Route {
    let main = Project::default().main.id;
    let outputs: Vec<_> = [A, B, main]
        .into_iter()
        .zip(to)
        .filter_map(|(output, routed)| routed.then_some(output))
        .collect();
    match outputs[..] {
        [] => Route::Group,
        _ => Route::Outputs(outputs),
    }
}

impl Set {
    pub(super) fn project(&self) -> Project {
        // Members sit together: those in no Group, then the outer one's own, then the inner's.
        let mut placed: Vec<(u8, Track)> = self
            .strips
            .iter()
            .enumerate()
            .map(|(at, strip)| (strip.depth, strip.track(at)))
            .collect();
        if let Some((_, delay_ms, depth)) = self.stream {
            let mut track = generator_track(A, delay_ms);
            track.route = Route::Outputs(vec![A, B]);
            placed.push((depth, track));
        }
        placed.sort_by_key(|(depth, _)| *depth);
        let of = |least: u8| -> Vec<TrackId> {
            let within = placed.iter().filter(|(depth, _)| *depth >= least);
            within.map(|(_, track)| track.id).collect()
        };
        let (outer, inner) = (of(1), of(2));
        let tracks = placed.into_iter().map(|(_, track)| track).collect();
        let mut p = project(120.0, &[A, B], tracks);
        for (members, group) in [(&outer, OUTER), (&inner, INNER)] {
            if members.is_empty() {
                continue;
            }
            let mut track = Track::new_group(group, "group", 1);
            track.route = Route::single(B);
            track.delay_ms = 1.5;
            p.insert_group(track, members);
        }
        if !inner.is_empty() {
            p.track_mut(INNER).unwrap().group = Some(OUTER);
        }
        if self.main_sends {
            p.main.output = Track::new_output(TrackId(1), "", "127.0.0.1", 9)
                .output
                .clone();
        }
        let main = self.main_sends.then_some(&mut p.main);
        for (track, out) in p.outputs.iter_mut().chain(main).zip(&self.outs) {
            track.delay_ms = out.delay_ms;
            let stage = &mut track.output.as_mut().unwrap().stage;
            stage.frame_rate = out.frame_rate;
            stage.budget_on = out.budget.is_some();
            stage.budget = out.budget.unwrap_or(stage.budget);
            stage.refresh_on = out.refresh.is_some();
            stage.refresh = out.refresh.unwrap_or(stage.refresh);
            stage.bundle = out.bundle;
        }
        p.validate().unwrap();
        p
    }

    /// What `act` asks of the scheduler, and what it leaves of the set in `p`.
    fn command(&self, act: Act, p: &mut Project) -> Option<SchedulerCommand> {
        let track = |strip: usize| (strip < self.strips.len()).then(|| id(strip));
        match act {
            Act::Stop => return Some(SchedulerCommand::Stop),
            Act::Play => return Some(SchedulerCommand::Play),
            Act::Launch => return Some(SchedulerCommand::LaunchScene(SceneId(1))),
            Act::Fire(strip) => {
                let track = p.track(track(strip)?)?;
                let device = track.devices.iter().find(|d| d.surface().is_some())?;
                let events = device.kind.events(&p.definitions);
                let event = EventRef {
                    device: device.id,
                    key: events.first()?.key.clone(),
                };
                return Some(SchedulerCommand::FireEvent(track.id, event));
            }
            Act::Level(strip, level) => {
                let Plays::Level(_) = self.strips.get(strip)?.plays else {
                    return None;
                };
                p.track_mut(track(strip)?)?.probe_mut().level = level;
            }
            Act::Mute(strip) => {
                let track = p.track_mut(track(strip)?)?;
                track.mixer.active = !track.mixer.active;
            }
            Act::Delay(strip, ms) => p.track_mut(track(strip)?)?.delay_ms = ms,
            Act::Switch(strip) => {
                let track = p.track_mut(track(strip)?)?;
                let source =
                    |device: &&mut Device| device.kind.capabilities().role == DeviceRole::Source;
                let device = track.devices.iter_mut().find(source)?;
                device.active = !device.active;
            }
            // Another name for the same loopback address, so its values go again.
            Act::Host(output) => {
                let host = &mut p.outputs[output].destination_mut().unwrap().host;
                *host = if host == "127.0.0.1" {
                    "127.0.0.2"
                } else {
                    "127.0.0.1"
                }
                .into();
            }
        }
        Some(SchedulerCommand::UpdateProject(p.clone()))
    }

    /// Play the set, as `dress` leaves it, with everything it does; `each` looks at the simulated
    /// worker every quarter of a millisecond.
    pub(super) fn play(
        &self,
        dress: impl FnOnce(&mut Project),
        prepare: impl FnOnce(&mut Sim),
        mut each: impl FnMut(&mut Sim),
    ) -> Sim {
        let mut project = self.project();
        dress(&mut project);
        project.validate().unwrap();
        let mut sim = Sim::new(project, MS(20), MS(3)).on_the_wire();
        sim.resumable = self.as_the_worker;
        sim.live_timing = self.as_the_worker;
        prepare(&mut sim);
        let mut sim = sim.launched();
        let mut current = (*sim.planner.project).clone();
        for &(at, act) in &self.acts {
            if let Some(command) = self.command(act, &mut current) {
                sim.post_at(command, sim.start + at);
            }
        }
        let mut tick: u32 = 0;
        while sim.now < sim.start + PLAYED {
            let elapsed = sim.now.saturating_duration_since(sim.start);
            if let Some((load, ..)) = &self.stream {
                while load.first + load.period * tick <= elapsed + LEAD
                    && sim.blocks.try_send(block(load, u64::from(tick))).is_ok()
                {
                    tick += 1;
                }
            }
            sim.run_until((sim.now + US(250)).min(sim.start + PLAYED));
            each(&mut sim);
        }
        sim
    }
}

/// A set whose last frame, late by two delays, is part-way out 60 ms after a Stop at the end (found by
/// chance among the random ones, 2026-12-31).
pub(super) fn cut_mid_frame() -> Set {
    let out = |frame_rate, delay_ms| Out {
        frame_rate,
        budget: None,
        refresh: None,
        bundle: false,
        delay_ms,
    };
    Set {
        strips: vec![Strip {
            plays: Plays::Ramp(480),
            delay_ms: 24.57958117250648,
            to: [true, false, false],
            depth: 0,
        }],
        outs: [
            out(35.37612766802416, 0.0),
            out(30.0, 0.0),
            out(30.0, 9.896323321806094),
        ],
        main_sends: true,
        stream: None,
        acts: vec![],
        as_the_worker: true,
    }
}

/// A Monitor in every gap of every chain, every third one off.
pub(super) fn monitors_everywhere(project: &mut Project) {
    let strips = project.tracks.iter_mut();
    for track in strips
        .chain(&mut project.outputs)
        .chain([&mut project.main])
    {
        let sources = std::mem::take(&mut track.devices);
        let mut place = 0;
        let mut monitor = || {
            place += 1;
            let id = DeviceId(1_000_000 + track.id.0 * 100 + place);
            let mut device = Device::new(id, DeviceKind::Monitor(MonitorDevice::default()));
            device.active = !id.0.is_multiple_of(3);
            device
        };
        let mut devices = vec![monitor()];
        for source in sources {
            devices.extend([source, monitor()]);
        }
        track.devices = devices;
    }
}

/// The first `count` sets of one fixed list, whatever proptest's own seed.
pub(super) fn fixed_sets(count: usize) -> Vec<Set> {
    let mut runner = TestRunner::deterministic();
    let set = set();
    (0..count)
        .map(|_| set.new_tree(&mut runner).unwrap().current())
        .collect()
}

/// FNV-1a over every datagram's instant, output and bytes.
fn digest(datagrams: &[Datagram]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut add = |bytes: &[u8]| {
        for byte in bytes {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for sent in datagrams {
        add(&sent.at.to_le_bytes());
        add(&sent.output.0.to_le_bytes());
        add(&(sent.bytes.len() as u64).to_le_bytes());
        add(&sent.bytes);
    }
    hash
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 48,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// A Monitor changes nothing: with one in every gap of every chain, the same bytes leave at
    /// the same instants as from the bare set.
    #[test]
    fn monitors_everywhere_change_no_byte_and_no_instant(set in set()) {
        let bare = set.play(|_| {}, |_| {}, |_| {}).datagrams;
        let watched = set.play(monitors_everywhere, |_| {}, |_| {}).datagrams;
        for (at, (a, b)) in bare.iter().zip(&watched).enumerate() {
            prop_assert_eq!(a, b, "datagram {}", at);
        }
        prop_assert_eq!(bare.len(), watched.len());
    }
}

/// The fixed list reaches all three producers in every setting that matters, plays the same twice,
/// and, given another build's digests, sends what that build sends.
#[test]
fn a_fixed_list_of_sets_sends_what_another_build_sends() {
    let compare = std::env::var_os("QTABLE_SENDS_READ");
    let write = std::env::var_os("QTABLE_SENDS_WRITE");
    let count = if compare.is_some() || write.is_some() {
        400
    } else {
        24
    };
    let mut lines = Vec::new();
    let (mut hits, mut manual, mut frames, mut jumps, mut packets, mut bundles) =
        (0, 0, 0, 0, 0, 0);
    let mut main = 0;
    for (at, set) in fixed_sets(count).iter().enumerate() {
        let sim = set.play(|_| {}, |_| {}, |_| {});
        if at < 8 {
            let again = set.play(|_| {}, |_| {}, |_| {});
            assert_eq!(
                sim.datagrams, again.datagrams,
                "set {at} plays the same twice"
            );
        }
        hits += sim.sent.iter().filter(|sent| !sent.manual).count();
        manual += sim.sent.iter().filter(|sent| sent.manual).count();
        frames += sim.frames.len();
        jumps += sim
            .frames
            .iter()
            .filter(|f| f.profile.jump.is_some())
            .count();
        packets += sim.stream_sent.len();
        let bundled = |sent: &&Datagram| sent.bytes.starts_with(b"#bundle");
        bundles += sim.datagrams.iter().filter(bundled).count();
        let to_main = |sent: &&Datagram| sent.output != A && sent.output != B;
        main += sim.datagrams.iter().filter(to_main).count();
        let (digest, sent) = (digest(&sim.datagrams), sim.datagrams.len());
        lines.push(format!("{at} {sent} {digest:016x}"));
    }
    let reached = [hits, manual, frames, jumps, packets, bundles, main];
    println!("hits, manual, frames, jumps, packets, bundles, to Main: {reached:?}");
    assert!(reached.iter().all(|count| *count > 0), "{reached:?}");
    if let Some(path) = write {
        std::fs::write(path, lines.join("\n") + "\n").unwrap();
    }
    if let Some(path) = compare {
        let other = std::fs::read_to_string(path).unwrap();
        let other: Vec<_> = other.lines().collect();
        assert_eq!(other.len(), lines.len());
        for (theirs, ours) in other.iter().zip(&lines) {
            assert_eq!(theirs, ours, "set, datagrams, digest");
        }
    }
}
