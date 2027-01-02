//! Which addresses a strip's meter lets go of: those an edit left behind (decided 2026-12-30).
//!
//! An address keeps its place on a meter however long it is silent, so nothing moves up or down while a
//! clip pauses or a knob rests. An edit that moves an address (a Path, a route, a Remap's Send As, a
//! device deleted) leaves the old one there, where it can never send again. So each edit to the set's
//! structure compares what every device and clip could send with what it can now. One that lost an
//! address is noted, with the time. From `LET_GO` after that, a read leaves out what it last sent before
//! the edit, but for an address it still holds: a knob at rest beside the one that moved
//! (`Moved::left_behind`). What it has sent since stays, and one left out that sends again is back at once.
//!
//! Nothing is asked of the scheduler: its tables keep the old address until a new one needs the place.
//! A value moved by hand changes no structure, so a path variable's value and Device On don't count;
//! neither does a mute.
use super::Slot;
use crate::model::{
    ClipId, DeviceHost, DeviceId, DeviceKind, DeviceRef, OscAddress, Pick, Project, RemapDevice,
    Track, TrackId, resolve_address,
};
use crate::source::Source;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

/// How long after an edit an address it left behind keeps its place: time for one that is still in use
/// to be heard.
pub(super) const LET_GO: Duration = Duration::from_secs(10);

/// What holds an address: a device, or a clip with messages of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Owner {
    Device(TrackId, DeviceId),
    Clip(TrackId, ClipId),
}

impl Owner {
    fn of(source: Source) -> Option<Self> {
        Some(match source {
            Source::Parameter { track, device, .. } | Source::Control { track, device, .. } => {
                let DeviceRef::Chain(device) = device;
                Self::Device(track, device)
            }
            Source::Generator { track, device, .. } => Self::Device(track, device),
            Source::Clip {
                track,
                clip,
                device,
                ..
            } => match device.get() {
                Some(device) => Self::Device(track, device),
                None => Self::Clip(track, clip),
            },
            Source::Script { track, clip, .. } => Self::Clip(track, clip),
            Source::Output(_) => return None,
        })
    }

    fn track(self) -> TrackId {
        let (Self::Device(track, _) | Self::Clip(track, _)) = self;
        track
    }
}

/// The addresses of each owner, as hashes: at which Output, under which address, past which Remaps.
type Places = HashMap<Owner, HashSet<u64>>;

/// When an edit last took an address from each device and clip.
#[derive(Debug, Default)]
pub(crate) struct Moved {
    places: Places,
    at: HashMap<Owner, Instant>,
}

impl Moved {
    /// A set just loaded: nothing has moved.
    pub(crate) fn new(project: &Project) -> Self {
        Self {
            places: places(project),
            at: HashMap::new(),
        }
    }

    /// The set's structure is `project`'s from `now` on.
    pub(crate) fn edited(&mut self, project: &Project, now: Instant) {
        let before = std::mem::replace(&mut self.places, places(project));
        for (owner, held) in before {
            let kept = |now: &HashSet<u64>| held.is_subset(now);
            if !self.places.get(&owner).is_some_and(kept) {
                self.at.insert(owner, now);
            }
        }
    }

    /// Whether `slot`, sent to `output`, has been let go by `now`.
    pub(super) fn left_behind(&self, output: TrackId, slot: &Slot, now: Instant) -> bool {
        let Some(owner) = Owner::of(slot.source) else {
            return false;
        };
        let at = self.at.get(&owner);
        at.is_some_and(|at| gone(*at, slot.last_send, now)) && {
            let still = place(output, &slot.address, &[]);
            let held = self.places.get(&owner);
            !held.is_some_and(|held| held.contains(&still))
        }
    }

    /// `left_behind` for the addresses of `track` a lane folded together, which name no one owner.
    pub(super) fn left_behind_by(
        &self,
        track: Option<TrackId>,
        sent: Instant,
        now: Instant,
    ) -> bool {
        let mut at = self.at.iter();
        at.any(|(owner, at)| Some(owner.track()) == track && gone(*at, sent, now))
    }
}

