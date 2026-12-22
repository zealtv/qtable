//! The write log's one rule, against a model that knows nothing of logs or states: what happened
//! last to a control stands, whether a setter line wrote it, a hand moved it, an envelope
//! launched on it or Re-Enable Automation gave it back.
use super::super::parameter_controls::SendValue;
use super::super::values::Values;
use super::*;

const LENGTH: Duration = Duration::from_millis(500);

/// A looping clip whose envelope climbs from 0 to 1 over one beat, on a track `delay_ms` late,
/// with the envelope's control a setter target.
struct Rig {
    planner: Planner,
    clock: InternalClock,
    values: Values,
    start: Instant,
    field: FieldRef,
}

impl Rig {
    fn new(delay_ms: f64) -> Self {
        let mut project = super::super::tests::project(delay_ms, true);
        project.global_quantisation = GlobalQuantisation::None;
        project.tracks[0].set_probe_on(true);
        let target = ArgumentRef::probe_level(TrackId(1));
        let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            region: None,
            target: target.clone(),
            points: [(0, 0.0), (960, 1.0)]
                .map(|(time, value)| Breakpoint {
                    time: BeatTime(time),
                    value,
                    curve: 0.0,
                })
                .to_vec(),
        }));
        let field = target.on(TrackId(1));
        let planner = Planner::new(project, Duration::ZERO).unwrap();
        let mut clock = InternalClock::default();
        let start = Instant::now();
        clock.play(start);
        let mut values = Values::default();
        values.set_targets(&vec![field.clone()].into());
        values.sync(&planner, &clock, start);
        Self {
            planner,
            clock,
            values,
            start,
            field,
        }
    }

    fn at(&self, ms: u64) -> Instant {
        self.start + Duration::from_millis(ms)
    }

    fn write(&mut self, value: f64, ms: u64) {
        let at = self.at(ms);
        assert!(self.values.write(&self.field, value, at));
    }

    fn hand(&mut self, value: f64, ms: u64) {
        let mut project = (*self.planner.project).clone();
        project
            .set_parameter_values(
                &self.field.parameter,
                vec![(self.field.field.clone(), value)],
            )
            .unwrap();
        self.planner.project = Arc::new(project);
        let at = self.at(ms);
        self.values
            .update_parameters(&self.planner.project, at, std::slice::from_ref(&self.field));
    }

    fn launch(&mut self, ms: u64) {
        let at = self.at(ms);
        self.planner
            .launch(TrackId(1), 0, &mut self.clock, at)
            .unwrap();
        self.values.sync(&self.planner, &self.clock, at);
    }

    fn reenable(&mut self, ms: u64) {
        let at = self.at(ms);
        self.values.sync(&self.planner, &self.clock, at);
        self.values.control(at, &[], Some(&None));
    }

    fn unrelated_edit(&mut self, ms: u64) {
        let at = self.at(ms);
        let mut project = (*self.planner.project).clone();
        project.tracks[0].name.push('\'');
        self.planner
            .update_project(project, &self.clock, at)
            .unwrap();
        self.values.sync(&self.planner, &self.clock, at);
    }

    /// What an output `delay_ms` late sends `ms` after the start; None where nothing sets it.
    fn sent(&self, ms: u64, delay_ms: f64) -> Option<f64> {
        let sent = self
            .values
            .sample(&self.field.parameter, self.at(ms), delay_ms)?;
        match sent.0[0] {
            SendValue::Float(value) => Some(f64::from(value)),
            _ => panic!("a float"),
        }
    }

    fn published(&self, ms: u64) -> Option<(f64, AutomationState)> {
        let values = self.values.values(self.at(ms));
        assert!(values.len() <= 1, "one entry for one control: {values:?}");
        values.first().map(|value| (value.value, value.state))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Happening {
    Write,
    Hand,
    Launch,
    ReEnable,
    UnrelatedEdit,
}
use Happening::*;

/// What stands on the control, worked out by hand from what happened, in order.
#[derive(Clone, Copy, Debug)]
struct Model {
    stored: f64,
    launched: Option<u64>,
    set: Option<(f64, AutomationState)>,
}

impl Model {
    fn happen(&mut self, happening: Happening, value: f64, ms: u64) {
        let taken = self
            .set
            .map_or(self.launched.is_some(), |(_, s)| s.overridden());
        match happening {
            Write if taken => self.set = Some((value, AutomationState::Written)),
            Write => self.set = Some((value, AutomationState::Held)),
            Hand => {
                self.stored = value;
                if taken {
                    self.set = Some((value, AutomationState::Overridden));
                } else if self.set.is_some() {
                    self.set = Some((value, AutomationState::Held));
                }
            }
            Launch => {
                self.launched = Some(ms);
                self.set = None;
            }
            ReEnable if taken => self.set = None,
            ReEnable | UnrelatedEdit => {}
        }
    }

    fn at(&self, ms: u64) -> Option<(f64, AutomationState)> {
        self.set.or_else(|| {
            let since = Duration::from_millis(ms - self.launched?);
            let pass = since.as_secs_f64() / LENGTH.as_secs_f64();
            Some((pass.fract(), AutomationState::Following))
        })
    }
}

/// Every order of up to four of a write, a hand's move, a launch, Re-Enable Automation and an
/// unrelated edit, 50 ms apart and all at one instant, each read after every step through an
/// output that sends early, one on time and one late.
#[test]
fn whatever_happened_last_stands_on_every_output() {
    let kinds = [Write, Hand, Launch, ReEnable, UnrelatedEdit];
    let mut orders: Vec<Vec<Happening>> = vec![vec![]];
    let mut longest = 0;
    while orders[longest].len() < 4 {
        for kind in kinds {
            let mut order = orders[longest].clone();
            order.push(kind);
            orders.push(order);
        }
        longest += 1;
    }
    let mut checked = 0;
    for order in orders.iter().skip(1) {
        for apart in [0, 50] {
            let mut rig = Rig::new(250.0);
            let stored = rig.planner.project.field(&rig.field).unwrap().value;
            let mut model = Model {
                stored,
                launched: None,
                set: None,
            };
            // The model as it stood from each instant on.
            let mut past = vec![(0, model)];
            for (step, &happening) in order.iter().enumerate() {
                let ms = 300 + apart * step as u64;
                let value = 0.15 + 0.2 * step as f64;
                match happening {
                    Write => rig.write(value, ms),
                    Hand => rig.hand(value, ms),
                    Launch => rig.launch(ms),
                    ReEnable => rig.reenable(ms),
                    UnrelatedEdit => rig.unrelated_edit(ms),
                }
                model.happen(happening, value, ms);
                past.push((ms, model));
                for now in [ms, ms + 25] {
                    for (delay, musical) in [(-100.0, now + 100), (0.0, now), (250.0, now - 250)] {
                        let then = past.iter().rfind(|(from, _)| *from <= musical).unwrap().1;
                        let expected = then.at(musical);
                        let sent = rig.sent(now, delay);
                        let context = format!(
                            "{order:?} {apart} ms apart, step {step}, read at {now} by {delay} ms: {sent:?}, expected {expected:?}"
                        );
                        assert_eq!(sent.is_some(), expected.is_some(), "{context}");
                        if let (Some(sent), Some((expected, _))) = (sent, expected) {
                            // A ramp's top and its wrap to 0 are the same instant.
                            let off = (sent - expected).abs();
                            assert!(off < 1e-6 || 1.0 - off < 1e-6, "{context}");
                        }
                        // A reader off the scheduler thread gets the same number, or the value
                        // stored then.
                        let mut read = vec![];
                        let at = rig.at(musical);
                        rig.values
                            .read(std::slice::from_ref(&rig.field), at, &mut read);
                        let expected = expected.map_or(then.stored, |(value, _)| value);
                        let off = (read[0].unwrap() - expected).abs();
                        assert!(off < 1e-6 || 1.0 - off < 1e-6, "{context}, read {read:?}");
                        checked += 1;
                    }
                    let published = rig.published(now);
                    let expected = model.at(now);
                    assert_eq!(
                        published.map(|(_, state)| state),
                        expected.map(|(_, state)| state),
                        "{order:?} {apart} ms apart, step {step}, published at {now}"
                    );
                    assert_eq!(
                        rig.values.follows(&rig.field, rig.at(now), 0.0),
                        expected.is_some_and(|(_, state)| !state.overridden())
                    );
                }
            }
        }
    }
    assert!(checked > 10_000, "{checked}");
}

#[test]
fn a_hand_reset_to_the_stored_value_stands_after_a_write() {
    let mut rig = Rig::new(0.0);
    let stored = rig.planner.project.field(&rig.field).unwrap().value;
    rig.write(stored / 2.0 + 0.25, 100);
    assert_ne!(rig.sent(100, 0.0), Some(stored));
    rig.hand(stored, 200);
    assert_eq!(rig.sent(200, 0.0), Some(f64::from(stored as f32)));
    assert_eq!(rig.published(200), Some((stored, AutomationState::Held)));
}

/// A command keeps its arrival time while the hits due go first, so its state can be stamped
/// before a write already made. The write stays, over what the command left.
#[test]
fn a_command_stamped_before_the_last_write_leaves_it_standing() {
    for happening in [Hand, Launch, ReEnable, UnrelatedEdit] {
        let mut rig = Rig::new(0.0);
        rig.write(0.3, 90);
        rig.write(0.7, 100);
        match happening {
            Hand => rig.hand(0.5, 95),
            Launch => rig.launch(95),
            ReEnable => rig.reenable(95),
            _ => rig.unrelated_edit(95),
        }
        let state = if happening == Launch {
            AutomationState::Written
        } else {
            AutomationState::Held
        };
        assert_eq!(rig.published(100), Some((0.7, state)), "{happening:?}");
        // And the next state takes it in as it stands.
        rig.unrelated_edit(150);
        assert_eq!(rig.published(150), Some((0.7, state)), "{happening:?}");
        if happening == Launch {
            rig.reenable(200);
            assert_eq!(rig.published(200).unwrap().1, AutomationState::Following);
        }
    }
}

/// A quantised launch waits in the state a write lands on, and takes the control at its beat.
#[test]
fn a_launch_already_waiting_takes_the_control_from_a_write_made_before_it() {
    let mut rig = Rig::new(250.0);
    // One beat is 500 ms.
    rig.planner.launch_at(TrackId(1), 0, BeatTime(960)).unwrap();
    let queued = rig.at(300);
    rig.values.sync(&rig.planner, &rig.clock, queued);
    rig.write(0.6, 400);
    assert_eq!(rig.published(499), Some((0.6, AutomationState::Held)));
    let (value, state) = rig.published(600).unwrap();
    assert_eq!(state, AutomationState::Following);
    assert!((value - 0.2).abs() < 1e-6, "{value}");
    assert!(rig.values.follows(&rig.field, rig.at(600), 0.0));
    // An early output hears the launch early, and a late one the write late.
    assert!((rig.sent(500, -100.0).unwrap() - 0.2).abs() < 1e-6);
    assert_eq!(rig.sent(700, 250.0).map(|v| v as f32), Some(0.6));
    assert!((rig.sent(850, 250.0).unwrap() - 0.2).abs() < 1e-6);
    // A write on the launch's own beat comes after the envelope's first step.
    rig.write(0.9, 500);
    assert_eq!(rig.published(500), Some((0.9, AutomationState::Written)));
}

#[test]
fn a_late_write_lands_after_what_already_stands() {
    let mut rig = Rig::new(250.0);
    rig.unrelated_edit(300);
    // Two hits a stall held back, both due before the edit: they land in order, after it.
    rig.write(0.2, 100);
    rig.write(0.4, 200);
    assert_eq!(rig.published(300), Some((0.4, AutomationState::Held)));
    let stored = rig.planner.project.field(&rig.field).unwrap().value;
    let mut read = vec![];
    rig.values
        .read(std::slice::from_ref(&rig.field), rig.at(250), &mut read);
    assert_eq!(read, [Some(stored)], "nothing changes before the edit");
}

#[test]
fn a_write_is_clamped_and_one_that_cannot_stand_is_refused() {
    let mut rig = Rig::new(0.0);
    rig.write(7.0, 100);
    assert_eq!(rig.published(100), Some((1.0, AutomationState::Held)));
    let at = rig.at(200);
    assert!(!rig.values.write(&rig.field, f64::NAN, at));
    let mut other = rig.field.clone();
    other.field = FieldKey("missing".into());
    assert!(!rig.values.write(&other, 0.5, at));
    assert_eq!(rig.published(200), Some((1.0, AutomationState::Held)));
}

#[test]
fn an_envelope_a_write_took_over_asks_for_no_frames_until_it_is_back() {
    let mut rig = Rig::new(250.0);
    rig.launch(100);
    let next = |rig: &Rig, ms, delay| {
        rig.values
            .next_frame(&rig.field.parameter, rig.at(ms), delay)
    };
    assert_eq!(next(&rig, 150, 0.0), Some(rig.at(150)));
    rig.write(0.6, 200);
    assert_eq!(next(&rig, 200, 0.0), None);
    // The late output still follows the envelope, and then hears the write.
    assert_eq!(next(&rig, 440, 250.0), Some(rig.at(440)));
    assert_eq!(next(&rig, 450, 250.0), None);
    rig.reenable(500);
    assert_eq!(next(&rig, 500, 0.0), Some(rig.at(500)));
}

#[test]
fn a_late_output_wakes_for_a_write_to_a_control_nothing_drove() {
    let mut rig = Rig::new(250.0);
    rig.write(0.6, 200);
    let next = rig
        .values
        .next_frame(&rig.field.parameter, rig.at(300), 250.0);
    assert_eq!(next, Some(rig.at(450)));
}

#[test]
fn targets_that_change_keep_the_writes_made_under_the_old_ones() {
    let mut rig = Rig::new(250.0);
    rig.write(0.6, 100);
    let mut other = rig.field.clone();
    other.parameter = ParameterRef {
        key: ParameterKey("gone".into()),
        ..other.parameter
    };
    // The setter line went, or another now comes before it.
    for targets in [vec![], vec![other, rig.field.clone()]] {
        rig.values.set_targets(&targets.into());
        rig.unrelated_edit(200);
        assert_eq!(rig.published(200), Some((0.6, AutomationState::Held)));
        assert_eq!(rig.sent(350, 250.0).map(|v| v as f32), Some(0.6));
        assert_eq!(
            rig.sent(349, 250.0),
            None,
            "the late output is not there yet"
        );
    }
    rig.write(0.8, 300);
    assert_eq!(rig.published(300), Some((0.8, AutomationState::Held)));
}

/// A count on every sixteenth for ten minutes, with no command to fold it into a state.
#[test]
fn the_log_keeps_only_what_a_late_output_can_still_read() {
    let mut rig = Rig::new(250.0);
    for hit in 0..4800_u64 {
        rig.write((hit % 10) as f64 / 10.0, hit * 125);
        let ms = hit * 125;
        if hit >= 2 {
            let late = ((hit - 2) % 10) as f64 / 10.0;
            assert_eq!(rig.sent(ms, 250.0).map(|v| v as f32), Some(late as f32));
        }
        assert!(rig.values.write_log_len() <= 12, "hit {hit}");
    }
    rig.unrelated_edit(600_000);
    rig.unrelated_edit(601_000);
    assert_eq!(rig.values.write_log_len(), 0);
}
