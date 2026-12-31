//! A clip whose speed changes while it plays goes on from the same point of its content, and every
//! output gets every hit once.
use super::automation::Automation;
use super::planner::PendingStop;
use super::*;
use crate::ingress::{ClipSpeed, ValidatedProject};
use crate::model::region::Region as Markers;
use crate::model::*;

const T: TrackId = TrackId(1);
/// How far ahead the player plans.
const AHEAD: Duration = Duration::from_millis(50);
/// A sixteenth.
const S: u64 = 240;
const B: u64 = 960;

fn markers(start: u64, end: u64, loop_start: u64, loop_end: u64, looping: bool) -> Markers {
    Markers {
        start: BeatTime(start),
        end: BeatTime(end),
        loop_start: BeatTime(loop_start),
        loop_end: BeatTime(loop_end),
        looping,
    }
}

fn set_markers(clip: &mut Clip, region: Markers) {
    clip.start = region.start;
    clip.end = region.end;
    clip.loop_start = region.loop_start;
    clip.loop_end = region.loop_end;
    clip.looping = region.looping;
}

/// A clip in slot 1 with a hit at each of `hits`, the nth to `/h<n>`, sent through an Output for each of
/// `delays`, in ms.
fn set(region: Markers, hits: &[u64], delays: &[f64]) -> Project {
    let mut p = super::tests::project(0.0, true);
    p.outputs = (201..)
        .zip(delays)
        .map(|(id, &delay_ms)| {
            let mut output = Track::new_output(TrackId(id), format!("out {id}"), "127.0.0.1", 9999);
            output.delay_ms = delay_ms;
            output
        })
        .collect();
    p.global_quantisation = GlobalQuantisation::None;
    p.follow_actions_enabled = true;
    let ids = p.outputs.iter().map(|output| output.id).collect();
    let track = &mut p.tracks[0];
    track.route = Route::Outputs(ids);
    let events = hits
        .iter()
        .enumerate()
        .map(|(n, &at)| {
            let path = OscAddress::Absolute(format!("/h{n}"));
            track.hit(&mut p.definitions, BeatTime(at), path, vec![], || {
                DeviceId(1)
            })
        })
        .collect();
    track.slots[1].clip.as_mut().unwrap().events.clear();
    let clip = track.slots[0].clip.as_mut().unwrap();
    clip.events = events;
    set_markers(clip, region);
    p
}

fn clip(p: &mut Project) -> &mut Clip {
    p.clip_mut(T, 0).unwrap()
}

/// A planner that steps through what is due, noting each hit: its Output, its number and its instant, no
/// sooner than the last press, since a hit can't go before the change that made it due.
struct Player {
    planner: Planner,
    clock: InternalClock,
    start: Instant,
    now: Instant,
    sent: Vec<(TrackId, usize, Instant)>,
    /// Every message, as it went, and when.
    heard: Vec<(TrackId, rosc::OscMessage, Instant)>,
}

impl Player {
    fn new(project: Project, launch: u64) -> Self {
        project.validate().unwrap();
        let start = Instant::now();
        let mut clock = InternalClock::default();
        clock.play(start);
        let mut planner = Planner::new(project, AHEAD).unwrap();
        planner.launch_at(T, 0, BeatTime(launch)).unwrap();
        Self {
            planner,
            clock,
            start,
            now: start,
            sent: Vec::new(),
            heard: Vec::new(),
        }
    }

    fn at(&self, beat: u64) -> Instant {
        self.clock.instant_at(BeatTime(beat)).unwrap()
    }

    /// Carry out everything due by `until`, planning a little ahead as the worker does.
    fn play_to(&mut self, until: Instant) {
        loop {
            let plan = self.planner.plan(&self.clock, self.now);
            let mut due = plan
                .into_iter()
                .filter(|event| event.at <= until)
                .peekable();
            if due.peek().is_none() {
                if self.now + AHEAD >= until {
                    break;
                }
                self.now += AHEAD;
            }
            for event in due {
                self.now = self.now.max(event.at);
                self.planner.consume_action(&event).unwrap();
                match event.action {
                    PlannedAction::Send {
                        output,
                        packet: Some(OscPacket::Message(message)),
                        ..
                    } => {
                        if let Ok(hit) = message.addr.trim_start_matches("/h").parse() {
                            self.sent.push((output, hit, self.now));
                        }
                        self.heard.push((output, message, self.now));
                    }
                    PlannedAction::Send { .. }
                    | PlannedAction::Automate { .. }
                    | PlannedAction::Run { .. } => {}
                    // It changes what is to come.
                    _ => break,
                }
            }
        }
        self.now = until;
    }

    fn update(&mut self, project: Project, speeds: Vec<ClipSpeed>) {
        let update = ValidatedProject::from_edit(project).with_speeds(speeds);
        self.planner
            .update_validated_project(update, &self.clock, self.now)
            .unwrap();
    }

    /// Half or Double Speed on the clip in `slot`, now.
    fn press(&mut self, slot: usize, change: SpeedChange) {
        let mut project = (*self.planner.project).clone();
        let id = project.clip(T, slot).unwrap().id;
        let track = T;
        let edit = crate::edit::ProjectEdit::ChangeClipSpeed {
            track,
            slot,
            change,
        };
        crate::edit::apply(&mut project, edit).unwrap();
        self.update(project, vec![speed(id, change.doublings())]);
    }

    fn position(&self, voice: usize, beat: u64) -> u64 {
        let voice = &self.planner.voices[voice];
        let clip = self.planner.project.clip(T, voice.slot).unwrap();
        voice.timeline(clip).position_at(BeatTime(beat)).0
    }

    fn follow(&self, voice: usize) -> Option<u64> {
        let beat = self.planner.follow_beat(&self.planner.voices[voice]);
        beat.map(|beat| beat.0)
    }
}

fn speed(clip: ClipId, doublings: i32) -> ClipSpeed {
    ClipSpeed {
        track: T,
        clip,
        doublings,
    }
}

struct Random(u64);
impl Random {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) % bound
    }
    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len() as u64) as usize]
    }
}

/// The hits of a clip in the order it plays them, each with the ticks of content before it, at the speed
/// it was launched at. Nothing here comes from `Timeline`.
fn played(region: Markers, hits: &[u64], until: u64) -> Vec<(usize, u64)> {
    let within = |from: u64, to: u64, before: u64| {
        let mut pass: Vec<_> = hits
            .iter()
            .enumerate()
            .filter(|&(_, &at)| at >= from && at < to)
            .map(|(n, &at)| (n, before + at - from))
            .collect();
        pass.sort_by_key(|&(_, at)| at);
        pass
    };
    if !region.looping {
        return within(region.start.0, region.end.0, 0);
    }
    // A Start past the loop wraps into it.
    let start = match region.start.0.checked_sub(region.loop_end.0) {
        Some(past) => region.loop_start.0 + past % (region.loop_end.0 - region.loop_start.0),
        None => region.start.0,
    };
    let mut all = within(start, region.loop_end.0, 0);
    let mut before = region.loop_end.0 - start;
    while before < until {
        all.extend(within(region.loop_start.0, region.loop_end.0, before));
        before += region.loop_end.0 - region.loop_start.0;
    }
    all
}

