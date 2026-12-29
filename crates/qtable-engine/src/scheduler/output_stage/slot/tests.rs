use super::*;
use crate::scheduler::parameter_controls::SendValue;

/// What an unbudgeted frame does: every pick goes out.
#[derive(Debug, Default, PartialEq)]
struct Outcome {
    send: Option<f32>,
    merged: u64,
}

impl Slot {
    fn frame(&mut self, at: Instant, period: Duration, runs: &[Run]) -> Outcome {
        let outcome = self.prepare(at, period, runs, false, &Values::default());
        let send = outcome.pick.map(|pick| match pick.value.0[0] {
            SendValue::Float(value) => value,
            _ => panic!("expected float"),
        });
        if let Some(value) = send {
            self.sent(value);
        }
        Outcome {
            send,
            merged: outcome.merged,
        }
    }
}

const FRAME: Duration = Duration::from_millis(20);

fn ms(start: Instant, ms: u64) -> Instant {
    start + Duration::from_millis(ms)
}

fn settings(mode: SendMode, threshold: f64, delay_ms: f64) -> Settings {
    Settings {
        mode,
        thresholds: Arc::from([threshold]),
        delay_ms,
        send_at_play: true,
    }
}

fn continuous() -> Settings {
    settings(SendMode::Continuous, 0.0, 0.0)
}

fn slot(start: Instant, settings: Settings) -> Slot {
    Slot::quiet("/level".into(), 1.0, settings, start)
}

/// What each frame sends, at these milliseconds after `start`.
fn sends(slot: &mut Slot, start: Instant, frames: &[u64], runs: &[Run]) -> Vec<Option<f32>> {
    frames
        .iter()
        .map(|&at| slot.frame(ms(start, at), FRAME, runs).send)
        .collect()
}

fn wants(slot: &Slot, runs: &[Run]) -> Vec<Want> {
    let mut wants = vec![];
    slot.wants(FRAME, runs, |want| wants.push(want));
    wants
}

#[test]
fn a_quiet_slot_owes_nothing_and_a_new_one_sends_once() {
    let start = Instant::now();
    let mut quiet = slot(start, continuous());
    assert!(wants(&quiet, &[]).is_empty());
    assert_eq!(sends(&mut quiet, start, &[0, 20], &[]), [None, None]);
    let mut new = Slot::new("/level".into(), 1.0, continuous(), start);
    assert_eq!(
        wants(&new, &[]),
        [Want::Frame {
            from: start,
            until: None
        }]
    );
    assert_eq!(sends(&mut new, start, &[0, 20], &[]), [Some(1.0), None]);
    assert!(wants(&new, &[]).is_empty());
}

#[test]
fn the_latest_value_wins_and_overwritten_values_count_as_merged() {
    let start = Instant::now();
    let mut slot = slot(start, continuous());
    for (index, value) in [0.1, 0.2, 0.3, 0.4].into_iter().enumerate() {
        slot.edit(value, ms(start, 1 + index as u64));
    }
    let outcome = slot.frame(ms(start, 20), FRAME, &[]);
    assert_eq!(
        outcome,
        Outcome {
            send: Some(0.4),
            merged: 3
        }
    );
    assert_eq!(slot.frame(ms(start, 40), FRAME, &[]), Outcome::default());
}

#[test]
fn compaction_keeps_the_newest_eligible_typed_value_and_the_delay_window() {
    let start = Instant::now();
    let mut slot = Slot::quiet(
        "/value".into(),
        SendValue::Int(16_777_217),
        settings(SendMode::Continuous, 0.0, 30.0),
        start,
    );
    for edit in 1..=100 {
        slot.edit(SendValue::Int(16_777_217 + edit), ms(start, edit as u64));
    }
    // Edit 70 is eligible at 100 ms; edits 71 through 100 are still delayed.
    assert_eq!(slot.history.len(), 31);
    let outcome = slot.prepare(ms(start, 100), FRAME, &[], false, &Values::default());
    assert_eq!(
        outcome.pick.unwrap().value,
        SendValues::from(SendValue::Int(16_777_287))
    );
    assert_eq!(outcome.merged, 69);
    slot.sent(SendValue::Int(16_777_287));
    let outcome = slot.prepare(ms(start, 130), FRAME, &[], false, &Values::default());
    assert_eq!(
        outcome.pick.unwrap().value,
        SendValues::from(SendValue::Int(16_777_317))
    );
    assert_eq!(outcome.merged, 29);
    slot.sent(SendValue::Int(16_777_317));
    assert_eq!(
        slot.prepare(ms(start, 150), FRAME, &[], false, &Values::default())
            .merged,
        0
    );
}

#[test]
fn compaction_preserves_an_unsent_starts_force_and_off_grid_send() {
    let start = Instant::now();
    let mut slot = slot(start, settings(SendMode::Continuous, 0.5, 0.0));
    slot.edit(0.5, ms(start, 1));
    assert_eq!(sends(&mut slot, start, &[20], &[]), [Some(0.5)]);
    slot.start(ms(start, 25));
    slot.edit(0.6, ms(start, 26));
    slot.edit(0.5, ms(start, 27));
    assert_eq!(slot.history.len(), 1);
    assert!(slot.starts_by(ms(start, 27)));
    assert_eq!(wants(&slot, &[]), [Want::At(ms(start, 27))]);
    let outcome = slot.prepare(ms(start, 27), FRAME, &[], false, &Values::default());
    assert!(outcome.pick.unwrap().forced);
    assert_eq!(outcome.merged, 2);
    slot.sent(0.5);
    assert_eq!(slot.frame(ms(start, 40), FRAME, &[]), Outcome::default());
}

