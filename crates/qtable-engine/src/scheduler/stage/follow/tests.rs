//! After an edit Send All says every value a Delivery remembers at the address it goes to now, and none
//! at one the set has left. The Surface here has Send at Play off, so no edit makes it say anything.
use super::*;
use crate::ingress::ValueEdit;
use crate::model::*;
use crate::scheduler::SchedulerCommand;
use crate::scheduler::cluster_sim::*;
use rosc::OscPacket;
use std::time::Duration;

const TRACK: TrackId = TrackId(700);
const OTHER: TrackId = TrackId(701);
const DELIVERY: DeviceId = DeviceId(90);
const REMAP: DeviceId = DeviceId(80);

/// A track whose Surface has Key, Fill and a pad, and the variable `n` with the values 0 to 3 for its
/// Target Path to use.
fn surface(id: TrackId) -> Track {
    let mut track = clip_track(id.0, A, 0.0, 960, &[]);
    edit_built(id.0, |definition| {
        definition.parameters = [("key", 1), ("fill", 1), ("pad", 2)]
            .map(|(key, arguments)| ParameterDef {
                key: EntryKey(key.into()),
                name: key.into(),
                path: OscAddress::Relative(format!("/{key}")),
                description: String::new(),
                fields: ["v", "w"][..arguments]
                    .iter()
                    .map(|key| FieldDef::new(FieldKey((*key).into()), FieldType::Float, true))
                    .collect(),
                send_mode: SendMode::Continuous,
                source: None,
            })
            .into();
    });
    let surface = held(&mut track);
    surface.send_at_play = false;
    track
}

fn held(track: &mut Track) -> &mut SurfaceDevice {
    let devices = track.devices.iter_mut();
    let mut surfaces = devices.filter_map(|device| match &mut device.kind {
        DeviceKind::Surface(surface) => Some(surface),
        _ => None,
    });
    surfaces.next().unwrap()
}

/// `n`, with these values.
fn n(values: &str) -> PathVariable {
    let values = VariableValues::parse(values).unwrap();
    PathVariable::new(VariableKey("n".into()), "n", values)
}

fn delivery(change: impl FnOnce(&mut DeliveryDevice)) -> Device {
    let mut delivery = DeliveryDevice::default();
    change(&mut delivery);
    Device::new(DELIVERY, DeviceKind::Delivery(delivery))
}

fn remap(change: impl FnOnce(&mut RemapDevice)) -> Device {
    let mut remap = RemapDevice::default();
    change(&mut remap);
    remap.validate().unwrap();
    Device::new(REMAP, DeviceKind::Remap(remap))
}

/// The Remap in `p`, wherever it stands.
fn remap_in(p: &mut Project) -> &mut RemapDevice {
    match &mut p.device_mut(REMAP).unwrap().kind {
        DeviceKind::Remap(remap) => remap,
        _ => unreachable!(),
    }
}

/// A row that takes a number from 0 to 1 to `end`.
fn row(argument: u8, end: f64, address: &str) -> RemapRow {
    RemapRow {
        output: [0.0, end],
        address: address.into(),
        ..RemapRow::new(argument)
    }
}

struct Rig {
    sim: Sim,
    p: Project,
    read: usize,
}

impl Rig {
    /// `p` as it stands, nothing sent yet.
    fn of(p: Project) -> Self {
        p.validate().unwrap();
        let sim = Sim::new(p, MS(20), Duration::ZERO).on_the_wire().launched();
        let p = (*sim.planner.project).clone();
        Self { sim, p, read: 0 }
    }

    /// One track of `surface`, with `devices` after it.
    fn new(devices: Vec<Device>) -> Self {
        let mut track = surface(TRACK);
        track.devices.extend(devices);
        Self::of(project(120.0, &[A], vec![track]))
    }

