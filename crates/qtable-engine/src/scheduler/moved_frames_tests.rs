//! 256 parameters moved at once through the worker's own path, beside clip hits: every frame carries
//! each where it should stand, and the hits are the ones a still set sends.
use super::cluster_sim::*;
use super::values::sway::Sway;
use crate::model::*;

const DEPTH: f64 = 0.25;
const COUNT: usize = 256;

/// Four tracks of sixteenths, and one whose Surface holds 256 numbers at 0.5.
fn set() -> (Project, Vec<FieldRef>) {
    let mut tracks: Vec<_> = CLIP_DELAYS_MS
        .iter()
        .enumerate()
        .map(|(i, &delay)| clip_track(i as u64 + 1, A, delay, 3840, &sixteenths()))
        .collect();
    let mut numbers = ramp_track(3840);
    numbers.slots[0].clip = None;
    edit_built(500, |definition| {
        let first = definition.parameters[0].clone();
        definition.parameters = (0..COUNT)
            .map(|index| ParameterDef {
                key: EntryKey(format!("p{index}")),
                path: OscAddress::Relative(format!("/parameter/p{index}")),
                ..first.clone()
            })
            .collect();
    });
    tracks.push(numbers);
    let mut p = project(120.0, &[A], tracks);
    let fields: Vec<_> = (0..COUNT)
        .map(|index| {
            ArgumentRef {
                device: DeviceRef::Chain(DeviceId(500)),
                parameter: ParameterKey(format!("p{index}")),
                field: FieldKey("value".into()),
            }
            .on(TrackId(500))
        })
        .collect();
    for field in &fields {
        let values = vec![(field.field.clone(), 0.5)];
        p.set_parameter_values(&field.parameter, values).unwrap();
    }
    (p, fields)
}

fn played(p: &Project, offsets: Option<Sway>) -> Sim {
    let mut sim = Sim::new(p.clone(), MS(20), US(500));
    sim.record_values = true;
    if let Some(offsets) = offsets {
        sim.stages.set_offsets(offsets.alone());
    }
    let mut sim = sim.launched();
    sim.run_until(sim.start + MS(1000));
    sim
}

#[test]
fn two_hundred_and_fifty_six_moved_parameters_each_stand_where_they_should_in_every_frame() {
    let (p, fields) = set();
    let still = played(&p, None);
    let moved = played(&p, Some(Sway::new(fields, DEPTH)));
    let due = |sim: &Sim| -> Vec<_> { sim.sent.iter().map(|hit| hit.due - sim.start).collect() };
    assert!(due(&moved).len() >= 32);
    assert_eq!(due(&moved), due(&still));
    // A still set has nothing to say once it has started.
    let said = |sim: &Sim| sim.values.iter().map(Vec::len).sum::<usize>();
    assert!(said(&still) <= COUNT, "{}", said(&still));
    let mut frames = 0;
    for (frame, values) in moved.frames.iter().zip(&moved.values) {
        if frame.start_send {
            continue;
        }
        frames += 1;
        assert_eq!(values.len(), COUNT, "at {:?}", frame.tick - moved.start);
        // Two bars a turn at 120 BPM: four seconds.
        let turn = (frame.tick - moved.start).as_secs_f64() / 4.0;
        for (address, value) in values {
            let index = address.rsplit_once("/p").unwrap().1;
            let behind = index.parse::<f64>().unwrap() / COUNT as f64;
            let stands = 0.5 + DEPTH * ((turn + behind) * std::f64::consts::TAU).sin();
            assert!(
                (f64::from(*value) - stands).abs() < 1e-4,
                "{address} at {turn}: {value}, not {stands}"
            );
        }
    }
    assert!(frames >= 58, "{frames} frames in a second at 60");
}