#[test]
fn equal_bits_are_not_resent() {
    let start = Instant::now();
    let mut slot = slot(start, continuous());
    slot.edit(0.5, ms(start, 1));
    assert_eq!(sends(&mut slot, start, &[20], &[]), [Some(0.5)]);
    // Away and back within one frame: nothing new reaches the receiver.
    slot.edit(0.6, ms(start, 21));
    slot.edit(0.5, ms(start, 22));
    assert_eq!(
        slot.frame(ms(start, 40), FRAME, &[]),
        Outcome {
            send: None,
            merged: 1
        }
    );
    assert!(wants(&slot, &[]).is_empty());
    // Editing to the current value adds nothing to send.
    slot.edit(0.5, ms(start, 41));
    assert!(wants(&slot, &[]).is_empty());
}

#[test]
fn threshold_holds_small_changes_until_they_settle_for_a_frame() {
    let start = Instant::now();
    let mut slot = slot(start, settings(SendMode::Continuous, 0.1, 0.0));
    slot.edit(0.5, ms(start, 1));
    assert_eq!(sends(&mut slot, start, &[20], &[]), [Some(0.5)]);
    slot.edit(0.55, ms(start, 25));
    assert_eq!(
        wants(&slot, &[]),
        [Want::Frame {
            from: ms(start, 45),
            until: None
        }]
    );
    assert_eq!(sends(&mut slot, start, &[40], &[]), [None]);
    // A newer small edit restarts the wait.
    slot.edit(0.56, ms(start, 50));
    assert_eq!(sends(&mut slot, start, &[60, 80], &[]), [None, Some(0.56)]);
    // A change of at least the threshold goes at once.
    slot.edit(0.7, ms(start, 81));
    assert_eq!(sends(&mut slot, start, &[100], &[]), [Some(0.7)]);
}

#[test]
fn delay_makes_edits_eligible_late_and_negative_delay_at_once() {
    let start = Instant::now();
    let mut slot = slot(start, settings(SendMode::Continuous, 0.0, 30.0));
    slot.edit(0.5, ms(start, 5));
    assert_eq!(
        wants(&slot, &[]),
        [Want::Frame {
            from: ms(start, 35),
            until: None
        }]
    );
    assert_eq!(sends(&mut slot, start, &[20, 40], &[]), [None, Some(0.5)]);
    slot.settings.delay_ms = -30.0;
    slot.edit(0.6, ms(start, 45));
    assert_eq!(sends(&mut slot, start, &[60], &[]), [Some(0.6)]);
}

#[test]
fn changing_mode_threshold_or_delay_alone_sends_nothing() {
    let start = Instant::now();
    let mut slot = slot(start, continuous());
    slot.settings = settings(SendMode::OnRelease, 0.2, 10.0);
    slot.settings = settings(SendMode::EveryFrame, 0.0, -10.0);
    assert!(wants(&slot, &[]).is_empty());
    assert_eq!(sends(&mut slot, start, &[20, 40], &[]), [None, None]);
}

#[test]
fn start_resends_an_unchanged_value_at_its_eligible_instant() {
    let start = Instant::now();
    let mut slot = slot(start, settings(SendMode::Continuous, 0.5, 10.0));
    slot.edit(0.5, start);
    assert_eq!(sends(&mut slot, start, &[20], &[]), [Some(0.5)]);
    slot.start(ms(start, 25));
    assert!(!slot.starts_by(ms(start, 34)));
    assert!(slot.starts_by(ms(start, 35)));
    assert_eq!(wants(&slot, &[]), [Want::At(ms(start, 35))]);
    assert_eq!(sends(&mut slot, start, &[35], &[]), [Some(0.5)]);
    // An edit that overtakes the start value keeps its claim to be sent.
    slot.start(ms(start, 50));
    slot.edit(0.6, ms(start, 51));
    slot.edit(0.5, ms(start, 52));
    assert_eq!(
        slot.frame(ms(start, 70), FRAME, &[]),
        Outcome {
            send: Some(0.5),
            merged: 2
        }
    );
}

#[test]
fn every_frame_resends_each_frame_of_a_run_and_otherwise_acts_as_continuous() {
    let start = Instant::now();
    let mut slot = slot(start, settings(SendMode::EveryFrame, 0.5, 0.0));
    let run = [Run {
        start: ms(start, 30),
        stop: None,
    }];
    // Stopped: one send per change; the threshold doesn't apply in Every Frame.
    slot.edit(0.9, ms(start, 1));
    assert_eq!(sends(&mut slot, start, &[20], &[]), [Some(0.9)]);
    assert_eq!(
        wants(&slot, &run),
        [Want::Frame {
            from: ms(start, 30),
            until: None
        }]
    );
    assert_eq!(
        sends(&mut slot, start, &[20, 40, 60], &run),
        [None, Some(0.9), Some(0.9)]
    );
}

