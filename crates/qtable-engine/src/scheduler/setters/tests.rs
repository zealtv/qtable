//! What a Triggers row with setter lines does when it is fired: its lines run top to bottom, each
//! setter once whatever the outputs, and one that writes nothing says why.
use super::*;
use crate::edit::ProjectEdit;
use crate::model::*;
use crate::scheduler::oneshots::Queue;
use crate::scheduler::runs::tests::{TRACK, level, project, row};
use rosc::{OscPacket, OscType};

/// A set at rest whose row holds `text`, with Gain stored at `stored`.
struct Rig {
    project: Project,
    values: Values,
    queue: Queue,
    now: Instant,
}

impl Rig {
    fn new(text: &str, stored: f64) -> Self {
        Self::changed(text, stored, |_| {})
    }

    /// The same, `change` made to the set before the scheduler takes it.
    fn changed(text: &str, stored: f64, change: impl FnOnce(&mut Project)) -> Self {
        let mut project = project(true, vec![]);
        let edit = ProjectEdit::SetParameter {
            target: level().parameter,
            values: vec![(level().field, stored)],
        };
        crate::edit::apply(&mut project, edit).unwrap();
        change(&mut project);
        let list = project.tracks[0]
            .devices
            .iter_mut()
            .find_map(Device::triggers_mut);
        list.unwrap().entries[0].block = MessageBlock::parse(text).unwrap();
        let planner = Planner::new(project.clone(), Duration::from_millis(20)).unwrap();
        let now = Instant::now();
        let mut values = Values::default();
        values.set_targets(&project.setter_targets().into());
        values.sync(&planner, &InternalClock::default(), now);
        Self {
            project,
            values,
            queue: Queue::default(),
            now,
        }
    }

    /// Fire the row, and give what each line it skipped says.
    fn fire(&mut self, time: SendTime) -> Vec<(usize, String)> {
        self.now += Duration::from_millis(10);
        let row = row();
        self.queue
            .fire_writing(
                (&self.project, 0),
                &mut self.values,
                (TRACK, row.event().unwrap()),
                self.now,
                time,
            )
            .iter()
            .map(|skipped| (skipped.line, skipped.why.to_string()))
            .collect()
    }

    fn gain(&self) -> f64 {
        let stored = self.project.field(&level()).unwrap().value;
        let gain = self.values.own(&level(), self.now).unwrap_or(stored);
        (gain * 1000.0).round() / 1000.0
    }

    /// What was queued: each address and first argument, in order.
    fn sent(&mut self) -> Vec<(String, f32)> {
        let late = self.now + Duration::from_secs(1);
        std::iter::from_fn(|| self.queue.pop_due(late, None))
            .map(|shot| {
                let OscPacket::Message(message) = shot.packet else {
                    panic!("a message")
                };
                let OscType::Float(value) = message.args[0] else {
                    panic!("a float")
                };
                (message.addr, (value * 1000.0).round() / 1000.0)
            })
            .collect()
    }
}

#[test]
fn a_fired_rows_lines_run_top_to_bottom() {
    let text = "/before {surface.gain}\nsurface.gain += 0.25\n/after {surface.gain}";
    let mut rig = Rig::new(text, 0.5);
    assert_eq!(rig.fire(SendTime::default()), []);
    let sent = [("/before".to_owned(), 0.5), ("/after".to_owned(), 0.75)];
    assert_eq!(rig.sent(), sent);
    assert_eq!(rig.gain(), 0.75);
}

/// A clip's setter due within the wait a command makes goes before the press and is stamped after
/// it. The row's setter writes past that stamp, so its messages read there too, above it and below
/// it, and still go out at the press. A row that writes nothing reads at the press.
#[test]
fn a_fired_rows_messages_read_past_a_write_stamped_after_the_press() {
    let cases: [(&str, &[(&str, f32)]); 2] = [
        (
            "/before {surface.gain}\nsurface.gain += 0.25\n/after {surface.gain}",
            &[("/before", 0.5), ("/after", 0.75)],
        ),
        ("/alone {surface.gain}", &[("/alone", 0.1)]),
    ];
    for (text, expected) in cases {
        // Another row writes Gain in both cases, as a clip's lane would: only a control that some
        // setter names can be written.
        let mut rig = Rig::changed(text, 0.1, |project| {
            let mut devices = project.tracks[0].devices.iter_mut();
            let list = devices.find_map(Device::triggers_mut).unwrap();
            let writer = TriggerRow::parse(EntryKey("writer".into()), "", "surface.gain = 0.5");
            list.entries.push(writer.unwrap());
        });
        // `fire` presses 10 ms on: the clip's write stands 1 ms after that.
        let written = rig.now + Duration::from_millis(11);
        assert!(rig.values.write(&level(), 0.5, written));
        assert_eq!(rig.fire(SendTime::default()), [], "{text}");
        assert!(rig.now < written);
        assert!(rig.queue.due_times().all(|at| at == rig.now), "{text}");
        let expected: Vec<_> = expected.iter().map(|&(a, v)| (a.to_owned(), v)).collect();
        assert_eq!(rig.sent(), expected, "{text}");
    }
}

