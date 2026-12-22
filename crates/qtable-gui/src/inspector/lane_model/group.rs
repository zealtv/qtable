//! A Triggers device's grouped lane: one row for the whole list in place of a lane per row, as
//! chosen on 2026-12-16 (one lane for the device, each hit labelled by its row's number or name,
//! hits at the same moment stacked), with the lane growing to its deepest stack. A hit draws as a
//! chip whose left edge marks its time; each chip takes the first level with room, so the lane's
//! height follows the zoom and the column's width and is laid out per view (`LaneModel::stacked`).
use qtable_engine::model::{BeatTime, Clip, DeviceId, EventRef, HitRef};

/// The least height: room for the header's two lines whatever the stacks.
pub(crate) const GROUP_MIN_HEIGHT: f32 = 38.0;
/// A chip's height, and the step from one level to the next.
pub(crate) const CHIP_HEIGHT: f32 = 14.0;
pub(crate) const CHIP_LEVEL: f32 = 16.0;
/// The first level's top, from the lane's top.
pub(crate) const CHIP_TOP: f32 = 4.0;
/// The room either side of a chip's label, inside the chip.
pub(crate) const CHIP_PAD: f32 = 4.0;
/// The least room between two chips on one level.
pub(crate) const CHIP_GAP: f32 = 2.0;
/// Chips' labels: the compact text size.
pub(crate) const CHIP_TEXT: f32 = crate::style::detail::COMPACT_TEXT_SIZE as f32;

/// The grouped lane of one Triggers device on the clip's track.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GroupRow {
    pub device: DeviceId,
    /// The device's name, as the header shows it.
    pub name: String,
    /// The list's rows in list order.
    pub entries: Vec<GroupEntry>,
    /// How many of the rows the clip hits.
    pub used: usize,
    /// The list's hits, each by its index in the clip with the level its chip sits on (0 the
    /// top), in clip order. Until `LaneModel::stacked` lays them out for a view, every chip sits
    /// on level 0.
    pub chips: Vec<Chip>,
}

/// One row of the list as the grouped lane reads it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GroupEntry {
    pub reference: EventRef,
    /// The row's place in the list, counted from 1 as the device's face numbers it.
    pub number: usize,
    pub name: String,
    /// The row's message as typed, for one line of display: a block's line and the count
    /// of its others (`block_lines::compact_text`).
    pub text: String,
    /// `text` split as a message lane's header draws it (`lane_model::block_parts`): the
    /// address, then the arguments and the count.
    pub address: String,
    pub arguments: String,
}

impl GroupEntry {
    /// What its hits' chips read: the row's name, else its number.
    pub(crate) fn label(&self) -> String {
        if self.name.is_empty() {
            self.number.to_string()
        } else {
            self.name.clone()
        }
    }