    /// Move a control of `track` by hand, and give what left.
    fn hand_on(&mut self, track: TrackId, key: &str, values: &[f64]) -> Vec<String> {
        let parameter = ParameterRef {
            track,
            device: DeviceRef::Chain(DeviceId(track.0)),
            key: ParameterKey(key.into()),
        };
        let fields = if key == TARGET_PATH {
            ["n", ""]
        } else {
            ["v", "w"]
        };
        let fields = fields.map(|field| FieldKey(field.into()));
        let values = fields.into_iter().zip(values.iter().copied());
        let values: Vec<_> = values.collect();
        (self.p.set_parameter_values(&parameter, values.clone())).unwrap();
        let fields = values.into_iter().map(|(field, _)| FieldRef {
            parameter: parameter.clone(),
            field,
        });
        let edit = ValueEdit::for_test(self.p.clone(), fields.collect());
        self.after(SchedulerCommand::UpdateParameters(edit))
    }

    fn hand(&mut self, key: &str, values: &[f64]) -> Vec<String> {
        self.hand_on(TRACK, key, values)
    }

    /// Edit the set, and give what left.
    fn edit(&mut self, change: impl FnOnce(&mut Project)) -> Vec<String> {
        change(&mut self.p);
        self.p.validate().unwrap();
        self.after(SchedulerCommand::UpdateProject(self.p.clone()))
    }

    /// Send All, and give what left, in order.
    fn press(&mut self) -> Vec<String> {
        self.after(SchedulerCommand::SendAll(DELIVERY))
    }

    /// What left in the 100 ms from `command` on, by its Output's place, address and numbers.
    fn after(&mut self, command: SchedulerCommand) -> Vec<String> {
        self.sim.command(command);
        let until = self.sim.now + MS(100);
        self.sim.run_until(until);
        let new = &self.sim.datagrams[self.read..];
        let mut left = Vec::new();
        for datagram in new {
            let (_, packet) = rosc::decoder::decode_udp(&datagram.bytes).unwrap();
            unpack(datagram.output, packet, &mut left);
        }
        self.read = self.sim.datagrams.len();
        left
    }
}

fn unpack(output: TrackId, packet: OscPacket, into: &mut Vec<String>) {
    match packet {
        OscPacket::Message(message) => {
            let second = if output == A { "" } else { "B " };
            let numbers = message.args.iter().map(|argument| match argument {
                OscType::Float(value) => format!(" {value}"),
                other => format!(" {other:?}"),
            });
            into.push(format!(
                "{second}{}{}",
                message.addr,
                numbers.collect::<String>()
            ));
        }
        OscPacket::Bundle(bundle) => {
            bundle
                .content
                .into_iter()
                .for_each(|packet| unpack(output, packet, into));
        }
    }
}

#[track_caller]
fn same(mut left: Vec<String>, expected: &[&str], what: &str) {
    left.sort();
    assert_eq!(left, expected, "{what}");
}

type Change = (&'static str, fn(&mut Project), [&'static str; 3]);

/// Each kind of edit that moves an address, and where the three values are said then.
const CHANGES: [Change; 9] = [
    (
        "the track's Path",
        |p| p.tracks[0].path = Path::new("/new").unwrap(),
        ["/new/fill 0.5", "/new/key 0.25", "/new/pad 0.5 1"],
    ),
    (
        "an Output's",
        |p| p.outputs[0].path = Path::new("/out").unwrap(),
        ["/out/fill 0.5", "/out/key 0.25", "/out/pad 0.5 1"],
    ),
    (
        "a Group round the track",
        |p| {
            p.insert_group(Track::new_group(TrackId(500), "group", 1), &[TRACK]);
            p.track_mut(TrackId(500)).unwrap().path = Path::new("/group").unwrap();
        },
        ["/group/fill 0.5", "/group/key 0.25", "/group/pad 0.5 1"],
    ),
    (
        "the Surface's Target Path",
        |p| held(&mut p.tracks[0]).path = Path::new("/target").unwrap(),
        ["/target/fill 0.5", "/target/key 0.25", "/target/pad 0.5 1"],
    ),
    (
        "a parameter's own",
        |p| {
            let mut all: Vec<_> = p
                .definitions
                .iter()
                .map(|d| DefinitionData::clone(d))
                .collect();
            all[0].parameters[0].path = OscAddress::Relative("/a_key".into());
            p.definitions = Definitions::kept(all);
        },
        ["/a_key 0.25", "/fill 0.5", "/pad 0.5 1"],
    ),
    (
        "a Remap's Send As",
        |p| remap_in(p).send_as = "/sent".into(),
        ["/sent/fill 0.5", "/sent/key 0.25", "/sent/pad 0.5 1"],
    ),
    (
        "a Remap's Messages, past which its row then acts",
        |p| remap_in(p).messages = "/pad".into(),
        ["/fill 0.5", "/key 0.25", "/pad 5 1"],
    ),
    (
        "a row's Address",
        |p| (remap_in(p).messages, remap_in(p).rows[0].address) = ("/pad".into(), "/x".into()),
        ["/fill 0.5", "/key 0.25", "/pad 1"],
    ),
    (
        "a Remap that comes in",
        |p| {
            let mut second = remap(|remap| remap.send_as = "/second".into());
            second.id = DeviceId(81);
            p.tracks[0].devices.insert(1, second);
        },
        ["/second/fill 0.5", "/second/key 0.25", "/second/pad 0.5 1"],
    ),
];

