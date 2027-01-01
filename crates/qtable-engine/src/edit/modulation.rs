//! Edits to a modulator's rows, and what other edits do to them.
//!
//! A row names its control as a mapping does, by track, device and parameter, on any track. So a row whose
//! control an edit takes away goes with it, in the same step, and an undo brings both back; its Depth is a
//! parameter, so the lanes and mappings on that go too (`super::apply`).
use super::{EditReport, devices};
use crate::model::*;

#[derive(Clone, Debug, PartialEq)]
pub enum ModulationEdit {
    /// Move this number too, by what a new row does (`DepthRange::first`).
    AddRow(FieldRef),
    /// Move each of these too, as `AddRow` does for one: all of them, or none where one is refused.
    AddRows(Vec<FieldRef>),
    /// The settings of the row with this id. Its Depth is a parameter: `SetParameter` sets that.
    SetRow {
        row: u32,
        polarity: Polarity,
        curve: f64,
        on: bool,
    },
    RemoveRow(u32),
    /// What an LFO keeps time with.
    SetSync(LfoSync),
}

fn err(message: &str) -> ModelError {
    ModelError(message.into())
}

pub(super) fn apply(
    project: &mut Project,
    device: DeviceId,
    edit: ModulationEdit,
) -> Result<(), ModelError> {
    match edit {
        ModulationEdit::AddRow(target) => add_row(project, device, target),
        ModulationEdit::AddRows(targets) => {
            let mut targets = targets.into_iter();
            targets.try_for_each(|target| add_row(project, device, target))
        }
        ModulationEdit::SetRow {
            row,
            polarity,
            curve,
            on,
        } => {
            let mut rows = rows_mut(project, device)?.iter_mut();
            let row = rows
                .find(|held| held.id == row)
                .ok_or_else(|| err("the modulator has no such row"))?;
            (row.polarity, row.curve, row.on) = (polarity, curve, on);
            Ok(())
        }
        ModulationEdit::RemoveRow(id) => {
            let rows = rows_mut(project, device)?;
            let place = rows
                .iter()
                .position(|row| row.id == id)
                .ok_or_else(|| err("the modulator has no such row"))?;
            rows.remove(place);
            Ok(())
        }
        ModulationEdit::SetSync(sync) => {
            let device = project.device_mut(device);
            match &mut device.ok_or_else(|| err("unknown device"))?.kind {
                DeviceKind::Lfo(lfo) => lfo.sync = sync,
                _ => return Err(err("not an LFO")),
            }
            Ok(())
        }
    }
}

fn rows_mut(
    project: &mut Project,
    device: DeviceId,
) -> Result<&mut Vec<ModulationRow>, ModelError> {
    let device = project.device_mut(device);
    let rows = device
        .ok_or_else(|| err("unknown device"))?
        .kind
        .modulation_mut();
    rows.ok_or_else(|| err("not a modulator"))
}

fn add_row(project: &mut Project, device: DeviceId, target: FieldRef) -> Result<(), ModelError> {
    let range = project
        .modulation_range(&target)
        .ok_or_else(|| err("a modulator can't move that"))?;
    let rows = rows_mut(project, device)?;
    if rows.iter().any(|row| row.target == target) {
        return Err(err("the modulator moves that already"));
    }
    let highest = rows.iter().map(|row| row.id).max().unwrap_or(0);
    let id = highest
        .checked_add(1)
        .ok_or_else(|| err("the modulator has no id left for a row"))?;
    rows.push(ModulationRow::new(id, target, range));
    Ok(())
}

/// A new modulator straight after the device of the control it moves, with its one row on that.
pub(super) fn add_for(
    project: &mut Project,
    target: FieldRef,
    kind: NewDevice,
) -> Result<(), ModelError> {
    let ParameterRef { track, device, .. } = &target.parameter;
    let DeviceRef::Chain(device) = device;
    let track = *track;
    let chain = &project
        .track(track)
        .ok_or_else(|| err("unknown track"))?
        .devices;
    let place = chain
        .iter()
        .position(|held| held.id == *device)
        .ok_or_else(|| err("unknown device"))?;
    let gap = ChainGap::before(chain.get(place + 1).map(|next| next.id));
    let added = project.next_device_id();
    devices::add(project, track, kind, Some(gap))?;
    add_row(project, added, target)
}

/// What an edit leaves for the rows: each fits the control it moves, and one whose control went goes. The
/// points of the lanes on a Depth come inside its new range. The report counts those that went; returns whether
/// any did.
pub(super) fn conform(before: &Project, project: &mut Project, report: &mut EditReport) -> bool {
    let fitted = project.fit_modulation(Some(before));
    for device in fitted.devices {
        devices::conform_points(project, device, report);
    }
    report.removed_modulations += fitted.went;
    fitted.went > 0
}

/// The rows of `from` of `device`, on `to` from now on.
pub(super) fn follow(
    project: &mut Project,
    device: DeviceId,
    from: &ParameterKey,
    to: &ParameterKey,
) {
    let on = |row: &ModulationRow| {
        row.target.parameter.device == DeviceRef::Chain(device) && row.target.parameter.key == *from
    };
    repoint(project, |_, row| {
        if on(row) {
            row.target.parameter.key = to.clone();
        }
        true
    });
}

/// A device that was copied: what it was called, and the track it is on and its name there now.
pub(super) type Copy = (DeviceId, (TrackId, DeviceId));

/// The rows of `copies`. One on a control that was copied with it moves the copy's. Any other goes on moving
/// the control it named, beside the row it was copied from; and where the set has no such control, as after a
/// copy from another set, it goes.
pub(super) fn renew(project: &mut Project, copies: &[Copy]) {
    let new = |device: DeviceId| copies.iter().any(|(_, (_, id))| *id == device);
    let is_copy: Vec<DeviceId> = (project.modulators())
        .map(|(_, device)| device.id)
        .filter(|id| new(*id))
        .collect();
    if is_copy.is_empty() {
        return;
    }
    let holds: Vec<FieldRef> = (project.modulators())
        .filter(|(_, device)| new(device.id))
        .flat_map(|(_, device)| device.kind.modulation())
        .map(|row| row.target.clone())
        .filter(|target| project.contains_field(target))
        .collect();
    repoint(project, |device, row| {
        if !is_copy.contains(&device) {
            return true;
        }
        let parameter = &mut row.target.parameter;
        let DeviceRef::Chain(named) = parameter.device;
        if let Some((_, (track, id))) = copies.iter().find(|(old, _)| *old == named) {
            (parameter.track, parameter.device) = (*track, DeviceRef::Chain(*id));
            return true;
        }
        holds.contains(&row.target)
    });
}

/// Goes over every row with its modulator, keeping those `change` returns true for. Writes only to the
/// tracks where something changed.
fn repoint(project: &mut Project, change: impl Fn(DeviceId, &mut ModulationRow) -> bool) {
    let mut changed = Vec::new();
    for (_, device) in project.modulators() {
        let mut rows = device.kind.modulation().to_vec();
        rows.retain_mut(|row| change(device.id, row));
        if rows != device.kind.modulation() {
            changed.push((device.id, rows));
        }
    }
    for (device, rows) in changed {
        *rows_mut(project, device).expect("found above") = rows;
    }
}

#[cfg(test)]
mod tests;
