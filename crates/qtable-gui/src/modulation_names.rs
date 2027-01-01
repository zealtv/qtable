//! How a modulator, and the control it moves, are named wherever a list shows them: on the LFO's face, in the Mod
//! tab, under Modulate with.
use qtable_engine::model::{
    ArgumentRef, Device, DeviceId, DeviceRef, DeviceRole, FieldRef, ModulationRow, Polarity,
    Project, Track, TrackId,
};
use std::collections::{HashMap, HashSet};

/// The control a row moves, in words.
pub(crate) struct Named {
    /// As its own face names it: `Dimmer`, `Position X`.
    pub short: String,
    /// With its device, and its track in front where that isn't the one asked from.
    pub full: String,
}

/// `control` of `device` on `track`, as read from the track `own`.
pub(crate) fn full(track: &Track, own: TrackId, device: &str, control: &str) -> String {
    let parts = [track.name.as_str(), device, control];
    once(&parts[usize::from(track.id == own)..])
}

/// A path whose neighbours of one name say it once: a device is often named after its track.
pub(crate) fn once(parts: &[&str]) -> String {
    let mut parts = parts.to_vec();
    parts.dedup();
    parts.join(" \u{b7} ")
}

/// The control of `target`, for a list read from the track `own`.
pub(crate) fn control(project: &Project, own: TrackId, target: &FieldRef) -> Named {
    named(project, Some(own), target)
}

/// The same with its track always in front.
pub(crate) fn with_its_track(project: &Project, target: &FieldRef) -> Named {
    named(project, None, target)
}

fn named(project: &Project, own: Option<TrackId>, target: &FieldRef) -> Named {
    let track = project.track(target.parameter.track);
    let argument = ArgumentRef {
        device: target.parameter.device,
        parameter: target.parameter.key.clone(),
        field: target.field.clone(),
    };
    let info = track.and_then(|t| Some((t, t.argument_info(&project.definitions, &argument)?)));
    let Some((track, info)) = info else {
        let gone = crate::source_name::GONE.to_owned();
        return Named {
            short: gone.clone(),
            full: gone,
        };
    };
    let short = info.name();
    let parts = [track.name.as_str(), &info.device_name, &short];
    let full = once(&parts[usize::from(own == Some(track.id))..]);
    Named { short, full }
}

/// Why no modulator can move what `row` names; None where one can.
pub(crate) fn stuck(project: &Project, row: &ModulationRow) -> Option<&'static str> {
    if project.is_modulation_target(&row.target) {
        return None;
    }
    let DeviceRef::Chain(device) = row.target.parameter.device;
    let role = project
        .device(device)
        .map(|(_, d)| d.kind.capabilities().role);
    Some(if !project.contains_field(&row.target) {
        "Its control isn't in the set"
    } else if role == Some(DeviceRole::Modulator) {
        "A modulator can't move a modulator's number"
    } else {
        "Moves only a slider, a dial or a number box"
    })
}

/// How a row's Depth reads: to both sides of the control's value, or one way from it.
pub(crate) fn depth(row: &ModulationRow, depth: f64) -> String {
    let spec = row.depth_spec();
    let sign = match (row.polarity, depth < 0.0) {
        (Polarity::Around, false) => "\u{b1}",
        // The wave upside down.
        (Polarity::Around, true) => "\u{2213}",
        (Polarity::OneWay, false) => "+",
        (Polarity::OneWay, true) => "\u{2212}",
    };
    format!("{sign}{}", spec.format(depth.abs()))
}

/// What each modulator of the set is called beside `target`: one name in every list about the control.
pub(crate) fn beside(project: &Project, target: &FieldRef) -> HashMap<DeviceId, String> {
    let listed: Vec<_> = (project.modulators())
        .map(|(_, device)| (device.id, target.parameter.track))
        .collect();
    let names = modulators(project, &listed);
    let ids = listed.into_iter().map(|(device, _)| device);
    ids.zip(names).collect()
}

/// What one list calls each modulator in it, given with the track of the control it stands beside: its device's
/// name, with its track in front where that isn't the control's. A new LFO is numbered on its track, but two of
/// one name can still stand there, in an older set or by a typed name. Where two modulators of the list would
/// read the same, or are two of one name on one track, each says what it moves first: `LFO (Dimmer)`, or
/// `LFO (nothing yet)`; `told_apart` sees to those that still read the same.
///
/// A list names all its modulators in one call, or two parts of it may call different ones the same.
pub(crate) fn modulators(project: &Project, listed: &[(DeviceId, TrackId)]) -> Vec<String> {
    let found = found(project, listed);
    let mut says: Vec<_> = (listed.iter().zip(&found))
        .map(|((_, beside), found)| Says {
            first: false,
            track: found.is_some_and(|(home, _)| home.id != *beside),
        })
        .collect();
    let names = read(project, &found, &says);
    // `Lights · LFO` beside one control and `LFO` beside another may be two LFOs of the one track.
    let called = |place: usize| found[place].map(|(home, device)| (home.id, device.name.as_str()));
    let mut told = shared(listed, called);
    told.extend(shared(listed, |place| Some(names[place].as_str())));
    for place in told.into_iter().flatten() {
        says[place].first = true;
    }
    told_apart(project, listed, says)
}

