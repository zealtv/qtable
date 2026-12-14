//! Atomic device-chain edits; selection and clipboards belong to clients.
use super::{EditReport, lanes};
use crate::model::{
    Definitions, Device, DeviceId, DeviceKind, DeviceRef, Lane, ModelError, NewDevice,
    ParticleParameter, ParticlesSettings, Project, Track, TrackId,
};

fn err(message: &str) -> ModelError {
    ModelError(message.into())
}

fn check_device(track: &Track, device: &Device) -> Result<(), ModelError> {
    if !track
        .capabilities()
        .accepts_device(device.kind.capabilities().category)
    {
        return Err(err(crate::model::device_refusal(
            device.kind.capabilities().category,
        )));
    }
    Ok(())
}

fn check_before(track: &Track, before: Option<DeviceId>) -> Result<(), ModelError> {
    if before.is_some_and(|id| track.device(id).is_none()) {
        return Err(err("insertion device must be on the same track"));
    }
    Ok(())
}

/// Resolve the whole selection first. Repeated ids select a device just once.
fn owner(project: &Project, devices: &[DeviceId]) -> Result<TrackId, ModelError> {
    let first = devices.first().ok_or_else(|| err("no devices selected"))?;
    let (track, _) = project
        .device(*first)
        .ok_or_else(|| err("unknown device"))?;
    for id in devices {
        let (other, _) = project.device(*id).ok_or_else(|| err("unknown device"))?;
        if other.id != track.id {
            return Err(err("devices must be on one track"));
        }
    }
    Ok(track.id)
}

/// A new device from the Browser. A Target gets a fresh, empty definition of its own, named
/// after the device.
pub(super) fn add(
    project: &mut Project,
    track: TrackId,
    kind: NewDevice,
    before: Option<DeviceId>,
) -> Result<(), ModelError> {
    let device = kind.build(project.next_device_id(), &mut project.definitions);
    insert(project, track, vec![device], before)
}

/// Copies of `devices` with fresh ids. Each Target gets its own definition: a copy of the one
/// `carried` holds for it. Copies are unique, so editing one never changes its source (decided
/// 2026-12-06).
pub(super) fn paste(
    project: &mut Project,
    track: TrackId,
    mut devices: Vec<Device>,
    carried: &Definitions,
    before: Option<DeviceId>,
) -> Result<(), ModelError> {
    for device in &mut devices {
        project.definitions.adopt(carried, device)?;
    }
    insert(project, track, devices, before)
}

/// Insert `devices` on `track` under fresh ids, before `before` (clamped to each kind's run),
/// keeping their order.
pub(super) fn insert(
    project: &mut Project,
    track: TrackId,
    devices: Vec<Device>,
    before: Option<DeviceId>,
) -> Result<(), ModelError> {
    if devices.is_empty() {
        return Err(err("nothing to paste"));
    }
    let next = project.next_device_id().0;
    let track = project
        .track_mut(track)
        .ok_or_else(|| err("unknown track"))?;
    check_before(track, before)?;
    for device in &devices {
        check_device(track, device)?;
    }
    let copies: Vec<_> = (next..)
        .zip(devices)
        .map(|(id, mut device)| {
            device.id = DeviceId(id);
            device
        })
        .collect();
    let mut before = before;
    // Work back from the insertion point, preserving order even when it is clamped.
    for device in copies.into_iter().rev() {
        let index = track.insert_index(device.kind.capabilities().category, before);
        before = Some(device.id);
        track.devices.insert(index, device);
    }
    Ok(())
}

/// Copies of `devices` directly after the last of them. Each copied Target gets its own copy of
/// its definition (copies are unique, decided 2026-12-06).
pub(super) fn duplicate(project: &mut Project, devices: Vec<DeviceId>) -> Result<(), ModelError> {
    let track = owner(project, &devices)?;
    let source = project.track(track).expect("resolved above");
    let last = source
        .devices
        .iter()
        .rposition(|d| devices.contains(&d.id))
        .unwrap();
    let before = source.devices.get(last + 1).map(|d| d.id);
    let copies: Vec<Device> = source
        .devices
        .iter()
        .filter(|d| devices.contains(&d.id))
        .cloned()
        .collect();
    let carried = project.definitions.used_by(&copies);
    paste(project, track, copies, &carried, before)
}

