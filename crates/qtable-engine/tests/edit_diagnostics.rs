//! Structural timing ends after the scheduler's entire command handler.
use qtable_engine::{
    edit::ProjectEdit,
    engine::{Command, Engine},
    model::*,
    scheduler::SchedulerEvent,
};
use std::time::{Duration, Instant};

#[test]
fn structural_edit_reports_scheduler_completion() {
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "before", 0));
    let mut engine = Engine::with_grid_lead(project, Duration::ZERO).unwrap();
    let submitted = Instant::now();
    engine
        .execute(Command::Edit(ProjectEdit::RenameTrack {
            track: TrackId(1),
            name: "after".into(),
        }))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let event = engine
            .scheduler_events()
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("missing structural completion");
        if let SchedulerEvent::ProjectApplied {
            started,
            completed,
            cpu,
        } = event
        {
            assert!(started >= submitted);
            assert!(completed >= started);
            assert!(Instant::now() >= completed);
            #[cfg(target_os = "macos")]
            assert!(cpu.is_some());
            let _ = cpu;
            break;
        }
    }
}