/// A Remap whose Messages name nothing here until an edit has them.
fn waiting() -> Device {
    remap(|remap| (remap.messages, remap.rows) = ("/none".into(), vec![row(1, 10.0, "")]))
}

#[test]
fn send_all_says_every_value_at_its_new_address_and_none_at_the_old_one() {
    for (name, change, expected) in CHANGES {
        let mut rig = Rig::new(vec![waiting(), delivery(|_| ())]);
        rig.hand("key", &[0.25]);
        rig.hand("fill", &[0.5]);
        rig.hand("pad", &[0.5, 1.0]);
        same(
            rig.press(),
            &["/fill 0.5", "/key 0.25", "/pad 0.5 1"],
            "before",
        );
        let send_as = name == "a Remap's Send As";
        let said = rig.edit(|p| {
            if send_as {
                remap_in(p).messages.clear();
                remap_in(p).rows.clear();
            }
            change(p);
        });
        assert!(said.is_empty(), "{name}: the edit says nothing: {said:?}");
        let mut all = expected.to_vec();
        if name == "a row's Address" {
            all.push("/pad/x 5");
        }
        same(rig.press(), &all, name);
        same(rig.press(), &all, "and once more");
        // Back again, by an undo: at the first address, and there alone.
        let mut before = Rig::new(vec![waiting(), delivery(|_| ())]).p;
        before.outputs = rig.p.outputs.clone();
        before.outputs[0].path = Path::default();
        for (key, values) in [("key", &[0.25][..]), ("fill", &[0.5]), ("pad", &[0.5, 1.0])] {
            let parameter = ParameterRef {
                track: TRACK,
                device: DeviceRef::Chain(DeviceId(TRACK.0)),
                key: ParameterKey(key.into()),
            };
            let values = ["v", "w"].into_iter().zip(values.iter().copied());
            let values = values.map(|(key, value)| (FieldKey(key.into()), value));
            before
                .set_parameter_values(&parameter, values.collect())
                .unwrap();
        }
        assert!(rig.edit(|p| *p = before).is_empty(), "{name}");
        same(rig.press(), &["/fill 0.5", "/key 0.25", "/pad 0.5 1"], name);
    }
}

#[test]
fn a_value_that_moved_since_the_edit_is_said_once_as_it_stands() {
    let mut rig = Rig::new(vec![delivery(|d| d.pass_again_on = false)]);
    rig.hand("key", &[0.25]);
    rig.hand("fill", &[0.5]);
    rig.edit(|p| p.tracks[0].path = Path::new("/new").unwrap());
    // To Changes Only nothing has been said there yet, though it is the number it had before.
    rig.hand("key", &[0.75]);
    assert_eq!(rig.hand("key", &[0.25]), ["/new/key 0.25"]);
    same(rig.press(), &["/new/fill 0.5", "/new/key 0.25"], "");
    // Send All has said that one there.
    rig.hand("fill", &[0.6]);
    assert_eq!(rig.hand("fill", &[0.5]), ["/new/fill 0.5"]);
}

