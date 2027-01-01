//! Keep playback smooth and continue supervision polling when transport is idle.
use crate::app::App;
use std::time::{Duration, Instant};

pub(crate) fn tick_interval(app: &App) -> Duration {
    let snapshot = &app.snapshot;
    let animating = app.remote.activity_level() > 0.0
        || snapshot.playing
        || app.meter_animating()
        || app.event_feedback.fading(Instant::now()).next().is_some()
        || (app.device_chain.placed.as_ref()).is_some_and(|placed| placed.lit(Instant::now()))
        || !snapshot.pending_stops.is_empty()
        || snapshot
            .tracks
            .iter()
            .any(|track| track.triggered.is_some())
        || app
            .fast_poll_until
            .is_some_and(|until| Instant::now() < until);
    Duration::from_millis(if animating { 33 } else { 250 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drafts::TrackField;
    use crate::{
        drafts::DraftKey,
        grid,
        messages::{EditMessage, FileMessage, Message},
        update::update,
    };
    use qtable_engine::edit::ProjectEdit;
    use qtable_engine::engine::{Command, Engine, TriggeredSlot};
    use qtable_engine::model::{BeatTime, Project};

    fn app() -> App {
        let project = Project::default();
        let engine = Engine::new(project.clone()).expect("engine starts");
        App::new(engine, String::new(), None)
    }

    #[test]
    fn the_tick_runs_fast_while_a_meter_moves_and_slows_once_every_one_is_still() {
        use crate::meter_flow::{Flow, Pattern};
        let mut app = app();
        let strip = app.project().main.id;
        assert_eq!(tick_interval(&app), Duration::from_millis(250), "all still");
        app.meter_flows
            .hold(strip, Flow::simulated(Pattern::Stream(100.0)));
        assert_eq!(tick_interval(&app), Duration::from_millis(33), "one moving");
        app.meter_flows.hold(strip, Flow::default());
        assert_eq!(tick_interval(&app), Duration::from_millis(250));
    }

    #[test]
    fn the_tick_follows_the_bands_while_they_are_drawn_and_the_levels_while_they_are_not() {
        use crate::meter_bands::Held;
        use crate::meter_flow::{Flow, Pattern};
        use crate::meter_setting::MeterChoice;
        use qtable_engine::sent::MessageKind;
        let mut app = app();
        let strip = app.project().main.id;
        let lit = |age: f32| {
            vec![Held {
                address: "/a".into(),
                other: false,
                kind: MessageKind::Event,
                pattern: None,
                age,
                sent: None,
            }]
        };
        // Peak and flow in use: a lit foot is not drawn, so it doesn't speed the tick up.
        app.meter_bands.hold(strip, lit(0.0));
        assert_eq!(tick_interval(&app), Duration::from_millis(250));
        let _ = app.remote.set_meter(MeterChoice::AddressBands);
        assert_eq!(
            tick_interval(&app),
            Duration::from_millis(33),
            "a foot is falling"
        );
        // Once the foot is faint and no band moves, nothing redraws faster than it polls.
        app.meter_bands.hold(strip, lit(5.0));
        assert_eq!(tick_interval(&app), Duration::from_millis(250));
        // A level that moves doesn't matter while bands are drawn.
        app.meter_flows
            .hold(strip, Flow::simulated(Pattern::Stream(100.0)));
        assert_eq!(tick_interval(&app), Duration::from_millis(250));
        let _ = app.remote.set_meter(MeterChoice::PeakFlow);
        assert_eq!(tick_interval(&app), Duration::from_millis(33));
    }

    #[test]
    fn the_tick_follows_score_while_a_mark_is_in_its_window_and_a_still_set_costs_nothing() {
        use crate::control::meter_score::{Form, Lane, Look, Score, Send};
        use crate::meter_flow::{Flow, Pattern};
        use crate::meter_setting::MeterChoice;
        let mut app = app();
        let strip = app.project().main.id;
        let sent = Lane {
            form: Form::Word,
            sends: vec![Send {
                at: 0.5,
                look: Look::Said,
            }],
            before: None,
        };
        // Peak and flow in use: Score is not drawn, so it doesn't speed the tick up.
        let score = Score {
            now: 1.0,
            lanes: vec![sent].into(),
            word: None,
        };
        app.meter_scores.hold(strip, score);
        assert_eq!(tick_interval(&app), Duration::from_millis(250));
        let _ = app.remote.set_meter(MeterChoice::RasterScope);
        assert_eq!(
            tick_interval(&app),
            Duration::from_millis(33),
            "a mark is crossing the box"
        );
        // A level or a band that moves doesn't matter while Score is drawn.
        app.meter_scores.reset();
        app.meter_flows
            .hold(strip, Flow::simulated(Pattern::Stream(100.0)));
        assert_eq!(
            tick_interval(&app),
            Duration::from_millis(250),
            "nothing in the window: the set is still"
        );
        let _ = app.remote.set_meter(MeterChoice::PeakFlow);
        assert_eq!(tick_interval(&app), Duration::from_millis(33));
    }

    #[test]
    fn idle_polling_slows_down_but_playback_and_pending_launches_keep_animating() {
        let mut app = app();
        assert_eq!(tick_interval(&app), Duration::from_millis(250));
        app.snapshot.playing = true;
        assert_eq!(tick_interval(&app), Duration::from_millis(33));
        app.snapshot.playing = false;

        let _ = update(&mut app, Message::Edit(EditMessage::AddTrack));
        app.snapshot.tracks[0].triggered = Some(TriggeredSlot {
            slot: 0,
            launch_beat: BeatTime(0),
        });
        assert_eq!(tick_interval(&app), Duration::from_millis(33));
        app.snapshot.tracks[0].triggered = None;
        app.snapshot
            .pending_stops
            .push((app.project().tracks[0].id, BeatTime(960)));
        assert_eq!(tick_interval(&app), Duration::from_millis(33));
        app.snapshot.pending_stops.clear();
        assert_eq!(tick_interval(&app), Duration::from_millis(250));
    }

    #[test]
    fn accepted_scheduler_command_polls_promptly_until_state_arrives() {
        let mut app = app();
        let _ = update(&mut app, Message::Play);
        assert_eq!(tick_interval(&app), Duration::from_millis(33));
        // Expired grace periods do not keep a stopped project at 30 fps.
        app.fast_poll_until = Some(Instant::now() - Duration::from_secs(1));
        assert_eq!(tick_interval(&app), Duration::from_millis(250));
    }

    #[test]
    fn edits_and_project_replacement_invalidate_cached_layout() {
        let mut app = app();
        let initial = app.project_revision();
        let _ = update(&mut app, Message::Edit(EditMessage::AddTrack));
        assert_ne!(app.project_revision(), initial);
        let track = app.project().tracks[0].id;
        let before_inspector = app.project_revision();
        crate::inspector_update::execute_inspector_edit(
            &mut app,
            DraftKey::Track(track, TrackField::Name),
            ProjectEdit::RenameTrack {
                track,
                name: "New".into(),
            },
        );
        assert_ne!(app.project_revision(), before_inspector);
        let before_rejected = app.project_revision();
        crate::edit_actions::execute_edit(
            &mut app,
            Command::Edit(ProjectEdit::RemoveTracks {
                tracks: vec![qtable_engine::model::TrackId(999)],
            }),
        );
        assert_eq!(app.project_revision(), before_rejected);
        app.mark_saved();
        let _ = update(&mut app, Message::Files(FileMessage::New));
        assert_ne!(app.project_revision(), before_rejected);
        assert!(app.fast_poll_until.is_none());
        assert_eq!(app.project(), &crate::files::new_project());
        assert_eq!(
            app.selection.inspector_tab,
            crate::inspector_panel::Tab::Clip
        );
        // Keep the test checking the same generation used by the canvas view.
        let _ = grid::view(
            app.project(),
            &app.snapshot,
            grid::ViewState {
                theme: app.theme,
                ghost: None,
                owner: None,
                cell: None,
                selected: None,
                selected_clips: Vec::new(),
                selected_scene: None,
                selected_scenes: &[],
                selected_tracks: &[],
                shift_down: false,
                scene_stop: Vec::new(),
                blink_on: true,
                moved: Default::default(),
                revision: app.project_revision(),
            },
            &app.grid_layout,
        );
    }
}