#[test]
fn every_frame_keeps_the_delayed_tail_before_stop_and_its_snapshots() {
    let start = Instant::now();
    let mut slot = slot(start, settings(SendMode::EveryFrame, 0.0, 200.0));
    slot.start(start);
    let run = [Run {
        start,
        stop: Some(ms(start, 55)),
    }];
    slot.edit(0.4, ms(start, 30));
    slot.edit(0.7, ms(start, 60));
    assert_eq!(
        wants(&slot, &run),
        [
            Want::At(ms(start, 200)),
            Want::Frame {
                from: ms(start, 230),
                until: None
            },
            Want::Frame {
                from: ms(start, 260),
                until: None
            },
            Want::Frame {
                from: ms(start, 200),
                until: Some(ms(start, 255))
            },
        ]
    );
    // Each tail frame sends the value edited by its musical time, then the tail ends and the
    // edit made after Stop goes once.
    assert_eq!(
        sends(&mut slot, start, &[200, 220, 240, 260, 280], &run),
        [Some(1.0), Some(1.0), Some(0.4), Some(0.7), None]
    );
}

#[test]
fn every_frame_skips_frames_before_the_slot_had_a_value() {
    let start = Instant::now();
    let run = [Run { start, stop: None }];
    let mut slot = Slot::new(
        "/level".into(),
        1.0,
        settings(SendMode::EveryFrame, 0.0, 45.0),
        ms(start, 70),
    );
    assert_eq!(
        sends(&mut slot, start, &[45, 65, 85, 105], &run),
        [None, None, Some(1.0), Some(1.0)]
    );
}

#[test]
fn a_new_slot_owes_its_value_from_now_whatever_its_delay() {
    let start = Instant::now();
    for delay in [-200.0, 0.0, 450.0] {
        let mut slot = Slot::new(
            "/level".into(),
            1.0,
            settings(SendMode::Continuous, 0.5, delay),
            start,
        );
        assert_eq!(
            wants(&slot, &[]),
            [Want::Frame {
                from: start,
                until: None
            }]
        );
        assert_eq!(sends(&mut slot, start, &[0, 20], &[]), [Some(1.0), None]);
    }
}

#[test]
fn typed_values_keep_their_wire_type_and_threshold_in_delayed_history() {
    let now = Instant::now();
    let mut slot = Slot::quiet(
        "/value".into(),
        SendValue::Int(16_777_217),
        Settings {
            mode: SendMode::Continuous,
            thresholds: Arc::from([10.0]),
            delay_ms: 100.0,
            send_at_play: true,
        },
        now,
    );
    slot.start(now);
    let pick = slot
        .prepare(ms(now, 100), FRAME, &[], false, &Values::default())
        .pick
        .unwrap();
    assert_eq!(pick.value, SendValues::from(SendValue::Int(16_777_217)));
    slot.sent(pick.value);
    slot.edit(SendValue::Int(16_777_218), ms(now, 110));
    assert!(
        slot.prepare(ms(now, 210), FRAME, &[], false, &Values::default())
            .pick
            .is_none()
    );
    let pick = slot
        .prepare(ms(now, 230), FRAME, &[], false, &Values::default())
        .pick
        .unwrap();
    assert_eq!(pick.value, SendValues::from(SendValue::Int(16_777_218)));
    slot.sent(pick.value);
    slot.edit(SendValue::Float(16_777_218.0), ms(now, 240));
    assert!(
        slot.prepare(ms(now, 339), FRAME, &[], false, &Values::default())
            .pick
            .is_none()
    );
    // A wire type change is a change even when its numeric distance is zero.
    let pick = slot
        .prepare(ms(now, 340), FRAME, &[], false, &Values::default())
        .pick
        .unwrap();
    assert_eq!(pick.value, SendValues::from(SendValue::Float(16_777_218.0)));
}

fn values(values: &[SendValue]) -> SendValues {
    SendValues(values.into())
}

#[test]
fn thresholds_compare_each_changed_field_in_sent_units() {
    let now = Instant::now();
    let initial = values(&[SendValue::Float(0.0), SendValue::Float(10.0)]);
    let mut slot = Slot::new(
        "/point".into(),
        initial.clone(),
        Settings {
            mode: SendMode::Continuous,
            thresholds: Arc::from([0.0, 0.5]),
            delay_ms: 0.0,
            send_at_play: true,
        },
        now,
    );
    slot.sent(initial);
    let small = values(&[SendValue::Float(0.0), SendValue::Float(10.2)]);
    slot.edit(small.clone(), ms(now, 1));
    // An unchanged zero-Threshold field must not defeat another field's hold.
    assert!(
        slot.prepare(ms(now, 20), FRAME, &[], false, &Values::default())
            .pick
            .is_none()
    );
    let pick = slot
        .prepare(ms(now, 40), FRAME, &[], false, &Values::default())
        .pick
        .unwrap();
    assert!(pick.value.same(&small));
    slot.sent(pick.value);
    let changed = values(&[SendValue::Float(0.2), SendValue::Float(10.3)]);
    slot.edit(changed.clone(), ms(now, 41));
    let pick = slot
        .prepare(ms(now, 60), FRAME, &[], false, &Values::default())
        .pick
        .unwrap();
    assert!(pick.value.same(&changed));
}