/// When each hit is to go to an Output `delay` ms late, `presses` each being a beat and the doublings
/// made there: at its beat by the speeds so far, or at the press that brought that into the past.
fn expected(content: f64, launch: u64, presses: &[(f64, i32)], delay: f64) -> Vec<f64> {
    let ms = |beat: f64| beat / B as f64 * 500.0;
    // From each press on: its beat, the content played by it, and the content a tick plays after it.
    let mut parts = vec![(launch as f64, 0.0, 1.0)];
    for &(beat, doublings) in presses {
        // One still to start is where it starts.
        let beat = beat.max(launch as f64);
        let &(from, played, rate) = parts.last().unwrap();
        parts.push((
            beat,
            played + (beat - from).max(0.0) * rate,
            rate * f64::from(-doublings).exp2(),
        ));
    }
    let mut maybe = Vec::new();
    for known in 1..=parts.len() {
        let part = parts[..known].iter().rev();
        let mut part = part.filter(|&&(_, played, _)| played <= content);
        let &(from, played, rate) = part.next().unwrap();
        let due = ms(from + (content - played) / rate) + delay;
        let due = if known == 1 {
            due
        } else {
            due.max(ms(presses[known - 2].0))
        };
        let next = presses.get(known - 1).map(|&(beat, _)| ms(beat));
        // Within a hair of the press, it may go before or after.
        if next.is_none_or(|next| due < next + 3.0) {
            maybe.push(due);
        }
        if next.is_none_or(|next| due < next - 3.0) {
            break;
        }
    }
    maybe
}

/// Random clips, presses and offsets. Each Output gets every hit, once, in the order of the content, at
/// the instant the speed of the day gives it.
#[test]
fn every_output_gets_each_hit_once_and_on_time_through_changes_of_speed() {
    const DELAYS: [f64; 4] = [0.0, 340.0, -290.0, -35.0];
    let regions = [
        markers(0, 8 * S, 0, 8 * S, true),
        markers(2 * S, 16 * S, 4 * S, 12 * S, true),
        markers(8 * S, 16 * S, 0, 6 * S, true), // Start two sixteenths into the loop
        markers(2 * S, 14 * S, 0, 16 * S, false),
    ];
    let mut random = Random(7);
    let mut rounded = 0;
    for case in 0..240 {
        let region = regions[case % regions.len()];
        let mut hits: Vec<u64> = (0..64)
            .map(|n| {
                (
                    n * S / 4,
                    random.pick(&[0, 0, 0, 1, 2, 31]),
                    random.below(3),
                )
            })
            .filter(|&(_, _, kept)| kept > 0)
            .map(|(at, off, _)| at + off)
            .collect();
        // Stored in any order.
        for n in (1..hits.len()).rev() {
            hits.swap(n, random.below(n as u64 + 1) as usize);
        }
        let launch = random.pick(&[0, 0, 4 * B]);
        let mut player = Player::new(set(region, &hits, &DELAYS), launch);
        let mut beat = random.below(5 * B);
        let mut presses = Vec::new();
        for _ in 0..1 + random.below(3) {
            let at = player.at(beat) + Duration::from_micros(random.below(500));
            player.play_to(at);
            // Undone too: back to the very clip it was, whatever was rounded.
            let before = Arc::clone(&player.planner.project);
            let change = random.pick(&[SpeedChange::Half, SpeedChange::Double]);
            let id = ClipId(1);
            player.press(0, change);
            presses.push((beat as f64, change.doublings()));
            if random.below(3) == 0 {
                beat += random.below(B);
                let at = player.at(beat);
                player.play_to(at);
                player.update((*before).clone(), vec![speed(id, -change.doublings())]);
                presses.push((beat as f64, -change.doublings()));
                rounded += usize::from(hits.iter().any(|at| at % 2 == 1));
            }
            beat += random.below(3 * B);
        }
        let end = player.at(beat + 6 * B);
        player.play_to(end);
        for (output, delay) in (201..).map(TrackId).zip(DELAYS) {
            let sent: Vec<_> = player.sent.iter().filter(|sent| sent.0 == output).collect();
            let all = played(region, &hits, 80 * B);
            for (n, &&(_, hit, at)) in sent.iter().enumerate() {
                let (wanted, content) = all[n];
                assert_eq!(hit, wanted, "case {case}, {delay} ms, hit {n}: {presses:?}");
                let at = at.saturating_duration_since(player.start).as_secs_f64() * 1000.0
                    - player.start.saturating_duration_since(at).as_secs_f64() * 1000.0;
                let wanted = expected(content as f64, launch, &presses, delay);
                assert!(
                    wanted
                        .iter()
                        .any(|wanted| (at - wanted.max(0.0)).abs() < 5.0),
                    "case {case}, {delay} ms, hit {n}: {at} for {wanted:?}, {presses:?}"
                );
            }
            // None is missing at the end.
            if let Some(&(_, content)) = all.get(sent.len()) {
                let wanted = expected(content as f64, launch, &presses, delay);
                let end = (beat + 6 * B) as f64 / B as f64 * 500.0;
                assert!(
                    wanted.iter().any(|wanted| *wanted > end - 5.0),
                    "case {case}, {delay} ms: hit {} never went",
                    sent.len()
                );
            }
        }
    }
    assert!(rounded > 20, "too few cases with a rounded time: {rounded}");
}

fn ramp(p: &mut Project, region: Option<Markers>, points: &[(u64, f64)]) {
    p.tracks[0].set_probe_on(true);
    let points = points
        .iter()
        .map(|&(at, value)| Breakpoint::new(BeatTime(at), value))
        .collect();
    clip(p).lanes.push(Lane::Envelope(AutomationEnvelope {
        target: ArgumentRef::probe_level(T),
        region,
        points,
    }));
}

/// What the envelope says at `beat`, and whether it plays.
fn level(automation: &Automation, player: &Player, beat: u64) -> (f64, AutomationState) {
    let values = automation.values(player.at(beat));
    assert_eq!(values.len(), 1);
    (values[0].value, values[0].state)
}

/// The value sent goes on from where it was, for a lane of the clip's own time and for an Unlinked one
/// with a loop of its own, in the intro, in the first pass and in later ones.
#[test]
fn envelopes_go_on_from_the_same_point_at_the_new_speed() {
    let own = markers(B, 8 * B, 2 * B, 5 * B, true);
    let regions = [
        (markers(0, 4 * B, 0, 4 * B, true), None),
        (markers(B, 12 * B, 4 * B, 8 * B, true), None),
        (markers(0, 4 * B, 0, 4 * B, true), Some(own)),
        (markers(2 * B, 12 * B, 0, 8 * B, true), Some(own)),
    ];
    for (region, lane) in regions {
        for change in [SpeedChange::Half, SpeedChange::Double] {
            for launch in [0, 8 * B] {
                // Off the beat; the later ones long after a whole pass.
                for after in [B / 2 + 14, 2 * B + 100, 6 * B + 334, 41 * B + 18] {
                    let mut p = set(region, &[0], &[0.0, 400.0]);
                    ramp(&mut p, lane, &[(0, 0.0), (12 * B, 1.0)]);
                    let mut player = Player::new(p, launch);
                    let mut automation = Automation::default();
                    automation.sync(&player.planner, &player.clock, player.start);
                    let press = launch + after;
                    // As it would have gone on, at the old speed.
                    let whole = automation.clone();
                    player.play_to(player.at(press));
                    player.press(0, change);
                    automation.sync(&player.planner, &player.clock, player.now);
                    for on in [0, 120, 2 * B, 5 * B + 240, 30 * B] {
                        let content = match change {
                            SpeedChange::Half => on / 2,
                            SpeedChange::Double => on * 2,
                        };
                        let (now, state) = level(&automation, &player, press + on);
                        let (was, _) = level(&whole, &player, press + content);
                        // Within two ticks of it.
                        assert!(
                            (now - was).abs() < 2.1 / (12 * B) as f64,
                            "{change:?} {after} after {launch}, {on} on: {now}, not {was}; {region:?}"
                        );
                        assert_eq!(state, AutomationState::Following);
                    }
                    // What was sent before the press is still what the receiver was told.
                    let early = press - 60;
                    let (then, was) = (
                        level(&automation, &player, early).0,
                        level(&whole, &player, early).0,
                    );
                    assert!((then - was).abs() < 1e-9);
                }
            }
        }
    }
}

