//! The Mixer row: the meter's box across the top of the cell, and under it the numbered
//! Activator and Solo as one row of two equal switches (a design choice of 2026-12-01; Live
//! stacks its switches beside a tall meter). Every strip kind has the same box in the same place.
//! Group tracks share the control layout and alone show the half-coloured Solo. A narrow column
//! keeps all three (they never leave): the meter and switches narrow to it, and below the width
//! that holds the switches side by side, Solo stacks under the Activator, as Live stacks them at
//! a track's least width (a Live 12 check, 2026-12-16).
use crate::app::App;
use crate::control::meter::{BOX_HEIGHT, BOX_WIDTH, Marks, MeterState};
use crate::control::meter_bands::BandMark;
use crate::control::meter_score::Score;
use crate::control::{Lit, Meter, SizeRole, Solo, Toggle};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId};
use crate::grid::narrow::{Fit, Part};
use crate::grid::{COLUMN_W, Row};
use crate::info::Id;
use crate::messages::{Message, OutputMessage};
#[cfg(any(test, feature = "dev-hooks"))]
use crate::meter_flow::Flow;
use crate::meter_state;
use crate::style::detail;
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::{Space, column, container, row};
use iced::{Element, Length};
use qtable_engine::model::{ControlRef, SoloLook, TrackId};

/// Activator and Solo: one toggle row, as two equal columns.
const SWITCH_W: f32 = detail::STRIP_SWITCH_WIDTH;
const SWITCH_H: f32 = detail::CONTROL_HEIGHT;
/// Between the two switches, and between their row and the meter above it.
const SWITCH_GAP: f32 = detail::CONTROL_GAP;
/// The cell inside its inset.
const INNER_W: f32 = COLUMN_W - 2.0 * detail::STRIP_INSET;
const INNER_H: f32 = Row::Mixer.content_height() - 2.0 * detail::STRIP_INSET;

// The meter's box spans the strip, the switches halve it, and box, gap and switch row fill the
// row's height exactly: change a size and this stops compiling until the others follow.
const _: () = {
    assert!(BOX_WIDTH == INNER_W);
    assert!(2.0 * SWITCH_W + SWITCH_GAP == INNER_W);
    assert!(BOX_HEIGHT + SWITCH_GAP + SWITCH_H == INNER_H);
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum MixerMessage {
    Activator(TrackId),
    Solo(TrackId),
    OutputSolo(TrackId),
    /// S: solo the selected tracks.
    SoloSelected,
    /// F1–F8: toggle the Activator of the track at this position.
    ToggleActivatorAt(usize),
    /// A click on the strip's meter: clear its dropped mark.
    ClearMeter(TrackId),
    /// A right-click on the strip's meter: open its popup, on the address band under the
    /// pointer (the nth, left to right) when the meter draws bands.
    MeterPopup(TrackId, Option<usize>),
}

/// Live's mixer keys (manual, Keyboard Shortcuts): S solos the selected tracks and F1–F8
/// toggle the first eight tracks' Activators. Only keys no text field took.
pub(crate) fn key(
    key: &Key,
    modifiers: Modifiers,
    repeat: bool,
    ignored: bool,
) -> Option<MixerMessage> {
    if repeat || !ignored || modifiers != Modifiers::NONE {
        return None;
    }
    let function = [
        Named::F1,
        Named::F2,
        Named::F3,
        Named::F4,
        Named::F5,
        Named::F6,
        Named::F7,
        Named::F8,
    ];
    match key.as_ref() {
        Key::Character("s" | "S") => Some(MixerMessage::SoloSelected),
        Key::Named(named) => function
            .iter()
            .position(|f| *f == named)
            .map(MixerMessage::ToggleActivatorAt),
        _ => None,
    }
}

/// Every strip has a meter that lights on OSC activity. Tracks, groups and outputs also have
/// Activator and Solo switches; Main has neither mute nor solo.
pub(crate) fn mixer(app: &App, strip: TrackId, fit: Fit) -> Element<'_, Message> {
    let project = app.project();
    let Some(facts) = project.track_facts(strip) else {
        return Space::new().into();
    };
    let snapshot = &app.snapshot;
    let caption = if facts.capabilities.destination {
        output_caption(project, strip)
    } else {
        facts.number.unwrap_or_default().to_string()
    };
    let size = Sizes::of(fit);
    let switches = facts.capabilities.switched.then(|| {
        let activator = switch(app, strip, caption, facts.mixer.active, size.switch);
        let solo = solo(app, strip, facts.solo_look, size.switch);
        if size.beside {
            row![activator, solo].spacing(SWITCH_GAP).into()
        } else {
            column![activator, solo].spacing(SWITCH_GAP).into()
        }
    });
    let state = meter_state::state(
        project,
        &meter_state::Reports::of(snapshot),
        &app.meter_cleared,
        strip,
    );
    controls_cell(app, switches, face(app, strip), state, strip, size)
}

/// The Mixer's sizes in a column: the meter and switches span its width up to the default's,
/// and stacking the switches gives their second row's height from the meter.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sizes {
    beside: bool,
    inner: f32,
    meter: f32,
    switch: f32,
}

impl Sizes {
    fn of(fit: Fit) -> Self {
        let inner = (fit.width().min(COLUMN_W) - 2.0 * detail::STRIP_INSET).max(0.0);
        let beside = fit.shows(Part::SoloBeside);
        Self {
            beside,
            inner,
            meter: if beside {
                BOX_HEIGHT
            } else {
                BOX_HEIGHT - SWITCH_H - SWITCH_GAP
            },
            switch: if beside {
                (inner - SWITCH_GAP) / 2.0
            } else {
                inner
            },
        }
    }

    /// The height the switches take under the meter.
    fn switches(self) -> f32 {
        if self.beside {
            SWITCH_H
        } else {
            2.0 * SWITCH_H + SWITCH_GAP
        }
    }
}

/// What the strip's meter draws: the marks its flow has reached (`meter_flow`), and, on Outputs
/// and Main while their Budget is on, the budget as a tick on the same scale.
fn strip_marks(app: &App, strip: TrackId) -> Marks {
    let budget = app
        .project()
        .destination(strip)
        .and_then(|track| track.output_stage())
        .and_then(|stage| stage.budget())
        .map(|budget| budget as f32);
    Marks {
        budget,
        ..app.meter_flows.marks(strip)
    }
}

/// The face the Settings choice gives the strip's meter: the bands of its addresses, Score
/// of its last 2 s, or Peak and flow's marks. Every meter takes the choice at once.
fn face(app: &App, strip: TrackId) -> Face {
    Face {
        marks: strip_marks(app, strip),
        bands: app
            .meters_draw_bands()
            .then(|| app.meter_bands.marks(strip)),
        score: app
            .meters_draw_score()
            .then(|| app.meter_scores.score(strip)),
    }
}

/// What a strip's meter draws: Peak and flow's marks, or, when the meters draw address bands or
/// Score (the Settings choice), the strip's bands or its Score.
struct Face {
    marks: Marks,
    bands: Option<Vec<BandMark>>,
    score: Option<Score>,
}