#[test]
fn every_address_a_variable_has_stepped_through_is_said_beneath_the_new_path() {
    let mut rig = Rig::new(vec![delivery(|_| ())]);
    rig.edit(|p| {
        let surface = held(&mut p.tracks[0]);
        (surface.variables, surface.path) =
            (vec![n("0..3")], Path::checked_by_caller("/{n}".into()));
    });
    for step in 0..4 {
        rig.hand(TARGET_PATH, &[f64::from(step)]);
        rig.hand("key", &[f64::from(step + 1) / 8.0]);
    }
    let stepped = ["/0/key 0.125", "/1/key 0.25", "/2/key 0.375", "/3/key 0.5"];
    assert_eq!(rig.press(), stepped, "in the order they came");
    rig.edit(|p| p.tracks[0].path = Path::new("/new").unwrap());
    let stepped = stepped.map(|said| format!("/new{said}"));
    same(
        rig.press(),
        &stepped.each_ref().map(String::as_str),
        "all four",
    );
    // Its list loses 3 and begins with a name: the others keep the number they had, not their place.
    rig.edit(|p| {
        let surface = held(&mut p.tracks[0]);
        surface.variables = vec![n("all, 0, 1, 2")];
    });
    same(
        rig.press(),
        &stepped[..3].iter().map(String::as_str).collect::<Vec<_>>(),
        "3 is gone",
    );
    // Without the variable they all go to one address, and the last one said has it: that of 3, which
    // was kept all along, as an undo would have needed it.
    rig.edit(|p| {
        let surface = held(&mut p.tracks[0]);
        (surface.variables, surface.path) = (Vec::new(), Path::default());
    });
    assert_eq!(rig.press(), ["/new/key 0.5"]);
}

#[test]
fn every_address_send_as_has_stepped_through_is_said_as_the_edited_one_makes_it() {
    let stepping = |text: &str, values: &str| {
        let values = VariableValues::parse(values).unwrap();
        RemapDevice {
            send_as: text.into(),
            variable: Some(PathVariable::new(VariableKey("t".into()), "t", values)),
            ..RemapDevice::default()
        }
    };
    let mut rig = Rig::new(vec![
        remap(|r| *r = stepping("/{t}", "0..2")),
        delivery(|_| ()),
    ]);
    for step in 0..3 {
        rig.edit(|p| {
            let variable = remap_in(p).variable.as_mut().unwrap();
            variable.set_current(PathValue::Int(step));
        });
        rig.hand("key", &[f64::from(step + 1) / 4.0]);
    }
    same(
        rig.press(),
        &["/0/key 0.25", "/1/key 0.5", "/2/key 0.75"],
        "as they came",
    );
    rig.edit(|p| *remap_in(p) = stepping("/box/{t}", "1..2"));
    same(
        rig.press(),
        &["/box/1/key 0.5", "/box/2/key 0.75"],
        "0 is gone",
    );
}

#[test]
fn numbers_that_left_apart_come_together_again() {
    let split = |address: &str| {
        remap(|r| {
            (r.messages, r.rows) = ("/pad".into(), vec![row(1, 10.0, address), row(2, 10.0, "")])
        })
    };
    let mut rig = Rig::new(vec![split("/x"), delivery(|_| ())]);
    same(
        rig.hand("pad", &[0.5, 1.0]),
        &["/pad 10", "/pad/x 5"],
        "apart",
    );
    rig.edit(|p| remap_in(p).rows[0].address.clear());
    assert_eq!(rig.press(), ["/pad 5 10"]);
    rig.edit(|p| remap_in(p).rows[1].address = "/y".into());
    same(
        rig.press(),
        &["/pad 5", "/pad/y 10"],
        "and apart in another way",
    );
}

#[test]
fn a_bound_that_moved_with_no_change_of_address_leaves_what_the_receiver_last_heard() {
    let scaled = remap(|r| (r.messages, r.rows) = ("/key".into(), vec![row(1, 10.0, "")]));
    let mut rig = Rig::new(vec![scaled, delivery(|_| ())]);
    assert_eq!(rig.hand("key", &[0.5]), ["/key 5"]);
    rig.edit(|p| remap_in(p).rows[0].output = [0.0, 100.0]);
    assert_eq!(rig.press(), ["/key 5"]);
    // An address that moves with it takes the number the set would send there.
    rig.edit(|p| p.tracks[0].path = Path::new("/new").unwrap());
    rig.edit(|p| remap_in(p).messages = "/new/key".into());
    assert_eq!(rig.press(), ["/new/key 50"]);
}