/// An early track's envelope is read ahead of the beat: it reaches a point as much ahead of the playhead as
/// it did, at the new speed. A late one's says what it owes of the old speed first.
#[test]
fn a_late_or_early_envelope_reads_the_same_history_as_its_beat() {
    let mut p = set(markers(0, 8 * B, 0, 8 * B, true), &[0], &[0.0, 400.0]);
    ramp(&mut p, None, &[(0, 0.0), (8 * B, 0.8)]);
    let mut player = Player::new(p, 0);
    let mut automation = Automation::default();
    automation.sync(&player.planner, &player.clock, player.start);
    player.play_to(player.at(2 * B));
    player.press(0, SpeedChange::Half);
    automation.sync(&player.planner, &player.clock, player.now);
    let at = |beat| level(&automation, &player, beat).0;
    // Half a beat late, at the press, then once the old speed is paid out.
    assert!((at(2 * B - B / 2) - 0.15).abs() < 1e-3);
    assert!((at(2 * B) - 0.2).abs() < 1e-3);
    // Half a beat early at the press: half as far ahead in the content.
    assert!((at(2 * B + B / 2) - 0.225).abs() < 1e-3);
}

#[test]
fn a_linked_follow_action_moves_with_the_end_and_an_unlinked_one_counts_from_the_launch() {
    // Launched at beat 4 and pressed 3 beats in; the clip is 8 long from Start to its loop's end, and 4 round.
    for (change, linked, twice) in [
        (SpeedChange::Half, 4 + 3 + 10, 4 + 3 + 18),
        (SpeedChange::Double, 0, 0),
    ] {
        for (multiplier, wanted) in [((1, 1), linked), ((3, 2), linked + 4), ((2, 1), twice)] {
            for is_linked in [true, false] {
                let mut p = set(markers(0, 8 * B, 4 * B, 8 * B, true), &[0], &[0.0]);
                let follow = &mut clip(&mut p).follow_actions;
                follow.actions.enabled = true;
                follow.linked = is_linked;
                follow.multiplier = FollowMultiplier::new(multiplier.0, multiplier.1).unwrap();
                follow.time = BeatTime(11 * B);
                let mut player = Player::new(p, 4 * B);
                player.play_to(player.at(7 * B));
                player.press(0, change);
                let wanted = match (is_linked, change) {
                    (false, _) => 15 * B,
                    (_, SpeedChange::Half) => wanted * B,
                    // 5 of the 8 beats were left, then 2 more or 4: half of it.
                    (_, SpeedChange::Double) => {
                        let left = 5 + 4 * (multiplier.0 - multiplier.1) / multiplier.1;
                        7 * B + u64::from(left) * B / 2
                    }
                };
                assert_eq!(
                    player.follow(0),
                    Some(wanted),
                    "{change:?} {multiplier:?} {is_linked}"
                );
            }
        }
    }
}

/// Pressed late in a clip, the follow action used to fall in the past and be passed over.
#[test]
fn a_follow_action_near_the_end_still_goes_after_double_speed() {
    let mut p = set(markers(0, 8 * B, 0, 8 * B, true), &[0], &[0.0]);
    let follow = &mut clip(&mut p).follow_actions;
    follow.actions.enabled = true;
    follow.actions.action_a = FollowAction::Next;
    let mut player = Player::new(p, 0);
    player.play_to(player.at(7 * B));
    player.press(0, SpeedChange::Double);
    assert_eq!(player.follow(0), Some(7 * B + B / 2));
    player.play_to(player.at(8 * B));
    let voices = &player.planner.voices;
    let playing = voices.iter().find(|voice| voice.slot == 1).unwrap();
    assert_eq!(playing.launch, BeatTime(7 * B + B / 2));
}

/// A Legato clip takes its place over from the one before, but counts its follow action from its own launch.
#[test]
fn a_legato_clip_keeps_its_place_and_its_own_count_to_the_follow_action() {
    let mut p = set(markers(0, 8 * B, 0, 8 * B, true), &[0], &[0.0]);
    let first = clip(&mut p).clone();
    let second = p.clip_mut(T, 1).unwrap();
    *second = Clip {
        id: second.id,
        legato: true,
        ..first
    };
    second.follow_actions.actions.enabled = true;
    let mut player = Player::new(p, 0);
    player.play_to(player.at(3 * B));
    player.planner.launch_at(T, 1, BeatTime(3 * B)).unwrap();
    player.play_to(player.at(5 * B));
    let voice = player.planner.voices.len() - 1;
    assert_eq!(player.position(voice, 5 * B), 5 * B);
    assert_eq!(player.follow(voice), Some(11 * B));
    player.press(1, SpeedChange::Half);
    assert_eq!(player.position(voice, 5 * B), 10 * B);
    assert_eq!(player.position(voice, 6 * B), 11 * B);
    assert_eq!(player.follow(voice), Some(17 * B));
    // The next Legato clip takes over the place it has now.
    player.play_to(player.at(6 * B));
    let mut project = (*player.planner.project).clone();
    clip(&mut project).legato = true;
    player.update(project, vec![]);
    player.planner.launch_at(T, 0, BeatTime(6 * B)).unwrap();
    let voice = player.planner.voices.len() - 1;
    assert_eq!(player.position(voice, 6 * B), 11 * B % (8 * B));
}