#[test]
fn a_fired_setter_writes_once_whatever_the_outputs() {
    type Change = fn(&mut Project);
    let cases: [(&str, Change, usize); 4] = [
        ("one output", |_| {}, 1),
        (
            "two outputs",
            |p| {
                let second = Track::new_output(TrackId(202), "Out 2", "127.0.0.1", 9001);
                p.outputs.push(second);
                p.tracks[0].route = Route::Outputs(vec![TrackId(201), TrackId(202)]);
            },
            2,
        ),
        (
            "no output",
            |p| p.tracks[0].route = Route::Outputs(vec![]),
            0,
        ),
        ("muted", |p| p.tracks[0].mixer.active = false, 0),
    ];
    for (name, change, sends) in cases {
        let mut rig = Rig::changed("surface.gain += 0.1\n/a {surface.gain}", 0.0, change);
        rig.fire(SendTime::default());
        assert_eq!(rig.gain(), 0.1, "{name}");
        assert_eq!(rig.sent().len(), sends, "{name}");
        rig.fire(SendTime::default());
        assert_eq!(rig.gain(), 0.2, "{name}");
    }
}

/// A control that holds an Int rounds each write to it, so it never holds a fraction and one too
/// small to round up never adds up.
#[test]
fn a_write_to_an_int_control_is_rounded_each_time() {
    for (text, stands) in [
        ("surface.gain += 0.4", [1.0, 1.0, 1.0]),
        ("surface.gain += 0.6", [2.0, 3.0, 4.0]),
    ] {
        let mut rig = Rig::changed(text, 1.0, |p| {
            let surface =
                p.tracks[0].first_surface_mut_or_insert(&mut p.definitions, || unreachable!());
            let mut parameters = surface.into_definition().parameters.iter_mut();
            let gain = parameters.find(|parameter| parameter.key.0 == level().parameter.key.0);
            let field = &mut gain.unwrap().fields[0];
            (field.value_type, field.default) = (FieldType::Int, OscArgument::Int(0));
            field.range = Some([0.0, 8.0]);
        });
        let held = [(); 3].map(|()| {
            rig.fire(SendTime::default());
            rig.gain()
        });
        assert_eq!(held, stands, "{text}");
    }
}

#[test]
fn a_fired_setter_writes_nothing_with_its_device_off() {
    let mut rig = Rig::changed("surface.gain += 0.1", 0.0, |p| {
        let mut devices = p.tracks[0].devices.iter_mut();
        let list = devices.find(|device| device.triggers().is_some());
        list.unwrap().active = false;
    });
    assert_eq!(rig.fire(SendTime::default()), []);
    assert_eq!(rig.gain(), 0.0);
}

/// `step` takes its next value at each fire that writes by it, as it does for a message.
#[test]
fn a_fired_setter_moves_its_own_count_on() {
    let mut rig = Rig::new("surface.gain = step(0.2, 0.4, 0.6)", 0.0);
    let gains: Vec<_> = (0..4)
        .map(|_| {
            rig.fire(SendTime::default());
            rig.gain()
        })
        .collect();
    assert_eq!(gains, [0.2, 0.4, 0.6, 0.2]);
}

#[test]
fn a_setter_that_writes_nothing_says_why_and_the_lines_below_still_run() {
    for (text, why) in [
        ("surface.gone = 1", "no parameter 'gone'"),
        ("surface.gain = surface.gone", "no parameter 'gone'"),
        ("surface.gain = screen", "surface.gain takes a number"),
        ("surface.gain /= 0", "it gives no value"),
        (
            "surface.gain = 1 / step(0..0)",
            "1 / step(0..0) has no value",
        ),
        ("surface.gain = clip.phase", "reads the clip"),
    ] {
        let mut rig = Rig::new(&format!("{text}\n/a {{surface.gain}}"), 0.5);
        let skipped = rig.fire(SendTime::default());
        assert_eq!(skipped.len(), 1, "{text}: {skipped:?}");
        assert!(skipped[0].1.contains(why), "{text}: {skipped:?}");
        assert_eq!(rig.gain(), 0.5, "{text}");
        assert_eq!(rig.sent(), [("/a".to_owned(), 0.5)], "{text}");
    }
}

/// A value no option holds may stand in a saved set, so the report names it. An unnamed row of several
/// lines goes by its first.
#[test]
fn a_value_no_option_has_is_named_under_the_rows_first_line() {
    let text = "path.side = up\n/a {surface.gain}";
    let mut rig = Rig::changed(text, 0.5, |p| {
        let edit = crate::edit::SurfaceEdit::AddVariable {
            name: "side".into(),
            values: VariableValues::parse("left, right").unwrap(),
        };
        let device = level().parameter.device;
        let DeviceRef::Chain(device) = device;
        crate::edit::apply(p, ProjectEdit::EditSurface { device, edit }).unwrap();
        p.tracks[0]
            .devices
            .iter_mut()
            .find_map(Device::triggers_mut)
            .unwrap()
            .entries[0]
            .name
            .clear();
    });
    let row = row();
    let skipped = rig.queue.fire_writing(
        (&rig.project, 0),
        &mut rig.values,
        (TRACK, row.event().unwrap()),
        rig.now,
        SendTime::default(),
    );
    let said: Vec<_> = skipped.iter().map(|skipped| skipped.text()).collect();
    assert_eq!(
        said,
        ["Row 'path.side = up' skipped line 1 path.side = up: path.side has no option up"]
    );
}
