//! What the window draws of modulators on the controls they move: whether something moves a control (its sine),
//! how far, and where it stands now (its `Moves`). `control::moved` and `control::corner` draw them.
//!
//! The control's own value stays the hand's, or a lane's. Where it stands now is the engine's published value
//! (`Snapshot::modulated`), so the marks move as snapshots come, and nothing here keeps time.
//!
//! Many controls may be moved at once, so both questions go to an `Index`: the rows by the control they move,
//! kept while the set stays the same, and the published values by control, kept while the engine publishes the
//! same list of them. In a set with no modulator the first answers at once.
use crate::app::App;
use crate::control::corner::Sine;
use crate::control::moved::{Moves, Travel};
use crate::parameter_gesture::shown_over;
use qtable_engine::model::{
    DEVICE_ON, DEVICE_ON_FIELD, Device, DeviceId, DeviceRef, FieldKey, FieldRef, ModulationRow,
    ParameterKey, ParameterKind, ParameterRef, ParameterSpec, TrackId,
};
use qtable_engine::scheduler::ModulatedValues;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Index {
    rows: RefCell<Rows>,
    places: RefCell<Places>,
    /// The published values as a line of text last read them, and when.
    read: RefCell<Option<(Instant, ModulatedValues)>>,
}

/// The rows that move each control, by where they stand, for the set at one revision.
#[derive(Default)]
struct Rows {
    revision: Option<u64>,
    by_target: HashMap<FieldRef, Vec<Row>>,
}

#[derive(Clone, Copy)]
struct Row {
    track: TrackId,
    device: DeviceId,
    /// Its place among the device's rows.
    place: usize,
}

/// Where each control's value stands in `ModulatedValues::values`.
#[derive(Default)]
struct Places {
    fields: Option<Arc<[FieldRef]>>,
    by_field: HashMap<FieldRef, usize>,
}

impl Rows {
    fn of(app: &App) -> Self {
        let project = app.project();
        let mut by_target: HashMap<_, Vec<_>> = HashMap::new();
        for (track, device) in project.modulators() {
            for (place, row) in device.kind.modulation().iter().enumerate() {
                // A row on what no modulator can move, a slider made a switch say, moves nothing.
                if project.is_modulation_target(&row.target) {
                    by_target.entry(row.target.clone()).or_default().push(Row {
                        track: track.id,
                        device: device.id,
                        place,
                    });
                }
            }
        }
        Self {
            revision: Some(app.project_revision()),
            by_target,
        }
    }
}

/// Each row that moves `field`, with the device it is on and whether it does so now: it is on, and so is its
/// modulator.
fn rows<'a>(app: &'a App, field: &FieldRef) -> Vec<(Row, &'a Device, &'a ModulationRow, bool)> {
    let index = &app.modulation_marks.rows;
    if index.borrow().revision != Some(app.project_revision()) {
        let rows = Rows::of(app);
        *index.borrow_mut() = rows;
    }
    let index = index.borrow();
    let Some(rows) = index.by_target.get(field) else {
        return Vec::new();
    };
    let found = rows.iter().filter_map(|at| {
        let device = app.project().track(at.track)?.device(at.device)?;
        let row = device.kind.modulation().get(at.place)?;
        Some((*at, device, row, row.on && is_on(app, at.track, device)))
    });
    found.collect()
}

/// A modulator that holds a control.
pub(crate) struct Held<'a> {
    pub device: DeviceId,
    pub row: &'a ModulationRow,
    /// Its Depth now, as a lane or a hand has it.
    pub depth: f64,
    /// Whether it moves the control: it is on, and so is the row.
    pub moves: bool,
}

/// What holds `field`, in the set's order.
pub(crate) fn held<'a>(app: &'a App, field: &FieldRef) -> Vec<Held<'a>> {
    let held = rows(app, field).into_iter().map(|(at, _, row, moves)| {
        let depth = own(at.track, at.device, row.depth_key());
        Held {
            device: at.device,
            row,
            depth: shown_over(app, &depth, row.depth),
            moves,
        }
    });
    held.collect()
}

/// The reference the seam knows a modulator's own parameter by.
pub(crate) fn own(track: TrackId, device: DeviceId, key: ParameterKey) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track,
            device: DeviceRef::Chain(device),
            key,
        },
        field: FieldKey(DEVICE_ON_FIELD.into()),
    }
}

/// Whether the modulator is on, as a lane or a hand has it.
fn is_on(app: &App, track: TrackId, device: &Device) -> bool {
    let switch = own(track, device.id, ParameterKey(DEVICE_ON.into()));
    let stored = if device.active { 1.0 } else { 0.0 };
    shown_over(app, &switch, stored) >= 0.5
}

/// Where the engine has `field` with everything that moves it; None where nothing does.
pub(crate) fn now(app: &App, field: &FieldRef) -> Option<f64> {
    let place = place(app, field)?;
    app.snapshot.modulated.values.get(place).copied()
}