/// What each modulator of the set is called where every modulation shows, and where one is spoken of alone: one
/// name wherever it stands. Alone with its name it has just that. Beside others of the name it has what it moves
/// first where one of them is on its track, else its track in front; `told_apart` sees to the rest.
pub(crate) fn in_set(project: &Project) -> HashMap<DeviceId, String> {
    let listed: Vec<_> = (project.modulators())
        .map(|(track, device)| (device.id, track.id))
        .collect();
    let found = found(project, &listed);
    let mut says = vec![Says::default(); listed.len()];
    let named = |place: usize| found[place].map(|(_, device)| device.name.as_str());
    for place in shared(&listed, named).into_iter().flatten() {
        says[place].track = true;
    }
    let on_track = |place: usize| Some((listed[place].1, named(place)));
    for place in shared(&listed, on_track).into_iter().flatten() {
        says[place] = Says {
            first: true,
            track: false,
        };
    }
    let names = told_apart(project, &listed, says);
    let ids = listed.into_iter().map(|(device, _)| device);
    ids.zip(names).collect()
}

/// What a modulator's name says beside its device's.
#[derive(Clone, Copy, Default)]
struct Says {
    /// What it moves first.
    first: bool,
    /// The track it is on.
    track: bool,
}

type Found<'a> = Option<(&'a Track, &'a Device)>;

fn found<'a>(project: &'a Project, listed: &[(DeviceId, TrackId)]) -> Vec<Found<'a>> {
    let listed = listed.iter();
    listed.map(|(device, _)| project.device(*device)).collect()
}

fn read(project: &Project, found: &[Found], says: &[Says]) -> Vec<String> {
    let read = |(found, says): (&Found, &Says)| name(project, *found, *says, 1);
    found.iter().zip(says).map(read).collect()
}

/// `Lights · LFO 2 (Dimmer)`, or as much of that as it `says`; the first of a name goes without its number.
fn name(project: &Project, found: Found, says: Says, number: usize) -> String {
    let Some((home, device)) = found else {
        return crate::source_name::GONE.to_owned();
    };
    let mut name = device.name.clone();
    if number > 1 {
        name = format!("{name} {number}");
    }
    if says.first {
        let first = device.kind.modulation().first();
        let first = first.map(|row| control(project, home.id, &row.target).short);
        name = format!("{name} ({})", first.as_deref().unwrap_or("nothing yet"));
    }
    if says.track {
        name = format!("{} \u{b7} {name}", home.name);
    }
    name
}

/// The names, once those that still read the same say more: what each moves first, their tracks where they are on
/// different ones, and last a number each.
fn told_apart(
    project: &Project,
    listed: &[(DeviceId, TrackId)],
    mut says: Vec<Says>,
) -> Vec<String> {
    let found = found(project, listed);
    let names = read(project, &found, &says);
    let home = |place: usize| found[place].map(|(home, _)| home.id);
    for alike in shared(listed, |place| Some(names[place].as_str())) {
        let apart = alike.iter().any(|place| home(*place) != home(alike[0]));
        for place in alike {
            says[place].first = true;
            says[place].track |= apart;
        }
    }
    let mut names = read(project, &found, &says);
    let alike = shared(listed, |place| Some(names[place].as_str()));
    if alike.is_empty() {
        return names;
    }
    let alike: HashSet<_> = (alike.into_iter().flatten())
        .map(|place| listed[place].0)
        .collect();
    let numbers = numbers(project);
    for (place, (device, _)) in listed.iter().enumerate() {
        if alike.contains(device) {
            names[place] = name(project, found[place], says[place], numbers[device]);
        }
    }
    names
}

/// The place of each modulator of the set among those of its name on tracks of one name that move the same control
/// first, by track and then by chain. It is counted in the set, not in a list, so that every list that numbers a
/// modulator gives it one number. A number that another's own name ends in is passed over.
fn numbers(project: &Project) -> HashMap<DeviceId, usize> {
    let own: HashSet<&str> = project
        .modulators()
        .map(|(_, device)| device.name.as_str())
        .collect();
    let says = Says {
        first: true,
        track: true,
    };
    let mut last: HashMap<String, usize> = HashMap::new();
    let number = |(home, device): (&Track, &Device)| {
        let last = last
            .entry(name(project, Some((home, device)), says, 1))
            .or_default();
        *last += 1;
        while *last > 1 && own.contains(format!("{} {last}", device.name).as_str()) {
            *last += 1;
        }
        (device.id, *last)
    };
    project.modulators().map(number).collect()
}

/// The places in the list whose `key` a different modulator has as well, those of each key together.
fn shared<K: std::hash::Hash + Eq>(
    listed: &[(DeviceId, TrackId)],
    key: impl Fn(usize) -> Option<K>,
) -> Vec<Vec<usize>> {
    let mut by_key: HashMap<K, Vec<usize>> = HashMap::new();
    for place in 0..listed.len() {
        if let Some(key) = key(place) {
            by_key.entry(key).or_default().push(place);
        }
    }
    let of = |place: &usize| listed[*place].0;
    let several = |places: &Vec<usize>| places.iter().any(|place| of(place) != of(&places[0]));
    by_key.into_values().filter(several).collect()
}

#[cfg(test)]
mod tests;