/// A row nobody has set, which shows 0 to 0.5: were it set, 0.75 would leave as 0.5.
fn open_row() -> Device {
    remap(|remap| {
        let mut row = RemapRow::new(1);
        row.begin(Some([0.0, 0.5]), None);
        row.open = true;
        remap.rows = vec![row];
    })
}

#[test]
fn an_open_row_passes_a_value_that_is_said_again_at_its_new_address() {
    let mut rig = Rig::new(vec![open_row(), delivery(|_| ())]);
    assert_eq!(rig.hand("key", &[0.75]), ["/key 0.75"]);
    assert_eq!(rig.press(), ["/key 0.75"]);
    assert!(
        rig.edit(|p| p.tracks[0].path = Path::new("/new").unwrap())
            .is_empty()
    );
    assert_eq!(rig.press(), ["/new/key 0.75"]);
    assert_eq!(rig.press(), ["/new/key 0.75"]);
}

#[test]
fn a_row_that_is_set_leaves_what_the_receiver_last_heard_until_the_address_changes() {
    // Typed, and turned by a knob, which leaves the ways as they are.
    for typed in [true, false] {
        let mut rig = Rig::new(vec![open_row(), delivery(|_| ())]);
        rig.hand("key", &[0.75]);
        let before = rig.p.clone();
        let said = if typed {
            rig.edit(|p| remap_in(p).rows[0].type_bound(RangeEnd::Max, 0.25))
        } else {
            let parameter = ParameterRef {
                track: TRACK,
                device: DeviceRef::Chain(REMAP),
                key: RemapRow::new(1).parameter_key(),
            };
            let field = FieldKey(RemapNumber::OutEnd.key().into());
            let values = vec![(field.clone(), 0.25)];
            rig.p.set_parameter_values(&parameter, values).unwrap();
            let edit = ValueEdit::for_test(rig.p.clone(), vec![FieldRef { parameter, field }]);
            rig.after(SchedulerCommand::UpdateParameters(edit))
        };
        assert!(said.is_empty() && !remap_in(&mut rig.p).rows[0].open);
        assert_eq!(rig.press(), ["/key 0.75"], "typed: {typed}");
        rig.edit(|p| p.tracks[0].path = Path::new("/new").unwrap());
        assert_eq!(rig.press(), ["/new/key 0.25"], "typed: {typed}");
        // Open again by an undo, it passes the number as it came.
        rig.edit(|p| *p = before);
        assert_eq!(rig.press(), ["/key 0.75"], "typed: {typed}");
    }
}

#[test]
fn two_controls_that_change_places_are_both_said() {
    let mut rig = Rig::new(vec![delivery(|_| ())]);
    let named = |p: &mut Project, names: [&str; 2]| {
        let mut all: Vec<_> = p
            .definitions
            .iter()
            .map(|d| DefinitionData::clone(d))
            .collect();
        for (parameter, name) in all[0].parameters.iter_mut().zip(names) {
            parameter.path = OscAddress::Relative(name.into());
        }
        p.definitions = Definitions::kept(all);
    };
    for order in [["key", "fill"], ["fill", "key"]] {
        rig.edit(|p| named(p, ["/key", "/fill"]));
        for key in order {
            rig.hand(key, &[0.0]);
            rig.hand(key, &[if key == "key" { 0.25 } else { 0.5 }]);
        }
        rig.edit(|p| named(p, ["/fill", "/key"]));
        same(
            rig.press(),
            &["/fill 0.25", "/key 0.5"],
            "each at the other's",
        );
        same(rig.press(), &["/fill 0.25", "/key 0.5"], "and once more");
        // Both at one address: the one that was moved last has it.
        rig.edit(|p| named(p, ["/one", "/one"]));
        let last = if order[1] == "key" {
            "/one 0.25"
        } else {
            "/one 0.5"
        };
        assert_eq!(rig.press(), [last]);
    }
}