    /// What its opened lane's header reads: the row's name, else its message.
    pub(crate) fn display_name(&self) -> &str {
        if self.name.is_empty() {
            &self.text
        } else {
            &self.name
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Chip {
    pub index: usize,
    pub level: usize,
}

impl GroupRow {
    /// The group of `device` named `name`, whose rows are `entries`, over `clip`'s hits.
    pub(crate) fn new(
        device: DeviceId,
        name: String,
        entries: Vec<GroupEntry>,
        clip: &Clip,
    ) -> Self {
        let chips: Vec<Chip> = clip
            .events
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(&e.definition, HitRef::Event(r) if r.device == device))
            .filter(|(_, e)| {
                entries
                    .iter()
                    .any(|x| matches!(&e.definition, HitRef::Event(r) if *r == x.reference))
            })
            .map(|(index, _)| Chip { index, level: 0 })
            .collect();
        let used = entries
            .iter()
            .filter(|entry| {
                chips.iter().any(|c| {
                    matches!(&clip.events[c.index].definition, HitRef::Event(r) if *r == entry.reference)
                })
            })
            .count();
        Self {
            device,
            name,
            entries,
            used,
            chips,
        }
    }

    /// Whether `reference` names one of this list's rows.
    pub(crate) fn holds(&self, reference: &HitRef) -> bool {
        matches!(reference, HitRef::Event(r) if r.device == self.device)
            && self
                .entries
                .iter()
                .any(|e| matches!(reference, HitRef::Event(r) if *r == e.reference))
    }

    /// The row a hit of `reference` plays.
    pub(crate) fn entry(&self, reference: &HitRef) -> Option<&GroupEntry> {
        self.entries
            .iter()
            .find(|e| matches!(reference, HitRef::Event(r) if *r == e.reference))
    }

    /// The deepest stack's level count, at least one.
    pub(crate) fn levels(&self) -> usize {
        self.chips.iter().map(|c| c.level + 1).max().unwrap_or(1)
    }

    /// The lane's height for its stacks: every level's chips, and at least the header's two lines.
    pub(crate) fn height(&self) -> f32 {
        (CHIP_TOP + self.levels() as f32 * CHIP_LEVEL + 2.0).max(GROUP_MIN_HEIGHT)
    }

    /// The chips stacked for a view: `x` places a time, `width` gives a chip's width for its label
    /// (`chip_width`). Each chip, in
    /// order of its time (then its row, then its place in the clip), takes the first level whose
    /// last chip ends, with `CHIP_GAP` to spare, at or before its left edge.
    pub(crate) fn stacked(
        &self,
        clip: &Clip,
        x: impl Fn(BeatTime) -> f32,
        width: impl Fn(&str) -> f32,
    ) -> Self {
        let widths: Vec<f32> = self.entries.iter().map(|e| width(&e.label())).collect();
        let mut placed: Vec<(usize, f32, f32, usize)> = self
            .chips
            .iter()
            .map(|chip| {
                let event = &clip.events[chip.index];
                let row = self
                    .entries
                    .iter()
                    .position(
                        |e| matches!(&event.definition, HitRef::Event(r) if *r == e.reference),
                    )
                    .unwrap_or(0);
                (chip.index, x(event.position), widths[row], row)
            })
            .collect();
        placed.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.3.cmp(&b.3)).then(a.0.cmp(&b.0)));
        let mut ends: Vec<f32> = Vec::new();
        let mut levels = std::collections::HashMap::new();
        for (index, left, width, _) in placed {
            let level = ends
                .iter()
                .position(|&end| end + CHIP_GAP <= left)
                .unwrap_or(ends.len());
            if level == ends.len() {
                ends.push(left + width);
            } else {
                ends[level] = left + width;
            }
            levels.insert(index, level);
        }
        Self {
            chips: self
                .chips
                .iter()
                .map(|c| Chip {
                    index: c.index,
                    level: levels.get(&c.index).copied().unwrap_or(0),
                })
                .collect(),
            ..self.clone()
        }
    }
}

/// The group for `reference`'s device on `track`, when that device is a Triggers list: its rows
/// in list order over `clip`'s hits.
pub(crate) fn of(
    track: &qtable_engine::model::Track,
    reference: &EventRef,
    clip: &Clip,
) -> Option<GroupRow> {
    let device = track.devices.iter().find(|d| d.id == reference.device)?;
    let list = device.triggers()?;
    let entries = list
        .entries
        .iter()
        .enumerate()
        .map(|(at, row)| {
            let (address, arguments) = super::block_parts(&row.block);
            GroupEntry {
                reference: EventRef {
                    device: device.id,
                    key: row.key.clone(),
                },
                number: at + 1,
                name: super::shown(&row.name).into_owned(),
                text: crate::block_lines::compact_text(&row.block),
                address,
                arguments,
            }
        })
        .collect();
    Some(GroupRow::new(device.id, device.name.clone(), entries, clip))
}

/// The face chips' labels draw in.
pub(crate) fn face() -> crate::control::measure::Face {
    crate::control::measure::Face::canvas(CHIP_TEXT)
}

/// How wide a chip labelled `label` draws: the label measured, and its padding.
pub(crate) fn chip_width(label: &str) -> f32 {
    crate::control::measure::width(label, face()) + 2.0 * CHIP_PAD
}