/// The meter's box on top, the same on every strip, and the row of switches under it. A strip
/// with no switches (Main) leaves that row empty, so every meter keeps one size and one baseline.
fn controls_cell<'a>(
    app: &'a App,
    switches: Option<Element<'a, Message>>,
    face: Face,
    state: MeterState,
    strip: TrackId,
    size: Sizes,
) -> Element<'a, Message> {
    let controls = column![
        meter(app, strip, face, state, size),
        switches.unwrap_or_else(|| Space::new().height(size.switches()).into()),
    ]
    .spacing(SWITCH_GAP)
    .width(size.inner);
    container(controls)
        .padding(detail::STRIP_INSET)
        .center_x(Length::Fill)
        .into()
}

/// The meter: a box, the same on every strip. A click clears its dropped mark, so it answers
/// that only while one is latched, and a right-click opens its popup (`meter_popup`); it never
/// takes keyboard focus: the mark is there to look at, and the Monitor is where to find what
/// dropped.
fn meter(
    app: &App,
    strip: TrackId,
    face: Face,
    state: MeterState,
    size: Sizes,
) -> Element<'_, Message> {
    app.controls().pointer_canvas(
        Control::new(
            ControlId::action(View::Mixer, "meter", ControlOwner::Track(strip)),
            Id::StripMeter,
            match (face.score, face.bands) {
                (Some(score), _) => Meter::score(&app.theme, score, state),
                (None, Some(bands)) => Meter::bands(&app.theme, bands, state),
                (None, None) => Meter::new(&app.theme, face.marks, state),
            },
        )
        .role(SizeRole::Fixed {
            width: size.inner,
            height: size.meter,
        })
        .enabled(app.meter_cleared.latched(&app.snapshot.meters, strip)),
        Message::Mixer(MixerMessage::ClearMeter(strip)),
        move |band| Message::Mixer(MixerMessage::MeterPopup(strip, band)),
    )
}

/// Unattended screenshots can hold illustrative traffic on the meters (`QTABLE_CAPTURE_METER`),
/// a different pattern on each strip, run through the real ballistics, without playing the set:
/// streams, separate hits and a quiet one in turn. Not measured traffic.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn capture(app: &mut App) {
    if states_scene().is_some() {
        capture_states(app);
        return;
    }
    if let Some(scene) = crate::meter_bands::capture::scene() {
        crate::meter_bands::capture::hold(app, &scene);
        return;
    }
    if let Some(scene) = crate::meter_score::capture::scene() {
        crate::meter_score::capture::hold(app, &scene);
        return;
    }
    if std::env::var_os("QTABLE_CAPTURE_METER").is_none() {
        return;
    }
    use crate::meter_flow::Pattern::{Hits, Stream};
    const DEMO: [Option<crate::meter_flow::Pattern>; 8] = [
        Some(Stream(100.0)),
        Some(Hits(2.0)),
        Some(Stream(30.0)),
        Some(Hits(5.0)),
        Some(Stream(8.0)),
        None,
        Some(Stream(300.0)),
        Some(Hits(1.0)),
    ];
    let project = app.project();
    let strips: Vec<TrackId> = project
        .tracks
        .iter()
        .map(|track| track.id)
        .chain(project.outputs.iter().map(|output| output.id))
        .chain(std::iter::once(project.main.id))
        .collect();
    for (index, strip) in strips.into_iter().enumerate() {
        let flow = DEMO[index % DEMO.len()].map_or_else(Flow::default, Flow::simulated);
        app.meter_flows.hold(strip, flow);
    }
}

/// What `QTABLE_CAPTURE_METER_STATES` asks for, if set: `tracks`, `groups`, `outputs` or
/// `new-group` (a group made on a Main with no host, `new-group-hosted` with one), and for the
/// `outputs` scene `:main=<state>` after it to set Main's own state.
#[cfg(any(test, feature = "dev-hooks"))]
fn states_scene() -> Option<(String, Option<String>)> {
    let value = std::env::var("QTABLE_CAPTURE_METER_STATES").ok()?;
    let (scene, main) = match value.split_once(":main=") {
        Some((scene, main)) => (scene, Some(main.to_owned())),
        None => (value.as_str(), None),
    };
    Some((scene.to_owned(), main))
}

#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn capture_wants_states_fixture() -> bool {
    states_scene().is_some()
}

/// The six states a strip is named for in a states capture, in the order the captures show them.
#[cfg(any(test, feature = "dev-hooks"))]
const STATE_NAMES: [&str; 6] = [
    "Sending",
    "Quiet",
    "Nowhere",
    "Over budget",
    "Dropped",
    "Off",
];

/// A set for the states captures, built with the ordinary edits so routes, groups and the
/// default for a new group are the model's own. A strip's name says which state it is in
/// (`capture_states` then holds the engine's side of it).
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn states_fixture() -> qtable_engine::model::Project {
    match states_scene() {
        Some((scene, main)) => states_project(&scene, main.as_deref()),
        None => crate::files::new_project(),
    }
}

