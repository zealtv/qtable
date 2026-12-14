//! Human-readable transport status and scheduler errors.
use crate::parse::quantisation_label;
use qtable_engine::engine::{Engine, Snapshot, TrackSnapshot};
use qtable_engine::model::{Project, TICKS_PER_BEAT, TrackId};

pub(super) fn print_help() {
    println!(
        "Commands (case-insensitive; aliases in brackets):
  launch <track> <slot> (l)         Launch a clip, or press the slot's stop button if empty
  scene <scene>                     Launch a scene
  stop <track> (s)                  Stop one track
  stopgroup <group> (sg)            Stop every track in a group
  stop-all (stopall, sa)            Stop all clips
  start-transport (play)            Start the transport
  stop-transport (halt)             Stop the transport; a second one rewinds to 1.1.1
  tempo <bpm>                       Set the tempo
  signature <n>/<d>                 Set the time signature
  quantisation <value> (quant)      Set global launch quantisation: none, 1bar, 2bars, 4bars,
                                    8bars, 1/2 1/4 1/8 1/16 1/32, with T for triplets
  follow-actions on|off (follow)    Turn follow actions on or off
  status                            Show transport, tracks and routes (a blank line does too)
  help (h, ?)                       Show this help
  quit (q, exit)                    Leave; end of input does the same
Tracks, groups and scenes go by name or 1-based position; names match without regard to case.
Slots start at 1."
    );
}

pub(super) fn print_status(snapshot: &Snapshot, project: &Project) {
    // The transport's meter, so bars count on through a signature a launched scene changed.
    let (bar, in_bar) = snapshot.meter.bar_at(snapshot.current_beat);
    let bar = bar + 1;
    let beat = in_bar.ticks() as f64
        / (TICKS_PER_BEAT as f64 * 4.0 / f64::from(snapshot.meter.signature.denominator()))
        + 1.0;
    println!(
        "Transport: {} | {:.2} BPM | {}.{:.2} | quant {}",
        if snapshot.playing {
            "playing"
        } else {
            "stopped"
        },
        snapshot.tempo_bpm,
        bar,
        beat,
        quantisation_label(snapshot.global_quantisation)
    );
    if let Some(failure) = &snapshot.status.scheduler_failure {
        println!("Scheduler FAILED: {failure}");
    }
    if let Some(error) = &snapshot.status.last_error {
        println!(
            "Scheduler errors: {} (last: {error})",
            snapshot.status.error_count
        );
    }
    if let Some(warning) = &snapshot.status.last_warning {
        println!("Output warning: {warning}");
    }
    for (id, throughput) in &snapshot.output_throughput {
        if let Some(output) = project.destination(*id) {
            let name = project
                .outputs
                .iter()
                .position(|track| track.id == *id)
                .map_or_else(
                    || output.name.clone(),
                    |position| format!("{} {}", output_letter(position), output.name),
                );
            println!("{}", throughput_line(&name, throughput));
        }
    }
    for item in &snapshot.unresolved_outputs {
        let name = project
            .outputs
            .iter()
            .find(|d| d.id == item.id)
            .map_or("?", |d| d.name.as_str());
        println!("Output {name} unresolved: {}", item.reason);
    }
    if let Some(id) = snapshot.last_triggered_scene
        && let Some((row, scene)) = project.scenes.iter().enumerate().find(|(_, s)| s.id == id)
    {
        println!("Last triggered scene: {} (row {})", scene.name, row + 1);
    }
    for state in &snapshot.tracks {
        if let Some(line) = track_line(snapshot, project, state) {
            println!("{line}");
        }
    }
}

/// A clip as the status line names it: its label, so a clip typed into a slot reads as its
/// message, or `?` when the slot holds none.
fn clip_label(project: &Project, track: TrackId, slot: usize) -> String {
    project
        .clip(track, slot)
        .map_or_else(|| "?".to_owned(), |clip| clip.label().into_owned())
}

