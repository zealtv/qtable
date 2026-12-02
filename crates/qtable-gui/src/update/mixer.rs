//! Activator and Solo clicks and keys, with Live's rules (live-solo-mute.md rules 3, 4, 18):
//! a plain Solo click is exclusive and ⌘-click adds or removes one track; a click on a track
//! inside a multi-track selection switches every selected track to the clicked track's new
//! state; S solos the selected tracks; F1–F8 toggle the first eight tracks' Activators.
use crate::app::App;
use crate::edit_actions::execute_edit;
use crate::mixer_band::MixerMessage;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::TrackId;

pub(super) fn update(app: &mut App, message: MixerMessage) {
    let exclusive = !app.selection.command_down;
    let edit = match message {
        MixerMessage::Activator(strip) => {
            let Some(state) = app.project().track_facts(strip).map(|f| f.mixer) else {
                return;
            };
            ProjectEdit::SetActive {
                strips: with_selection(app, strip),
                active: !state.active,
            }
        }
        MixerMessage::Solo(strip) => {
            let Some(state) = app.project().track_facts(strip).map(|f| f.mixer) else {
                return;
            };
            ProjectEdit::SetSolo {
                strips: with_selection(app, strip),
                solo: !state.solo,
                exclusive,
            }
        }
        MixerMessage::OutputSolo(output) => {
            let Some(receiver) = app.project().output(output) else {
                return;
            };
            ProjectEdit::SetOutputSolo {
                output,
                solo: !receiver.mixer.solo,
                exclusive,
            }
        }
        MixerMessage::SoloSelected => {
            let tracks = selected_tracks(app);
            if tracks.is_empty() {
                return;
            }
            // Like pressing the Solo of one selected track: all follow its new state.
            let solo = !app
                .project()
                .track_facts(tracks[0])
                .is_some_and(|f| f.mixer.solo);
            ProjectEdit::SetSolo {
                strips: tracks,
                solo,
                exclusive: true,
            }
        }
        MixerMessage::ClearMeter(strip) => {
            // A click on the meter, not an edit: it forgets the strip's dropped mark.
            app.meter_cleared.clear(strip, std::time::Instant::now());
            return;
        }
        MixerMessage::MeterPopup(strip, band) => {
            // A right-click on the meter, not an edit: it opens the strip's popup.
            crate::meter_popup::open(app, strip, band);
            return;
        }
        MixerMessage::ToggleActivatorAt(index) => {
            // Live's track order, so F1 toggles a group track that comes first.
            let Some(strip) = app.project().strips().get(index).copied() else {
                return;
            };
            ProjectEdit::SetActive {
                strips: vec![strip],
                active: !app
                    .project()
                    .track_facts(strip)
                    .is_some_and(|f| f.mixer.active),
            }
        }
    };
    execute_edit(app, Command::Edit(edit));
}

/// The clicked strip, or every selected track when the clicked track is one of several
/// selected (Live 12 manual 18.1).
fn with_selection(app: &App, strip: TrackId) -> Vec<TrackId> {
    let selected = &app.selection.tracks;
    match strip {
        track if selected.len() > 1 && selected.contains(&track) => selected.clone(),
        _ => vec![strip],
    }
}

/// What S acts on: the selected track headers, or the selected clip's track.
fn selected_tracks(app: &App) -> Vec<TrackId> {
    if app.selection.tracks.is_empty() {
        app.selection.track().into_iter().collect()
    } else {
        app.selection.tracks.clone()
    }
}