/// A clip, or an Unlinked lane, that has reached its End stays there, launched at the set's first beat or
/// later.
#[test]
fn what_has_ended_stays_at_its_end() {
    for launch in [0, 4 * B] {
        for change in [SpeedChange::Half, SpeedChange::Double] {
            // The clip loops, with a lane of two beats that plays once.
            let mut p = set(markers(0, 8 * B, 0, 8 * B, true), &[0], &[0.0]);
            let once = markers(0, 2 * B, 0, 2 * B, false);
            ramp(&mut p, Some(once), &[(0, 0.0), (B, 0.3), (2 * B, 0.8)]);
            let mut player = Player::new(p, launch);
            let mut automation = Automation::default();
            automation.sync(&player.planner, &player.clock, player.start);
            player.play_to(player.at(launch + 7 * B));
            player.press(0, change);
            automation.sync(&player.planner, &player.clock, player.now);
            for on in [0, B, 9 * B] {
                let (value, _) = level(&automation, &player, launch + 7 * B + on);
                assert!((value - 0.8).abs() < 1e-9, "{value} {on} after {change:?}");
            }

            // The clip itself plays once, kept past its end for its follow action.
            let mut p = set(markers(0, 2 * B, 0, 2 * B, false), &[0, B], &[0.0]);
            let follow = &mut clip(&mut p).follow_actions;
            follow.actions.enabled = true;
            follow.actions.action_a = FollowAction::Next;
            follow.linked = false;
            follow.time = BeatTime(9 * B);
            let mut player = Player::new(p, launch);
            player.play_to(player.at(launch + 7 * B));
            assert!(player.planner.voices[0].silent);
            player.press(0, change);
            assert!(player.planner.voices[0].silent);
            let project = Arc::clone(&player.planner.project);
            let end = project.clip(T, 0).unwrap().end.0;
            assert_eq!(player.position(0, launch + 7 * B), end);
            assert_eq!(player.position(0, launch + 8 * B), end);
            player.play_to(player.at(launch + 8 * B));
            assert_eq!(player.sent.len(), 2, "nothing plays again");
            player.play_to(player.at(launch + 9 * B));
            assert_eq!(player.planner.voices[0].slot, 1);
        }
    }
}

/// Loop turned off part way: the clip runs on to its End, and so it does at the new speed. With a late
/// output that still owes hits of the loop, and Loop turned off near the set's first beat.
#[test]
fn a_clip_running_on_after_its_loop_was_turned_off_keeps_its_place() {
    for change in [SpeedChange::Half, SpeedChange::Double] {
        let hits: Vec<u64> = (0..48).map(|n| n * S).collect();
        let region = markers(0, 12 * B, B, 3 * B, true);
        let mut p = set(region, &hits, &[0.0, 700.0]);
        let follow = &mut clip(&mut p).follow_actions;
        follow.actions.enabled = true;
        follow.multiplier = FollowMultiplier::new(10, 1).unwrap();
        let mut player = Player::new(p, 0);
        // Beat 4.5 is content 2.5, in the second round.
        player.play_to(player.at(4 * B + B / 2));
        let mut project = (*player.planner.project).clone();
        clip(&mut project).looping = false;
        player.update(project, vec![]);
        player.play_to(player.at(5 * B));
        assert_eq!(player.position(0, 5 * B), 3 * B);
        assert_eq!(player.follow(0), Some(14 * B));
        player.press(0, change);
        let (place, end) = match change {
            SpeedChange::Half => (6 * B, 5 * B + 18 * B),
            SpeedChange::Double => (3 * B / 2, 5 * B + 9 * B / 2),
        };
        assert_eq!(player.position(0, 5 * B), place);
        assert_eq!(player.position(0, 5 * B + 100), place + 100);
        assert_eq!(player.follow(0), Some(end));
        player.play_to(player.at(end + 4 * B));
        // The intro and the first round, half a round more, then on to End.
        let wanted: Vec<usize> = (0..12).chain(4..48).collect();
        for output in [201, 202].map(TrackId) {
            let sent = player.sent.iter().filter(|sent| sent.0 == output);
            assert_eq!(sent.map(|sent| sent.1).collect::<Vec<_>>(), wanted);
        }
    }
}

/// A clip still waiting starts at its launch, from Start. An early output may have sent some of its hits.
#[test]
fn a_clip_still_queued_starts_where_it_was_to() {
    for change in [SpeedChange::Half, SpeedChange::Double] {
        let hits: Vec<u64> = (0..16).map(|n| n * S).collect();
        let region = markers(0, 4 * B, 0, 4 * B, true);
        let mut player = Player::new(set(region, &hits, &[0.0, -400.0]), 4 * B);
        // The early output has sent the hits at 0 and at one sixteenth.
        player.play_to(player.at(4 * B - 500));
        assert_eq!(player.sent.len(), 2);
        player.press(0, change);
        assert_eq!(player.position(0, 4 * B), 0);
        player.play_to(player.at(14 * B));
        for output in [201, 202].map(TrackId) {
            let sent = player.sent.iter().filter(|sent| sent.0 == output);
            let sent: Vec<_> = sent.map(|sent| sent.1).collect();
            assert!(sent.len() > 16);
            for (n, &hit) in sent.iter().enumerate() {
                assert_eq!(hit, n % 16);
            }
        }
        let first = player.sent.iter().find(|sent| sent.0 == TrackId(201));
        assert_eq!(first.unwrap().2, player.at(4 * B));
    }
}

/// How a clip has come to an end, at beat 3 or just before it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ended {
    Stopped,
    WithTheTransport,
    /// Stop pressed again after that, which goes back to the start.
    Rewound,
    ByItself,
}

/// A clip that has ended, by a stop, with the transport or at its End, stays where it ended, and what a
/// late output owes of it still goes when it was to.
#[test]
fn a_clip_that_has_ended_stays_there_and_a_late_output_pays_what_it_owes() {
    let ends = [
        Ended::Stopped,
        Ended::WithTheTransport,
        Ended::Rewound,
        Ended::ByItself,
    ];
    for (ended, change) in ends
        .into_iter()
        .flat_map(|ended| [SpeedChange::Half, SpeedChange::Double].map(|change| (ended, change)))
    {
        let case = format!("{ended:?} {change:?}");
        let hits: Vec<u64> = (0..16).map(|n| n * S).collect();
        let region = match ended {
            Ended::ByItself => markers(0, 3 * B, 0, 3 * B, false),
            _ => markers(0, 4 * B, 0, 4 * B, true),
        };
        let mut player = Player::new(set(region, &hits, &[0.0, 1000.0]), 0);
        if matches!(ended, Ended::WithTheTransport | Ended::Rewound) {
            player.play_to(player.at(3 * B - 10));
            let now = player.now;
            player.planner.stop_transport(&player.clock, now);
            player.clock.stop(now);
            if ended == Ended::Rewound {
                player.clock.rewind();
            }
        } else if ended == Ended::Stopped {
            let stop = PendingStop {
                beat: BeatTime(3 * B),
                scene: None,
                left: false,
                followed: None,
            };
            player.planner.stops.insert(T, stop);
        }
        // Long enough that a hit of the time since would show.
        player.play_to(player.start + Duration::from_millis(1900));
        assert!(player.planner.voices[0].silent);
        let at = player.position(0, 4 * B);
        player.press(0, change);
        let scaled = match change {
            SpeedChange::Half => at * 2,
            SpeedChange::Double => at / 2,
        };
        assert_eq!(player.position(0, 4 * B), scaled, "{case}");
        player.play_to(player.start + Duration::from_secs(6));
        let sent = |output| {
            let sent = player
                .sent
                .iter()
                .filter(move |sent| sent.0 == TrackId(output));
            sent.map(|sent| (sent.1, sent.2)).collect::<Vec<_>>()
        };
        assert_eq!(sent(201).len(), 12, "{case}");
        let late: Vec<_> = sent(201)
            .into_iter()
            .map(|(hit, at)| (hit, at + Duration::from_secs(1)))
            .collect();
        assert_eq!(sent(202), late, "{case}");
    }
}