#[test]
fn arity_types_strings_and_float_bits_are_wire_changes() {
    let float = values(&[SendValue::Float(0.0)]);
    let negative_zero = values(&[SendValue::Float(-0.0)]);
    assert!(!float.same(&negative_zero));
    for other in [
        values(&[SendValue::Int(0)]),
        values(&[SendValue::Bool(false)]),
        values(&[SendValue::Float(0.0), SendValue::Float(0.0)]),
    ] {
        assert!(!float.same(&other));
        assert!(!float.holds(&other, &[100.0]));
    }
    let a = values(&[SendValue::String("a".into())]);
    let b = values(&[SendValue::String("b".into())]);
    assert!(a.same(&a.clone()));
    assert!(!a.holds(&b, &[100.0]));
    assert!(!values(&[SendValue::Bool(true)]).holds(&values(&[SendValue::Bool(false)]), &[0.0]));
}

#[test]
fn a_thousand_one_field_edits_share_storage_through_prepare_and_sent() {
    let now = Instant::now();
    let mut slot = slot(now, continuous());
    let thresholds = slot.settings.thresholds.clone();
    for edit in 1..=1000 {
        let value = SendValues::from((edit + 1) as f32);
        let at = ms(now, edit * 20);
        slot.edit(value.clone(), at);
        assert!(Arc::ptr_eq(
            value.0.shared(),
            slot.history[0].value.0.shared()
        ));
        let pick = slot
            .prepare(at, FRAME, &[], false, &Values::default())
            .pick
            .unwrap();
        assert!(Arc::ptr_eq(value.0.shared(), pick.value.0.shared()));
        assert_eq!(Arc::strong_count(value.0.shared()), 3);
        slot.sent(pick.value);
        assert!(Arc::ptr_eq(
            value.0.shared(),
            slot.last_sent.as_ref().unwrap().0.shared()
        ));
        assert_eq!(Arc::strong_count(value.0.shared()), 3);
        assert!(Arc::ptr_eq(&thresholds, &slot.settings.thresholds));
        assert_eq!(slot.history_len(), 1);
    }
}

#[test]
fn transport_start_keeps_the_automation_sample_it_resends() {
    let start = Instant::now();
    let mut slot = slot(start, continuous());
    slot.sample(SendValues::from(0.5), start);
    slot.start(start);
    assert!(slot.sampled(start));
    assert!(slot.value().same(&SendValues::from(0.5)));
    slot.edit(0.25, ms(start, 1));
    assert!(!slot.sampled(start));
}

/// The variable path `/{box}/gain`, `box` = `0..3`, its control stored at `stored`.
fn boxes(stored: u32) -> Option<Arc<VariableAddress>> {
    use crate::model::{PathValue, VariableValues};
    variable_path(VariableValues::range(0, 3), PathValue::Int(stored))
}

/// `/{box}/gain`, `box` = `values`, its control stored at `stored`.
fn variable_path(
    values: crate::model::VariableValues,
    stored: crate::model::PathValue,
) -> Option<Arc<VariableAddress>> {
    use crate::model::{
        DeviceId, DeviceRef, ParameterKey, ParameterRef, PathVariable, TARGET_PATH, TrackId,
        VariableKey,
    };
    let mut variable = PathVariable::new(VariableKey("box".into()), "box", values);
    variable.set_current(stored);
    let parameter = ParameterRef {
        track: TrackId(1),
        device: DeviceRef::Chain(DeviceId(1)),
        key: ParameterKey(TARGET_PATH.into()),
    };
    let variables: Arc<[PathVariable]> = vec![variable].into();
    Some(Arc::new(
        VariableAddress::new("/{box}/gain", parameter, &variables, &[]).unwrap(),
    ))
}

/// What an unbudgeted frame at `at` sends, with the address it goes to, as the stage sends it.
fn send_to(slot: &mut Slot, at: Instant) -> Option<(String, f32)> {
    let values = Values::default();
    let pick = slot.prepare(at, FRAME, &[], false, &values).pick?;
    let SendValue::Float(value) = pick.value.0[0] else {
        panic!("expected float");
    };
    slot.route(at, &values);
    slot.sent_at(pick.value, at);
    Some((slot.address_now().to_owned(), value))
}

fn to(address: &str, value: f32) -> Option<(String, f32)> {
    Some((address.to_owned(), value))
}

#[test]
fn a_value_counts_as_sent_only_to_the_address_it_went_to() {
    let start = Instant::now();
    let mut slot = Slot::new("/{box}/gain".into(), 0.5, continuous(), start);
    slot.set_variables(boxes(0));
    assert_eq!(send_to(&mut slot, ms(start, 0)), to("/0/gain", 0.5));
    // The control moves: nothing is owed, and no frame sends.
    slot.set_variables(boxes(1));
    assert!(wants(&slot, &[]).is_empty());
    assert_eq!(send_to(&mut slot, ms(start, 20)), None);
    // 0.5 comes back between two frames: sent to /0 only, so it goes to /1.
    slot.edit(0.6, ms(start, 21));
    slot.edit(0.5, ms(start, 22));
    assert_eq!(send_to(&mut slot, ms(start, 40)), to("/1/gain", 0.5));
    // Again at the same address: already sent there.
    slot.edit(0.6, ms(start, 41));
    slot.edit(0.5, ms(start, 42));
    assert_eq!(send_to(&mut slot, ms(start, 60)), None);
}