#[test]
fn a_delivery_on_the_output_follows_the_track_that_changed_and_leaves_the_other() {
    let mut p = project(120.0, &[A, B], vec![surface(TRACK), surface(OTHER)]);
    p.tracks[1].path = Path::new("/other").unwrap();
    p.tracks[0].route = Route::Outputs(vec![A, B]);
    p.outputs[0].devices.push(delivery(|_| ()));
    let mut second = delivery(|_| ());
    second.id = DeviceId(91);
    p.outputs[1].devices.push(second);
    let mut rig = Rig::of(p);
    rig.hand("key", &[0.25]);
    rig.hand_on(OTHER, "key", &[0.5]);
    rig.edit(|p| p.tracks[0].path = Path::new("/new").unwrap());
    same(
        rig.press(),
        &["/new/key 0.25", "/other/key 0.5"],
        "the first Output's",
    );
    // The other Output has a Path of its own, and what its Delivery remembers follows that.
    rig.edit(|p| p.outputs[1].path = Path::new("/b").unwrap());
    let said = rig.after(SchedulerCommand::SendAll(DeviceId(91)));
    assert_eq!(said, ["B /b/new/key 0.25"]);
}

#[test]
fn a_remap_switched_by_hand_moves_the_values_and_one_a_lane_switches_does_not() {
    let sent = || remap(|r| r.send_as = "/sent".into());
    let mut rig = Rig::new(vec![sent(), delivery(|_| ())]);
    rig.hand("key", &[0.25]);
    rig.edit(|p| p.device_mut(REMAP).unwrap().active = false);
    assert_eq!(rig.press(), ["/key 0.25"]);
    rig.hand("key", &[0.5]);
    rig.edit(|p| p.device_mut(REMAP).unwrap().active = true);
    assert_eq!(
        rig.press(),
        ["/sent/key 0.5"],
        "the newer one, though both were said there"
    );
    // A clip's lane switches it: both addresses are in use.
    let mut track = surface(TRACK);
    track.devices.extend([sent(), delivery(|_| ())]);
    let clip = track.slots[0].clip.as_mut().unwrap();
    clip.lanes.push(Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef {
            device: DeviceRef::Chain(REMAP),
            parameter: ParameterKey(DEVICE_ON.into()),
            field: FieldKey("value".into()),
        },
        points: vec![
            Breakpoint::new(BeatTime(0), 1.0),
            Breakpoint::new(BeatTime(480), 1.0),
            Breakpoint::new(BeatTime(480), 0.0),
        ],
    }));
    let mut rig = Rig::of(project(120.0, &[A], vec![track]));
    assert_eq!(rig.hand("key", &[0.25]), ["/sent/key 0.25"]);
    rig.sim.run_until(rig.sim.start + MS(300));
    assert_eq!(rig.hand("key", &[0.5]), ["/key 0.5"]);
    same(rig.press(), &["/key 0.5", "/sent/key 0.25"], "both");
}

#[test]
fn a_copy_never_goes_to_an_address_an_edit_has_left() {
    for moved in [false, true] {
        let mut rig = Rig::new(vec![delivery(|d| (d.resend, d.gap_ms) = (true, 150.0))]);
        assert_eq!(rig.hand("key", &[0.25]).len(), 1);
        let path = if moved { "/new" } else { "" };
        let said = rig.edit(|p| {
            p.tracks[0].path = Path::new(path).unwrap();
            p.tracks[0].devices.push(Device::new(
                DeviceId(95),
                DeviceKind::Monitor(MonitorDevice::default()),
            ));
        });
        let until = rig.sim.now + MS(400);
        rig.sim.run_until(until);
        let copies = said.len() + rig.sim.datagrams.len() - rig.read;
        assert_eq!(copies, if moved { 0 } else { 2 }, "{moved}");
    }
}

#[test]
fn a_parameter_that_has_gone_and_an_address_the_pick_leaves_out_are_not_said() {
    let mut rig = Rig::new(vec![delivery(|d| d.messages = "/key".into())]);
    rig.hand("key", &[0.25]);
    rig.edit(|p| p.tracks[0].path = Path::new("/new").unwrap());
    assert!(rig.press().is_empty(), "its Messages say /key");
    rig.edit(|p| p.tracks[0].path = Path::default());
    assert_eq!(rig.press(), ["/key 0.25"]);
    rig.edit(|p| {
        let mut all: Vec<_> = p
            .definitions
            .iter()
            .map(|d| DefinitionData::clone(d))
            .collect();
        all[0].parameters.remove(0);
        p.definitions = Definitions::kept(all);
        held(&mut p.tracks[0]).values = SurfaceValues::default();
        p.seed_values();
    });
    assert!(rig.press().is_empty(), "it has gone");
}

