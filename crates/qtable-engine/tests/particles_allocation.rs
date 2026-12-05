//! Rendering the particle simulation allocates nothing of its own once it is built: the points
//! live in an array, and the argument list is reserved up front. The host's `Tick` allocates for
//! what is emitted (a list of messages, and each message's arguments), and that is the only
//! allocation a tick may cost, so each render is measured against an emitter replaying the same
//! messages, and the two must cost the same.
//!
//! This file is a test binary of its own because it installs a counting global allocator.
use qtable_engine::generator::{Generator, Particles, Random, RunTime, Tick, Window};
use qtable_engine::model::{
    MessageTemplate, OscAddress, ParticleForm, ParticleParameter as P, ParticlesDevice, PointField,
    TemplateArgument,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

fn allocations() -> u64 {
    ALLOCATIONS.with(Cell::get)
}

fn device(motion: f64, form: ParticleForm) -> ParticlesDevice {
    let mut device = ParticlesDevice::default();
    device.values.motion = motion;
    device.values.expand_in = 0.2;
    device.values.shrink_out = 0.2;
    device.values.size_spread = 0.5;
    device.settings.form = form;
    device.settings.start = Some(MessageTemplate {
        address: OscAddress::Relative("/start".into()),
        arguments: [
            PointField::Id,
            PointField::X,
            PointField::Y,
            PointField::Size,
        ]
        .into_iter()
        .map(TemplateArgument::point)
        .collect(),
    });
    device
}

/// Render 200 ticks at 25 Hz while the count, Clear and the rest move, and compare each tick
/// after the first five with what replaying its messages costs.
fn measure(device: &ParticlesDevice) -> (u64, u64) {
    let mut generator = Particles::build(device, None);
    let mut random = Random::new(device.settings.seed);
    let outputs = 3;
    let mut values: Vec<f64> = P::ALL.iter().map(|p| device.values.get(*p)).collect();
    let (mut rendered, mut messages_seen) = (0, 0);
    for tick_number in 0..200u64 {
        match tick_number {
            40 => values[P::Count.index()] = 24.0,
            80 => values[P::Clear.index()] = 1.0,
            120 => values[P::Clear.index()] = 0.0,
            150 => values[P::Count.index()] = 1.0,
            _ => {}
        }
        let to = RunTime(tick_number * 40_000_000);
        let window = Window {
            index: tick_number,
            from: RunTime(tick_number.saturating_sub(1) * 40_000_000),
            to,
        };
        let mut tick = Tick::new(window, &values, &mut random, outputs);
        let before = allocations();
        generator.render(&mut tick);
        let render_cost = allocations() - before;
        let (messages, _) = tick.finish();
        if tick_number < 5 {
            continue;
        }
        let mut unused = Random::new(0);
        let mut replay = Tick::new(window, &values, &mut unused, outputs);
        let before = allocations();
        for message in &messages {
            replay.emit(message.output as usize, &message.args);
        }
        let replay_cost = allocations() - before;
        assert_eq!(
            render_cost,
            replay_cost,
            "tick {tick_number}: rendering cost {render_cost} allocations, the {} messages alone {replay_cost}",
            messages.len()
        );
        rendered += render_cost;
        messages_seen += messages.len() as u64;
    }
    (rendered, messages_seen)
}

#[test]
fn rendering_allocates_nothing_of_its_own_in_any_motion_and_either_form() {
    for motion in 0..4 {
        for form in [ParticleForm::PerPoint, ParticleForm::Frame] {
            let (allocations, messages) = measure(&device(motion as f64, form));
            assert!(
                messages > 100,
                "motion {motion}: only {messages} messages measured"
            );
            assert!(
                allocations > 0,
                "the emitter's own allocations were not counted"
            );
        }
    }
}
