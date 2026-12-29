//! Clip lane edits. Lanes are addressed by stable identity (`LaneKey`, `EventRef`, `MessageKey`)
//! or by index in the one mixed `Clip::lanes` list.
//!
//! A clip adds no event of its own: a device lane comes from an event the track's devices
//! define (`AddEvent`), and a clip's own lanes are message lanes. The edits that typed a lane's
//! path and created or renamed an event in the track's first Surface (`AddPath`, `SetPath`) and
//! the removal by event-only index went on 2026-12-15: no client had sent them since the clip
//! editor stopped managing lanes (2026-11-02, 2026-11-03).
use super::{Carried, EditReport};
use crate::model::{EventLane, EventRef, ModelError, Project, Track, TrackId};

/// Stable identity of a clip lane: Surface refs are track-local, message keys clip-local.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LaneKey {
    Events(EventRef),
    Message(crate::model::MessageKey),
    Envelope(crate::model::ArgumentRef),
}

#[derive(Clone, Debug, PartialEq)]
pub enum LaneContent {
    Hits(Vec<crate::model::Event>),
    Points(Vec<crate::model::Breakpoint>),
    /// Points copied from the one lane of a control of this kind, which go only on such a lane.
    /// `Points` go wherever they hold what the lane's points do.
    WholePoints(crate::model::JointKind, Vec<crate::model::Breakpoint>),
    /// Points of one number, for that number alone of a lane whose points hold several. The
    /// others go on as they were, or as the control holds them where the lane has no points
    /// (`RowWrite`).
    Row {
        number: usize,
        points: Vec<crate::model::Breakpoint>,
    },
}

impl LaneContent {
    /// `points` of a lane, marked by the kind of control it belongs to if that holds several
    /// numbers.
    pub fn of_lane(
        kind: Option<crate::model::JointKind>,
        points: Vec<crate::model::Breakpoint>,
    ) -> Self {
        match kind {
            Some(kind) => Self::WholePoints(kind, points),
            None => Self::Points(points),
        }
    }

    /// The points of an envelope lane; None for hits.
    pub fn points(&self) -> Option<&[crate::model::Breakpoint]> {
        match self {
            Self::Hits(_) => None,
            Self::Points(points) | Self::WholePoints(_, points) | Self::Row { points, .. } => {
                Some(points)
            }
        }
    }
}

/// Which existing envelope points a ReplaceRange write removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointReplacement {
    /// Time-range edits preserve both edges (D8).
    KeepEdges,
    /// Picked-item edits replace [start, end), including points at start.
    Exact,
}

impl PointReplacement {
    /// Apply a validated point write, also used by client previews. Time-range writes keep
    /// the first arriving value and last outgoing value at each time; an equal pair keeps
    /// only the last point, whose curve shapes the segment leaving it. Exact picked writes
    /// preserve the supplied siblings and their ordinals without coalescing them.
    pub fn replace_points(
        self,
        existing: &mut Vec<crate::model::Breakpoint>,
        range: &std::ops::Range<crate::model::BeatTime>,
        incoming: impl IntoIterator<Item = crate::model::Breakpoint>,
    ) {
        existing.retain(|p| !self.contains(range, p.time));
        existing.extend(incoming);
        // Stable order puts retained edges before the incoming content.
        existing.sort_by_key(|p| p.time);
        if self == Self::Exact {
            return;
        }
        let (mut read, mut write) = (0, 0);
        while read < existing.len() {
            let first = read;
            while read + 1 < existing.len() && existing[read + 1].time == existing[first].time {
                read += 1;
            }
            if !existing[first].numbers().eq(existing[read].numbers()) {
                existing[write] = existing[first].clone();
                write += 1;
            }
            existing[write] = existing[read].clone();
            write += 1;
            read += 1;
        }
        existing.truncate(write);
    }