/// A looping Unlinked lane stops where the clip does, at whatever point of its own loop, and stays there.
#[test]
fn an_unlinked_lane_of_an_ended_clip_stays_where_the_clip_left_it() {
    for change in [SpeedChange::Half, SpeedChange::Double] {
        let mut p = set(markers(0, 4 * B, 0, 4 * B, false), &[0], &[0.0]);
        let lane = markers(0, 3 * B, 0, 3 * B, true);
        ramp(&mut p, Some(lane), &[(0, 0.0), (4 * B, 0.4)]);
        // Kept past its end for its follow action.
        let follow = &mut clip(&mut p).follow_actions;
        follow.actions.enabled = true;
        follow.linked = false;
        follow.time = BeatTime(20 * B);
        let mut player = Player::new(p, 0);
        let mut automation = Automation::default();
        // So long after that at half speed it would have ended before the set's first beat.
        player.play_to(player.at(11 * B));
        automation.sync(&player.planner, &player.clock, player.now);
        let lane = |player: &Player, beat: u64| {
            let voice = &player.planner.voices[0];
            let clip = player.planner.project.clip(T, 0).unwrap();
            let lane = clip.lanes.iter().find_map(Lane::envelope).unwrap();
            voice
                .envelope_timeline(clip, lane)
                .position_at(BeatTime(beat))
                .0
        };
        assert_eq!(lane(&player, 11 * B), B);
        player.press(0, change);
        let wanted = match change {
            SpeedChange::Half => 2 * B,
            SpeedChange::Double => B / 2,
        };
        assert_eq!(lane(&player, 11 * B), wanted, "{change:?}");
        automation.sync(&player.planner, &player.clock, player.now);
        for beat in [11 * B, 13 * B] {
            let (value, _) = level(&automation, &player, beat);
            assert!((value - 0.1).abs() < 1e-9, "{change:?}: {value}");
        }
    }
}

/// A lane unlinked while the clip plays carries the clip's place away with it, and one whose own Loop is
/// then turned off runs on to its End: each goes on from there through more changes of speed.
#[test]
fn a_lane_unlinked_or_let_run_on_mid_play_goes_on_from_its_own_place() {
    for change in [SpeedChange::Half, SpeedChange::Double] {
        let region = markers(0, 4 * B, 0, 4 * B, true);
        let mut p = set(region, &[0], &[0.0]);
        ramp(&mut p, None, &[(0, 0.0), (8 * B, 0.8)]);
        let mut player = Player::new(p, 0);
        let mut automation = Automation::default();
        let lane = |player: &mut Player, change: &dyn Fn(Markers) -> Markers| {
            let mut project = (*player.planner.project).clone();
            let whole = clip(&mut project).region();
            let mut lanes = clip(&mut project).lanes.iter_mut();
            let Some(Lane::Envelope(lane)) = lanes.next() else {
                panic!("one lane");
            };
            lane.region = Some(change(lane.region.unwrap_or(whole)));
            player.update(project, vec![]);
        };
        let across = |player: &mut Player, automation: &mut Automation, beat: u64| {
            player.play_to(player.at(beat));
            automation.sync(&player.planner, &player.clock, player.now);
            let before = level(automation, player, beat).0;
            player.press(0, change);
            automation.sync(&player.planner, &player.clock, player.now);
            let after = level(automation, player, beat).0;
            assert!(
                (after - before).abs() < 1e-9,
                "{change:?} at {beat}: {before} to {after}"
            );
            before
        };
        across(&mut player, &mut automation, 5 * B);
        lane(&mut player, &|whole| whole);
        across(&mut player, &mut automation, 5 * B + B / 2);
        lane(&mut player, &|own| Markers {
            end: BeatTime(own.end.0 * 2),
            looping: false,
            ..own
        });
        let running = across(&mut player, &mut automation, 5 * B + 3 * B / 4);
        assert!(running > 0.1, "{running}");
        // It runs on, no more round its loop.
        let on = level(&automation, &player, 6 * B).0;
        assert!(on > running, "{on}, from {running}");
    }
}

/// The worker passes over what a stall made too late. A hit the playhead passed before the press is as
/// late as it was, not as late as its place in the clip would make it now.
#[test]
fn a_press_makes_no_owed_hit_too_late_to_send() {
    for change in [SpeedChange::Half, SpeedChange::Double] {
        let hits: Vec<u64> = (0..16).map(|n| n * S).collect();
        let region = markers(0, 4 * B, 0, 4 * B, true);
        let mut player = Player::new(set(region, &hits, &[1000.0]), 0);
        player.play_to(player.at(6 * B + 10));
        let sent = player.sent.len();
        player.press(0, change);
        let (now, bound) = (player.now, Duration::from_millis(50));
        let values = values::Values::default();
        let planner = &mut player.planner;
        assert_eq!(
            planner.skip_stale_sends(&player.clock, now, bound, &values),
            0
        );
        // A quarter of a second's stall makes one a sixteenth on too late, and not the one after.
        let now = now + Duration::from_millis(250);
        assert_eq!(
            planner.skip_stale_sends(&player.clock, now, bound, &values),
            1
        );
        player.play_to(player.at(6 * B + 10) + Duration::from_secs(1));
        // The other seven of the two beats owed.
        assert_eq!(player.sent.len() - sent, 7);
    }
}

/// On an early track a follow action is carried out ahead of its beat. Pressed after that, the next clip
/// still starts at the beat it was queued for, once.
#[test]
fn a_follow_action_already_carried_out_early_stands() {
    for change in [SpeedChange::Half, SpeedChange::Double] {
        let mut p = set(
            markers(0, 4 * B, 0, 4 * B, true),
            &[0, B, 2 * B, 3 * B],
            &[-300.0],
        );
        let follow = &mut clip(&mut p).follow_actions;
        follow.actions.enabled = true;
        follow.actions.action_a = FollowAction::Next;
        let mut second = clip(&mut p).clone();
        second.id = ClipId(2);
        second.follow_actions.actions.enabled = false;
        p.tracks[0].slots[1].clip = Some(second);
        let mut player = Player::new(p, 0);
        player.play_to(player.at(4 * B) - Duration::from_millis(200));
        assert_eq!(player.planner.voices.len(), 2);
        player.press(0, change);
        assert_eq!(player.planner.voices[0].cutoff, Some(BeatTime(4 * B)));
        let mut starts = Vec::new();
        for beat in 8..80 {
            player.play_to(player.at(beat * S * 2));
            let voices = player.planner.voices.iter();
            starts.extend(voices.filter(|v| v.slot == 1).map(|v| (v.id, v.launch)));
        }
        starts.dedup();
        assert_eq!(starts.len(), 1, "{starts:?}");
        assert_eq!(starts[0].1, BeatTime(4 * B));
    }
}

