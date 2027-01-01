//! What the LFO's face says in words, and the scales its rows are drawn on.
use super::{LfoDevice, shown};
use crate::app::App;
use crate::control::Nudge;
use crate::control::moved::Travel;
use crate::drafts::LfoField;
use crate::modulation_marks;
use crate::modulation_names::stuck;
use qtable_engine::model::{
    DepthRange, DeviceId, ModulationRow, ParameterKind, ParameterSpec, TrackId, Unit,
};

/// A row's Curve, which is a setting and no parameter.
pub(super) fn curve_spec() -> ParameterSpec {
    ParameterSpec {
        name: "Curve".into(),
        min: -1.0,
        max: 1.0,
        default: 0.0,
        kind: ParameterKind::Continuous,
        unit: Unit::None,
    }
}

/// How an arrow or a drag moves a row's Depth: by a hundredth of the control's range, or of 1 where the control
/// has none.
pub(super) fn depth_nudge(row: &ModulationRow) -> Nudge {
    let spec = row.depth_spec();
    if row.range.most >= DepthRange::MOST {
        return Nudge::continuous(spec.min, spec.max, 0.01);
    }
    if row.range.step > 0.0 {
        return Nudge::from_spec(&spec);
    }
    // Depth goes either way, so its own range is twice the control's.
    Nudge::continuous(spec.min, spec.max, row.range.most / 100.0)
}

/// The foot line.
pub(super) fn foot(app: &App, device: DeviceId, lfo: &LfoDevice, on: bool) -> String {
    let pointed = app.device_chain.lfo.pointed;
    let pointed = pointed.and_then(|(at, row)| lfo.row(row).filter(|_| at == device));
    let stuck = pointed.and_then(|row| stuck(app.project(), row));
    if let Some(why) = stuck {
        return why.to_owned();
    }
    match lfo.rows.len() {
        0 => "Select it, then add controls in the Mod tab".to_owned(),
        _ if !on => "Off: controls stand where your hand left them".to_owned(),
        _ if !app.snapshot.playing => "Stopped: holding".to_owned(),
        1 => "1 control".to_owned(),
        rows => format!("{rows} controls"),
    }
}

/// A row on its control's own range: what sets that, how far this LFO takes it, and where it stands with every
/// modulator that moves it. None for a control with no range, and for one that can't be moved.
pub(super) fn travel(
    app: &App,
    (track, device): (TrackId, DeviceId),
    lfo: &LfoDevice,
    row: &ModulationRow,
    now: Option<f64>,
) -> Option<Travel> {
    let project = app.project();
    project.modulation_range(&row.target)?;
    let parameter = project.parameter(&row.target.parameter)?;
    let mut fields = parameter.fields.iter();
    let field = fields.find(|field| *field.key == row.target.field)?;
    let hand = crate::parameter_gesture::shown_value(app, &row.target).unwrap_or(field.value);
    let depth = shown(app, track, device, lfo, LfoField::Depth(row.id));
    modulation_marks::on_range(&field.spec, hand, modulation_marks::reach(row, depth), now)
}
