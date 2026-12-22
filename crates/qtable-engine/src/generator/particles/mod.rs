//! The Particles generator: the seeded simulation behind `DeviceKind::Particles`.
//!
//! It keeps up to 64 points in fixed slots and moves them in one of four modes (Drift, Bounce,
//! Orbit, Flock) with a fixed internal step of 5 ms of run time (`motion::STEP`). A render runs the
//! steps up to its window's end, then sends what is due there, in this order: End for each point
//! that has gone, Start for each that has appeared, then Update (every point, or one frame).
//!
//! - **Determinism.** The same seed, parameter values at each window's end and windows give the
//!   same stream. Every random number comes from the host's source (`Tick::random`), every
//!   transcendental function from `libm`. A window of any length reaches the same points as the
//!   shorter windows it replaces while the values stay put.
//! - **Starts and Ends.** A point is born when its slot is below the target count (Count, or none
//!   while Clear is on) and ends when the slot is above it, after Shrink out. Each point has one
//!   Start and one End: a point leaving that is wanted again turns back and keeps its life.
//! - **Rate and Keep-alive.** The generator ticks at Rate. Update goes out each tick while any
//!   point has moved (or the set changed); while every point is still it goes out only as often
//!   as Keep-alive says, and not at all at 0.
//! - **Ids.** A point's id is the id offset plus its slot. Editing the offset while points live
//!   ends each under the id the receiver knows and starts it under the new one, in one tick.
//! - **Space.** Inside, the room is the bounds over their larger span, one scale for both axes.
//!   Positions, sizes and speeds go out in the device's units.
//! - **View.** `view` shows each point that moves and shows (Live or Leaving) at the x, y and size
//!   its Update sends, read with the last render's parameters.
//! - **Allocation.** Rendering allocates nothing of its own once built: the slots are an array
//!   and the argument list is reserved up front. (A template that sends a point field as text, or
//!   holds a text constant, builds that text anew for each message.)
use super::{Generator, PointsView, Tick, ViewPoint, carried};
use crate::model::{
    FieldType, MAX_POINTS, OscArgument, ParticleForm, ParticleOutput, ParticlesDevice, PointField,
    TemplateArgument,
};
use std::time::Duration;

mod motion;
mod sim;
#[cfg(test)]
mod tests;

pub use motion::{STEP, STEP_NANOS};
use sim::{Life, Params, Sim, Space};

/// One argument of a compiled template: a point's field as a type, or a constant.
#[derive(Clone, Debug)]
enum Argument {
    Field(PointField, FieldType),
    Constant(OscArgument),
}

/// A message template ready to fill: where it goes, by output index, and its arguments.
#[derive(Clone, Debug)]
struct Template {
    output: usize,
    arguments: Vec<Argument>,
}

impl Template {
    fn compile(device: &ParticlesDevice, output: ParticleOutput) -> Option<Self> {
        let template = device.settings.template(output)?;
        Some(Self {
            output: device.settings.output_index(output)?,
            arguments: template
                .arguments
                .iter()
                .map(|argument| match argument {
                    TemplateArgument::Point { field, value_type } => {
                        Argument::Field(*field, *value_type)
                    }
                    TemplateArgument::Constant(value) => Argument::Constant(value.clone()),
                })
                .collect(),
        })
    }

    /// Append one point's arguments.
    fn fill(&self, point: &Sent, args: &mut Vec<OscArgument>) {
        args.extend(self.arguments.iter().map(|argument| match argument {
            Argument::Field(field, value_type) => point.argument(*field, *value_type),
            Argument::Constant(value) => value.clone(),
        }));
    }
}

/// Which template a message is sent by.
#[derive(Clone, Copy)]
enum Which {
    Update,
    Start,
    End,
}

/// One point as a message sends it, in the device's units and single precision.
#[derive(Clone, Copy, Debug)]
struct Sent {
    id: i32,
    slot: i32,
    x: f32,
    y: f32,
    size: f32,
    vx: f32,
    vy: f32,
}

