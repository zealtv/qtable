//! What the Mod tab's list holds, line by line, and where each line stands.
use super::{Asked, Subject};
use crate::app::App;
use crate::modulation_names::{self as names, Named};
use crate::parameter_gesture::played_with;
use crate::style::detail;
use qtable_engine::model::{Device, DeviceId, FieldRef, ModulationRow, Project, Track, TrackId};
use std::collections::HashSet;

/// A device with more free controls to show than this has them behind one row.
const FOLDS_ABOVE: usize = 4;
/// How many of the controls touched last are offered first.
const LAST_TOUCHED: usize = 3;

/// What a row stands for, by which it stays selected as the list changes round it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Key {
    /// A modulation: the row of this id on the modulator.
    Join(DeviceId, u32),
    /// A number `device` could move too. `touched` tells its row under Last touched from its own further down.
    Add {
        device: DeviceId,
        target: FieldRef,
        touched: bool,
    },
    /// A new LFO for this number.
    New(FieldRef),
    /// Every number of the device `of` that `device` doesn't move yet.
    All { device: DeviceId, of: DeviceId },
}

impl Key {
    pub(super) fn add(device: DeviceId, target: FieldRef) -> Self {
        let touched = false;
        Self::Add {
            device,
            target,
            touched,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Row {
    pub key: Key,
    pub source: String,
    pub control: String,
    /// The control's name with everything that leads to it, which a narrow column cuts.
    pub whole: String,
    /// How many steps it stands in: one under a track's strip, two under its device's row there.
    pub indent: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Line {
    /// `Add to LFO`, over what could be joined.
    Heading(String),
    /// Whose controls follow: a track's, or those touched last.
    Under(String),
    Row(Row),
    /// Why there is nothing.
    Note(&'static str),
}

impl Line {
    fn height(&self) -> f32 {
        match self {
            Self::Heading(_) => detail::MODULATION_HEADING_HEIGHT,
            Self::Under(_) => UNDER_HEIGHT,
            Self::Row(_) => PITCH,
            Self::Note(_) => 3.0 * detail::DEVICE_LABEL_ROW,
        }
    }
}

/// The room over a track's strip, and with that and a point under it the line's height.
pub(super) const UNDER_ABOVE: f32 = 2.0;
pub(super) const UNDER_HEIGHT: f32 = UNDER_ABOVE + detail::MODULATION_UNDER_HEIGHT + 1.0;

/// From one row's top to the next.
pub(super) const PITCH: f32 = detail::INLINE_ROW_HEIGHT + 1.0;

/// The list, with where each line begins and, last, where they end.
#[derive(Debug, Default)]
pub(super) struct Lines {
    lines: Vec<Line>,
    tops: Vec<f32>,
}

impl Lines {
    fn new(lines: Vec<Line>) -> Self {
        let mut end = 0.0;
        let mut tops = vec![end];
        for line in &lines {
            end += line.height();
            tops.push(end);
        }
        Self { lines, tops }
    }

    pub(super) fn all(&self) -> &[Line] {
        &self.lines
    }

    pub(super) fn height(&self) -> f32 {
        self.tops.last().copied().unwrap_or(0.0)
    }

    pub(super) fn top(&self, place: usize) -> f32 {
        self.tops.get(place).copied().unwrap_or(0.0)
    }

    /// The lines that show in `room` when scrolled by `offset`, with one more at either end so that a scroll
    /// shows no gap before the next frame.
    pub(super) fn within(&self, offset: f32, room: f32) -> std::ops::Range<usize> {
        let offset = offset.min(self.height() - room).max(0.0);
        let first = self.tops.partition_point(|top| *top <= offset);
        let last = self.tops.partition_point(|top| *top < offset + room);
        first.saturating_sub(2)..(last + 1).min(self.lines.len())
    }

    pub(super) fn key(&self, place: usize) -> Option<&Key> {
        match self.lines.get(place)? {
            Line::Row(row) => Some(&row.key),
            _ => None,
        }
    }

    pub(super) fn place(&self, key: &Key) -> Option<usize> {
        (0..self.lines.len()).find(|place| self.key(*place) == Some(key))
    }

    /// Where the row at `place` begins, and its height.
    pub(super) fn span(&self, place: usize) -> (f32, f32) {
        (self.top(place), detail::INLINE_ROW_HEIGHT)
    }

    /// Where the modulations stand that `before` didn't list, from the first of them to the last: the top, and the
    /// height.
    pub(super) fn joined_since(&self, before: &Self) -> Option<(f32, f32)> {
        let joins = |lines: &Self| -> HashSet<(DeviceId, u32)> {
            let keys = (0..lines.lines.len()).filter_map(|place| match lines.key(place)? {
                Key::Join(device, row) => Some((*device, *row)),
                _ => None,
            });
            keys.collect()
        };
        let before = joins(before);
        let new = |place: &usize| match self.key(*place) {
            Some(Key::Join(device, row)) => !before.contains(&(*device, *row)),
            _ => false,
        };
        let mut new = (0..self.lines.len()).filter(new);
        let first = new.next()?;
        let (top, _) = self.span(first);
        let (last, height) = self.span(new.next_back().unwrap_or(first));
        Some((top, last + height - top))
    }

    /// The row after or before `from`, which stays at the ends; with none, the first or the last.
    pub(super) fn step(&self, from: Option<&Key>, down: bool) -> Option<usize> {
        let at = from.and_then(|key| self.place(key));
        let is_row = |place: &usize| self.key(*place).is_some();
        let next = match (at, down) {
            (Some(at), true) => (at + 1..self.lines.len()).find(is_row),
            (Some(at), false) => (0..at).rev().find(is_row),
            (None, true) => (0..self.lines.len()).find(is_row),
            (None, false) => (0..self.lines.len()).rev().find(is_row),
        };
        next.or(at)
    }
}

/// The numbers of the device `of` that `modulator` doesn't move yet.
pub(super) fn free(project: &Project, modulator: DeviceId, of: DeviceId) -> Vec<FieldRef> {
    let moved = moved_by(project, modulator);
    let Some((track, device)) = project.device(of) else {
        return Vec::new();
    };
    let targets = project.modulation_targets(track, device).into_iter();
    let targets = targets.map(|(target, _)| target);
    targets.filter(|target| !moved.contains(target)).collect()
}

/// What `modulator` moves, a row for each number.
pub(super) fn rows(project: &Project, modulator: DeviceId) -> &[ModulationRow] {
    let held = project.device(modulator);
    held.map_or(&[], |(_, device)| device.kind.modulation())
}

fn moved_by(project: &Project, modulator: DeviceId) -> HashSet<&FieldRef> {
    let rows = rows(project, modulator);
    rows.iter().map(|row| &row.target).collect()
}

/// What the list's subject is called: a control over several numbers goes by the name they share.
pub(super) fn called(app: &App, subject: &Subject) -> Option<String> {
    let project = app.project();
    match subject {
        Subject::Everything => None,
        Subject::Modulator(device) => names::in_set(project).remove(device),
        Subject::Control(target) => {
            let several = played_with(app, target).len() > 1;
            let shared = || Some(project.parameter(&target.parameter)?.name.into_owned());
            let own = || names::control(project, target.parameter.track, target).short;
            Some(several.then(shared).flatten().unwrap_or_else(own))
        }
    }
}

pub(super) fn of(app: &App, asked: &Asked) -> Lines {
    let project = app.project();
    let mut lines = match &asked.subject {
        Subject::Modulator(device) => moved_and_free(app, asked, *device),
        Subject::Control(target) => moving(app, target),
        Subject::Everything => {
            let names = names::in_set(project);
            let joins = joins(project, |_| true).into_iter();
            let lines = joins.map(|(track, device, row)| {
                let named = names::control(project, track, &row.target);
                let control = named.full.clone();
                join(device, row, names[&device].clone(), named, control)
            });
            lines.collect()
        }
    };
    if !asked.filter.is_empty() {
        lines.retain(|line| match line {
            Line::Row(row) => {
                // Under one modulator its name is over the list and in no row.
                let source = match asked.subject {
                    Subject::Modulator(_) => "",
                    _ => row.source.as_str(),
                };
                let said = format!("{source} {}", row.whole);
                said.to_lowercase().contains(&asked.filter)
            }
            _ => false,
        });
        if lines.is_empty() {
            lines.push(Line::Note("Nothing here matches the filter."));
        }
    }
    if lines.is_empty() {
        lines.push(Line::Note(match asked.subject {
            Subject::Everything => "No modulations. Select a control or an LFO to add one.",
            _ => "Nothing to add. It can move a slider, a dial or a number box.",
        }));
    }
    Lines::new(lines)
}

/// Every modulation of the set whose control is `wanted`, by modulator, with the track that one is on.
fn joins(
    project: &Project,
    wanted: impl Fn(&FieldRef) -> bool,
) -> Vec<(TrackId, DeviceId, &ModulationRow)> {
    let mut found = Vec::new();
    for (track, device) in project.modulators() {
        for row in device.kind.modulation() {
            if wanted(&row.target) {
                found.push((track.id, device.id, row));
            }
        }
    }
    found
}

fn join(
    device: DeviceId,
    row: &ModulationRow,
    source: String,
    named: Named,
    control: String,
) -> Line {
    Line::Row(Row {
        key: Key::Join(device, row.id),
        source,
        whole: named.full,
        control,
        indent: 0,
    })
}

/// For a modulator: what it moves, then what it could, those touched last and the track in view first.
fn moved_and_free(app: &App, asked: &Asked, modulator: DeviceId) -> Vec<Line> {
    let project = app.project();
    let Some((home, held)) = project.device(modulator) else {
        return Vec::new();
    };
    let source = &held.name;
    let moved = moved_by(project, modulator);
    let mut lines = Vec::new();
    for row in held.kind.modulation() {
        let named = names::control(project, home.id, &row.target);
        let control = named.full.clone();
        lines.push(join(modulator, row, source.clone(), named, control));
    }
    // Filtered, the list is of single controls, with nothing over them to say whose they are.
    let filtered = !asked.filter.is_empty();
    let add = |target: FieldRef, control: String, whole: String, touched: bool| {
        Line::Row(Row {
            key: Key::Add {
                device: modulator,
                target,
                touched,
            },
            source: source.clone(),
            control,
            whole,
            indent: u8::from(!filtered),
        })
    };
    let mut free = Vec::new();
    let touched: Vec<_> = (asked.touched.iter().filter(|_| !filtered))
        .flat_map(|first| played_with(app, first))
        .filter(|target| project.is_modulation_target(target) && !moved.contains(target))
        .take(LAST_TOUCHED)
        .collect();
    if !touched.is_empty() {
        free.push(Line::Under("Last touched".into()));
    }
    for target in touched {
        let named = names::control(project, home.id, &target).full;
        free.push(add(target, named.clone(), named, true));
    }
    for track in in_view_first(project, asked.track) {
        let mut part = Vec::new();
        for device in &track.devices {
            let targets = project.modulation_targets(track, device);
            let all = targets.len();
            let targets: Vec<_> = (targets.into_iter())
                .filter(|(target, _)| !moved.contains(target))
                .collect();
            if targets.is_empty() {
                continue;
            }
            let full = |name: &str| names::full(track, home.id, &device.name, name);
            let folds = all > FOLDS_ABOVE && !filtered;
            if folds {
                part.push(whole_device(
                    modulator,
                    source,
                    (track, device),
                    targets.len(),
                    all,
                ));
            }
            if folds && !asked.opened.contains(&device.id) {
                continue;
            }
            for (target, name) in targets {
                let whole = full(&name);
                // Under its device's row a control needs only its own name.
                let control = if folds {
                    name
                } else if filtered {
                    whole.clone()
                } else {
                    under(track, device, &name)
                };
                let mut line = add(target, control, whole, false);
                if let Line::Row(row) = &mut line {
                    row.indent += u8::from(folds);
                }
                part.push(line);
            }
        }
        if !part.is_empty() {
            free.push(Line::Under(track.name.clone()));
            free.append(&mut part);
        }
    }
    if !free.is_empty() {
        lines.push(Line::Heading(format!("Add to {source}")));
        lines.append(&mut free);
    }
    lines
}

/// What of `device` reads `says` under the strip of `track`, which has said the device's name where the two share it.
fn under(track: &Track, device: &Device, says: &str) -> String {
    if device.name == track.name {
        return says.to_owned();
    }
    names::once(&[&device.name, says])
}

/// The one row for `free` of the `all` controls `device` has.
fn whole_device(
    modulator: DeviceId,
    source: &str,
    (track, device): (&Track, &Device),
    free: usize,
    all: usize,
) -> Line {
    // Alone under the strip that has its device's name, it begins the row.
    let alone = device.name == track.name;
    let which = match (free == all, alone) {
        (true, false) => "all",
        (true, true) => "All",
        (false, false) => "other",
        (false, true) => "Other",
    };
    let which = format!("{which} {free}");
    Line::Row(Row {
        key: Key::All {
            device: modulator,
            of: device.id,
        },
        source: source.to_owned(),
        whole: names::once(&[&device.name, &which]),
        control: under(track, device, &which),
        indent: 1,
    })
}

fn in_view_first(project: &Project, track: Option<TrackId>) -> Vec<&Track> {
    let mut tracks: Vec<_> = project.every_strip().collect();
    tracks.sort_by_key(|held| Some(held.id) != track);
    tracks
}

/// The numbers of the control of `target` that a modulator can move.
fn numbers(app: &App, target: &FieldRef) -> Vec<FieldRef> {
    let takes = |target: &FieldRef| app.project().is_modulation_target(target);
    let played = played_with(app, target).into_iter();
    played.filter(takes).collect()
}

/// The modulation of the control of `target`, where it has just one, whatever the filter leaves in the list.
pub(super) fn only_join(app: &App, target: &FieldRef) -> Option<Key> {
    let numbers = numbers(app, target);
    match joins(app.project(), |on| numbers.contains(on))[..] {
        [(_, device, row)] => Some(Key::Join(device, row.id)),
        _ => None,
    }
}

/// For a control: what moves it, then for each of its numbers what could.
fn moving(app: &App, target: &FieldRef) -> Vec<Line> {
    let project = app.project();
    let numbers = numbers(app, target);
    let joins = joins(project, |on| numbers.contains(on));
    let mut offered = Vec::new();
    for target in &numbers {
        for (_, device) in project.modulators() {
            let mut rows = device.kind.modulation().iter();
            if rows.all(|row| row.target != *target) {
                offered.push((device.id, target));
            }
        }
    }
    // Named in one call: what moves the control and what could are told apart from each other too.
    let moving = joins.iter().map(|(_, device, row)| (*device, &row.target));
    let listed: Vec<_> = (moving.chain(offered.iter().copied()))
        .map(|(device, target)| (device, target.parameter.track))
        .collect();
    let mut sources = names::modulators(project, &listed).into_iter();
    let mut lines = Vec::new();
    for ((track, device, row), source) in joins.into_iter().zip(sources.by_ref()) {
        let named = names::control(project, track, &row.target);
        let control = named.short.clone();
        lines.push(join(device, row, source, named, control));
    }
    let name = called(app, &Subject::Control(target.clone())).unwrap_or_default();
    lines.push(Line::Heading(format!("Add to {name}")));
    let mut offered = offered.into_iter().zip(sources).peekable();
    for target in &numbers {
        let named = names::control(project, target.parameter.track, target);
        let row = |key: Key, source: String| {
            Line::Row(Row {
                key,
                source,
                control: named.short.clone(),
                whole: named.full.clone(),
                indent: 0,
            })
        };
        while let Some(((device, _), source)) = offered.next_if(|((_, to), _)| *to == target) {
            lines.push(row(Key::add(device, target.clone()), source));
        }
        lines.push(row(Key::New(target.clone()), "New LFO".into()));
    }
    lines
}