#[test]
fn the_threshold_holds_a_value_back_only_against_the_same_address() {
    let start = Instant::now();
    let mut slot = Slot::new(
        "/{box}/gain".into(),
        0.5,
        settings(SendMode::Continuous, 0.1, 0.0),
        start,
    );
    slot.set_variables(boxes(0));
    assert_eq!(send_to(&mut slot, ms(start, 0)), to("/0/gain", 0.5));
    // Inside the Threshold of what /0 holds, but /2 holds nothing from this slot: it goes now.
    slot.set_variables(boxes(2));
    slot.edit(0.55, ms(start, 1));
    assert_eq!(send_to(&mut slot, ms(start, 20)), to("/2/gain", 0.55));
    // At the same address a small change waits a frame to settle, as anywhere.
    slot.edit(0.58, ms(start, 21));
    assert_eq!(send_to(&mut slot, ms(start, 40)), None);
    assert_eq!(send_to(&mut slot, ms(start, 60)), to("/2/gain", 0.58));
}

#[test]
fn a_jump_repeats_a_same_instant_send_only_to_another_address() {
    let start = Instant::now();
    let values = Values::default();
    let mut slot = Slot::new("/{box}/gain".into(), 0.5, continuous(), start);
    slot.set_variables(boxes(0));
    let at = ms(start, 10);
    slot.jump(SendValues::from(0.5), at, &values);
    assert_eq!(send_to(&mut slot, at), to("/0/gain", 0.5));
    // The same value at the same instant and address shares that send.
    slot.jump(SendValues::from(0.5), at, &values);
    assert_eq!(send_to(&mut slot, at), None);
    // At another address it goes.
    slot.set_variables(boxes(3));
    slot.jump(SendValues::from(0.5), at, &values);
    assert_eq!(send_to(&mut slot, at), to("/3/gain", 0.5));
}

#[test]
fn a_new_set_of_values_leaves_the_last_address_unknown() {
    use crate::model::{PathValue, VariableValues};
    let names = |list: &[&str], stored: &str| {
        variable_path(
            VariableValues::names(list.iter().copied()),
            PathValue::String(stored.into()),
        )
    };
    let start = Instant::now();
    let mut slot = Slot::new("/{box}/gain".into(), 0.5, continuous(), start);
    slot.set_variables(names(&["a", "b"], "a"));
    assert_eq!(send_to(&mut slot, ms(start, 0)), to("/a/gain", 0.5));
    // The list becomes `c, a` with `c` chosen: the same first step, another address. 0.5 comes
    // back between two frames and goes, to /c.
    slot.set_variables(names(&["c", "a"], "c"));
    assert_eq!(send_to(&mut slot, ms(start, 20)), None);
    slot.edit(0.6, ms(start, 21));
    slot.edit(0.5, ms(start, 22));
    assert_eq!(send_to(&mut slot, ms(start, 40)), to("/c/gain", 0.5));
}

/// A real value seam for a slot under `/{box}/gain`: the planner's fixture set, whose Surface
/// (device 1 on track 1) gets the path `/{box}` and two variables, `box` (placed) and `row`
/// (declared, not placed), both `0..3`, synced at `start`. Returns the project, the seam and the
/// slot's variable path.
struct Seam {
    project: crate::model::Project,
    values: Values,
    variables: Arc<VariableAddress>,
}

impl Seam {
    fn new(start: Instant) -> Self {
        use crate::model::{DeviceId, Path, PathVariable, TrackId, VariableKey, VariableValues};
        let mut project = crate::scheduler::tests::project(0.0, false);
        let (instance, _) = project.tracks[0]
            .first_surface_mut_or_insert(&mut project.definitions, || DeviceId(1))
            .into_split();
        instance.path = Path::checked_by_caller("/{box}".into());
        instance.variables = ["box", "row"]
            .map(|name| {
                PathVariable::new(VariableKey(name.into()), name, VariableValues::range(0, 3))
            })
            .to_vec();
        let variables: Arc<[crate::model::PathVariable]> = instance.variables.clone().into();
        let parameter = crate::model::ParameterRef::path_variables(TrackId(1), DeviceId(1));
        let variables =
            Arc::new(VariableAddress::new("/{box}/gain", parameter, &variables, &[]).unwrap());
        let planner = crate::scheduler::Planner::new(project.clone(), Duration::ZERO).unwrap();
        let mut values = Values::default();
        values.sync(&planner, &crate::clock::InternalClock::default(), start);
        Self {
            project,
            values,
            variables,
        }
    }

    /// The variable `name` moved by hand to `value` at `at`, as a value-only edit lands: a new
    /// project in force from `at`, with no controls rebuilt.
    fn hand_move(&mut self, name: &str, value: u32, at: Instant) {
        use crate::model::{DeviceId, FieldKey, FieldRef, PathValue, TrackId};
        let (instance, _) = self.project.tracks[0]
            .first_surface_mut_or_insert(&mut self.project.definitions, || DeviceId(1))
            .into_split();
        let variable = instance
            .variables
            .iter_mut()
            .find(|v| v.name == name)
            .unwrap();
        variable.set_current(PathValue::Int(value));
        let field = FieldRef {
            parameter: crate::model::ParameterRef::path_variables(TrackId(1), DeviceId(1)),
            field: FieldKey(name.into()),
        };
        self.values
            .update_parameters(&Arc::new(self.project.clone()), at, &[field]);
    }