pub(super) fn move_device(
    project: &mut Project,
    device: DeviceId,
    before: Option<DeviceId>,
) -> Result<(), ModelError> {
    let track = owner(project, &[device])?;
    let track = project.track_mut(track).expect("resolved above");
    check_before(track, before)?;
    check_device(track, track.device(device).expect("resolved above"))?;
    if before == Some(device) {
        return Ok(());
    }
    let index = track.device_index(device).expect("resolved above");
    let device = track.devices.remove(index);
    let index = track.insert_index(device.kind.capabilities().category, before);
    track.devices.insert(index, device);
    Ok(())
}

pub(super) fn remove(
    project: &mut Project,
    devices: Vec<DeviceId>,
) -> Result<EditReport, ModelError> {
    let track = owner(project, &devices)?;
    let track = project.track_mut(track).expect("resolved above");
    let mut report = EditReport::default();
    lanes::remove_matching(
        track,
        |reference| devices.contains(&reference.device),
        &mut report,
    );
    track.devices.retain(|d| !devices.contains(&d.id));
    Ok(report)
}

pub(super) fn set_active(
    project: &mut Project,
    devices: Vec<DeviceId>,
    active: bool,
) -> Result<(), ModelError> {
    let track = owner(project, &devices)?;
    let track = project.track_mut(track).expect("resolved above");
    for device in track.devices.iter_mut().filter(|d| devices.contains(&d.id)) {
        device.active = active;
    }
    Ok(())
}

/// Replace a Particles device's settings. Lengths and positions are stored in the device's units
/// and their ranges follow its bounds, so a change of bounds brings the stored values and the
/// envelope points on the device inside the new ranges, as a Target's definition edit does for
/// its own (`EditReport::converted_points` counts the envelope points that moved).
pub(super) fn set_particles(
    project: &mut Project,
    device: DeviceId,
    settings: ParticlesSettings,
) -> Result<EditReport, ModelError> {
    settings.validate()?;
    let bounds = settings.bounds;
    let found = project
        .device_mut(device)
        .ok_or_else(|| err("unknown device"))?;
    let DeviceKind::Particles(particles) = &mut found.kind else {
        return Err(err("not a Particles device"));
    };
    particles.values = particles.values.conformed(&bounds);
    particles.settings = settings;
    let mut report = EditReport::default();
    // Read before writing: only a track with an envelope on this device changes.
    let automates = |track: &crate::model::Track| {
        track
            .slots
            .iter()
            .filter_map(|slot| slot.clip.as_ref())
            .flat_map(|clip| &clip.lanes)
            .any(|lane| {
                matches!(lane, Lane::Envelope(e) if e.target.device == DeviceRef::Chain(device))
            })
    };
    for track in project.tracks.iter_mut().filter(|track| automates(track)) {
        let lanes = track
            .slots
            .iter_mut()
            .filter_map(|slot| slot.clip.as_mut())
            .flat_map(|clip| clip.lanes.iter_mut());
        for lane in lanes {
            let Lane::Envelope(envelope) = lane else {
                continue;
            };
            if envelope.target.device != DeviceRef::Chain(device) {
                continue;
            }
            let Some(parameter) = ParticleParameter::from_key(&envelope.target.parameter.0) else {
                continue;
            };
            let spec = parameter.spec(&bounds);
            for point in &mut envelope.points {
                let before = point.value;
                point.value = spec
                    .check(point.value.clamp(spec.min, spec.max))
                    .unwrap_or(spec.default);
                report.converted_points += usize::from(point.value != before);
            }
        }
    }
    Ok(report)
}
