//! What fires a row besides a press and the clip: the notes and keys mapped to it, as the face
//! writes them.
use qtable_engine::model::{
    ControlRef, Device, DeviceId, EntryKey, EventRef, MidiMessage, MidiSource, Project, Source,
    TrackId,
};

/// What fires a row besides its button and the clip: the sources mapped to the row itself, in
/// the mapping list's order, then the note of each range over the list that reaches it now.
pub(crate) fn sources(
    project: &Project,
    track: TrackId,
    row: &EntryKey,
    device: DeviceId,
) -> Vec<Source> {
    let control = ControlRef::Event {
        track,
        event: EventRef {
            device,
            key: row.clone(),
        },
    };
    let at = project
        .track(track)
        .and_then(|owner| owner.device(device))
        .and_then(Device::triggers)
        .and_then(|list| list.position(row));
    let own = project
        .mappings
        .iter()
        .filter(|m| m.control == control)
        .map(|m| m.source.clone());
    // The note `at` rows above the range's own, if the resolver agrees it fires this row.
    let ranged = project.mappings.iter().filter_map(|m| {
        let Source::Midi(MidiSource {
            channel,
            message: MidiMessage::Note(first),
        }) = m.source
        else {
            return None;
        };
        let note = u8::try_from(usize::from(first) + at?).ok()?;
        let played = MidiSource {
            channel,
            message: MidiMessage::Note(note),
        };
        (m.list_row(project, &played).as_ref() == Some(&control)).then_some(Source::Midi(played))
    });
    own.chain(ranged).collect()
}

/// The notes a range over `device` covers now, as the heading and the mapping list write them:
/// `Notes C1–D#6`, `Note C1` for one row, or `Notes from C1` while the list is empty.
pub(crate) fn range_text(project: &Project, track: TrackId, device: DeviceId) -> Option<String> {
    let control = ControlRef::EventList { track, device };
    let mapping = project.mappings.iter().find(|m| m.control == control)?;
    let (first, last) = mapping.list_notes(project)?;
    Some(crate::map_mode::labels::note_range(first, last))
}

/// The Note column: the first note, key or CC mapped to the row (`C1`, `Key b`, `CC5`).
pub(crate) fn readout(source: &Source) -> String {
    match source {
        Source::Midi(midi) if matches!(midi.message, MidiMessage::Note(_)) => {
            crate::map_mode::labels::short(source)
        }
        Source::Key(_) => crate::map_mode::labels::control_cell(source),
        Source::Midi(_) => crate::map_mode::labels::short(source),
    }
}
