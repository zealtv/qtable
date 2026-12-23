//! What a Control Surface with no path variable costs: to plan its hits, to work out its
//! parameters' controls after an edit, and to send a frame of its moving parameters. Printed for a
//! paired run of two builds, in an optimized build on a quiet machine:
//!
//! `cargo test --release -p qtable-engine --lib output_stage::tests::cost -- --ignored --nocapture`
use super::*;
use crate::clock::{InternalClock, TempoClock};
use crate::model::*;
use crate::scheduler::Planner;

const PARAMETERS: usize = 64;

/// One Surface of 64 parameters, each a whole number and a level, and a clip of 32 hits, each
/// with three arguments of its own.
fn surface_project() -> Project {
    let mut p = at_50_hz(project(SendMode::Continuous, 0.0));
    let field = |key: &str, ty, range: [f64; 2]| {
        let mut field = FieldDef::new(FieldKey(key.into()), ty, true);
        field.control = crate::model::Control::Slider;
        field.range = Some(range);
        field
    };
    let fields = vec![
        field("track", FieldType::Int, [0.0, 127.0]),
        field("level", FieldType::Float, [0.0, 1.0]),
    ];
    let definition = p.definitions.add(DefinitionData {
        parameters: (0..PARAMETERS)
            .map(|i| ParameterDef {
                key: EntryKey(format!("p{i}")),
                name: format!("p{i}"),
                path: OscAddress::Relative(format!("/set/p{i}")),
                description: String::new(),
                fields: fields.clone(),
                send_mode: SendMode::Continuous,
                source: None,
            })
            .collect(),
        events: vec![EventDef {
            key: EntryKey("fire".into()),
            name: "fire".into(),
            path: OscAddress::Relative("/fire".into()),
            fields: ["a", "b", "c"]
                .map(|key| field(key, FieldType::Int, [0.0, 127.0]))
                .to_vec(),
            description: String::new(),
            source: None,
            trigger_encoding: Default::default(),
        }],
        ..DefinitionData::new(DefinitionId(1), "Cost")
    });
    let mut surface = SurfaceDevice::new(definition);
    surface
        .values
        .seed_all(p.definitions.get(definition).unwrap());
    p.scenes = vec![Scene::new(SceneId(1), "Scene")];
    let mut track = Track::new(TrackId(1), "Track", 1);
    track.route = Route::single(TrackId(2));
    track
        .devices
        .push(Device::new_surface(DeviceId(1), "Cost", surface));
    let mut clip = Clip::new(ClipId(1), "Hits", BeatTime(4 * 960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.events = (0..32)
        .map(|i| Event {
            position: BeatTime(i * 120),
            definition: EventRef {
                device: DeviceId(1),
                key: EntryKey("fire".into()),
            }
            .into(),
            arguments: vec![OscArgument::Int(1); 3],
            variables: Default::default(),
            chance: Chance::ALWAYS,
        })
        .collect();
    track.slots[0].clip = Some(clip);
    p.tracks = vec![track];
    let p = with_stage(p, |stage| stage.bundle = true);
    p.validate().unwrap();
    p
}

fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

/// The median over `samples` calls of what `f` times itself, in microseconds.
fn times(samples: usize, mut f: impl FnMut(usize) -> Duration) -> f64 {
    median((0..samples).map(|i| f(i).as_secs_f64() * 1e6).collect())
}

#[test]
#[ignore = "paired cost measurement"]
fn surface_cost_probe() {
    let mut p = surface_project();
    let mut clock = InternalClock::default();
    let start = Instant::now();
    clock.play(start);
    let plan = times(2_000, |_| {
        let mut planner = Planner::new(p.clone(), Duration::from_millis(1_900)).unwrap();
        planner.launch_at(TrackId(1), 0, BeatTime::ZERO).unwrap();
        let began = Instant::now();
        let planned = std::hint::black_box(planner.plan(&clock, start));
        let took = began.elapsed();
        assert!(planned.len() >= 30, "planned {}", planned.len());
        took
    });
    let build = times(2_000, |_| {
        let began = Instant::now();
        std::hint::black_box(controls(&p));
        began.elapsed()
    });
    let mut rig = Rig::new(&p);
    rig.receiver.set_nonblocking(true).unwrap();
    let (tx, _rx) = mpsc::sync_channel(100);
    let mut sent = 0;
    let frame = times(3_000, |i| {
        let at = ms(rig.anchor, 20 * (i as u64 + 1));
        let instance = p.tracks[0].devices[0].surface_mut().unwrap();
        for n in 0..PARAMETERS {
            let level = if i % 2 == 0 { 0.25 } else { 0.75 };
            let key = EntryKey(format!("p{n}"));
            instance
                .values
                .set_number(&key, &FieldKey("level".into()), level);
        }
        rig.stages.update_project(&p, at);
        let mut sink = EventSink::new(tx.clone());
        let began = Instant::now();
        let chain = clear(at, None);
        rig.stages
            .dispatch(&p, &mut rig.sender, &rig.activity, &mut sink, &chain);
        let took = began.elapsed();
        for packet in rig.read() {
            sent += match packet {
                OscPacket::Bundle(bundle) => bundle.content.len(),
                OscPacket::Message(_) => 1,
            };
        }
        took
    });
    println!(
        "surface_cost plan {plan:.3} us, controls {build:.3} us, frame {frame:.3} us, sent {sent}"
    );
}