/// One track's status line: what plays or waits to, then its route.
fn track_line(snapshot: &Snapshot, project: &Project, state: &TrackSnapshot) -> Option<String> {
    let track = project.track(state.id)?;
    let mut activity = if let Some(slot) = state.playing_slot {
        let name = clip_label(project, track.id, slot);
        format!(
            "{name} (slot {}, {:.2} beats)",
            slot + 1,
            state.play_position_beats.unwrap_or(0.0)
        )
    } else {
        "—".to_owned()
    };
    if let Some(triggered) = &state.triggered {
        let name = clip_label(project, track.id, triggered.slot);
        activity.push_str(&format!(
            " | triggered: {name} (slot {}, at beat {:.3})",
            triggered.slot + 1,
            triggered.launch_beat.ticks() as f64 / TICKS_PER_BEAT as f64
        ));
    }
    if let Some((_, beat)) = snapshot
        .pending_stops
        .iter()
        .find(|(id, _)| *id == track.id)
    {
        activity.push_str(&format!(
            " | stopping at beat {:.3}",
            beat.ticks() as f64 / TICKS_PER_BEAT as f64
        ));
    }
    let route = project
        .routed_outputs(track.id)
        .map(|o| {
            format!(
                "{}{}",
                o.name,
                if o.mixer.active { "" } else { " (disabled)" }
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let route = if route.is_empty() {
        "empty (sends nothing)"
    } else {
        &route
    };
    Some(format!("{}: {} | route: {}", track.name, activity, route))
}

/// Print scheduler errors that arrived since the last call.
pub(super) fn report_new_errors(engine: &Engine, seen: &mut u64) {
    engine.poll_events();
    let status = engine.snapshot().status;
    let new = status.error_count.saturating_sub(*seen) as usize;
    let skipped = new.saturating_sub(status.recent_errors.len());
    if skipped > 0 {
        eprintln!("scheduler: {skipped} earlier errors not shown");
    }
    let from = status.recent_errors.len().saturating_sub(new);
    for error in &status.recent_errors[from..] {
        eprintln!("scheduler: {error}");
    }
    *seen = status.error_count;
}

fn output_letter(mut position: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push((b'A' + (position % 26) as u8) as char);
        if position < 26 {
            break;
        }
        position = position / 26 - 1;
    }
    letters.into_iter().rev().collect()
}

fn throughput_line(name: &str, value: &qtable_engine::scheduler::Throughput) -> String {
    format!(
        "{name}  {} msg/s  {} pkt/s  {:.1} kB/s  merged {}/s  deferred {}/s  skipped {}/s  oversize {}/s  frame late {}/s{}",
        value.messages,
        value.packets,
        value.bytes as f64 / 1000.0,
        value.merged,
        value.deferred,
        value.skipped,
        value.oversize,
        value.frames_late,
        if value.deferring { " (deferring)" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use qtable_engine::scheduler::Throughput;

    #[test]
    fn output_status_includes_rates_and_budget_wait_state() {
        assert_eq!(output_letter(0), "A");
        assert_eq!(output_letter(26), "AA");
        let value = Throughput {
            messages: 600,
            packets: 30,
            bytes: 21400,
            merged: 1204,
            deferred: 112,
            deferring: true,
            ..Throughput::default()
        };
        assert_eq!(
            throughput_line("B bopOS", &value),
            "B bopOS  600 msg/s  30 pkt/s  21.4 kB/s  merged 1204/s  deferred 112/s  skipped 0/s  oversize 0/s  frame late 0/s (deferring)"
        );
        assert!(!throughput_line("Main", &Throughput::default()).contains("deferring"));
    }

    /// A clip typed into an empty slot has no name and reads as its message: the status line
    /// names a playing or waiting clip by that message, not by an empty name.
    #[test]
    fn a_typed_clip_shows_its_message_in_the_status_line() {
        use qtable_engine::edit::ProjectEdit;
        use qtable_engine::engine::{Command, Engine, TriggeredSlot};
        use qtable_engine::model::BeatTime;
        let mut engine = Engine::new(Project::default()).expect("engine starts");
        let mut edit = |edit| engine.execute(Command::Edit(edit)).expect("edit applies");
        edit(ProjectEdit::AddTrack {
            name: "Cues".into(),
        });
        edit(ProjectEdit::AddScene {
            at: 0,
            name: "Scene".into(),
        });
        let track = engine.project().tracks[0].id;
        engine
            .execute(Command::Edit(ProjectEdit::CreateMessageClip {
                track,
                slot: 0,
                text: "/trig/gain 0 1 2000".into(),
            }))
            .expect("message clip is made");
        assert_eq!(engine.project().clip(track, 0).unwrap().name, "");

        let mut snapshot = engine.snapshot();
        let state = snapshot
            .tracks
            .iter_mut()
            .find(|state| state.id == track)
            .expect("track state");
        state.playing_slot = Some(0);
        state.triggered = Some(TriggeredSlot {
            slot: 0,
            launch_beat: BeatTime::ZERO,
        });
        let state = state.clone();
        let line = track_line(&snapshot, engine.project(), &state).expect("a line");
        assert!(
            line.starts_with("Cues: /trig/gain 0 1 2000 (slot 1,"),
            "playing clip reads as its message: {line}"
        );
        assert!(
            line.contains("| triggered: /trig/gain 0 1 2000 (slot 1,"),
            "triggered clip too: {line}"
        );
    }
}