/// Two edits that give the very same clip: Length typed twice as long keeps the beat count, as it did, and
/// so does an update whose word doesn't fit what it brings.
#[test]
fn only_a_change_of_speed_keeps_the_place() {
    let region = markers(0, 4 * B, 0, 4 * B, true);
    let press = |edit: &dyn Fn(&mut Player)| {
        let mut player = Player::new(set(region, &[0], &[0.0]), 0);
        player.play_to(player.at(7 * B));
        edit(&mut player);
        player.position(0, 7 * B)
    };
    let length = |player: &mut Player, speeds: Vec<ClipSpeed>| {
        let mut project = (*player.planner.project).clone();
        let edit = crate::edit::ProjectEdit::SetClipLength {
            track: T,
            slot: 0,
            length: BeatTime(8 * B),
        };
        crate::edit::apply(&mut project, edit).unwrap();
        player.update(project, speeds);
    };
    assert_eq!(press(&|player| length(player, vec![])), 7 * B);
    assert_eq!(press(&|player| player.press(0, SpeedChange::Half)), 6 * B);
    for wrong in [
        speed(ClipId(1), 2),
        speed(ClipId(1), -1),
        speed(ClipId(2), 1),
    ] {
        assert_eq!(press(&|player| length(player, vec![wrong.clone()])), 7 * B);
    }
}

/// Several presses undone as one step.
#[test]
fn a_step_of_several_presses_is_taken_back_at_once() {
    let hits: Vec<u64> = (0..64).map(|n| n * S).collect();
    let region = markers(0, 16 * B, 0, 16 * B, true);
    let mut player = Player::new(set(region, &hits, &[0.0, 250.0, -250.0]), 0);
    let before = (*player.planner.project).clone();
    player.play_to(player.at(6 * B));
    for _ in 0..3 {
        player.press(0, SpeedChange::Double);
    }
    assert_eq!(player.position(0, 6 * B), 6 * B / 8);
    player.play_to(player.at(6 * B + B / 2));
    player.update(before, vec![speed(ClipId(1), 3)]);
    assert_eq!(player.position(0, 6 * B + B / 2), 10 * B);
    player.play_to(player.at(20 * B));
    for output in (201..204).map(TrackId) {
        let sent = player.sent.iter().filter(|sent| sent.0 == output);
        for (n, sent) in sent.enumerate() {
            assert_eq!(sent.1, n % 64, "{output:?}");
        }
    }
}

/// Every output gives a hit the same chance, whichever side of the change each sends it on.
#[test]
fn a_hit_by_chance_goes_to_every_output_or_to_none() {
    for (change, seed) in [SpeedChange::Half, SpeedChange::Double]
        .into_iter()
        .flat_map(|change| (0..20).map(move |seed| (change, seed)))
    {
        let hits: Vec<u64> = (0..64).map(|n| n * S / 4).collect();
        let region = markers(0, 4 * B, 0, 4 * B, true);
        let mut p = set(region, &hits, &[0.0, 330.0, -330.0]);
        p.random_seed = seed;
        for hit in &mut clip(&mut p).events {
            hit.chance = Chance::new(50).unwrap();
        }
        let mut player = Player::new(p, 0);
        player.play_to(player.at(2 * B + 100));
        player.press(0, change);
        player.play_to(player.at(30 * B));
        let sent = |output| {
            let sent = player
                .sent
                .iter()
                .filter(move |sent| sent.0 == TrackId(output));
            sent.map(|sent| sent.1).collect::<Vec<_>>()
        };
        let on_time = sent(201);
        assert!(on_time.len() > 100);
        for other in [sent(202), sent(203)] {
            let both = on_time.len().min(other.len());
            assert_eq!(on_time[..both], other[..both], "{change:?} {seed}");
        }
    }
}

/// Hits of two lanes one tick apart meet when the clip halves, and lanes play top first. Pressed between them, the
/// one still to go is the one that goes.
#[test]
fn hits_that_meet_as_the_press_falls_between_them_both_go_once() {
    // The lower lane's comes first in time, then the upper's.
    for hits in [[B + 1, B], [B, B + 1]] {
        let region = markers(0, 4 * B, 0, 4 * B, true);
        let mut player = Player::new(set(region, &hits, &[0.0]), 0);
        player.play_to(player.at(B));
        assert_eq!(player.sent.len(), 1);
        let before = (*player.planner.project).clone();
        player.press(0, SpeedChange::Double);
        player.play_to(player.at(2 * B));
        let went: Vec<_> = player.sent.iter().map(|sent| sent.1).collect();
        assert!(went == [0, 1] || went == [1, 0], "{went:?}");
        player.update(before, vec![speed(ClipId(1), 1)]);
        player.play_to(player.at(6 * B));
        assert_eq!(player.sent.len(), 4);
    }
}

/// A clip on another track, and what waits on this one, go on as they were.
#[test]
fn other_clips_play_on_untouched() {
    let hits: Vec<u64> = (0..16).map(|n| n * S).collect();
    let region = markers(0, 4 * B, 0, 4 * B, true);
    let mut p = set(region, &hits, &[0.0]);
    let mut other = super::tests::copy_track(&p.tracks[0], TrackId(2));
    for slot in &mut other.slots {
        slot.clip.as_mut().unwrap().id.0 += 10;
    }
    p.tracks.push(other);
    let mut player = Player::new(p, 0);
    player
        .planner
        .launch_at(TrackId(2), 0, BeatTime::ZERO)
        .unwrap();
    player.play_to(player.at(3 * B));
    let plan = |player: &Player| {
        let planner = &player.planner;
        let id = planner
            .voices
            .iter()
            .find(|v| v.track == TrackId(2))
            .unwrap()
            .id;
        let plan = planner.plan(&player.clock, player.at(20 * B));
        let of = plan.into_iter().filter(|event| event.voice == id);
        of.map(|event| (event.at, event.cursor)).collect::<Vec<_>>()
    };
    let before = plan(&player);
    assert!(before.len() > 50);
    player.press(0, SpeedChange::Half);
    assert_eq!(plan(&player), before);
}

/// A set whose clip hits two message lanes at each of `hits`, reading what a hit counts and its times.
fn counting(region: Markers, hits: &[u64], delays: &[f64]) -> Project {
    let mut p = set(region, &[], delays);
    let lanes = [
        ("m1", "/n/{hit.n} {step(1..7)} {shuffle(1..5)} {clip.beat}"),
        ("m2", "/other/{hit.n}"),
    ];
    let clip = clip(&mut p);
    for (n, (key, text)) in lanes.into_iter().enumerate() {
        let key = MessageKey(key.into());
        let lane = MessageLane::parse(key.clone(), text).unwrap();
        clip.lanes.push(Lane::Message(lane));
        // The second lane hits at every other one.
        clip.events
            .extend(hits.iter().step_by(n + 1).map(|&at| Event {
                position: BeatTime(at),
                definition: HitRef::Message(key.clone()),
                arguments: vec![],
                variables: Default::default(),
                chance: Default::default(),
            }));
    }
    p.remove_unused_definitions();
    p
}