    /// Whether an existing point at this time is removed by the write.
    pub fn contains(
        self,
        range: &std::ops::Range<crate::model::BeatTime>,
        time: crate::model::BeatTime,
    ) -> bool {
        range.contains(&time) && (self == Self::Exact || time > range.start)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum LaneEdit {
    /// Set an envelope's own markers, or relink it with None, preserving points.
    /// Address envelopes by stable argument identity. To unlink without changing markers,
    /// pass Some(clip.region()); event lanes cannot unlink.
    SetRegion {
        lane: LaneKey,
        region: Option<crate::model::region::Region>,
    },
    /// Replace hits in [start, end), and points according to point_policy, on each
    /// named lane atomically. No points are synthesized.
    /// Incoming content must be sorted and inside [start, end). Missing lanes are
    /// created for valid track-local identities. An empty range is rejected.
    /// A message lane's hits land on the lane `carried` holds under their key, reused by its
    /// message or added under a fresh key (`Carried::from_clip` of the clip they were copied
    /// from); with none carried, the key must name a message lane of this clip.
    ReplaceRange {
        range: std::ops::Range<crate::model::BeatTime>,
        lanes: Vec<(LaneKey, LaneContent)>,
        point_policy: PointReplacement,
        carried: Vec<Carried>,
    },
    /// Append a lane for an event a device on the clip's track answers for, preserving its
    /// identity even when another event has the same path, or the path is absolute.
    AddEvent(EventRef),
    /// Move a nonempty contiguous range in the mixed list to its final start index,
    /// as MoveTrack does (the destination is measured after removing the range).
    Move {
        from: std::ops::Range<usize>,
        to: usize,
    },
    /// Remove a set of mixed-list indices and their content atomically.
    RemoveMany { lanes: Vec<usize> },
    /// Append a message lane typed as text (`parse_message`), under a fresh key. Refused when
    /// another lane of the clip already holds that message.
    AddMessage(String),
    /// Retype a message lane in place: its key and hits stay, and every hit plays the new
    /// message. Refused when another lane of the clip already holds it.
    SetMessage {
        lane: crate::model::MessageKey,
        text: String,
    },
    /// Paste whole lanes and their hits at a mixed-list insertion index. Definitions
    /// travel as for PasteClip. Existing event lanes merge hits; existing envelopes win.
    /// A message lane merges with one that holds the same message, or else joins under a
    /// fresh key if its own is taken.
    Paste {
        at: usize,
        lanes: Vec<crate::model::Lane>,
        hits: Vec<crate::model::Event>,
        carried: Vec<Carried>,
    },
}

fn taken(lanes: &[EventRef], reference: &EventRef) -> Result<(), ModelError> {
    if lanes.contains(reference) {
        Err(ModelError("another lane already plays that event".into()))
    } else {
        Ok(())
    }
}

pub(super) fn apply(
    project: &mut Project,
    track: TrackId,
    slot: usize,
    edit: LaneEdit,
) -> Result<EditReport, ModelError> {
    match edit {
        LaneEdit::SetRegion { lane, region } => {
            let region = region.map(|r| r.normalised());
            if let Some(region) = region {
                region.validate()?;
            }
            let clip = super::lane_list::get_clip(project, track, slot)?;
            let target = match lane {
                LaneKey::Envelope(target) => target,
                LaneKey::Events(_) => return Err(ModelError("event lanes cannot unlink".into())),
                LaneKey::Message(_) => {
                    return Err(ModelError("message lanes cannot unlink".into()));
                }
            };
            let envelope = clip
                .lanes
                .iter_mut()
                .filter_map(|lane| match lane {
                    crate::model::Lane::Envelope(envelope) => Some(envelope),
                    _ => None,
                })
                .find(|envelope| envelope.target == target)
                .ok_or_else(|| ModelError("envelope lane not found".into()))?;
            envelope.region = region;
            Ok(EditReport::default())
        }
        LaneEdit::ReplaceRange {
            range,
            lanes,
            point_policy,
            carried,
        } => super::replace_range::apply(project, track, slot, range, lanes, point_policy, carried),
        LaneEdit::AddMessage(text) => super::messages::add(project, track, slot, &text),
        LaneEdit::SetMessage { lane, text } => {
            super::messages::set(project, track, slot, lane, &text)
        }
        LaneEdit::Move { from, to } => super::lane_list::move_lanes(project, track, slot, from, to),
        LaneEdit::RemoveMany { lanes } => super::lane_list::remove(project, track, slot, lanes),
        LaneEdit::Paste {
            at,
            lanes,
            hits,
            carried,
        } => super::lane_list::paste(project, track, slot, at, lanes, hits, carried),
        LaneEdit::AddEvent(reference) => {
            if project.event(track, &reference).is_none() {
                return Err(ModelError("the lane's event isn't on its track".into()));
            }
            let clip = super::lane_list::get_clip(project, track, slot)?;
            taken(&clip.lane_refs(), &reference)?;
            // Lanes derived from hits are declared first, so the new lane comes after them.
            super::lane_list::declare_events(clip);
            clip.lanes.push(crate::model::Lane::Events(EventLane {
                definition: reference,
            }));
            Ok(EditReport::default())
        }
    }
}

/// Remove matching lanes (declared or derived) and their hits from every clip on a track,
/// adding what went to `report`. Device deletion and Surface-entry deletion share this rule. A
/// track with nothing to remove is not taken for writing, so it stays shared with the snapshot.
pub(super) fn remove_matching(
    track: &mut Track,
    matches: impl Fn(&EventRef) -> bool,
    report: &mut EditReport,
) {
    if !track
        .slots
        .iter()
        .filter_map(|slot| slot.clip.as_ref())
        .any(|clip| {
            clip.lane_refs().iter().any(&matches)
                || clip
                    .events
                    .iter()
                    .any(|e| e.definition.event().is_some_and(&matches))
        })
    {
        return;
    }
    for clip in track.slots.iter_mut().filter_map(|slot| slot.clip.as_mut()) {
        let lanes = clip.lane_refs().iter().filter(|r| matches(r)).count();
        let hits = clip.events.len();
        clip.lanes
            .retain(|lane| lane.event().is_none_or(|lane| !matches(&lane.definition)));
        clip.events
            .retain(|event| event.definition.event().is_none_or(&|r| !matches(r)));
        report.removed(lanes, hits - clip.events.len());
    }
}

#[cfg(test)]
mod tests {
    use crate::edit::{EditReport, LaneEdit, LaneKey, ProjectEdit, apply};
    use crate::model::*;

    fn relative(a: &str) -> OscAddress {
        OscAddress::Relative(a.into())
    }

    /// Track 1 with two clips: slot 0 hits `/a` (i) twice and `/b` (absolute) once; slot 1
    /// is empty. No lanes are declared, so they are derived.
    fn project() -> Project {
        let mut p = Project {
            scenes: (0..2)
                .map(|i| Scene {
                    id: SceneId(i),
                    name: format!("S{i}"),
                    follow_actions: Default::default(),
                    tempo: None,
                    time_signature: None,
                })
                .collect(),
            ..Project::default()
        };
        p.tracks.push(Track::new(TrackId(1), "T", 2));
        let mut clip = Clip::new(ClipId(1), "C", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
        let int = || vec![OscArgument::Int(1)];
        clip.events = vec![
            p.hit(TrackId(1), BeatTime(0), relative("/a"), int()),
            p.hit(
                TrackId(1),
                BeatTime(960),
                OscAddress::Absolute("/b".into()),
                vec![],
            ),
            p.hit(TrackId(1), BeatTime(1920), relative("/a"), int()),
        ]
        .into_iter()
        .map(Option::unwrap)
        .collect();
        let mut empty = clip.clone();
        empty.id = ClipId(2);
        empty.events.clear();
        p.tracks[0].slots[0].clip = Some(clip);
        p.tracks[0].slots[1].clip = Some(empty);
        p.validate().unwrap();
        p
    }

    fn lane(p: &mut Project, slot: usize, edit: LaneEdit) -> Result<EditReport, ModelError> {
        let track = TrackId(1);
        apply(p, ProjectEdit::EditLane { track, slot, edit })
    }

    fn clip(p: &Project, slot: usize) -> &Clip {
        p.tracks[0].slots[slot].clip.as_ref().unwrap()
    }

    fn path(p: &Project, reference: &EventRef) -> OscAddress {
        p.tracks[0]
            .event_def(&p.definitions, reference)
            .unwrap()
            .1
            .path
            .clone()
    }

    fn events(p: &Project) -> Vec<(OscAddress, Vec<FieldType>)> {
        p.tracks[0]
            .surfaces(&p.definitions)
            .flat_map(|t| t.events())
            .map(|e| (e.path.clone(), e.signature().collect()))
            .collect()
    }

    #[test]
    fn derived_lanes_follow_first_appearance_and_declared_lanes_come_first() {
        let mut p = project();
        let lanes = clip(&p, 0).lane_refs();
        assert_eq!(path(&p, &lanes[0]), relative("/a"));
        assert_eq!(path(&p, &lanes[1]), OscAddress::Absolute("/b".into()));
        let definition = p.ensure_event(TrackId(1), relative("/e"), &[]).unwrap();
        p.tracks[0].slots[0].clip.as_mut().unwrap().lanes =
            vec![crate::model::Lane::Events(EventLane { definition })];
        let lanes = clip(&p, 0).lane_refs();
        assert_eq!(path(&p, &lanes[0]), relative("/e"));
        assert_eq!(lanes.len(), 3);
    }

    #[test]
    fn add_event_preserves_identity_and_rejects_duplicate_or_missing_refs_atomically() {
        let mut p = project();
        let reference = clip(&p, 0).events[1].definition.clone();
        assert!(matches!(
            path(&p, reference.event().unwrap()),
            OscAddress::Absolute(_)
        ));
        let definitions = events(&p);
        lane(
            &mut p,
            1,
            LaneEdit::AddEvent(reference.event().unwrap().clone()),
        )
        .unwrap();
        assert_eq!(clip(&p, 1).lane_refs(), vec![reference.clone()]);
        assert!(clip(&p, 1).events.is_empty());
        assert_eq!(events(&p), definitions);
        let before = p.clone();
        assert!(
            lane(
                &mut p,
                1,
                LaneEdit::AddEvent(reference.event().unwrap().clone())
            )
            .is_err()
        );
        assert_eq!(p, before);
        let missing = EventRef {
            device: crate::model::DeviceId(999),
            ..reference.event().unwrap().clone()
        };
        assert!(lane(&mut p, 1, LaneEdit::AddEvent(missing)).is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn add_event_takes_an_event_a_device_answers_for_itself() {
        let mut p = project();
        p.tracks[0].devices.push(Device::new(
            probe_id(TrackId(1)),
            DeviceKind::Probe(ProbeDevice {
                ping: true,
                ..ProbeDevice::default()
            }),
        ));
        let ping = EventRef::probe_ping(TrackId(1));
        lane(&mut p, 1, LaneEdit::AddEvent(ping.clone())).unwrap();
        assert_eq!(clip(&p, 1).lane_refs(), vec![ping.clone()]);
        // Slot 0's lanes are derived from its hits: they are declared first, in order.
        let derived = clip(&p, 0).lane_refs();
        lane(&mut p, 0, LaneEdit::AddEvent(ping.clone())).unwrap();
        assert_eq!(clip(&p, 0).lanes.len(), 3);
        assert_eq!(clip(&p, 0).lane_refs(), [derived, vec![ping]].concat());
        p.validate().unwrap();
    }

    #[test]
    fn unlinked_regions_preserve_points_relink_and_reject_events_or_bad_markers_atomically() {
        let mut p = project();
        p.tracks[0] = p.tracks[0].clone().with_probe();
        let target = ArgumentRef::probe_level(TrackId(1));
        let points = vec![Breakpoint::new(BeatTime(9000), 0.5)];
        let markers = clip(&p, 0).region();
        let definition = clip(&p, 0).events[0].definition.clone();
        p.clip_mut(TrackId(1), 0).unwrap().lanes = vec![
            Lane::Events(EventLane {
                definition: definition.event().unwrap().clone(),
            }),
            Lane::Envelope(AutomationEnvelope {
                target: target.clone(),
                region: None,
                points: points.clone(),
            }),
        ];
        lane(
            &mut p,
            0,
            LaneEdit::SetRegion {
                lane: LaneKey::Envelope(target.clone()),
                region: Some(markers),
            },
        )
        .unwrap();
        let envelope = clip(&p, 0).lanes[1].envelope().unwrap();
        assert_eq!(envelope.region, Some(markers));
        assert_eq!(envelope.points, points);
        // A queued identity-based command still targets the envelope after a lane move.
        lane(&mut p, 0, LaneEdit::Move { from: 1..2, to: 0 }).unwrap();
        let mut own = markers;
        own.loop_start = BeatTime(960);
        own.loop_end = BeatTime(1920);
        own.start = BeatTime(2880);
        lane(
            &mut p,
            0,
            LaneEdit::SetRegion {
                lane: LaneKey::Envelope(target.clone()),
                region: Some(own),
            },
        )
        .unwrap();
        assert_eq!(
            clip(&p, 0).lanes[0]
                .envelope()
                .unwrap()
                .region
                .unwrap()
                .start,
            BeatTime(960)
        );
        let before = p.clone();
        own.loop_end = own.loop_start;
        for edit in [
            LaneEdit::SetRegion {
                lane: LaneKey::Envelope(target.clone()),
                region: Some(own),
            },
            LaneEdit::SetRegion {
                lane: LaneKey::Events(definition.event().unwrap().clone()),
                region: Some(markers),
            },
            LaneEdit::SetRegion {
                lane: LaneKey::Events(definition.event().unwrap().clone()),
                region: None,
            },
            LaneEdit::SetRegion {
                lane: LaneKey::Envelope(ArgumentRef {
                    field: FieldKey("missing".into()),
                    ..target.clone()
                }),
                region: None,
            },
        ] {
            assert!(lane(&mut p, 0, edit).is_err());
            assert_eq!(p, before);
        }
        lane(
            &mut p,
            0,
            LaneEdit::SetRegion {
                lane: LaneKey::Envelope(target.clone()),
                region: None,
            },
        )
        .unwrap();
        let envelope = clip(&p, 0).lanes[0].envelope().unwrap();
        assert_eq!(envelope.region, None);
        assert_eq!(envelope.points, points);
        assert_eq!(clip(&p, 0).region(), markers);
    }

    #[test]
    fn validation_rejects_a_duplicate_lane_or_an_unresolved_ref() {
        let mut p = project();
        let definition = clip(&p, 0).events[0].definition.clone();
        let duplicate = vec![
            crate::model::Lane::Events(EventLane {
                definition: definition.event().unwrap().clone(),
            }),
            crate::model::Lane::Events(EventLane {
                definition: definition.event().unwrap().clone(),
            }),
        ];
        p.tracks[0].slots[0].clip.as_mut().unwrap().lanes = duplicate;
        assert!(p.validate().is_err());
        let mut p = project();
        p.tracks[0].slots[0].clip.as_mut().unwrap().events[0]
            .definition
            .event_mut()
            .unwrap()
            .key = EntryKey("gone".into());
        assert!(p.validate().is_err());
        let mut p = project();
        p.tracks[0].slots[0].clip.as_mut().unwrap().events[0].arguments = vec![];
        assert!(p.validate().is_err());
    }
}