    /// A slot at the fixed address `/gain` holding 0.5, whose one argument takes `box`.
    fn filled(&self, settings: Settings, start: Instant) -> Slot {
        use crate::model::{DeviceId, FieldDef, FieldKey, FieldType, ParameterRef, TrackId};
        let surface = self.project.tracks[0].devices[0].surface().unwrap();
        let variables: Arc<[crate::model::PathVariable]> = surface.variables.clone().into();
        let parameter = ParameterRef::path_variables(TrackId(1), DeviceId(1));
        let taking = FieldDef {
            variable: Some("box".into()),
            ..FieldDef::new(FieldKey("n".into()), FieldType::Float, true)
        };
        let filled = VariableAddress::new("/gain", parameter, &variables, &[taking]).unwrap();
        let mut slot = Slot::new("/gain".into(), 0.5, settings, start);
        slot.set_variables(Some(Arc::new(filled)));
        slot
    }

    /// What a frame at `at` sends for `slot`, as the stage sends it.
    fn send(&self, slot: &mut Slot, at: Instant, runs: &[Run]) -> Option<(String, f32)> {
        let pick = slot.prepare(at, FRAME, runs, false, &self.values).pick?;
        let SendValue::Float(value) = pick.value.0[0] else {
            panic!("expected float");
        };
        slot.route(at, &self.values);
        slot.sent_at(pick.value, at);
        Some((slot.address_now().to_owned(), value))
    }
}

#[test]
fn an_argument_s_variable_taken_away_leaves_the_last_send_uncomparable() {
    let start = Instant::now();
    let seam = Seam::new(start);
    let mut slot = seam.filled(continuous(), start);
    assert_eq!(seam.send(&mut slot, ms(start, 0), &[]), to("/gain", 0.5));
    let sent = slot.arguments_now(&slot.value());
    assert_eq!(sent, [rosc::OscType::Float(0.0)], "the variable's value");
    // The argument has its own control again: that alone owes nothing.
    slot.set_variables(None);
    assert!(wants(&slot, &[]).is_empty());
    assert_eq!(seam.send(&mut slot, ms(start, 20), &[]), None);
    assert_eq!(
        slot.arguments_now(&slot.value()),
        [rosc::OscType::Float(0.5)]
    );
    // 0.5 never went out: moved away and back between two frames, it goes.
    slot.edit(0.6, ms(start, 21));
    slot.edit(0.5, ms(start, 22));
    assert_eq!(seam.send(&mut slot, ms(start, 40), &[]), to("/gain", 0.5));
}

#[test]
fn a_value_counts_as_sent_only_with_the_arguments_its_variables_filled() {
    let start = Instant::now();
    let mut seam = Seam::new(start);
    let mut slot = seam.filled(continuous(), start);
    let gain = to("/gain", 0.5);
    assert_eq!(seam.send(&mut slot, ms(start, 0), &[]), gain);
    // The variable alone owes nothing.
    seam.hand_move("box", 2, ms(start, 5));
    assert!(wants(&slot, &[]).is_empty());
    assert_eq!(seam.send(&mut slot, ms(start, 20), &[]), None);
    // 0.5 comes back between two frames: it went with 0, so it goes with 2, and then no more.
    slot.edit(0.6, ms(start, 21));
    slot.edit(0.5, ms(start, 22));
    assert_eq!(seam.send(&mut slot, ms(start, 40), &[]), gain);
    assert_eq!(
        slot.arguments_now(&slot.value()),
        [rosc::OscType::Float(2.0)]
    );
    slot.edit(0.6, ms(start, 41));
    slot.edit(0.5, ms(start, 42));
    assert_eq!(seam.send(&mut slot, ms(start, 60), &[]), None);
}

#[test]
fn the_threshold_holds_a_value_back_only_with_the_same_filled_arguments() {
    let start = Instant::now();
    let mut seam = Seam::new(start);
    let mut slot = seam.filled(settings(SendMode::Continuous, 0.1, 0.0), start);
    assert_eq!(seam.send(&mut slot, ms(start, 0), &[]), to("/gain", 0.5));
    slot.edit(0.55, ms(start, 19));
    assert_eq!(seam.send(&mut slot, ms(start, 20), &[]), None, "held");
    assert_eq!(seam.send(&mut slot, ms(start, 40), &[]), to("/gain", 0.55));
    // As small a move, once the variable has changed: nothing went there to hold it against.
    seam.hand_move("box", 2, ms(start, 45));
    slot.edit(0.6, ms(start, 59));
    assert_eq!(seam.send(&mut slot, ms(start, 60), &[]), to("/gain", 0.6));
}

#[test]
fn a_refresh_whose_send_at_play_is_off_repeats_only_with_the_same_filled_arguments() {
    let start = Instant::now();
    let mut seam = Seam::new(start);
    let mut slot = seam.filled(silent_at_play(SendMode::Continuous), start);
    let refreshes = |seam: &Seam, slot: &mut Slot, at: Instant| {
        let pick = slot.prepare(at, FRAME, &[], true, &seam.values).pick;
        pick.map(|pick| slot.sent_at(pick.value, at)).is_some()
    };
    slot.edit(0.75, ms(start, 1));
    assert_eq!(seam.send(&mut slot, ms(start, 20), &[]), to("/gain", 0.75));
    assert!(refreshes(&seam, &mut slot, ms(start, 40)));
    seam.hand_move("box", 2, ms(start, 45));
    assert!(!refreshes(&seam, &mut slot, ms(start, 60)), "another box");
    seam.hand_move("box", 0, ms(start, 65));
    assert!(refreshes(&seam, &mut slot, ms(start, 80)), "the same box");
}