fn gone(edited: Instant, sent: Instant, now: Instant) -> bool {
    sent < edited && now.saturating_duration_since(edited) >= LET_GO
}

fn places(project: &Project) -> Places {
    let mut places = Places::new();
    let strips = project.tracks.iter().chain(&project.outputs);
    for track in strips.chain([&project.main]) {
        let outputs: Vec<TrackId> = project
            .path_destinations(track.id)
            .iter()
            .map(|output| output.id)
            .collect();
        for (owner, addresses) in held(project, track) {
            let device = match owner {
                Owner::Device(_, device) => Some(device),
                Owner::Clip(..) => None,
            };
            let mut all = HashSet::new();
            for output in &outputs {
                let remaps = remaps(project, track.id, device, *output);
                for address in &addresses {
                    if let Some(to) = project.resolve_event_address(track.id, *output, address) {
                        all.insert(place(*output, &to, &remaps));
                    }
                }
            }
            places.insert(owner, all);
        }
    }
    places
}

/// The addresses the devices and clips of `track` hold, before the track's Path, with any braces as typed.
fn held(project: &Project, track: &Track) -> Vec<(Owner, Vec<OscAddress>)> {
    let mut held = Vec::new();
    for device in &track.devices {
        let host = DeviceHost::new(device, &project.definitions);
        let mut own: Vec<OscAddress> = Vec::new();
        for event in host.events() {
            match event.block {
                Some(block) => {
                    own.extend(
                        block
                            .messages()
                            .map(|(_, message)| message.path.address().clone()),
                    );
                }
                None => own.push(event.path.clone()),
            }
        }
        if let Some(surface) = device.surface_view(&project.definitions) {
            own.extend(surface.parameters().iter().map(|p| p.path.clone()));
        }
        if let Some(path) = host.path() {
            for address in &mut own {
                if let OscAddress::Relative(_) = address {
                    *address = OscAddress::Relative(resolve_address(path.as_str(), address));
                }
            }
        }
        // A stream's addresses stand under the track's Path alone.
        let stream = device.kind.stream();
        own.extend(
            stream
                .into_iter()
                .flat_map(|s| s.outputs)
                .map(|o| o.address),
        );
        if !own.is_empty() {
            held.push((Owner::Device(track.id, device.id), own));
        }
    }
    for clip in track.slots.iter().filter_map(|slot| slot.clip.as_ref()) {
        let lanes = clip.lanes.iter().filter_map(|lane| lane.message());
        let messages = lanes.flat_map(|lane| lane.block.messages());
        let own: Vec<_> = messages.map(|(_, m)| m.path.address().clone()).collect();
        if !own.is_empty() {
            held.push((Owner::Clip(track.id, clip.id), own));
        }
    }
    held
}

/// The Remaps on the way out that give a message another address, with what each picks.
fn remaps(
    project: &Project,
    track: TrackId,
    device: Option<DeviceId>,
    output: TrackId,
) -> Vec<(Pick, &RemapDevice)> {
    let way = project.way_out(Some(track), device, output).into_iter();
    way.filter_map(|device| match &device.kind {
        DeviceKind::Remap(remap) => Some(remap),
        _ => None,
    })
    .filter(|remap| !remap.send_as.is_empty() || remap.rows.iter().any(|r| !r.address.is_empty()))
    .filter_map(|remap| Some((Pick::parse(&remap.messages).ok()?, remap)))
    .collect()
}

/// One place of an owner. Past no Remap that picks it, it is the same as for the address as sent.
fn place(output: TrackId, address: &str, remaps: &[(Pick, &RemapDevice)]) -> u64 {
    let mut hash = DefaultHasher::new();
    (output, address).hash(&mut hash);
    // Where the address is only known as it is sent, any Remap may pick it.
    let mut open = address.contains('{');
    for (pick, remap) in remaps {
        if open || pick.picks(address) {
            open = true;
            (&remap.messages, &remap.send_as).hash(&mut hash);
            for row in remap.rows.iter().filter(|row| !row.address.is_empty()) {
                (row.argument, &row.address).hash(&mut hash);
            }
        }
    }
    hash.finish()
}

#[cfg(test)]
mod tests;
