//! What a parameter sends when a setter line writes it: at the hit's instant on each output, off
//! the frame grid and unforced, or with the frames where Threshold or the Budget holds it back.
use super::*;
use crate::clock::{InternalClock, TempoClock};
use crate::model::*;
use crate::scheduler::plan_cost_tests::allocations;
use crate::scheduler::{AutomationState, Planner};

fn level(track: u64) -> FieldRef {
    ArgumentRef::probe_level(TrackId(track)).on(TrackId(track))
}

struct Writing {
    p: Project,
    rig: Rig,
    planner: Planner,
    clock: InternalClock,
}

impl Writing {
    /// Level on every track of `p` a setter target, the transport running from the anchor.
    fn new(p: Project) -> Self {
        let mut rig = Rig::new(&p);
        let targets: Vec<_> = p.tracks.iter().map(|track| level(track.id.0)).collect();
        rig.stages
            .update(&p, controls(&p).writing(&targets), rig.anchor, false);
        let planner = Planner::new(p.clone(), Duration::ZERO).unwrap();
        let mut clock = InternalClock::default();
        clock.play(rig.anchor);
        rig.stages.sync_automation(&planner, &clock, rig.anchor);
        Self {
            p,
            rig,
            planner,
            clock,
        }
    }

    fn write(&mut self, track: u64, value: f64, at: u64) {
        let at = ms(self.rig.anchor, at);
        self.rig.stages.write(at, |values, at| {
            assert!(values.write(&level(track), value, at))
        });
    }

    fn sync(&mut self, at: u64) {
        let at = ms(self.rig.anchor, at);
        self.rig
            .stages
            .sync_automation(&self.planner, &self.clock, at);
    }

    /// Dispatch at each deadline up to `until`: what went, and when. A stage that owes something
    /// it never sends would come back at one instant for ever.
    fn drain(&mut self, until: u64) -> Vec<(u64, f32)> {
        let mut sent = vec![];
        let mut passes = 0;
        while let Some(due) = self.rig.deadline(&self.p) {
            let at = due.saturating_duration_since(self.rig.anchor).as_millis() as u64;
            if at > until {
                break;
            }
            passes += 1;
            assert!(passes < 200, "stuck at {at} ms: {sent:?}");
            let values = self.rig.values(&self.p, at);
            sent.extend(values.into_iter().map(|value| (at, value)));
        }
        sent
    }

    fn published(&self, at: u64) -> Vec<(f64, AutomationState)> {
        self.rig
            .stages
            .automation_values(ms(self.rig.anchor, at))
            .into_iter()
            .map(|value| (value.value, value.state))
            .collect()
    }
}

/// Level stored at 0.3, frames on whole 20 ms steps, the track `delay_ms` late.
fn stored(delay_ms: f64) -> Project {
    let mut p = at_50_hz(project(SendMode::Continuous, delay_ms));
    set_level(&mut p, 0.3);
    p
}

/// `stored`, with a looping clip whose envelope climbs Level from 0 to 1 in 500 ms, launched at
/// the anchor and its first frame gone.
fn enveloped(delay_ms: f64) -> Writing {
    let mut p = stored(delay_ms);
    let mut clip = Clip::new(ClipId(1), "clip", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = true;
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef::probe_level(TrackId(1)),
        points: [(0, 0.0), (960, 1.0)]
            .map(|(time, value)| Breakpoint {
                time: BeatTime(time),
                value,
                curve: 0.0,
            })
            .to_vec(),
    }));
    p.scenes = vec![Scene {
        id: SceneId(1),
        name: String::new(),
        follow_actions: SceneFollowActions::default(),
        tempo: None,
        time_signature: None,
    }];
    p.tracks[0].slots = vec![Slot::default()];
    p.tracks[0].slots[0].clip = Some(clip);
    let mut w = Writing::new(p);
    w.planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
    w.sync(0);
    w
}

#[test]
fn a_write_goes_at_its_instant_and_an_unchanged_one_sends_nothing() {
    let mut w = Writing::new(stored(0.0));
    w.write(1, 0.6, 47);
    assert_eq!(w.rig.deadline(&w.p), Some(ms(w.rig.anchor, 47)));
    assert_eq!(w.drain(300), [(47, 0.6)], "once, off the grid");
    w.write(1, 0.6, 333);
    assert_eq!(w.rig.deadline(&w.p), None);
    // It moved the control without an edit, and holds through one.
    w.sync(400);
    assert_eq!(w.drain(700), []);
    assert_eq!(w.published(700), [(0.6, AutomationState::Held)]);
    assert_eq!(w.p.tracks[0].probe().level, 0.3);
}

#[test]
fn an_edit_to_the_strip_keeps_a_write_and_sends_nothing() {
    for delay in [0.0, 100.0] {
        let mut w = Writing::new(stored(delay));
        w.write(1, 0.6, 47);
        // The threshold is part of the strip, so its slots are merged again from stored values.
        w.p.tracks[0].probe_mut().level_output.threshold = 0.001;
        let at = ms(w.rig.anchor, 60);
        w.planner.update_project(w.p.clone(), &w.clock, at).unwrap();
        let edited = controls(&w.p).writing(&[level(1)]);
        w.rig.stages.update(&w.p, edited, at, false);
        w.sync(60);
        let sent = w.drain(500);
        assert_eq!(sent.len(), 1, "delay {delay}: {sent:?}");
        assert_eq!(sent[0].1, 0.6, "delay {delay}");
        assert_eq!(w.published(500), [(0.6, AutomationState::Held)]);
    }
}