impl Sent {
    fn argument(&self, field: PointField, value_type: FieldType) -> OscArgument {
        let natural = match field {
            PointField::Id => OscArgument::Int(self.id),
            PointField::Slot => OscArgument::Int(self.slot),
            PointField::X => OscArgument::Float(self.x),
            PointField::Y => OscArgument::Float(self.y),
            PointField::Size => OscArgument::Float(self.size),
            PointField::Vx => OscArgument::Float(self.vx),
            PointField::Vy => OscArgument::Float(self.vy),
        };
        // The Surface's conversion table; a number to a number or a bool builds nothing.
        natural.convert(value_type)
    }
}

/// The seeded particle simulation, as a generator.
#[derive(Debug)]
pub struct Particles {
    /// The id offset the settings name now.
    id_offset: i32,
    /// The id offset the receiver knows the live points by: the one their Starts were sent
    /// under. It follows `id_offset` once the points have been announced again (`reannounce`).
    announced: i32,
    form: ParticleForm,
    update: Template,
    start: Option<Template>,
    end: Option<Template>,
    sim: Sim,
    /// The last render's parameters, for `view`: None before the first.
    params: Option<Params>,
    /// The arguments of the message being built, kept between messages so it allocates once.
    args: Vec<OscArgument>,
}

impl Particles {
    /// A simulation for `device`. A `carry` that is a Particles hands over its points, so they
    /// keep their places across an edit of the templates, the bounds or the id offset.
    pub fn build(device: &ParticlesDevice, carry: Option<Box<dyn Generator>>) -> Self {
        let space = Space::new(&device.settings.bounds);
        let (sim, announced, params) = match carried::<Particles>(carry) {
            Some(old) => (old.sim.rebased(space), old.announced, old.params),
            None => (Sim::new(space), device.settings.id_offset, None),
        };
        Self {
            id_offset: device.settings.id_offset,
            announced,
            form: device.settings.form,
            update: Template::compile(device, ParticleOutput::Update)
                .expect("the Update template is always on"),
            start: Template::compile(device, ParticleOutput::Start),
            end: Template::compile(device, ParticleOutput::End),
            sim,
            params,
            // The frame form's longest message: a count and seven arguments for 64 points.
            args: Vec::with_capacity(1 + MAX_POINTS * 7),
        }
    }

    /// What point `slot` sends now.
    fn sent(&self, slot: usize, params: &Params) -> Sent {
        let space = &self.sim.space;
        let point = &self.sim.points[slot];
        let clamp = |value: f64, (low, high): (f32, f32)| (value as f32).clamp(low, high);
        Sent {
            id: self.announced + slot as i32,
            slot: slot as i32,
            x: clamp(space.x_units(point.x), space.x_range),
            y: clamp(space.y_units(point.y), space.y_range),
            size: params.size_of(point) as f32,
            vx: (point.vx * space.scale) as f32,
            vy: (point.vy * space.scale) as f32,
        }
    }

    /// Send `template` for point `slot`, if the template is on.
    fn emit_one(&mut self, tick: &mut Tick<'_>, which: Which, slot: usize, params: &Params) {
        let sent = self.sent(slot, params);
        let template = match which {
            Which::Update => Some(&self.update),
            Which::Start => self.start.as_ref(),
            Which::End => self.end.as_ref(),
        };
        if let Some(template) = template {
            self.args.clear();
            template.fill(&sent, &mut self.args);
            tick.emit(template.output, &self.args);
        }
    }

    /// The End of every point that has gone, in slot order, each slot free again after.
    fn send_ends(&mut self, tick: &mut Tick<'_>, params: &Params) -> bool {
        let mut any = false;
        for slot in 0..MAX_POINTS {
            if self.sim.life[slot] != Life::Ended {
                continue;
            }
            any = true;
            self.emit_one(tick, Which::End, slot, params);
            self.sim.life[slot] = Life::Absent;
        }
        any
    }