/// What a hit counts, and the clip's time at it, are the same whichever output sends it, on whichever side
/// of the press. An output that sent a hit ahead of the press read the time it was to fall on then.
#[test]
fn an_owed_hit_counts_and_reads_the_time_it_fell_on() {
    let hits: Vec<u64> = (0..16).map(|n| n * S).collect();
    for region in [
        markers(0, 4 * B, 0, 4 * B, true),
        markers(B, 4 * B, 2 * B, 4 * B, true),
    ] {
        for change in [SpeedChange::Half, SpeedChange::Double] {
            // In the first pass, and in a later one.
            for press in [1930, 9 * B + 700] {
                let case = format!("{change:?} at {press}, {region:?}");
                let p = counting(region, &hits, &[0.0, 500.0, -500.0]);
                let mut player = Player::new(p, 0);
                player.play_to(player.at(press));
                let ahead = player
                    .heard
                    .iter()
                    .filter(|heard| heard.0 == TrackId(203))
                    .count();
                player.press(0, change);
                player.play_to(player.at(press + 12 * B));
                let heard = |output| {
                    let to = player
                        .heard
                        .iter()
                        .filter(move |heard| heard.0 == TrackId(output));
                    to.map(|heard| (heard.1.addr.clone(), heard.1.args.clone()))
                        .collect::<Vec<_>>()
                };
                let (on_time, late, early) = (heard(201), heard(202), heard(203));
                assert!(late.len() > 20, "{case}");
                assert_eq!(on_time[..late.len()], late, "{case}");
                for (n, (at, sent)) in on_time.iter().zip(&early).enumerate() {
                    let time = if n < ahead { 1 } else { 0 };
                    let read = at.1.len().saturating_sub(time);
                    assert_eq!(
                        (&at.0, &at.1[..read]),
                        (&sent.0, &sent.1[..read]),
                        "{case}, {n}"
                    );
                }
                let counts = |lane: &str| {
                    let of = on_time
                        .iter()
                        .filter_map(|heard| heard.0.strip_prefix(lane));
                    of.map(|n| n.parse().unwrap()).collect::<Vec<usize>>()
                };
                for lane in ["/n/", "/other/"] {
                    let counts = counts(lane);
                    assert_eq!(counts, (0..counts.len()).collect::<Vec<_>>(), "{case}");
                }
            }
        }
    }
}

/// A new tempo soon after the press leaves what is owed at its instants.
#[test]
fn a_tempo_changed_soon_after_the_press_keeps_what_is_owed_on_time() {
    let hits: Vec<u64> = (0..16).map(|n| n * S).collect();
    let region = markers(0, 4 * B, 0, 4 * B, true);
    for change in [SpeedChange::Half, SpeedChange::Double] {
        let mut player = Player::new(set(region, &hits, &[0.0, 500.0]), 0);
        player.play_to(player.at(1930));
        player.press(0, change);
        player.play_to(player.at(1960));
        let (now, tempo) = (player.now, Tempo::new(90.0).unwrap());
        player.planner.set_tempo(&mut player.clock, tempo, now);
        player.play_to(now + Duration::from_secs(4));
        let sent = |output| {
            let sent = player
                .sent
                .iter()
                .filter(move |sent| sent.0 == TrackId(output));
            sent.map(|sent| (sent.1, sent.2)).collect::<Vec<_>>()
        };
        let (on_time, late) = (sent(201), sent(202));
        assert!(late.len() > 9, "{change:?}");
        for ((hit, at), (late_hit, late_at)) in on_time.into_iter().zip(late) {
            assert_eq!(hit, late_hit, "{change:?}");
            let off = (late_at - at).abs_diff(Duration::from_millis(500));
            assert!(
                off < Duration::from_millis(1),
                "{change:?}, hit {hit}: {off:?}"
            );
        }
    }
}

/// Another output of the track turned on or off, or this one's delay changed, soon after the press.
#[test]
fn a_changed_route_soon_after_the_press_loses_nothing_owed() {
    let hits: Vec<u64> = (0..16).map(|n| n * S).collect();
    let region = markers(0, 4 * B, 0, 4 * B, true);
    type Change = fn(&mut Project);
    let changes: [(&str, Change, u64); 4] = [
        (
            "one off",
            |p| p.tracks[0].route = Route::Outputs(vec![TrackId(201), TrackId(202)]),
            960,
        ),
        (
            "one on",
            |p| p.tracks[0].route = Route::Outputs([201, 202, 203, 204].map(TrackId).into()),
            960,
        ),
        ("less late", |p| p.outputs[1].delay_ms = 400.0, 768),
        ("later", |p| p.outputs[1].delay_ms = 600.0, 1152),
    ];
    for (what, edit, delay) in changes {
        for change in [SpeedChange::Half, SpeedChange::Double] {
            let case = format!("{what}, {change:?}");
            let mut p = set(region, &hits, &[0.0, 500.0, 0.0, 500.0]);
            p.tracks[0].route = Route::Outputs([201, 202, 203].map(TrackId).into());
            let mut player = Player::new(p, 0);
            player.play_to(player.at(1930));
            player.press(0, change);
            player.play_to(player.at(1940));
            let mut project = (*player.planner.project).clone();
            edit(&mut project);
            player.update(project, vec![]);
            let (now, bound) = (player.now, Duration::from_millis(50));
            let values = values::Values::default();
            let skipped = player
                .planner
                .skip_stale_sends(&player.clock, now, bound, &values);
            assert_eq!(skipped, 0, "{case}");
            player.play_to(player.at(8 * B));
            let sent = |output| {
                let sent = player
                    .sent
                    .iter()
                    .filter(move |sent| sent.0 == TrackId(output));
                sent.map(|sent| (sent.1, sent.2)).collect::<Vec<_>>()
            };
            let (on_time, late) = (sent(201), sent(202));
            for (n, &(hit, at)) in late.iter().enumerate() {
                assert_eq!(hit, n % 16, "{case}");
                // The first five had gone; the rest go so long after their beats.
                if n > 4 {
                    let owed = player.at(delay) - player.start;
                    let off = (at - on_time[n].1).abs_diff(owed);
                    assert!(off < Duration::from_millis(1), "{case}, {n}: {off:?} off");
                }
            }
            assert!(late.len() > 9, "{case}");
            // One turned on has what it would owe had it been on.
            if what == "one on" {
                assert_eq!(sent(204), late[5..], "{case}");
            }
        }
    }
}

/// A Legato clip still queued takes over where the clip before it stands when its turn comes, at whatever speed
/// that plays by then. One an early output has sent some of keeps the place it sent from.
#[test]
fn a_queued_legato_clip_takes_over_the_place_the_press_gives() {
    let hits: Vec<u64> = (0..8).map(|n| n * B).collect();
    let region = markers(0, 8 * B, 0, 8 * B, true);
    let queued = |delay: f64| {
        let mut p = set(region, &hits, &[delay]);
        let first = clip(&mut p).clone();
        let second = p.clip_mut(T, 1).unwrap();
        *second = Clip {
            id: second.id,
            legato: true,
            ..first
        };
        let mut player = Player::new(p, 0);
        player.play_to(player.at(3 * B));
        player.planner.launch_at(T, 1, BeatTime(4 * B)).unwrap();
        player
    };
    for (change, place) in [(SpeedChange::Half, 7 * B), (SpeedChange::Double, 5 * B / 2)] {
        let mut player = queued(0.0);
        player.press(0, change);
        assert_eq!(player.position(1, 4 * B), place, "{change:?}");
        let before = player.sent.len();
        player.play_to(player.at(6 * B - 1));
        // The first beats of the second clip, from there on.
        let sent: Vec<_> = player.sent[before..].iter().map(|sent| sent.1).collect();
        let wanted: &[usize] = match change {
            // The first clip reaches beat 7 as the second starts.
            SpeedChange::Half => &[7, 0],
            // Its hits a half beat apart, 2 at beat 4 less a half; the second goes on from 2.5.
            SpeedChange::Double => &[3, 4],
        };
        assert!(sent.ends_with(wanted), "{change:?}: {sent:?}");
        // An undo gives the place back.
        let mut player = queued(0.0);
        let before = (*player.planner.project).clone();
        player.press(0, change);
        player.update(before, vec![speed(ClipId(1), -change.doublings())]);
        assert_eq!(player.position(1, 4 * B), 4 * B, "{change:?}");

        let mut player = queued(-300.0);
        player.play_to(player.at(4 * B - 200));
        let ahead = player.sent.len();
        assert_eq!(player.sent.last().unwrap().1, 4);
        player.press(0, change);
        assert_eq!(player.position(1, 4 * B), 4 * B, "{change:?}");
        player.play_to(player.at(7 * B));
        // At Double the first clip reaches its own hit 4 just before it is cut off.
        let next: Vec<_> = player.sent[ahead..].iter().map(|sent| sent.1).collect();
        match change {
            SpeedChange::Half => assert_eq!(next[..2], [5, 6]),
            SpeedChange::Double => assert_eq!(next[..3], [4, 5, 6]),
        }
    }
}

