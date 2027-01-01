//! Atomic device-chain edits; selection and clipboards belong to clients.
use super::{EditReport, lanes};
use crate::model::{
    Breakpoint, ChainGap, Definitions, Device, DeviceId, DeviceKind, DeviceRef, DeviceRole, Lane,
    LfoSync, ModelError, NewDevice, ParameterSpec, ParticlesSettings, Project, Track, TrackId,
};

fn err(message: &str) -> ModelError {
    ModelError(message.into())
}

fn check_device(track: &Track, device: &Device) -> Result<(), ModelError> {
    if !track.capabilities().accepts_device(&device.kind) {
        return Err(ModelError(crate::model::device_refusal(&device.kind)));
    }
    Ok(())
}

fn check_gap(track: &Track, gap: Option<ChainGap>) -> Result<(), ModelError> {
    if let Some(ChainGap::Before(id)) = gap
        && track.device(id).is_none()
    {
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

/// A new device from the Browser. A Surface gets a fresh, empty definition of its own, named
/// after the device.
pub(super) fn add(
    project: &mut Project,
    track: TrackId,
    kind: NewDevice,
    at: Option<ChainGap>,
) -> Result<(), ModelError> {
    let mut device = kind.build(project.next_device_id(), &mut project.definitions);
    // Clip time counts from a launch, which such a track has none of.
    let clips = project
        .track(track)
        .is_none_or(|t| t.capabilities().holds_clips);
    if let DeviceKind::Lfo(lfo) = &mut device.kind
        && !clips
    {
        lfo.sync = LfoSync::Set;
    }
    insert(project, track, vec![device], at)
}

/// Copies of `devices` with fresh ids. Each Surface gets its own definition: a copy of the one
/// `carried` holds for it. Copies are unique, so editing one never changes its source (decided
/// 2026-12-06).
pub(super) fn paste(
    project: &mut Project,
    track: TrackId,
    mut devices: Vec<Device>,
    carried: &Definitions,
    at: Option<ChainGap>,
) -> Result<(), ModelError> {
    for device in &mut devices {
        project.definitions.adopt(carried, device)?;
    }
    insert(project, track, devices, at)
}

/// Give `device` another name. A Surface's is what a message may read it by
/// (`surface("Layer B").opacity`), so the messages on its track that name it are rewritten in the same
/// edit (decided 2026-12-22), where the old name meant this Surface alone and the new one does. Else
/// they stay as typed, and the report counts those left reading nothing.
pub(super) fn rename(
    project: &mut Project,
    device: DeviceId,
    name: String,
) -> Result<EditReport, ModelError> {
    let (track, definitions) = project
        .device_owner_mut(device)
        .ok_or_else(|| err("unknown device"))?;
    let named = |track: &Track| track.surface_name(definitions, device).map(str::to_owned);
    let old = named(track);
    track
        .device_mut(device)
        .ok_or_else(|| err("unknown device"))?
        .name = name;
    match (old, named(track)) {
        (Some(old), Some(new)) if old != new => {
            super::messages::rename_reads(track, &old, &new, &|read| {
                (read.surface.as_ref() == Some(&old)).then(|| read.on_surface(&new))
            })
        }
        _ => Ok(EditReport::default()),
    }
}

/// Insert `devices` on `track` under fresh ids: all of them in the gap `at` names, in their order,
/// or with no gap chosen each where `Track::default_index` places its role. Every new device of a chain
/// that was there comes through here, so this is where a modulator gets its number (`numbered`).
pub(super) fn insert(
    project: &mut Project,
    track: TrackId,
    devices: Vec<Device>,
    at: Option<ChainGap>,
) -> Result<(), ModelError> {
    if devices.is_empty() {
        return Err(err("nothing to paste"));
    }
    let next = project.next_device_id().0;
    let named = devices.iter().map(|device| device.id).zip(next..);
    let renewed: Vec<_> = named
        .map(|(old, id)| (old, (track, DeviceId(id))))
        .collect();
    let track = project
        .track_mut(track)
        .ok_or_else(|| err("unknown track"))?;
    check_gap(track, at)?;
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
    // In a gap, each copy goes after the one before it. With none, each lands where its role
    // does, after any of its role placed before it.
    let mut following = None;
    for mut device in copies {
        if let Some(name) = numbered(track, &device) {
            device.name = name;
        }
        let index =
            following.unwrap_or_else(|| track.insert_index(device.kind.capabilities().role, at));
        track.devices.insert(index, device);
        following = at.map(|_| index + 1);
    }
    super::modulation::renew(project, &renewed);
    Ok(())
}

/// What a modulator new to `track` is called there: `LFO`, or `LFO 2` where that is taken, by the lowest number
/// free (decided 2027-01-01). None for one with a name somebody typed, and for any other kind.
fn numbered(track: &Track, device: &Device) -> Option<String> {
    if device.kind.capabilities().role != DeviceRole::Modulator {
        return None;
    }
    let base = device.kind.default_name();
    let number = |name: &str| match name.strip_prefix(base)? {
        "" => Some(1),
        rest => {
            let digits = rest.strip_prefix(' ')?;
            let plain = digits.bytes().all(|byte| byte.is_ascii_digit());
            plain.then(|| digits.parse::<usize>().ok()).flatten()
        }
    };
    number(&device.name)?;
    let taken: Vec<_> = (track.devices.iter())
        .filter_map(|held| number(&held.name))
        .collect();
    let free = (1..).find(|number| !taken.contains(number))?;
    Some(match free {
        1 => base.to_owned(),
        free => format!("{base} {free}"),
    })
}

/// Copies of `devices` directly after the last of them. Each copied Surface gets its own copy of
/// its definition (copies are unique, decided 2026-12-06).
pub(super) fn duplicate(project: &mut Project, devices: Vec<DeviceId>) -> Result<(), ModelError> {
    let track = owner(project, &devices)?;
    let source = project.track(track).expect("resolved above");
    let last = source
        .devices
        .iter()
        .rposition(|d| devices.contains(&d.id))
        .unwrap();
    let at = ChainGap::before(source.devices.get(last + 1).map(|d| d.id));
    let copies: Vec<Device> = source
        .devices
        .iter()
        .filter(|d| devices.contains(&d.id))
        .cloned()
        .collect();
    let carried = project.definitions.used_by(&copies);
    paste(project, track, copies, &carried, Some(at))
}

pub(super) fn move_device(
    project: &mut Project,
    device: DeviceId,
    before: Option<DeviceId>,
) -> Result<(), ModelError> {
    let track = owner(project, &[device])?;
    let track = project.track_mut(track).expect("resolved above");
    let gap = ChainGap::before(before);
    check_gap(track, Some(gap))?;
    check_device(track, track.device(device).expect("resolved above"))?;
    if before == Some(device) {
        return Ok(());
    }
    let index = track.device_index(device).expect("resolved above");
    let device = track.devices.remove(index);
    let index = track.gap_index(gap);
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
/// envelope points on the device inside the new ranges, as a Surface's definition edit does for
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
    conform_points(project, device, &mut report);
    Ok(report)
}

/// Bring the points of every envelope on `device`, a kind that keeps its own parameters, inside the
/// ranges its parameters have now, and count those that moved.
pub(super) fn conform_points(project: &mut Project, device: DeviceId, report: &mut EditReport) {
    let device = DeviceRef::Chain(device);
    let Project {
        tracks,
        definitions,
        ..
    } = project;
    let outside =
        |spec: &ParameterSpec, point: &Breakpoint| spec.check(point.value) != Ok(point.value);
    for track in tracks {
        // Read before writing: only a track with a point to move changes.
        let specs: Vec<_> = (track.slots.iter())
            .filter_map(|slot| slot.clip.as_ref())
            .flat_map(|clip| clip.lanes.iter().filter_map(Lane::envelope))
            .filter(|envelope| envelope.target.device == device)
            .filter_map(|envelope| {
                let spec = track.argument_spec(definitions, &envelope.target)?;
                let moves = envelope.points.iter().any(|point| outside(&spec, point));
                moves.then(|| (envelope.target.clone(), spec))
            })
            .collect();
        if specs.is_empty() {
            continue;
        }
        for clip in track.slots.iter_mut().filter_map(|slot| slot.clip.as_mut()) {
            for lane in &mut clip.lanes {
                let Lane::Envelope(envelope) = lane else {
                    continue;
                };
                let Some((_, spec)) = specs.iter().find(|(target, _)| *target == envelope.target)
                else {
                    continue;
                };
                for point in envelope
                    .points
                    .iter_mut()
                    .filter(|point| outside(spec, point))
                {
                    let before = point.value;
                    point.value = spec
                        .check(point.value.clamp(spec.min, spec.max))
                        .unwrap_or(spec.default);
                    report.converted_points += usize::from(point.value != before);
                }
            }
        }
    }
}