#[test]
fn a_slot_reads_a_hand_moved_variable_from_the_values_in_force() {
    let start = Instant::now();
    let mut seam = Seam::new(start);
    let mut slot = Slot::new(
        "/{box}/gain".into(),
        0.5,
        settings(SendMode::Continuous, 0.1, 0.0),
        start,
    );
    slot.set_variables(Some(Arc::clone(&seam.variables)));
    assert_eq!(seam.send(&mut slot, ms(start, 10), &[]), to("/0/gain", 0.5));
    // row isn't placed: moving it leaves the address, so the Threshold holds a small change
    // for a frame, as at any unchanged address.
    seam.hand_move("row", 3, ms(start, 15));
    slot.edit(0.55, ms(start, 16));
    assert_eq!(seam.send(&mut slot, ms(start, 20), &[]), None);
    assert_eq!(
        seam.send(&mut slot, ms(start, 40), &[]),
        to("/0/gain", 0.55)
    );
    // box moved by hand: no controls rebuilt, the slot reads it from the project in force. 0.55
    // comes back between two frames and goes to /2, where it was never sent.
    seam.hand_move("box", 2, ms(start, 45));
    slot.edit(0.6, ms(start, 46));
    slot.edit(0.55, ms(start, 47));
    assert_eq!(
        seam.send(&mut slot, ms(start, 60), &[]),
        to("/2/gain", 0.55)
    );
}

#[test]
fn a_sync_resolves_the_address_again_at_the_same_instant() {
    // An Every Frame slot sends at an instant; then a value edit lands in force from that same
    // instant and the stages forget their samples (as every sync and value update does). The
    // grid frame at that instant sends again, to the new box, not deduplicated against the old.
    let start = Instant::now();
    let mut seam = Seam::new(start);
    let runs = [Run { start, stop: None }];
    let mut slot = Slot::new(
        "/{box}/gain".into(),
        0.5,
        settings(SendMode::EveryFrame, 0.0, 0.0),
        start,
    );
    slot.set_variables(Some(Arc::clone(&seam.variables)));
    let at = ms(start, 20);
    assert_eq!(seam.send(&mut slot, at, &runs), to("/0/gain", 0.5));
    seam.hand_move("box", 2, at);
    slot.forget_sample();
    assert_eq!(seam.send(&mut slot, at, &runs), to("/2/gain", 0.5));
}

#[test]
fn a_small_change_at_a_new_address_asks_for_its_frame_at_once() {
    // Planning can't know a variable slot's address, so it foresees no Threshold hold: a change
    // inside the Threshold of the old address asks for the frame at its own instant.
    let start = Instant::now();
    let mut slot = Slot::new(
        "/{box}/gain".into(),
        0.5,
        settings(SendMode::Continuous, 0.1, 0.0),
        start,
    );
    slot.set_variables(boxes(0));
    assert_eq!(send_to(&mut slot, ms(start, 0)), to("/0/gain", 0.5));
    slot.set_variables(boxes(1));
    slot.edit(0.55, ms(start, 5));
    assert_eq!(
        wants(&slot, &[]),
        [Want::Frame {
            from: ms(start, 5),
            until: None
        }]
    );
    assert_eq!(send_to(&mut slot, ms(start, 5)), to("/1/gain", 0.55));
}

#[test]
fn a_project_s_stored_values_are_read_once_per_project() {
    use crate::scheduler::variable_address::StoredMemo;
    let start = Instant::now();
    let mut seam = Seam::new(start);
    seam.hand_move("box", 2, ms(start, 10));
    let mut memo = StoredMemo::default();
    let at = ms(start, 20);
    let steps = seam.variables.steps(&seam.values, at, &mut memo);
    assert_eq!(steps[0], 2);
    // While the same project is in force the memo answers; a new project is read afresh.
    let mut remembered = steps;
    remembered[0] = 3;
    memo.remember_for_test(remembered);
    assert_eq!(seam.variables.steps(&seam.values, at, &mut memo)[0], 3);
    seam.hand_move("box", 1, ms(start, 30));
    assert_eq!(
        seam.variables.steps(&seam.values, ms(start, 40), &mut memo)[0],
        1
    );
}

/// With Send at Play off (decided 2026-12-23) a value goes only once its control moves.
fn silent_at_play(mode: SendMode) -> Settings {
    Settings {
        send_at_play: false,
        ..settings(mode, 0.0, 0.0)
    }
}

/// Whether a Refresh step at `at` sends the slot's value.
fn refreshes(slot: &mut Slot, at: Instant) -> bool {
    let pick = slot
        .prepare(at, FRAME, &[], true, &Values::default())
        .pick
        .inspect(|pick| assert!(!pick.forced, "a repeat"));
    pick.map(|pick| slot.sent_at(pick.value, at)).is_some()
}

