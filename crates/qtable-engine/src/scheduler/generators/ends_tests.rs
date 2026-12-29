//! A real Particles behind a Delivery, on the scheduler's simulated clock: an End is the last a receiver
//! hears of its point, and no End or Start is ever held back (decided 2026-12-29).
use std::collections::BTreeSet;
use std::time::Duration;

use rosc::{OscMessage, OscPacket, OscType};

use super::host::{Hosted, Pool};
use crate::generator::{self, StreamId};
use crate::model::*;
use crate::scheduler::SchedulerCommand;
use crate::scheduler::cluster_sim::*;

const TRACK: TrackId = TrackId(900);
const DELIVERY: DeviceId = DeviceId(90);
const ID: StreamId = StreamId {
    track: TRACK,
    device: DeviceId(900),
};

/// The simulated scheduler with the generator hosted beside it, as its own thread hosts it.
struct Played {
    sim: Sim,
    hosted: Option<(Hosted, u32, DeviceKind)>,
    pool: Pool,
}

fn particles(p: &mut Project) -> &mut ParticlesDevice {
    match &mut p.device_mut(ID.device).unwrap().kind {
        DeviceKind::Particles(particles) => particles,
        _ => unreachable!(),
    }
}

/// Three points at 25 Hz as the device comes, and on Main a Delivery that `change` sets: Resend says each
/// value four times, 40 ms apart, and nothing passes again by itself.
fn set(change: impl FnOnce(&mut DeliveryDevice)) -> Project {
    let mut track = Track::new(TRACK, "points", 1);
    track.route = Route::single(A);
    let kind = DeviceKind::Particles(Box::default());
    track.devices.push(Device::new(ID.device, kind));
    let mut p = project(120.0, &[A], vec![track, clip_track(2, A, 0.0, 960, &[])]);
    p.outputs[0].output.as_mut().unwrap().stage.bundle = false;
    let mut delivery = DeliveryDevice {
        resend: true,
        sent: 4,
        pass_again_on: false,
        ..DeliveryDevice::default()
    };
    change(&mut delivery);
    let delivery = Device::new(DELIVERY, DeviceKind::Delivery(delivery));
    p.main.devices.push(delivery);
    p
}

impl Played {
    fn new(p: Project) -> Self {
        let sim = Sim::new(p, Duration::from_millis(20), Duration::ZERO);
        let mut sim = sim.on_the_wire().launched();
        sim.command(SchedulerCommand::Play);
        Self {
            sim,
            hosted: None,
            pool: Pool::default(),
        }
    }

    /// Run until `ms` after the start, the generator looking each millisecond.
    fn until(&mut self, ms: u64) {
        while self.sim.now < self.sim.start + Duration::from_millis(ms) {
            self.host();
            let next = self.sim.now + Duration::from_millis(1);
            self.sim.run_until(next);
        }
    }

    fn host(&mut self) {
        let live = self.sim.streams.live().find(|(id, ..)| *id == ID);
        let Some((_, _, epoch, clock)) = live else {
            if let Some((mut gone, ..)) = self.hosted.take() {
                for block in gone.take_former() {
                    self.sim.blocks.try_send(block).unwrap();
                }
                let last = gone.farewell(&mut self.pool).unwrap();
                self.sim.blocks.try_send(last).unwrap();
            }
            return;
        };
        let kind = &self.sim.planner.project.device(ID.device).unwrap().1.kind;
        match &mut self.hosted {
            Some((hosted, was, of)) => {
                if (*was, &*of) != (epoch, kind) {
                    hosted.build(epoch, kind, generator::build);
                    (*was, *of) = (epoch, kind.clone());
                }
            }
            None => {
                let hosted = Hosted::new(ID, epoch, kind, generator::build);
                self.hosted = Some((hosted, epoch, kind.clone()));
            }
        }
        let (hosted, ..) = self.hosted.as_mut().unwrap();
        hosted.clock = clock;
        let blocks = &self.sim.blocks;
        let mut send = |block| blocks.try_send(block);
        let values = self.sim.stages.values().as_ref();
        assert!(hosted.render_due(self.sim.now, values, &mut self.pool, &mut send));
    }

    fn edit(&mut self, edit: impl FnOnce(&mut Project)) {
        let mut p = (*self.sim.planner.project).clone();
        edit(&mut p);
        self.sim.command(SchedulerCommand::UpdateProject(p));
    }

    /// What left, each with its time in ms.
    fn left(&self) -> Vec<(i128, OscMessage)> {
        let datagrams = self.sim.datagrams.iter();
        let messages = datagrams.map(|datagram| {
            let (_, packet) = rosc::decoder::decode_udp(&datagram.bytes).unwrap();
            match packet {
                OscPacket::Message(message) => (datagram.at / 1_000_000, message),
                OscPacket::Bundle(_) => panic!("Bundle is off"),
            }
        });
        messages.collect()
    }
}

fn int(argument: &OscType) -> i32 {
    match argument {
        OscType::Int(value) => *value,
        other => panic!("an Int, not {other:?}"),
    }
}