/// A chip's top on `level`, from its lane's top.
pub(crate) fn chip_top(level: usize) -> f32 {
    CHIP_TOP + level as f32 * CHIP_LEVEL
}

#[cfg(test)]
mod tests {
    use super::*;
    use qtable_engine::model::{ClipId, EntryKey, Event, LIVE_CLIP_PALETTE, TICKS_PER_BEAT};

    const LIST: DeviceId = DeviceId(2);

    fn entry(number: usize, name: &str) -> GroupEntry {
        GroupEntry {
            reference: EventRef {
                device: LIST,
                key: EntryKey(format!("t{number}")),
            },
            number,
            name: name.into(),
            text: format!("/{number}"),
            address: format!("/{number}"),
            arguments: String::new(),
        }
    }

    /// A list of four rows (the third named "Blackout") over a clip hitting row 1 at beat 0,
    /// rows 1, 2 and 3 together at beat 1, and row 1 at beat 3: three rows of four in use.
    fn group() -> (GroupRow, Clip) {
        let mut clip = Clip::new(
            ClipId(1),
            "c",
            BeatTime(4 * TICKS_PER_BEAT),
            LIVE_CLIP_PALETTE[0],
        )
        .unwrap();
        let hit = |beats: u64, number: usize| Event {
            position: BeatTime(beats * TICKS_PER_BEAT),
            definition: HitRef::Event(entry(number, "").reference),
            arguments: Vec::new(),
            variables: Default::default(),
            chance: Default::default(),
        };
        clip.events = vec![hit(0, 1), hit(1, 3), hit(1, 1), hit(1, 2), hit(3, 1)];
        let entries = vec![
            entry(1, ""),
            entry(2, ""),
            entry(3, "Blackout"),
            entry(4, ""),
        ];
        (GroupRow::new(LIST, "Triggers".into(), entries, &clip), clip)
    }

    fn levels(group: &GroupRow) -> Vec<usize> {
        group.chips.iter().map(|c| c.level).collect()
    }

    #[test]
    fn a_chip_reads_its_rows_name_or_number_and_the_group_counts_the_rows_in_use() {
        let (group, clip) = group();
        assert_eq!(
            group
                .entries
                .iter()
                .map(GroupEntry::label)
                .collect::<Vec<_>>(),
            ["1", "2", "Blackout", "4"]
        );
        assert_eq!(group.used, 3);
        assert_eq!(
            group.chips.iter().map(|c| c.index).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4]
        );
        assert!(group.holds(&clip.events[1].definition));
        assert_eq!(group.entry(&clip.events[1].definition).unwrap().number, 3);
    }

    /// Wide apart, only the hits at one moment stack, in list order; zoomed out, a chip's label
    /// runs into its neighbours and the stacks deepen, so the lane grows: 4A.
    #[test]
    fn chips_stack_on_the_first_level_with_room_and_the_lane_grows_as_the_zoom_crowds_them() {
        let (group, clip) = group();
        let width = |label: &str| 8.0 * label.len() as f32 + 2.0 * CHIP_PAD;
        let wide = group.stacked(&clip, |t| t.ticks() as f32 / 10.0, width);
        // Clip order: row 1 at 0, row 3, row 1 and row 2 at 1, row 1 at 3.
        assert_eq!(levels(&wide), [0, 2, 0, 1, 0]);
        assert_eq!(wide.levels(), 3);
        assert_eq!(wide.height(), CHIP_TOP + 3.0 * CHIP_LEVEL + 2.0);
        // At a twentieth of that (a beat 4.8 px), beat 0's chip reaches past beat 1's, and every
        // chip at beat 1 past beat 3's, which takes a fifth level.
        let crowded = group.stacked(&clip, |t| t.ticks() as f32 / 200.0, width);
        assert_eq!(levels(&crowded), [0, 3, 1, 2, 4]);
        assert!(crowded.height() > wide.height());
        // Unstacked, every chip sits on the top level and the lane keeps the header's height.
        assert_eq!(levels(&group), [0; 5]);
        assert_eq!(group.height(), GROUP_MIN_HEIGHT);
    }
}