#[test]
fn a_late_output_sends_each_write_its_own_delay_after_the_hit() {
    let mut w = Writing::new(stored(100.0));
    // Both inside one delay window, and back to the stored value at the end.
    w.write(1, 0.6, 7);
    w.write(1, 0.8, 57);
    w.write(1, 0.3, 91);
    assert_eq!(w.drain(500), [(107, 0.6), (157, 0.8), (191, 0.3)]);
}

#[test]
fn an_early_output_sends_a_write_at_the_hit() {
    let mut w = Writing::new(stored(-100.0));
    w.write(1, 0.6, 47);
    assert_eq!(w.drain(500), [(47, 0.6)]);
}

#[test]
fn a_late_output_goes_on_following_the_envelope_until_the_write_reaches_it() {
    let mut w = enveloped(100.0);
    let before = w.drain(207);
    w.write(1, 0.9, 207);
    let sent = w.drain(700);
    // Frames climb to the last one before 307 ms, each the envelope 100 ms earlier.
    let (write, frames) = sent.split_last().unwrap();
    assert_eq!(*write, (307, 0.9), "{sent:?}");
    assert_eq!(
        frames.iter().map(|(at, _)| *at).collect::<Vec<_>>(),
        [220, 240, 260, 280, 300]
    );
    for (at, value) in before.iter().chain(frames).filter(|(at, _)| *at > 100) {
        let expected = (*at as f32 - 100.0) / 500.0;
        assert!((value - expected).abs() < 1e-5, "{at}: {value}");
    }
    assert_eq!(w.published(700), [(0.9, AutomationState::Written)]);
}

/// An envelope's exact jump, due on a late output before a write that already happened, sends
/// the envelope's value and leaves the write to its own instant.
#[test]
fn a_jump_before_a_waiting_write_sends_its_own_value() {
    let mut w = enveloped(100.0);
    w.drain(520);
    w.write(1, 0.45, 530);
    // The loop's wrap, at 500 ms, reaches this output at 600: here an extra jump on the grid of
    // neither frame, before the write's 630.
    let at = ms(w.rig.anchor, 607);
    w.drain(606);
    // A launch's own sync samples every slot at the jump's instant first.
    w.sync(607);
    w.rig.stages.jump(TrackId(2), &[level(1)], at);
    let sent = w.drain(700);
    assert_eq!(sent.first().map(|(at, _)| *at), Some(607), "{sent:?}");
    assert!((sent[0].1 - 0.014).abs() < 1e-5, "{sent:?}");
    assert_eq!(sent.last(), Some(&(630, 0.45)), "{sent:?}");
}

#[test]
fn a_write_smaller_than_the_threshold_settles_on_the_frames() {
    let mut p = stored(0.0);
    p.tracks[0].probe_mut().level_output.threshold = 0.2;
    let mut w = Writing::new(p);
    w.write(1, 0.6, 7);
    assert_eq!(w.drain(100), [(7, 0.6)]);
    // Held at its instant, it goes with the first frame a full period later, as an edit would.
    w.write(1, 0.7, 107);
    let anchor = w.rig.anchor;
    assert!(w.rig.values(&w.p, 107).is_empty());
    assert_eq!(w.rig.deadline(&w.p), Some(ms(anchor, 140)));
    assert_eq!(w.drain(300), [(140, 0.7)]);
}

#[test]
fn a_write_the_budget_defers_waits_for_the_frames() {
    let mut p = with_stage(many(2, SendMode::Continuous), |stage| {
        stage.budget_on = true;
        stage.budget = 10;
    });
    set_level(&mut p, 0.3);
    let mut w = Writing::new(p);
    // A bucket of one message, refilled every 100 ms.
    w.write(1, 0.6, 7);
    w.write(2, 0.8, 9);
    let sent = w.drain(500);
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(sent[0], (7, 0.6));
    assert_eq!(sent[1].1, 0.8);
    assert!(sent[1].0 >= 100 && sent[1].0.is_multiple_of(20), "{sent:?}");
}

/// `Writing` over two tracks, each on an output of its own (100 and 101), whose frames wait for
/// `send_next`. Both outputs send to the rig's one socket.
fn two_outputs() -> Writing {
    let mut p = many(2, SendMode::Continuous);
    let mut other = p.outputs[0].clone();
    other.id = TrackId(101);
    p.outputs.push(other);
    p.tracks[1].route = Route::single(TrackId(101));
    let mut w = Writing::new(p);
    let address = w.rig.receiver.local_addr().unwrap();
    w.rig.sender.insert_resolved(&w.p.outputs[1], address);
    w.rig.stages.resumable = true;
    w
}