#[test]
fn a_press_after_an_edit_follows_so_many_values_a_frame_and_all_of_them_in_the_end() {
    const EACH: usize = 3 * FOLLOWED_A_FRAME;
    let mut track = surface(TRACK);
    edit_built(TRACK.0, |definition| {
        let one = definition.parameters[0].clone();
        definition.parameters = (0..EACH)
            .map(|i| ParameterDef {
                key: EntryKey(format!("p{i}")),
                path: OscAddress::Relative(format!("/p{i}")),
                ..one.clone()
            })
            .collect();
    });
    held(&mut track).send_at_play = true;
    track.devices.push(delivery(|_| ()));
    let mut rig = Rig::of(project(120.0, &[A], vec![track]));
    rig.after(SchedulerCommand::SetFollowActionsEnabled(true));
    rig.edit(|p| held(&mut p.tracks[0]).send_at_play = false);
    rig.edit(|p| p.tracks[0].path = Path::new("/new").unwrap());
    let from = rig.sim.datagrams.len();
    let left = rig.press();
    let mut frames: Vec<_> = rig.sim.datagrams[from..].iter().map(|d| d.at).collect();
    frames.dedup_by(|a, b| *a - *b < 5_000_000);
    assert!(frames.len() >= 3, "{} frames", frames.len());
    let mut addresses: Vec<_> = left
        .iter()
        .map(|said| said.split(' ').next().unwrap())
        .collect();
    addresses.sort_unstable();
    addresses.dedup();
    assert_eq!((left.len(), addresses.len()), (EACH, EACH));
    assert!(
        addresses
            .iter()
            .all(|address| address.starts_with("/new/p"))
    );
}

/// A passage of one Output, past a Remap with a variable and a Delivery, and the source of its values.
fn passage() -> (Passage, crate::source::Source, Values) {
    let mut track = surface(TRACK);
    track.devices.push(remap(|remap| {
        remap.rows = vec![row(1, 10.0, "")];
        remap.send_as = "/{t}".into();
        let values = VariableValues::parse("0..3").unwrap();
        remap.variable = Some(PathVariable::new(VariableKey("t".into()), "t", values));
    }));
    track.devices.push(delivery(|_| ()));
    let p = project(120.0, &[A], vec![track]);
    p.validate().unwrap();
    let controls = crate::scheduler::parameter_controls::controls(&p);
    let source = controls.sources()[0].controls[0].source;
    let passage = Passage::of(controls.chains(), A, None).unwrap();
    let values = crate::scheduler::stage::tests::values(&p, Instant::now());
    (passage, source, values)
}

#[test]
fn how_a_value_came_is_kept_without_allocating_once_its_address_is_known() {
    let (mut passage, source, values) = passage();
    let mark = Mark {
        source,
        kind: MessageKind::Parameter,
        again: false,
        ends: false,
    };
    let start = Instant::now();
    let mut out = Vec::new();
    let mut origin = Origin::default();
    for i in 0..4 {
        out.clear();
        let message = OscMessage {
            addr: "/key".into(),
            args: vec![OscType::Float(i as f32 / 10.0)],
        };
        let at = start + MS(i);
        passage.pass(message, mark, None, at, at, &values, &mut out);
        assert_eq!(out.len(), 1);
    }
    let from = passage.memories.0[0]
        .1
        .values()
        .next()
        .unwrap()
        .origin
        .clone();
    assert!(from.changed && from.past.len() == 1, "a Remap changed it");
    origin.clone_from(&from);
    let settings = Arc::clone(&from.past[0].settings);
    let processor = passage.chains.strips[&TRACK].processors[0].clone();
    let messages = [OscMessage {
        addr: "/key".into(),
        args: vec![OscType::Float(1.0)],
    }];
    let allocated = crate::scheduler::plan_cost_tests::allocations(|| {
        for _ in 0..100 {
            origin.begin(from.way, None);
            origin.meets(&processor, &settings, true, Some(1), &messages);
            origin.clone_from(&from);
        }
    });
    assert_eq!(allocated, 0);
}