/// The points a message says are there: one, or all those of a frame.
fn points(message: &OscMessage, form: ParticleForm) -> Vec<i32> {
    match form {
        ParticleForm::PerPoint => vec![int(&message.args[0])],
        // A count, then five arguments a point, the id first.
        ParticleForm::Frame => message.args[1..].chunks(5).map(|p| int(&p[0])).collect(),
    }
}

/// An edit that has points leave, by its name.
type Leave = (&'static str, fn(&mut Project), usize);

const LEAVES: [Leave; 4] = [
    ("Count lowered", |p| particles(p).values.count = 1.0, 2),
    ("Clear on", |p| particles(p).values.clear = 1.0, 3),
    (
        "the device deleted",
        |p| p.tracks[0].devices.retain(|d| d.id != ID.device),
        3,
    ),
    (
        "the id offset edited",
        |p| particles(p).settings.id_offset = 100,
        3,
    ),
];

#[test]
fn nothing_brings_a_point_back_after_its_end() {
    for form in ParticleForm::ALL {
        for key_arguments in 0..=1 {
            for (name, leave, ending) in LEAVES {
                let case = format!("{name}, {form:?}, Key Arguments {key_arguments}");
                let mut p = set(|d| d.key_arguments = key_arguments);
                particles(&mut p).settings.form = form;
                let mut played = Played::new(p);
                played.until(190);
                played.edit(leave);
                played.until(400);
                // Once with the points that stay still moving, and once with everything at rest.
                played.sim.command(SchedulerCommand::SendAll(DELIVERY));
                played.until(600);
                played.sim.command(SchedulerCommand::Stop);
                played.sim.command(SchedulerCommand::SendAll(DELIVERY));
                played.until(900);
                let left = played.left();
                let mut ended = BTreeSet::new();
                let mut said = BTreeSet::new();
                for (at, message) in &left {
                    if message.addr.ends_with("/pt/clear") {
                        assert!(ended.insert(int(&message.args[0])), "{case}: twice");
                        continue;
                    }
                    let points = points(message, form);
                    said.extend(points.iter().copied());
                    let back: Vec<_> = points.iter().filter(|p| ended.contains(p)).collect();
                    assert!(back.is_empty(), "{case}: {back:?} at {at} ms in {left:?}");
                }
                assert_eq!(ended.len(), ending, "{case}: {left:?}");
                assert!(ended.is_subset(&said), "{case}: {ended:?} of {said:?}");
            }
        }
    }
}

#[test]
fn the_points_that_stay_are_still_said_again() {
    let mut played = Played::new(set(|d| d.key_arguments = 1));
    played.until(190);
    played.edit(|p| particles(p).values.count = 1.0);
    played.until(400);
    played.sim.command(SchedulerCommand::Stop);
    played.until(700);
    let before = played.sim.datagrams.len();
    played.sim.command(SchedulerCommand::SendAll(DELIVERY));
    played.until(900);
    let said: Vec<_> = (played.left()[before..].iter())
        .map(|(_, message)| points(message, ParticleForm::PerPoint))
        .collect();
    assert_eq!(said, [[0]], "the one that is there");
}

/// The Starts and Ends that leave while Count goes down and up, each as its address and its id.
fn starts_and_ends(mut p: Project, end: bool) -> Vec<(String, i32)> {
    let settings = &mut particles(&mut p).settings;
    settings.start = settings.end.clone();
    settings.start.as_mut().unwrap().address = OscAddress::Relative("/pt/start".into());
    if end {
        // One that says more than the id is no less an End.
        let constant = TemplateArgument::Constant(OscArgument::Int(0));
        settings.end.as_mut().unwrap().arguments.push(constant);
    } else {
        settings.end = None;
    }
    let mut played = Played::new(p);
    for step in 1..=8 {
        played.until(step * 100);
        played.edit(move |p| particles(p).values.count = f64::from(u8::from(step % 2 == 0)));
    }
    let left = played.left().into_iter();
    let named = left.filter(|(_, m)| m.addr.ends_with("/start") || m.addr.ends_with("/clear"));
    named.map(|(_, m)| (m.addr, int(&m.args[0]))).collect()
}

#[test]
fn under_filter_every_start_and_end_still_passes() {
    for end in [true, false] {
        for key_arguments in 0..=1 {
            let filter = set(|d| (d.hits, d.key_arguments) = (DeliveryHits::Filter, key_arguments));
            let mut without = filter.clone();
            without.main.devices[0].active = false;
            let expected = starts_and_ends(without, end);
            // Point 0 comes four times, and with Ends leaves as often.
            let of_the_first = expected.iter().filter(|(_, id)| *id == 0).count();
            assert_eq!(of_the_first, if end { 8 } else { 4 }, "{expected:?}");
            let got = starts_and_ends(filter, end);
            assert_eq!(got, expected, "Ends {end}, Key Arguments {key_arguments}");
        }
    }
}