#[cfg(any(test, feature = "dev-hooks"))]
fn states_project(scene: &str, main_state: Option<&str>) -> qtable_engine::model::Project {
    use qtable_engine::edit::{self, ProjectEdit};
    use qtable_engine::model::Route;
    let mut project = crate::files::new_project();
    project.tracks.clear();
    let main = project.main.id;
    let apply = |project: &mut qtable_engine::model::Project, edit: ProjectEdit| {
        edit::apply(project, edit).expect("a fixture edit applies");
    };
    let output = |project: &mut qtable_engine::model::Project, name: &str, port: u16| {
        apply(
            project,
            ProjectEdit::AddOutput {
                name: name.into(),
                host: "127.0.0.1".into(),
                port,
            },
        );
        project.outputs.last().expect("the output just added").id
    };
    // The Outputs that carry traffic have a Budget of 60 a second, so their meters show its tick.
    let budget = |project: &mut qtable_engine::model::Project, id: TrackId| {
        if let Some(output) = project
            .outputs
            .iter_mut()
            .find(|output| output.id == id)
            .and_then(|output| output.output.as_mut())
        {
            output.stage.budget_on = true;
            output.stage.budget = 60;
        }
    };
    let track = |project: &mut qtable_engine::model::Project, name: &str| {
        apply(project, ProjectEdit::AddTrack { name: name.into() });
        project.tracks.last().expect("the track just added").id
    };
    match scene {
        "new-group" | "new-group-hosted" => {
            // As observed on a 2026-11-07 hand trial: group a track on a set whose Main has no host.
            let pulse = track(&mut project, "Pulse");
            track(&mut project, "Bass");
            apply(
                &mut project,
                ProjectEdit::CreateGroup {
                    tracks: vec![pulse],
                },
            );
            if scene == "new-group" {
                project.main.output = None;
            }
        }
        "outputs" => {
            // Outputs always have a host (the model refuses one without), so "Nowhere" is an
            // Output whose address doesn't resolve: `hold_states` reports it so.
            let sending = output(&mut project, STATE_NAMES[0], 9001);
            output(&mut project, STATE_NAMES[1], 9002);
            output(&mut project, STATE_NAMES[2], 9003);
            let over = output(&mut project, STATE_NAMES[3], 9004);
            output(&mut project, STATE_NAMES[4], 9005);
            let off = output(&mut project, STATE_NAMES[5], 9006);
            budget(&mut project, sending);
            budget(&mut project, over);
            apply(
                &mut project,
                ProjectEdit::SetActive {
                    strips: vec![off],
                    active: false,
                },
            );
            if main_state == Some("nowhere") {
                project.main.output = None;
            }
            let feeder = track(&mut project, "Feeds Sending");
            apply(
                &mut project,
                ProjectEdit::SetTrackRoutes {
                    routes: vec![(feeder, Route::single(sending))],
                },
            );
        }
        scene => {
            // `tracks` and `groups`: one strip per state. Each routes to what gives it its
            // state: a plain Output, one that defers, or a Main with no host (the case met
            // in a 2026-11-07 hand trial), which also leaves Main itself grey.
            let plain = output(&mut project, "Plain", 9001);
            let over = output(&mut project, "Defers", 9002);
            budget(&mut project, plain);
            budget(&mut project, over);
            project.main.output = None;
            let nowhere = main;
            let grouped = scene == "groups";
            let mut routes = Vec::new();
            for name in STATE_NAMES {
                let to = match name {
                    "Nowhere" => nowhere,
                    "Over budget" => over,
                    _ => plain,
                };
                let strip = if grouped {
                    let member = track(&mut project, &format!("{name} member"));
                    apply(
                        &mut project,
                        ProjectEdit::CreateGroup {
                            tracks: vec![member],
                        },
                    );
                    let group = project
                        .tracks
                        .iter()
                        .find(|t| t.is_group() && t.name.starts_with("Group"))
                        .map(|t| t.id)
                        .expect("the group just made");
                    apply(
                        &mut project,
                        ProjectEdit::RenameTrack {
                            track: group,
                            name: name.into(),
                        },
                    );
                    apply(
                        &mut project,
                        ProjectEdit::SetGroupFolded {
                            group,
                            folded: true,
                        },
                    );
                    group
                } else {
                    let strip = track(&mut project, name);
                    apply(
                        &mut project,
                        ProjectEdit::RenameTrack {
                            track: strip,
                            name: name.into(),
                        },
                    );
                    strip
                };
                routes.push((strip, Route::single(to)));
                if name == "Off" {
                    apply(
                        &mut project,
                        ProjectEdit::SetActive {
                            strips: vec![strip],
                            active: false,
                        },
                    );
                }
            }
            apply(&mut project, ProjectEdit::SetTrackRoutes { routes });
        }
    }
    project
}

/// The engine's side of a states capture, held every tick like the other capture hooks: traffic
/// on the strips that would be sending, Output "Over budget" deferring and a dropped
/// count on whatever is named for it. Illustrative, not measured traffic.
#[cfg(any(test, feature = "dev-hooks"))]
fn capture_states(app: &mut App) {
    if let Some((scene, main_state)) = states_scene() {
        hold_states(app, &scene, main_state.as_deref());
    }
}

#[cfg(any(test, feature = "dev-hooks"))]
fn hold_states(app: &mut App, scene: &str, main_state: Option<&str>) {
    use qtable_engine::meter::StripMeter;
    use qtable_engine::scheduler::Throughput;
    let project = app.project();
    let name = |id: TrackId| {
        project
            .track(id)
            .or_else(|| project.destination(id))
            .map(|t| t.name.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    use crate::meter_flow::Pattern::{Hits, Stream};
    let pattern_of = |name: &str| match name {
        "Sending" | "Feeds Sending" => Some(Stream(40.0)),
        "Over budget" => Some(Stream(90.0)),
        "Dropped" => Some(Hits(3.0)),
        _ => None,
    };
    let strip_name = |name: &str| name.trim_end_matches(" member").to_owned();
    let main = project.main.id;
    let hosted_group = scene == "new-group-hosted";
    let mut held = Vec::new();
    let mut dropped = Vec::new();
    let mut deferring = Vec::new();
    for track in &project.tracks {
        let label = strip_name(&name(track.id));
        let pattern = if hosted_group && track.name == "Pulse" {
            Some(Stream(40.0))
        } else {
            pattern_of(&label)
        };
        held.push((track.id, pattern));
        if label == "Dropped" {
            dropped.push(track.id);
        }
    }
    for output in project.outputs.iter() {
        let label = output.name.as_str();
        let pattern = match label {
            "Defers" => Some(Stream(90.0)),
            "Plain" => Some(Stream(55.0)),
            _ => pattern_of(label),
        };
        held.push((output.id, pattern));
        if label == "Dropped" {
            dropped.push(output.id);
        }
        if label == "Over budget" || label == "Defers" {
            deferring.push(output.id);
        }
    }
    // Main: its level and marks follow what the capture asked of it.
    let state = main_state.unwrap_or("sending");
    let main_pattern = if project.main.destination().is_none() {
        // Nothing reaches a Main with no host.
        None
    } else if hosted_group || matches!(state, "sending" | "over" | "dropped") {
        Some(Stream(40.0))
    } else {
        None
    };
    held.push((main, main_pattern));
    if state == "over" {
        deferring.push(main);
    }
    if state == "dropped" {
        dropped.push(main);
    }
    let strips = dropped
        .iter()
        .map(|id| StripMeter {
            strip: *id,
            events: 0,
            parameters: 0,
            recent: 0,
            recent_events: 0,
            last_send: None,
            dropped: 3,
            last_dropped: Some(std::time::Instant::now()),
            bands: Vec::new(),
            other: None,
            marks: Vec::new(),
        })
        .collect();
    let bands = crate::meter_bands::capture::scene().is_some();
    let score = crate::meter_score::capture::scene().is_some();
    for (strip, pattern) in held {
        app.meter_flows
            .hold(strip, pattern.map_or_else(Flow::default, Flow::simulated));
        if bands {
            app.meter_bands
                .hold(strip, crate::meter_bands::capture::from_pattern(pattern));
        }
        if score {
            app.meter_scores.hold(
                strip,
                crate::meter_score::capture::from_pattern(strip, pattern),
            );
        }
    }
    app.snapshot.output_throughput = deferring
        .into_iter()
        .map(|id| {
            (
                id,
                Throughput {
                    messages: 90,
                    deferring: true,
                    ..Throughput::default()
                },
            )
        })
        .collect();
    app.snapshot.meters.strips = strips;
    // In the outputs scene the Output named "Nowhere" has an address that doesn't resolve.
    app.snapshot.unresolved_outputs = if scene == "outputs" {
        app.project()
            .outputs
            .iter()
            .filter(|o| o.name == "Nowhere")
            .map(|o| qtable_engine::resolver::UnresolvedOutput {
                id: o.id,
                reason: "no such host".into(),
            })
            .collect()
    } else {
        Vec::new()
    };
}

fn is_group(app: &App, strip: TrackId) -> bool {
    app.project()
        .track_capabilities(strip)
        .is_some_and(|c| c.foldable)
}

fn is_output(app: &App, strip: TrackId) -> bool {
    app.project()
        .track_capabilities(strip)
        .is_some_and(|c| c.destination)
}

/// Live's Track Activator: lit orange with the track number (or the output's positional letter) while the
/// track plays out, grey when it is muted.
fn switch(
    app: &App,
    strip: TrackId,
    caption: String,
    active: bool,
    width: f32,
) -> Element<'_, Message> {
    let (message, help) = if is_output(app, strip) {
        (
            Message::Outputs(OutputMessage::ToggleOutputEnabled(strip)),
            Id::OutputEnable,
        )
    } else {
        (
            Message::Mixer(MixerMessage::Activator(strip)),
            if is_group(app, strip) {
                Id::GroupActivator
            } else {
                Id::TrackActivator
            },
        )
    };
    app.controls().toggle(
        Control::new(
            ControlId::action(View::Mixer, "activator", ControlOwner::Track(strip)),
            help,
            Toggle { label: caption },
        )
        .drives(ControlRef::TrackActivator(strip))
        .role(SizeRole::Fixed {
            width,
            height: SWITCH_H,
        })
        .lit(active),
        message,
    )
}

/// Solo, drawn so a group with only some soloed members can show Live's half-coloured
/// button (manual 18.3).
fn solo(app: &App, strip: TrackId, look: SoloLook, width: f32) -> Element<'_, Message> {
    let (message, help) = if is_output(app, strip) {
        (
            Message::Mixer(MixerMessage::OutputSolo(strip)),
            Id::OutputSolo,
        )
    } else {
        (
            Message::Mixer(MixerMessage::Solo(strip)),
            if is_group(app, strip) {
                Id::GroupSolo
            } else {
                Id::TrackSolo
            },
        )
    };
    let lit = match look {
        SoloLook::On => Lit::On,
        SoloLook::Partial => Lit::Partial,
        SoloLook::Off => Lit::Off,
    };
    app.controls().canvas(
        Control::new(
            ControlId::action(View::Mixer, "solo", ControlOwner::Track(strip)),
            help,
            Solo,
        )
        .drives(ControlRef::TrackSolo(strip))
        .role(SizeRole::Fixed {
            width,
            height: SWITCH_H,
        })
        .lit_as(lit),
        Some(message),
    )
}