/// A clip that has ended may be given a cutoff still to come, by a scene's follow action carried out ahead.
#[test]
fn an_ended_clip_cut_off_later_stays_at_its_end() {
    for change in [SpeedChange::Half, SpeedChange::Double] {
        let region = markers(0, 3 * B, 0, 3 * B, false);
        let mut player = Player::new(set(region, &[0, 2 * B], &[0.0, 1000.0]), 0);
        player.play_to(player.at(3 * B + 100));
        assert!(player.planner.voices[0].silent);
        player.planner.keep_tail(T, BeatTime(10 * B));
        player.press(0, change);
        let end = player.planner.project.clip(T, 0).unwrap().end.0;
        for beat in [3 * B + 100, 4 * B, 12 * B] {
            assert_eq!(player.position(0, beat), end, "{change:?} at {beat}");
        }
    }
}

/// What a press remembers of the hits around it goes once they have.
#[test]
fn nothing_is_remembered_once_every_output_is_past_the_press() {
    let hits: Vec<u64> = (0..16).map(|n| n * S).collect();
    let region = markers(0, 4 * B, 0, 4 * B, true);
    for (delays, held) in [(&[0.0, 500.0, -300.0][..], true), (&[0.0][..], false)] {
        let mut player = Player::new(set(region, &hits, delays), 0);
        player.play_to(player.at(1930));
        player.press(0, SpeedChange::Half);
        assert_eq!(!player.planner.voices[0].kept.is_empty(), held);
        player.play_to(player.at(5 * B));
        assert!(player.planner.voices[0].kept.is_empty());
    }
}

/// The clip's own hits edited soon after the press: a late output sends nothing again. At Double it still
/// sends all it owes; at Half it may pass over some of that, which isn't mended.
#[test]
fn an_edit_of_the_hits_soon_after_the_press_sends_nothing_twice() {
    let hits: Vec<u64> = (0..16).map(|n| n * S).collect();
    for change in [SpeedChange::Half, SpeedChange::Double] {
        let p = set(markers(0, 4 * B, 0, 4 * B, true), &hits, &[0.0, 500.0]);
        let mut player = Player::new(p, 0);
        player.play_to(player.at(1930));
        player.press(0, change);
        player.play_to(player.at(1940));
        let mut project = (*player.planner.project).clone();
        clip(&mut project).events[15].position.0 -= 60;
        player.update(project, vec![]);
        player.play_to(player.at(7 * B));
        let sent = |output| {
            let sent = player.sent.iter().filter(|sent| sent.0 == TrackId(output));
            sent.map(|sent| sent.1).collect::<Vec<_>>()
        };
        let (on_time, late) = (sent(201), sent(202));
        assert!(late.len() > 9, "{change:?}: {late:?}");
        match change {
            // The first pass alone.
            SpeedChange::Half => assert!(late[..10].is_sorted_by(|a, b| a < b), "{late:?}"),
            SpeedChange::Double => assert_eq!(late, on_time[..late.len()]),
        }
    }
}

/// A few hits far apart: at Half the last one gone comes to lie before the set's first beat, once nothing is
/// remembered of it. A second press, or an undo, still finds what a late output owes.
#[test]
fn a_second_press_keeps_what_is_owed_when_the_last_hit_gone_lies_before_the_start() {
    use SpeedChange::Half;
    for undone in [false, true] {
        let region = markers(0, 8 * B, 0, 8 * B, true);
        let mut player = Player::new(set(region, &[0, 3 * B], &[0.0, 500.0]), 0);
        let before = (*player.planner.project).clone();
        player.play_to(player.at(3 * B / 2));
        player.press(0, Half);
        assert!(player.planner.voices[0].kept.is_empty());
        player.play_to(player.at(5 * B));
        if undone {
            player.update(before, vec![speed(ClipId(1), -Half.doublings())]);
        } else {
            player.press(0, Half);
        }
        player.play_to(player.at(7 * B));
        let sent = |output| {
            let sent = player
                .sent
                .iter()
                .filter(move |sent| sent.0 == TrackId(output));
            sent.map(|sent| (sent.1, sent.2)).collect::<Vec<_>>()
        };
        assert_eq!(
            sent(201)[..2],
            [(0, player.at(0)), (1, player.at(9 * B / 2))]
        );
        assert_eq!(
            sent(202)[..2],
            [(0, player.at(B)), (1, player.at(11 * B / 2))],
            "{undone}"
        );
    }
}

/// A Legato clip queued behind one that was to end before its turn: at Half that one lasts, and it takes over
/// from it. An undo sends it back to its Start.
#[test]
fn a_queued_legato_clip_takes_over_from_one_that_lasts_until_its_turn_after_all() {
    let hits: Vec<u64> = (0..16).map(|n| n * B).collect();
    let mut p = set(markers(0, 16 * B, 0, 16 * B, true), &hits, &[0.0]);
    let first = clip(&mut p).clone();
    let second = p.clip_mut(T, 1).unwrap();
    *second = Clip {
        id: second.id,
        legato: true,
        ..first
    };
    clip(&mut p).events.truncate(4);
    set_markers(clip(&mut p), markers(0, 9 * B / 2, 0, 9 * B / 2, false));
    let mut player = Player::new(p, 0);
    player.play_to(player.at(3 * B));
    player.planner.launch_at(T, 1, BeatTime(5 * B)).unwrap();
    assert_eq!(player.position(1, 5 * B), 0);
    let before = (*player.planner.project).clone();
    player.press(0, SpeedChange::Half);
    assert_eq!(player.position(1, 5 * B), 8 * B);
    let mut undone = player.planner.clone();
    let update = ValidatedProject::from_edit(before).with_speeds(vec![speed(ClipId(1), -1)]);
    undone
        .update_validated_project(update, &player.clock, player.now)
        .unwrap();
    let (playing, clip) = (&undone.voices[1], undone.project.clip(T, 1).unwrap());
    assert_eq!(playing.timeline(clip).position_at(BeatTime(5 * B)).0, 0);
    player.play_to(player.at(6 * B - 1));
    assert_eq!(player.sent.last().unwrap().1, 8);
}