impl Writing {
    /// Ask the gate for a hit on `output` due at `at`, as the worker does before the hit goes.
    fn ahead(&mut self, output: u64, at: u64) -> bool {
        let at = ms(self.rig.anchor, at);
        let (tx, _rx) = mpsc::sync_channel(100);
        self.rig.stages.start_ahead(
            &self.p,
            &mut self.rig.sender,
            &self.rig.activity,
            &mut EventSink::new(tx),
            (TrackId(output), at),
            at,
        )
    }

    /// Send every packet waiting, as `p` stands, and read what went, in order.
    fn send_all(&mut self, p: &Project) -> Vec<f32> {
        let (tx, _rx) = mpsc::sync_channel(100);
        let mut tx = EventSink::new(tx);
        while self.rig.stages.sending() {
            self.rig
                .stages
                .send_next(p, &mut self.rig.sender, &self.rig.activity, &mut tx);
        }
        let read = self.rig.read().into_iter();
        read.map(|packet| match packet {
            OscPacket::Message(message) => value(&message),
            OscPacket::Bundle(_) => panic!("expected a message"),
        })
        .collect()
    }
}

#[test]
fn a_frame_abandoned_with_a_hit_waiting_leaves_the_next_one_no_place_ahead() {
    let mut w = two_outputs();
    w.write(2, 0.6, 7);
    assert!(w.ahead(101, 7), "the hit waits for the control's message");
    // The output's address goes before the message does.
    let mut gone = w.p.clone();
    gone.outputs[1].destination_mut().unwrap().port = 1;
    assert_eq!(w.send_all(&gone), []);
    let p = w.p.clone();
    w.write(1, 0.5, 21);
    w.write(2, 0.7, 23);
    assert!(w.rig.values(&p, 23).is_empty());
    assert_eq!(w.send_all(&p), [0.5, 0.7], "the earlier due goes first");
}

#[test]
fn the_frames_up_to_the_one_a_hit_waits_for_go_before_another_outputs() {
    let mut w = two_outputs();
    let p = w.p.clone();
    for (track, value, at) in [(2, 0.4, 41), (1, 0.3, 43)] {
        w.write(track, value, at);
        assert!(w.rig.values(&p, at).is_empty());
    }
    w.write(2, 0.6, 47);
    assert!(w.ahead(101, 47));
    w.write(2, 0.8, 49);
    assert!(w.rig.values(&p, 49).is_empty());
    assert_eq!(w.send_all(&p), [0.4, 0.6, 0.3, 0.8]);
}

/// Hits a stall made late run in order, and the parameter sends the last of them.
#[test]
fn a_burst_of_late_writes_all_land_and_the_last_is_sent() {
    let mut w = Writing::new(stored(0.0));
    for (value, at) in [(0.4, 10), (0.5, 20), (0.6, 30)] {
        w.write(1, value, at);
    }
    let mut sent = vec![];
    while w.rig.deadline(&w.p).is_some() {
        sent.extend(w.rig.values(&w.p, 1000));
    }
    assert_eq!(sent, [0.6]);
    assert_eq!(w.published(1000), [(0.6, AutomationState::Held)]);
}

#[test]
fn a_muted_track_takes_the_write_and_sends_nothing() {
    let mut p = stored(0.0);
    p.tracks[0].mixer.active = false;
    let mut w = Writing::new(p);
    w.write(1, 0.6, 47);
    assert_eq!(w.rig.deadline(&w.p), None);
    assert_eq!(w.published(47), [(0.6, AutomationState::Held)]);
}

#[test]
fn two_lines_of_one_hit_see_each_other_and_send_once() {
    let mut w = Writing::new(stored(0.0));
    let at = ms(w.rig.anchor, 47);
    let (mut first, mut second) = (vec![], vec![]);
    w.rig.stages.write(at, |values, at| {
        values.write(&level(1), 0.5, at);
        values.read(&[level(1)], at, &mut first);
        values.write(&level(1), 0.7, at);
        values.read(&[level(1)], at, &mut second);
    });
    assert_eq!((first, second), (vec![Some(0.5)], vec![Some(0.7)]));
    assert_eq!(w.drain(300), [(47, 0.7)]);
}

/// The values are shared with the generators and copied once for a hit, whatever its lines: the
/// `Arc` itself and its lists of states, envelope sources and writes, with room to grow.
#[test]
fn a_hit_allocates_a_few_times_however_many_lines_write() {
    let mut w = enveloped(100.0);
    w.drain(200);
    let count = |w: &mut Writing, at: u64, lines: usize| {
        let at = ms(w.rig.anchor, at);
        let field = level(1);
        allocations(|| {
            let old = w.rig.stages.write(at, |values, at| {
                for line in 0..lines {
                    values.write(&field, line as f64 / 100.0, at);
                }
            });
            drop(old);
        })
    };
    // The slot's list of values waiting grows with the first.
    count(&mut w, 201, 1);
    let one = count(&mut w, 203, 1);
    let sixteen = count(&mut w, 205, 16);
    println!("setter_write allocations: one line {one}, sixteen {sixteen}");
    assert!(one <= 5, "{one}");
    assert!(
        sixteen <= one + 3,
        "{sixteen} for sixteen lines, {one} for one"
    );
}