fn output_caption(project: &qtable_engine::model::Project, output: TrackId) -> String {
    project
        .outputs
        .iter()
        .position(|track| track.id == output)
        .map(output_letter)
        .unwrap_or_default()
}

/// A return-style caption derived from the zero-based position in the outputs region.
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

#[cfg(test)]
mod frame_cost;
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_strip_kind_draws_the_marks_of_its_own_flow() {
        use crate::meter_flow::{Flow, Pattern};
        let (mut app, strips) = four_kinds();
        let [track, group, output, main] = strips;
        app.meter_flows
            .hold(track, Flow::simulated(Pattern::Stream(100.0)));
        app.meter_flows
            .hold(group, Flow::simulated(Pattern::Hits(2.0)));
        app.meter_flows
            .hold(output, Flow::simulated(Pattern::Stream(8.0)));
        let stream = strip_marks(&app, track);
        let hits = strip_marks(&app, group);
        assert!(stream.flow > 0.7, "{stream:?}");
        assert!(hits.column > hits.flow, "hits over a short bar: {hits:?}");
        assert!(strip_marks(&app, output).flow > 0.3);
        assert_eq!(
            strip_marks(&app, main),
            Marks::default(),
            "Main has not sent"
        );
        assert!(stream.flow != hits.flow, "strips don't share a reading");
    }

    #[test]
    fn the_settings_choice_gives_every_strip_one_kind_of_face_at_once() {
        use crate::control::meter_bands::BandKind;
        use crate::meter_bands::Held;
        use crate::meter_flow::Pattern;
        use crate::meter_setting::MeterChoice;
        use qtable_engine::sent::MessageKind;
        let (mut app, strips) = four_kinds();
        for strip in strips {
            assert!(
                face(&app, strip).bands.is_none(),
                "Peak and flow by default"
            );
        }
        // Each strip holds its own addresses; none of this is drawn until the choice says so.
        for (index, strip) in strips.into_iter().enumerate() {
            let held = (0..=index)
                .map(|n| Held {
                    address: format!("/s{index}/a{n}"),
                    other: false,
                    kind: MessageKind::Event,
                    pattern: Some(Pattern::Hits(2.0)),
                    age: 1.0,
                    sent: None,
                })
                .collect();
            app.meter_bands.hold(strip, held);
        }
        let _ = app.remote.set_meter(MeterChoice::AddressBands);
        for (index, strip) in strips.into_iter().enumerate() {
            let bands = face(&app, strip).bands.expect("address bands");
            assert_eq!(bands.len(), index + 1, "each strip draws its own addresses");
            assert!(bands.iter().all(|band| band.kind == BandKind::Event));
        }
        // And back: the same strips draw Peak and flow again.
        let _ = app.remote.set_meter(MeterChoice::PeakFlow);
        for strip in strips {
            assert!(face(&app, strip).bands.is_none());
        }
    }

    #[test]
    fn the_settings_choice_can_give_every_strip_a_score_of_its_own_addresses() {
        use crate::control::meter_score::{Form, Lane};
        use crate::meter_setting::MeterChoice;
        let (mut app, strips) = four_kinds();
        for (index, strip) in strips.into_iter().enumerate() {
            let lane = Lane {
                form: Form::Number,
                sends: Vec::new(),
                before: None,
            };
            let score = Score {
                now: 0.0,
                lanes: vec![lane; index + 1].into(),
                word: None,
            };
            app.meter_scores.hold(strip, score);
            assert!(
                face(&app, strip).score.is_none(),
                "Peak and flow by default"
            );
        }
        let _ = app.remote.set_meter(MeterChoice::RasterScope);
        for (index, strip) in strips.into_iter().enumerate() {
            let face = face(&app, strip);
            let score = face.score.expect("a Score");
            assert_eq!(score.lanes.len(), index + 1, "each strip draws its own");
            assert!(face.bands.is_none(), "one kind at a time");
        }
        let _ = app.remote.set_meter(MeterChoice::AddressBands);
        for strip in strips {
            assert!(face(&app, strip).score.is_none());
        }
    }

    #[test]
    fn a_strip_that_has_sent_nothing_draws_an_empty_score_in_the_same_box() {
        use crate::meter_setting::MeterChoice;
        let (mut app, strips) = four_kinds();
        let _ = app.remote.set_meter(MeterChoice::RasterScope);
        for strip in strips {
            let score = face(&app, strip).score.expect("a Score");
            assert!(score.lanes.is_empty());
            assert_eq!(
                rectangles(&app, strip)
                    .iter()
                    .filter(|r| **r == meter_box())
                    .count(),
                1,
                "the box is the same size on every strip and every kind"
            );
        }
    }

    #[test]
    fn a_strip_that_has_sent_nothing_draws_an_empty_box_of_bands() {
        use crate::meter_setting::MeterChoice;
        let (mut app, [track, ..]) = four_kinds();
        let _ = app.remote.set_meter(MeterChoice::AddressBands);
        assert_eq!(face(&app, track).bands, Some(Vec::new()));
    }

    #[test]
    fn each_strip_kind_builds_a_meter_that_lays_out_bands_in_its_box() {
        use crate::meter_bands::Held;
        use crate::meter_setting::MeterChoice;
        use qtable_engine::sent::MessageKind;
        let (mut app, strips) = four_kinds();
        let _ = app.remote.set_meter(MeterChoice::AddressBands);
        for strip in strips {
            let held = (0..17)
                .map(|n| Held {
                    address: format!("/a/{n:02}"),
                    other: n == 16,
                    kind: MessageKind::Parameter,
                    pattern: None,
                    age: 0.0,
                    sent: None,
                })
                .collect();
            app.meter_bands.hold(strip, held);
        }
        for strip in strips {
            assert_eq!(
                rectangles(&app, strip)
                    .iter()
                    .filter(|r| **r == meter_box())
                    .count(),
                1
            );
            let bands = face(&app, strip).bands.expect("bands");
            assert_eq!(
                bands.len(),
                17,
                "sixteen and other, in the same box on every kind"
            );
        }
    }

    #[test]
    fn only_an_output_or_main_with_its_budget_on_shows_a_budget_tick() {
        use qtable_engine::{engine::Engine, model::Project};
        let (app, strips) = four_kinds();
        for strip in strips {
            assert_eq!(strip_marks(&app, strip).budget, None, "off by default");
        }
        let mut project: Project = app.project().clone();
        let stage_of = |project: &mut Project, strip: TrackId| {
            let track = if strip == project.main.id {
                &mut project.main
            } else {
                project.outputs.iter_mut().find(|o| o.id == strip).unwrap()
            };
            let output = track.output.as_mut().expect("a destination");
            output.stage.budget_on = true;
            output.stage.budget = 60;
        };
        let [track, group, output, main] = strips;
        stage_of(&mut project, output);
        stage_of(&mut project, main);
        let app = App::new(Engine::new(project).unwrap(), "120".into(), None);
        assert_eq!(strip_marks(&app, output).budget, Some(60.0));
        assert_eq!(strip_marks(&app, main).budget, Some(60.0));
        assert_eq!(strip_marks(&app, track).budget, None, "a track has none");
        assert_eq!(strip_marks(&app, group).budget, None, "nor a Group");
    }

    #[test]
    fn a_budget_that_is_off_keeps_its_value_but_draws_no_tick() {
        use qtable_engine::{engine::Engine, model::Project};
        let (app, [_, _, output, _]) = four_kinds();
        let mut project: Project = app.project().clone();
        let stage = &mut project
            .outputs
            .iter_mut()
            .find(|o| o.id == output)
            .unwrap()
            .output
            .as_mut()
            .unwrap()
            .stage;
        stage.budget = 60;
        stage.budget_on = false;
        let app = App::new(Engine::new(project).unwrap(), "120".into(), None);
        assert_eq!(strip_marks(&app, output).budget, None);
    }

    /// A track in a group, the group, an output and Main: the four strip kinds.
    fn four_kinds() -> (App, [TrackId; 4]) {
        use qtable_engine::{
            engine::Engine,
            model::{Project, Track},
        };
        let mut project = Project::default();
        let mut member = Track::new(TrackId(1), "Track", 0);
        member.group = Some(TrackId(2));
        member.route = qtable_engine::model::Route::Group;
        project
            .tracks
            .push(Track::new_group(TrackId(2), "Group", 0));
        project.tracks.push(member);
        project
            .outputs
            .push(Track::new_output(TrackId(3), "Output", "127.0.0.1", 9001));
        let app = App::new(Engine::new(project).unwrap(), "120".into(), None);
        let main = app.project().main.id;
        (app, [TrackId(1), TrackId(2), TrackId(3), main])
    }

    /// The Mixer cell as the grid frames it: under its rule, in one Session column.
    fn cell(app: &App, strip: TrackId) -> Element<'_, Message> {
        crate::grid::band::framed(&app.theme, Row::Mixer, mixer(app, strip, Fit::ALL))
    }

    const CELL: iced::Size = iced::Size::new(COLUMN_W, Row::Mixer.height());
    /// The rule above the row's content.
    const TOP: f32 = Row::Mixer.height() - Row::Mixer.content_height();

    fn meter_box() -> iced::Rectangle {
        iced::Rectangle::new(
            iced::Point::new(detail::STRIP_INSET, TOP + detail::STRIP_INSET),
            iced::Size::new(BOX_WIDTH, BOX_HEIGHT),
        )
    }

    /// Activator on the left, Solo on the right, under the meter.
    fn switch_boxes() -> [iced::Rectangle; 2] {
        let y = TOP + detail::STRIP_INSET + BOX_HEIGHT + SWITCH_GAP;
        [0.0, SWITCH_W + SWITCH_GAP].map(|x| {
            iced::Rectangle::new(
                iced::Point::new(detail::STRIP_INSET + x, y),
                iced::Size::new(SWITCH_W, SWITCH_H),
            )
        })
    }

    /// Every distinct rectangle in the cell's layout.
    fn rectangles(app: &App, strip: TrackId) -> Vec<iced::Rectangle> {
        use iced::advanced::{Layout, layout, widget::Tree};
        fn collect(layout: Layout<'_>, found: &mut Vec<iced::Rectangle>) {
            if !found.contains(&layout.bounds()) {
                found.push(layout.bounds());
            }
            for child in layout.children() {
                collect(child, found);
            }
        }
        let renderer = crate::grid::test_renderer();
        let mut widget = cell(app, strip);
        let mut tree = Tree::new(&widget);
        let node = widget.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, CELL),
        );
        let mut found = Vec::new();
        collect(Layout::new(&node), &mut found);
        found
    }

    /// What a left click at `point` in the strip's cell does, apart from moving the focus.
    fn press(app: &App, strip: TrackId, point: iced::Point) -> Vec<Message> {
        click(app, strip, point, iced::mouse::Button::Left)
    }

    /// What pressing and releasing `button` at `point` in the strip's cell does.
    fn click(
        app: &App,
        strip: TrackId,
        point: iced::Point,
        button: iced::mouse::Button,
    ) -> Vec<Message> {
        use iced::advanced::{Layout, Shell, layout, widget::Tree};
        use iced::{Event, Rectangle, mouse};
        let renderer = crate::grid::test_renderer();
        let mut widget = cell(app, strip);
        let mut tree = Tree::new(&widget);
        let node = widget.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, CELL),
        );
        let mut messages = Vec::new();
        for button in [
            mouse::Event::ButtonPressed(button),
            mouse::Event::ButtonReleased(button),
        ] {
            // One shell per event, as the runtime has: a captured press must not mute the release.
            let mut shell = Shell::new(&mut messages);
            widget.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(button),
                Layout::new(&node),
                mouse::Cursor::Available(point),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &Rectangle::with_size(CELL),
            );
        }
        // A press also moves the focus outline; what matters here is what the switch does.
        messages.retain(|message| !matches!(message, Message::ControlFocused(_)));
        messages
    }

    #[test]
    fn the_meter_box_spans_the_strip_over_one_row_of_two_equal_switches() {
        assert_eq!((BOX_WIDTH, BOX_HEIGHT), (96.0, 72.0));
        assert_eq!((SWITCH_W, SWITCH_H, SWITCH_GAP), (46.0, 20.0, 4.0));
        // The Mixer row keeps its height and the column its width: the short window's hide
        // order and the grid's columns are sized against them.
        assert_eq!((COLUMN_W, Row::Mixer.height()), (104.0, 106.0));
        let meter = meter_box();
        let [activator, solo] = switch_boxes();
        // One left edge and one right edge down the cell, 4 px in, as the strip's fields have.
        assert_eq!(meter.x, detail::STRIP_INSET);
        assert_eq!(activator.x, meter.x);
        assert_eq!(solo.x + solo.width, meter.x + meter.width);
        assert_eq!(meter.x + meter.width, COLUMN_W - detail::STRIP_INSET);
        assert_eq!(activator.width, solo.width);
        assert_eq!(solo.x - (activator.x + activator.width), SWITCH_GAP);
        assert_eq!(activator.y - (meter.y + meter.height), SWITCH_GAP);
        // The switch row ends 4 px above the row's foot.
        assert_eq!(
            activator.y + activator.height,
            Row::Mixer.height() - detail::STRIP_INSET
        );
    }

    #[test]
    fn every_strip_kind_has_the_same_meter_box_and_only_switched_kinds_have_switches() {
        let (app, strips) = four_kinds();
        for strip in strips {
            let found = rectangles(&app, strip);
            assert!(
                found.contains(&meter_box()),
                "the meter's box on {strip:?}: {found:?}"
            );
            let switched = app.project().track_capabilities(strip).unwrap().switched;
            for (name, bounds) in ["Activator", "Solo"].into_iter().zip(switch_boxes()) {
                assert_eq!(
                    found.contains(&bounds),
                    switched,
                    "{name} on {strip:?}: {found:?}"
                );
            }
            // No control in the cell reaches outside the 4 px inset or the row.
            let top = TOP + detail::STRIP_INSET;
            for bounds in found.iter().filter(|b| b.y >= top && b.height > 0.0) {
                assert!(
                    bounds.x >= detail::STRIP_INSET
                        && bounds.x + bounds.width <= COLUMN_W - detail::STRIP_INSET
                        && bounds.y + bounds.height <= Row::Mixer.height() - detail::STRIP_INSET,
                    "{bounds:?} on {strip:?}"
                );
            }
        }
        let main = strips[3];
        assert!(!app.project().track_capabilities(main).unwrap().switched);
    }

    #[test]
    fn a_press_anywhere_on_a_switch_toggles_it_and_the_meter_and_gaps_take_none() {
        let (app, strips) = four_kinds();
        let [activator, solo] = switch_boxes();
        let meter = meter_box();
        // Each switch's corners, just inside, and its centre.
        let across = |bounds: iced::Rectangle| {
            [
                bounds.center(),
                iced::Point::new(bounds.x + 0.5, bounds.y + 0.5),
                iced::Point::new(
                    bounds.x + bounds.width - 0.5,
                    bounds.y + bounds.height - 0.5,
                ),
            ]
        };
        for strip in strips {
            let switched = app.project().track_capabilities(strip).unwrap().switched;
            let output = app.project().track_capabilities(strip).unwrap().destination;
            for point in across(activator) {
                let published = press(&app, strip, point);
                match (switched, output) {
                    (false, _) => assert!(published.is_empty(), "{strip:?}: {published:?}"),
                    (true, true) => assert!(
                        matches!(
                            published[..],
                            [Message::Outputs(OutputMessage::ToggleOutputEnabled(id))] if id == strip
                        ),
                        "{strip:?} at {point:?}: {published:?}"
                    ),
                    (true, false) => assert!(
                        matches!(
                            published[..],
                            [Message::Mixer(MixerMessage::Activator(id))] if id == strip
                        ),
                        "{strip:?} at {point:?}: {published:?}"
                    ),
                }
            }
            for point in across(solo) {
                let published = press(&app, strip, point);
                match (switched, output) {
                    (false, _) => assert!(published.is_empty(), "{strip:?}: {published:?}"),
                    (true, true) => assert!(
                        matches!(
                            published[..],
                            [Message::Mixer(MixerMessage::OutputSolo(id))] if id == strip
                        ),
                        "{strip:?} at {point:?}: {published:?}"
                    ),
                    (true, false) => assert!(
                        matches!(
                            published[..],
                            [Message::Mixer(MixerMessage::Solo(id))] if id == strip
                        ),
                        "{strip:?} at {point:?}: {published:?}"
                    ),
                }
            }
            // The meter is a readout; the gaps between and around the controls are dead.
            let quiet = [
                meter.center(),
                iced::Point::new(meter.x + 1.0, meter.y + meter.height - 1.0),
                iced::Point::new(
                    activator.x + activator.width + SWITCH_GAP / 2.0,
                    activator.center_y(),
                ),
                iced::Point::new(activator.center_x(), activator.y - SWITCH_GAP / 2.0),
                iced::Point::new(detail::STRIP_INSET / 2.0, activator.center_y()),
            ];
            for point in quiet {
                let published = press(&app, strip, point);
                assert!(
                    published.is_empty(),
                    "{strip:?} at {point:?}: {published:?}"
                );
            }
        }
    }

    /// The strip's meter as the engine reports it after `count` late drops, the last of them
    /// long ago (an hour, plus `count` ms): before any click in the test.
    fn dropped(app: &mut App, strip: TrackId, count: u64) {
        let long_ago = std::time::Instant::now() - std::time::Duration::from_secs(3600);
        dropped_at(
            app,
            strip,
            count,
            long_ago + std::time::Duration::from_millis(count),
        );
    }

    /// The same, the last drop at `at`.
    fn dropped_at(app: &mut App, strip: TrackId, count: u64, at: std::time::Instant) {
        let meters = &mut app.snapshot.meters.strips;
        meters.retain(|m| m.strip != strip);
        meters.push(qtable_engine::meter::StripMeter {
            strip,
            events: 0,
            parameters: 0,
            recent: 0,
            recent_events: 0,
            last_send: None,
            dropped: count,
            last_dropped: Some(at),
            bands: Vec::new(),
            other: None,
            marks: Vec::new(),
        });
    }

    /// The pointer cursor the cell shows over the meter's middle.
    fn cursor_over_meter(app: &App, strip: TrackId) -> iced::mouse::Interaction {
        use iced::advanced::{Layout, layout, widget::Tree};
        let renderer = crate::grid::test_renderer();
        let widget = cell(app, strip);
        let mut tree = Tree::new(&widget);
        let mut widget = widget;
        let node = widget.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, CELL),
        );
        widget.as_widget().mouse_interaction(
            &tree,
            Layout::new(&node),
            iced::mouse::Cursor::Available(meter_box().center()),
            &iced::Rectangle::with_size(CELL),
            &renderer,
        )
    }

    #[test]
    fn a_meter_with_nothing_to_clear_takes_no_pointer_and_a_click_does_nothing() {
        let (app, strips) = four_kinds();
        for strip in strips {
            // The arrow stays through the help wrapper.
            assert_eq!(
                cursor_over_meter(&app, strip),
                iced::mouse::Interaction::None,
                "{strip:?}"
            );
            let published = press(&app, strip, meter_box().center());
            assert!(published.is_empty(), "{strip:?}: {published:?}");
        }
    }

    #[test]
    fn a_click_on_a_latched_meter_clears_that_strip_s_mark_and_hover_does_not() {
        use iced::advanced::{Layout, Shell, layout, widget::Tree};
        use iced::{Event, Rectangle, mouse};
        let (mut app, strips) = four_kinds();
        for strip in strips {
            dropped(&mut app, strip, 2);
            assert_eq!(
                cursor_over_meter(&app, strip),
                iced::mouse::Interaction::Pointer,
                "{strip:?}: a mark to clear"
            );
            // Moving over the meter (hover) publishes nothing.
            let renderer = crate::grid::test_renderer();
            let mut widget = cell(&app, strip);
            let mut tree = Tree::new(&widget);
            let node = widget.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(iced::Size::ZERO, CELL),
            );
            let mut hovered = Vec::new();
            let mut shell = Shell::new(&mut hovered);
            widget.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(mouse::Event::CursorMoved {
                    position: meter_box().center(),
                }),
                Layout::new(&node),
                mouse::Cursor::Available(meter_box().center()),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &Rectangle::with_size(CELL),
            );
            // The help line may follow the pointer; nothing else does.
            hovered.retain(|message| !matches!(message, Message::Info(_)));
            assert!(hovered.is_empty(), "{strip:?}: {hovered:?}");
            assert!(app.meter_cleared.latched(&app.snapshot.meters, strip));
            // A press anywhere in the box asks to clear this strip's meter.
            for point in [
                meter_box().center(),
                iced::Point::new(meter_box().x + 1.0, meter_box().y + 1.0),
            ] {
                let published = press(&app, strip, point);
                assert!(
                    matches!(
                        published[..],
                        [Message::Mixer(MixerMessage::ClearMeter(id))] if id == strip
                    ),
                    "{strip:?} at {point:?}: {published:?}"
                );
            }
        }
    }

    #[test]
    fn a_right_click_on_any_meter_asks_for_its_popup_marked_or_not_and_a_left_click_still_only_clears()
     {
        use iced::mouse::Button::Right;
        let (mut app, strips) = four_kinds();
        for strip in strips {
            for count in [0, 2] {
                dropped(&mut app, strip, count);
                let published = click(&app, strip, meter_box().center(), Right);
                assert!(
                    matches!(
                        published[..],
                        [Message::Mixer(MixerMessage::MeterPopup(id, None))] if id == strip
                    ),
                    "{strip:?} with {count} drops: {published:?}"
                );
            }
            // Beside the meter (the switches, the gaps) there is no popup.
            let [activator, _] = switch_boxes();
            let beside = click(&app, strip, activator.center(), Right);
            assert!(
                beside
                    .iter()
                    .all(|m| !matches!(m, Message::Mixer(MixerMessage::MeterPopup(..)))),
                "{strip:?}: {beside:?}"
            );
        }
        // The left click on a latched meter clears and opens nothing.
        let published = press(&app, strips[0], meter_box().center());
        assert!(
            matches!(published[..], [Message::Mixer(MixerMessage::ClearMeter(_))]),
            "{published:?}"
        );
    }

    #[test]
    fn a_right_click_on_address_bands_names_the_band_under_the_pointer() {
        use crate::meter_bands::Held;
        use crate::meter_flow::Pattern;
        use crate::meter_setting::MeterChoice;
        use iced::mouse::Button::Right;
        use qtable_engine::sent::MessageKind;
        let (mut app, [strip, ..]) = four_kinds();
        let held = (0..6)
            .map(|n| Held {
                address: format!("/a{n}"),
                other: false,
                kind: MessageKind::Event,
                pattern: Some(Pattern::Hits(2.0)),
                age: 1.0,
                sent: None,
            })
            .collect();
        app.meter_bands.hold(strip, held);
        let _ = app.remote.set_meter(MeterChoice::AddressBands);
        let layout = crate::control::meter_bands::layout(
            iced::Rectangle::with_size(iced::Size::new(BOX_WIDTH, BOX_HEIGHT)),
            6,
        );
        let floor = meter_box().y + BOX_HEIGHT / 2.0;
        for band in 0..6 {
            let x = meter_box().x + layout.left + band as f32 * layout.pitch + layout.width / 2.0;
            let published = click(&app, strip, iced::Point::new(x, floor), Right);
            assert!(
                matches!(
                    published[..],
                    [Message::Mixer(MixerMessage::MeterPopup(id, Some(n)))] if id == strip && n == band
                ),
                "band {band}: {published:?}"
            );
        }
        // Beside the bands: the strip's overview.
        let beside = iced::Point::new(meter_box().x + 1.5, floor);
        let published = click(&app, strip, beside, Right);
        assert!(
            matches!(
                published[..],
                [Message::Mixer(MixerMessage::MeterPopup(_, None))]
            ),
            "{published:?}"
        );
    }

    #[test]
    fn clearing_forgets_the_drops_so_far_and_a_later_drop_latches_again() {
        let (mut app, [track, group, ..]) = four_kinds();
        dropped(&mut app, track, 2);
        dropped(&mut app, group, 2);
        let latched = |app: &App, strip| app.meter_cleared.latched(&app.snapshot.meters, strip);
        assert!(latched(&app, track) && latched(&app, group));
        let _ = crate::update::update(&mut app, Message::Mixer(MixerMessage::ClearMeter(track)));
        assert!(!latched(&app, track));
        assert!(latched(&app, group), "each meter keeps its own mark");
        // A drop after the click, though the count is no higher than before it.
        let later = std::time::Instant::now() + std::time::Duration::from_secs(60);
        dropped_at(&mut app, track, 1, later);
        assert!(latched(&app, track), "a new drop is a new mark");
    }

    #[test]
    fn the_meter_is_a_pointer_target_only_and_never_a_focus_stop() {
        let (mut app, strips) = four_kinds();
        for strip in strips {
            // Latched or not, the Mixer cell registers the switches and nothing else.
            for count in [0, 2] {
                dropped(&mut app, strip, count);
                let mut element = mixer(&app, strip, Fit::ALL);
                let focusable = crate::control_focus::test_registry::controls::<
                    _,
                    crate::drafts::DraftKey,
                >(&mut element);
                let switched = app.project().track_capabilities(strip).unwrap().switched;
                assert_eq!(
                    focusable.len(),
                    if switched { 2 } else { 0 },
                    "{strip:?}: {focusable:?}"
                );
                assert!(
                    focusable.iter().all(|id| *id
                        != ControlId::action(View::Mixer, "meter", ControlOwner::Track(strip))),
                    "{strip:?}"
                );
            }
        }
    }

    #[test]
    fn the_meter_draws_activity_in_the_theme_s_activity_colour_whatever_the_strip() {
        use crate::control::{ControlKind, Interaction, LIVE_DARK};
        for flow in [0.0, 0.6, 1.0] {
            let marks = Marks {
                flow,
                column: flow,
                hold: flow,
                budget: None,
            };
            let meter = Meter::new(&LIVE_DARK, marks, MeterState::default());
            let look = meter.look(&LIVE_DARK, Default::default(), Interaction::Idle);
            assert_eq!(look.accent, LIVE_DARK.orange_vu_meter);
        }
    }

    /// The state of the strip named `name` in a states scene, read as the meter draws it.
    fn scene_state(scene: &str, main: Option<&str>, name: &str) -> MeterState {
        use qtable_engine::{engine::Engine, model::Project};
        let project: Project = states_project(scene, main);
        project.validate().expect("the scene is a valid set");
        let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
        hold_states(&mut app, scene, main);
        let project = app.project();
        let strip = project
            .tracks
            .iter()
            .map(|t| (t.id, t.name.as_str()))
            .chain(project.destinations().map(|t| (t.id, t.name.as_str())))
            .find(|(_, n)| *n == name)
            .unwrap_or_else(|| panic!("no strip named {name} in {scene}"))
            .0;
        meter_state::state(
            project,
            &meter_state::Reports::of(&app.snapshot),
            &app.meter_cleared,
            strip,
        )
    }

    #[test]
    fn the_states_captures_show_each_strip_in_the_state_it_is_named_for() {
        use crate::control::meter::{Faults, Ink};
        let expect = |name: &str| match name {
            "Nowhere" => (Ink::Nowhere, Faults::default()),
            "Over budget" => (
                Ink::Sending,
                Faults {
                    deferring: true,
                    dropped: false,
                },
            ),
            "Dropped" => (
                Ink::Sending,
                Faults {
                    deferring: false,
                    dropped: true,
                },
            ),
            "Off" => (Ink::Off, Faults::default()),
            _ => (Ink::Sending, Faults::default()),
        };
        for scene in ["tracks", "groups"] {
            for name in STATE_NAMES {
                let state = scene_state(scene, None, name);
                assert_eq!((state.ink, state.faults), expect(name), "{scene}: {name}");
            }
        }
        // Outputs, with the Over budget one deferring and the Dropped one latched.
        for name in STATE_NAMES {
            let state = scene_state("outputs", None, name);
            assert_eq!((state.ink, state.faults), expect(name), "outputs: {name}");
        }
    }

    #[test]
    fn main_takes_each_state_a_capture_asks_of_it() {
        use crate::control::meter::Ink;
        let main = |state: &str| scene_state("outputs", Some(state), "Main");
        assert_eq!(main("sending"), MeterState::default());
        assert_eq!(main("nowhere").ink, Ink::Nowhere);
        assert!(main("over").faults.deferring && !main("over").faults.dropped);
        assert!(main("dropped").faults.dropped && !main("dropped").faults.deferring);
        assert_eq!(main("sending").ink, Ink::Sending);
    }

    #[test]
    fn a_new_group_on_a_main_with_no_host_shows_grey_and_with_one_does_not() {
        use crate::control::meter::Ink;
        for (scene, ink) in [
            ("new-group", Ink::Nowhere),
            ("new-group-hosted", Ink::Sending),
        ] {
            let project = states_project(scene, None);
            // The group the edit made routes to Main, by the model's own default.
            let group = project.tracks.iter().find(|t| t.is_group()).unwrap();
            assert_eq!(
                group.route,
                qtable_engine::model::Route::single(project.main.id),
                "{scene}"
            );
            let pulse = project.tracks.iter().find(|t| t.name == "Pulse").unwrap();
            assert_eq!(pulse.route, qtable_engine::model::Route::Group, "{scene}");
            for name in ["Group 1", "Pulse", "Main"] {
                let found = project
                    .tracks
                    .iter()
                    .map(|t| (t.name.clone(), t.id))
                    .chain(project.destinations().map(|t| (t.name.clone(), t.id)))
                    .find(|(n, _)| *n == name || (name == "Group 1" && n.starts_with("Group")))
                    .map(|(_, id)| id)
                    .unwrap_or_else(|| panic!("{name} in {scene}"));
                let state = meter_state::state(
                    &project,
                    &meter_state::Reports {
                        throughput: &[],
                        unresolved: &[],
                        meters: &Default::default(),
                    },
                    &Default::default(),
                    found,
                );
                assert_eq!(state.ink, ink, "{scene}: {name}");
            }
        }
    }

    #[test]
    fn captions_follow_order_after_reorder_delete_and_rename() {
        use qtable_engine::{
            edit::{self, ProjectEdit},
            model::{Project, Track},
        };
        let mut project = Project {
            outputs: (0..3)
                .map(|i| Track::new_output(TrackId(201 + i), "Lights", "localhost", 9000))
                .collect(),
            ..Project::default()
        };
        let a = TrackId(201);
        let b = TrackId(202);
        assert_eq!(output_caption(&project, a), "A");
        edit::apply(
            &mut project,
            ProjectEdit::PlaceTrack {
                track: a,
                before: None,
                group: None,
            },
        )
        .unwrap();
        assert_eq!(output_caption(&project, a), "C");
        assert_eq!(output_caption(&project, b), "A");
        edit::apply(&mut project, ProjectEdit::RemoveTracks { tracks: vec![b] }).unwrap();
        assert_eq!(output_caption(&project, a), "B");
        edit::apply(
            &mut project,
            ProjectEdit::RenameTrack {
                track: a,
                name: "Video".into(),
            },
        )
        .unwrap();
        assert_eq!(output_caption(&project, a), "B");
    }

    #[test]
    fn output_letters_continue_after_z() {
        for (position, expected) in [
            (0, "A"),
            (1, "B"),
            (25, "Z"),
            (26, "AA"),
            (27, "AB"),
            (51, "AZ"),
            (52, "BA"),
            (701, "ZZ"),
            (702, "AAA"),
        ] {
            assert_eq!(output_letter(position), expected);
        }
    }

    #[test]
    fn each_strip_declares_the_controls_it_drives_and_they_describe() {
        use qtable_engine::{
            engine::Engine,
            model::{Project, Track, describe_control},
        };
        let mut project = Project::default();
        let mut member = Track::new(TrackId(1), "Track", 0);
        member.group = Some(TrackId(2));
        member.route = qtable_engine::model::Route::Group;
        project
            .tracks
            .push(Track::new_group(TrackId(2), "Group", 0));
        project.tracks.push(member);
        project
            .outputs
            .push(Track::new_output(TrackId(3), "Output", "127.0.0.1", 9001));
        let app = App::new(Engine::new(project).unwrap(), "120".into(), None);
        let main = app.project().main.id;
        for strip in [TrackId(1), TrackId(2), TrackId(3)] {
            let mut element = mixer(&app, strip, Fit::ALL);
            let declared = crate::control_focus::test_registry::declared(
                &mut element,
                iced::Size::new(200.0, 700.0),
            );
            let expect = [
                ControlRef::TrackActivator(strip),
                ControlRef::TrackSolo(strip),
            ];
            for control in &expect {
                assert!(declared.contains(control), "{strip:?}: {control:?}");
                assert!(describe_control(app.project(), control).is_some());
            }
        }
        // Main has a meter and no Activator or Solo, so it declares no control.
        let mut element = mixer(&app, main, Fit::ALL);
        let declared = crate::control_focus::test_registry::declared(
            &mut element,
            iced::Size::new(200.0, 700.0),
        );
        assert!(declared.is_empty(), "{declared:?}");
    }
}