    /// After an edit of the id offset: End each live point under the id the receiver knows it
    /// by, then Start it under its new one, and mark it unsent so the next Update says where it
    /// is. A receiver that took the Starts then sees every id it was told of end once.
    fn reannounce(&mut self, tick: &mut Tick<'_>, params: &Params) -> bool {
        if self.announced == self.id_offset {
            return false;
        }
        let mut active = [0usize; MAX_POINTS];
        let count = self.sim.active(&mut active);
        for &slot in &active[..count] {
            self.emit_one(tick, Which::End, slot, params);
        }
        self.announced = self.id_offset;
        for &slot in &active[..count] {
            self.emit_one(tick, Which::Start, slot, params);
            let point = &mut self.sim.points[slot];
            (point.sent_x, point.sent_y, point.sent_size) = (f64::NAN, f64::NAN, f64::NAN);
        }
        count > 0
    }

    /// Start a point in each free slot below the target, in slot order, and send its Start.
    fn spawn_and_start(&mut self, tick: &mut Tick<'_>, params: &Params) -> bool {
        let mut any = false;
        for slot in 0..params.target {
            if self.sim.life[slot] != Life::Absent {
                continue;
            }
            any = true;
            self.sim.spawn(slot, params, &mut || tick.random());
            self.emit_one(tick, Which::Start, slot, params);
        }
        any
    }

    /// Whether an Update is due, and if it is, send it and note what it said.
    fn send_updates(&mut self, tick: &mut Tick<'_>, params: &Params, changed: bool) {
        let mut active = [0usize; MAX_POINTS];
        let count = self.sim.active(&mut active);
        let now = tick.window().to;
        let moved = active[..count]
            .iter()
            .any(|&slot| self.sim.points[slot].moved(params.size_of(&self.sim.points[slot])));
        let frame = self.form == ParticleForm::Frame;
        let due = if moved || (frame && changed) {
            true
        } else if count > 0 && params.keep_alive > 0.0 {
            // Still: only as often as Keep-alive says.
            let interval = (1.0e9 / params.keep_alive) as u64;
            self.sim
                .last_update
                .is_none_or(|last| now.0.saturating_sub(last.0) >= interval)
        } else {
            false
        };
        if !due {
            return;
        }
        self.sim.last_update = Some(now);
        match self.form {
            ParticleForm::PerPoint => {
                for &slot in &active[..count] {
                    self.emit_one(tick, Which::Update, slot, params);
                }
            }
            ParticleForm::Frame => {
                self.args.clear();
                self.args.push(OscArgument::Int(count as i32));
                for &slot in &active[..count] {
                    let sent = self.sent(slot, params);
                    self.update.fill(&sent, &mut self.args);
                }
                tick.emit(self.update.output, &self.args);
            }
        }
        for &slot in &active[..count] {
            let size = params.size_of(&self.sim.points[slot]);
            let point = &mut self.sim.points[slot];
            (point.sent_x, point.sent_y, point.sent_size) = (point.x, point.y, size);
        }
    }
}

impl Generator for Particles {
    fn render(&mut self, tick: &mut Tick<'_>) -> Duration {
        let params = Params::read(|parameter| tick.value(parameter.index()), &self.sim.space);
        self.sim.retarget(&params);
        self.sim
            .advance(tick.window().to, &params, &mut || tick.random());
        let ended = self.send_ends(tick, &params);
        let renumbered = self.reannounce(tick, &params);
        let started = self.spawn_and_start(tick, &params);
        self.send_updates(tick, &params, ended || renumbered || started);
        self.params = Some(params);
        Duration::from_secs_f64(1.0 / params.rate)
    }

    fn farewell(&mut self, tick: &mut Tick<'_>) {
        let params = Params::read(|parameter| tick.value(parameter.index()), &self.sim.space);
        for slot in 0..MAX_POINTS {
            if self.sim.life[slot] == Life::Absent {
                continue;
            }
            self.emit_one(tick, Which::End, slot, &params);
            self.sim.life[slot] = Life::Absent;
        }
    }

    fn view(&self, into: &mut PointsView) -> bool {
        if let Some(params) = &self.params {
            let mut active = [0usize; MAX_POINTS];
            let count = self.sim.active(&mut active);
            for &slot in &active[..count] {
                let Sent { x, y, size, .. } = self.sent(slot, params);
                into.push(ViewPoint { x, y, size });
            }
        }
        true
    }
}