#[test]
fn a_slot_whose_send_at_play_is_off_owes_nothing_by_itself() {
    let start = Instant::now();
    let mut slot = Slot::new(
        "/level".into(),
        1.0,
        silent_at_play(SendMode::Continuous),
        start,
    );
    assert!(wants(&slot, &[]).is_empty(), "a route that opened");
    slot.start(ms(start, 10));
    assert!(wants(&slot, &[]).is_empty(), "Play");
    slot.resend(ms(start, 10));
    assert!(wants(&slot, &[]).is_empty(), "a new address");
    slot.edit(0.5, ms(start, 30));
    assert_eq!(
        sends(&mut slot, start, &[20, 40, 60], &[]),
        [None, Some(0.5), None]
    );
    // What a move owed goes to the new address; what had gone doesn't go again.
    slot.edit(0.75, ms(start, 70));
    slot.resend(ms(start, 70));
    assert_eq!(sends(&mut slot, start, &[80], &[]), [Some(0.75)]);
    slot.resend(ms(start, 90));
    assert_eq!(sends(&mut slot, start, &[100], &[]), [None]);
}

#[test]
fn a_slot_whose_send_at_play_is_off_learns_what_automation_holds_as_it_arrives() {
    let start = Instant::now();
    let quiet = silent_at_play(SendMode::Continuous);
    let mut slot = Slot::new("/level".into(), 1.0, quiet, start);
    slot.sample(0.5.into(), start);
    assert!(wants(&slot, &[]).is_empty());
    assert!(slot.value().same(&0.5.into()));
    slot.sample(0.5.into(), ms(start, 20));
    assert_eq!(sends(&mut slot, start, &[20], &[]), [None]);
    slot.sample(0.75.into(), ms(start, 40));
    assert_eq!(sends(&mut slot, start, &[40], &[]), [Some(0.75)]);
}

#[test]
fn a_refresh_whose_send_at_play_is_off_repeats_only_the_last_send() {
    let start = Instant::now();
    let quiet = silent_at_play(SendMode::Continuous);
    let mut slot = Slot::new("/level".into(), 1.0, quiet, start);
    assert!(!refreshes(&mut slot, start), "nothing sent yet");
    // An envelope's jump is forced; a repeat of what it sent isn't.
    slot.jump(0.5.into(), ms(start, 20), &Values::default());
    assert_eq!(sends(&mut slot, start, &[20], &[]), [Some(0.5)]);
    assert!(refreshes(&mut slot, ms(start, 40)));
    slot.resend(ms(start, 50));
    assert!(!refreshes(&mut slot, ms(start, 60)), "a new address");
    // A value its device was off for never went.
    slot.edit(0.75, ms(start, 70));
    assert_eq!(sends(&mut slot, start, &[80], &[]), [Some(0.75)]);
    slot.edit(0.25, ms(start, 90));
    slot.prepare(ms(start, 100), FRAME, &[], false, &Values::default());
    slot.drop_value();
    assert!(!refreshes(&mut slot, ms(start, 120)), "a value dropped");
}

/// What a frame at `at` ms picks, sent: the value and whether it is marked as said again.
fn picked(slot: &mut Slot, start: Instant, at: u64, refresh: bool) -> Option<(f32, bool)> {
    let at = ms(start, at);
    let pick = slot
        .prepare(at, FRAME, &[], refresh, &Values::default())
        .pick?;
    let SendValue::Float(value) = pick.value.0[0] else {
        panic!("expected float");
    };
    slot.sent_at(pick.value, at);
    Some((value, pick.again))
}

#[test]
fn a_refresh_that_sends_a_held_change_says_something_new() {
    let start = Instant::now();
    let mut slot = slot(start, settings(SendMode::Continuous, 0.1, 0.0));
    slot.edit(5.0, ms(start, 1));
    assert_eq!(picked(&mut slot, start, 20, false), Some((5.0, false)));
    // Too small a change to go at once: the Refresh takes it before it settles.
    slot.edit(5.05, ms(start, 39));
    assert_eq!(picked(&mut slot, start, 40, true), Some((5.05, false)));
    assert_eq!(picked(&mut slot, start, 60, true), Some((5.05, true)));
}

#[test]
fn a_mark_stays_with_the_value_it_was_made_for() {
    let start = Instant::now();
    let fresh = || {
        let mut slot = slot(start, continuous());
        slot.edit(5.0, ms(start, 1));
        assert_eq!(picked(&mut slot, start, 20, false), Some((5.0, false)));
        slot
    };
    // Play says the value again.
    let mut slot = fresh();
    slot.start(ms(start, 30));
    assert_eq!(picked(&mut slot, start, 40, false), Some((5.0, true)));
    // The control moves before Play's or a moved receiver's resend has gone: a new value goes.
    for resend in [Slot::start, Slot::resend] {
        let mut slot = fresh();
        resend(&mut slot, ms(start, 30));
        slot.edit(6.0, ms(start, 35));
        assert_eq!(picked(&mut slot, start, 40, false), Some((6.0, false)));
        // And back again: the resend's own value.
        let mut slot = fresh();
        resend(&mut slot, ms(start, 30));
        slot.edit(6.0, ms(start, 33));
        slot.edit(5.0, ms(start, 35));
        assert_eq!(picked(&mut slot, start, 40, false), Some((5.0, true)));
    }
    // Play before a change has gone doesn't make it an old one.
    let mut slot = fresh();
    slot.edit(6.0, ms(start, 30));
    slot.start(ms(start, 35));
    assert_eq!(picked(&mut slot, start, 40, false), Some((6.0, false)));
}