/// `now`, for a line of text: it changes ten times a second, which a figure can be read at.
pub(crate) fn now_to_read(app: &App, field: &FieldRef) -> Option<f64> {
    const EVERY: Duration = Duration::from_millis(100);
    let place = place(app, field)?;
    let modulated = &app.snapshot.modulated;
    let mut read = app.modulation_marks.read.borrow_mut();
    let now = crate::gesture_clock::now();
    let current = read.as_ref().is_some_and(|(at, read)| {
        Arc::ptr_eq(&read.fields, &modulated.fields) && now.saturating_duration_since(*at) < EVERY
    });
    if !current {
        *read = Some((now, modulated.clone()));
    }
    let (_, read) = read.as_ref()?;
    read.values.get(place).copied()
}

/// The place of `field` among the published values.
fn place(app: &App, field: &FieldRef) -> Option<usize> {
    let modulated = &app.snapshot.modulated;
    if modulated.fields.is_empty() {
        return None;
    }
    let index = &app.modulation_marks.places;
    let same = |fields: &Arc<[FieldRef]>| Arc::ptr_eq(fields, &modulated.fields);
    if !index.borrow().fields.as_ref().is_some_and(same) {
        let numbered = modulated.fields.iter().cloned().enumerate();
        *index.borrow_mut() = Places {
            by_field: numbered.map(|(at, field)| (field, at)).collect(),
            fields: Some(Arc::clone(&modulated.fields)),
        };
    }
    index.borrow().by_field.get(field).copied()
}

/// The sine of a control that plays `fields`; None where no modulator holds any of them.
pub(crate) fn sine<'a>(app: &App, fields: impl IntoIterator<Item = &'a FieldRef>) -> Option<Sine> {
    let mut sine = None;
    for field in fields {
        for (.., moves) in rows(app, field) {
            if moves {
                return Some(Sine::Moving);
            }
            sine = Some(Sine::Off);
        }
    }
    sine
}

/// The first of `fields` that a modulator holds, for its sine's click.
pub(crate) fn first_moved<'a>(app: &App, fields: &'a [FieldRef]) -> Option<&'a FieldRef> {
    let mut fields = fields.iter();
    fields.find(|field| !rows(app, field).is_empty())
}

/// The tracks that hold something the Mod tab's modulator moves, while the tab shows one.
pub(crate) fn tracks(app: &App) -> std::rc::Rc<[(TrackId, Sine)]> {
    let subject = crate::sidebar::modulation::shown_modulator(app);
    let Some((track, device)) = subject.and_then(|id| app.project().device(id)) else {
        return Default::default();
    };
    let mut tracks: Vec<(TrackId, Sine)> = Vec::new();
    for row in device.kind.modulation() {
        if !app.project().is_modulation_target(&row.target) {
            continue;
        }
        let moves = row.on && is_on(app, track.id, device);
        let sine = if moves { Sine::Moving } else { Sine::Off };
        let on = row.target.parameter.track;
        match tracks.iter_mut().find(|(id, _)| *id == on) {
            Some((_, held)) if moves => *held = sine,
            Some(_) => {}
            None => tracks.push((on, sine)),
        }
    }
    tracks.into()
}

/// `hand` and what moves it on the range of `spec`, `reach` being how far down and up; None for a number with no
/// range, which leaves nothing to draw it on.
pub(crate) fn on_range(
    spec: &ParameterSpec,
    hand: f64,
    [down, up]: [f64; 2],
    now: Option<f64>,
) -> Option<Travel> {
    use qtable_engine::model::DepthRange;
    let range = DepthRange::of(spec);
    if range.most >= DepthRange::MOST || range.most <= 0.0 {
        return None;
    }
    let wide = spec.max - spec.min;
    let place = |value: f64| ((value - spec.min) / wide).clamp(0.0, 1.0);
    Some(Travel {
        hand: place(hand),
        band: [place(hand + down), place(hand + up)],
        now: now.map(place),
        step: match spec.kind {
            ParameterKind::Quantised { step } => step / wide,
            _ => 0.0,
        },
    })
}

/// How far `row` takes its control down and up with its Depth at `depth`.
pub(crate) fn reach(row: &ModulationRow, depth: f64) -> [f64; 2] {
    let ends = [0.0, 1.0].map(|way| row.offset(depth, way));
    [ends[0].min(ends[1]), ends[0].max(ends[1])]
}

/// How modulators move `field`, whose control has `spec` and shows `hand`: what every one of them that is on adds
/// up to. None where none is, or where the control has no range to draw it on.
pub(crate) fn moves(
    app: &App,
    field: Option<&FieldRef>,
    spec: &ParameterSpec,
    hand: f64,
) -> Option<Moves> {
    let field = field?;
    let mut on = (held(app, field).into_iter())
        .filter(|held| held.moves)
        .peekable();
    on.peek()?;
    let reach = on.fold([0.0; 2], |[down, up], held| {
        let [low, high] = reach(held.row, held.depth);
        [down + low, up + high]
    });
    let travel = on_range(spec, hand, reach, now(app, field))?;
    Some(Moves {
        travel,
        ink: app.theme.modulation,
    })
}

#[cfg(test)]
pub(crate) mod tests;
