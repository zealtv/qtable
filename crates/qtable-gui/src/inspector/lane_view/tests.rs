use super::*;
use crate::inspector::Message as Inspect;
use crate::inspector::event_editor::{Action, PointTarget};
use crate::inspector::lane_model::tests::mixed_project;
use crate::inspector::lane_view::chooser::entries::RowSpec;
use crate::messages::Message as Root;
use crate::overlay::Overlay;
use qtable_engine::model::{
    Axis, BeatTime, Breakpoint, DEVICE_ON, DEVICE_ON_FIELD, DeviceId, FieldKey, Lane, ParameterKey,
    Project,
};

fn app_with(project: Project) -> App {
    let engine = qtable_engine::engine::Engine::new(project).unwrap();
    let mut app = App::new(engine, "120".into(), None);
    let track = app.project().tracks[0].id;
    app.selection.clip = Some(crate::grid::Selection { track, slot: 0 });
    app.chrome.detail_open = true;
    app.selection.inspector_tab = crate::inspector_panel::Tab::Clip;
    super::super::event_editor::reconcile(&mut app);
    app
}
fn send(app: &mut App, message: Inspect) {
    let _ = crate::update::update(app, Root::Inspector(message));
}
fn bop() -> DeviceRef {
    DeviceRef::Chain(DeviceId(1))
}
fn argument(parameter: &str, field: &str) -> ArgumentRef {
    ArgumentRef {
        device: bop(),
        parameter: ParameterKey(parameter.into()),
        field: FieldKey(field.into()),
    }
}
/// The Level the mixed project's last lane automates.
fn volume() -> ArgumentRef {
    argument("level", "value")
}
fn clip_id(app: &App) -> ClipId {
    app.project().clip(TrackId(1), 0).unwrap().id
}
fn choice(app: &App) -> Choice {
    current(app, TrackId(1), 0)
}
fn lanes(app: &App) -> usize {
    app.project().clip(TrackId(1), 0).unwrap().lanes.len()
}
fn key(app: &App) -> ClipKey {
    ClipKey {
        track: TrackId(1),
        slot: 0,
        id: clip_id(app),
        epoch: app.clip_view.editor.epoch,
    }
}
fn points(app: &App, target: &ArgumentRef) -> Option<Vec<(u64, f64)>> {
    app.project()
        .clip(TrackId(1), 0)
        .unwrap()
        .lanes
        .iter()
        .find_map(|l| l.envelope().filter(|e| e.target == *target))
        .map(|e| e.points.iter().map(|p| (p.time.ticks(), p.value)).collect())
}
fn chooser_rows(app: &App) -> Vec<(String, bool, bool)> {
    let Some(Overlay::Chooser(open)) = app.overlay else {
        panic!("a chooser is open");
    };
    super::chooser::rows(app, open)
        .into_iter()
        .map(
            |RowSpec {
                 label, led, press, ..
             }| (label, led, press.is_some()),
        )
        .collect()
}
fn without_lane(parameter: &str) -> Project {
    let mut project = mixed_project();
    let target = argument(parameter, "value");
    project.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .retain(|l| l.envelope().is_none_or(|e| e.target != target));
    project
}

#[test]
fn a_clip_opens_on_overview_and_the_device_chooser_lists_only_devices_in_chain_order() {
    let mut app = app_with(mixed_project());
    assert_eq!(choice(&app), Choice::default());
    assert_eq!(choice(&app).tab, EditorTab::Overview);
    assert_eq!(choice(&app).one_lane(), None);
    send(
        &mut app,
        Inspect::ChooseTab(TrackId(1), 0, EditorTab::Envelopes),
    );
    send(
        &mut app,
        Inspect::OpenChooser(TrackId(1), 0, chooser::Which::Device),
    );
    assert_eq!(
        chooser_rows(&app),
        [("BopOS".to_owned(), false, true),],
        "the Overview tab replaced All lanes"
    );
}

#[test]
fn the_control_chooser_leads_with_only_adjusted_then_arguments_with_red_dots_and_no_events() {
    let mut app = app_with(mixed_project());
    send(&mut app, Inspect::ChooseDevice(TrackId(1), 0, bop()));
    send(
        &mut app,
        Inspect::OpenChooser(TrackId(1), 0, chooser::Which::Control),
    );
    let rows = chooser_rows(&app);
    let labels: Vec<(&str, bool)> = rows.iter().map(|(l, led, _)| (l.as_str(), *led)).collect();
    assert_eq!(
        labels,
        [
            ("Only show adjusted envelopes", false),
            ("Show other envelopes", false),
            ("Device On", false),
            ("Opacity", true),
            ("Steps", true),
            ("Strobe", true),
            ("Mode", true),
            ("Position x", false),
            ("Position y", true),
            ("Level", true),
        ]
    );
    assert!(rows.iter().all(|(_, _, pressable)| *pressable));
}

#[test]
fn the_chooser_faces_carry_the_lists_leds_and_the_control_greys_once_overridden() {
    use crate::control::automation_mark::Mark;
    use crate::control::multi_select::FaceLed::{Lit, Unlit};
    use crate::parameter_gesture::{AutomationState, Effective};
    let mut project = mixed_project();
    let leds = |project: &Project, device, argument, state: Option<AutomationState>| {
        let choice = Choice {
            tab: EditorTab::Envelopes,
            device: Some(device),
            argument,
            only_adjusted: false,
        };
        let live = state.map(|state| Effective { value: 0.5, state });
        chooser::leds(project, (TrackId(1), 0), &choice, live)
    };
    let opacity = Some(argument("opacity", "value"));
    // An argument with a lane lights both faces; one without lights only its device.
    assert_eq!(
        leds(
            &project,
            bop(),
            opacity.clone(),
            Some(AutomationState::Following)
        ),
        [Lit(Mark::Following), Lit(Mark::Following)]
    );
    assert_eq!(
        leds(&project, bop(), Some(argument("position", "x")), None),
        [Lit(Mark::Following), Unlit]
    );
    // A manual change greys the control's LED, as it greys the curve.
    assert_eq!(
        leds(&project, bop(), opacity, Some(AutomationState::Overridden)),
        [Lit(Mark::Following), Lit(Mark::Overridden)]
    );
    // Once the clip has no lanes, both faces are unlit, with their room kept.
    project.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .clear();
    assert_eq!(leds(&project, bop(), Some(volume()), None), [Unlit, Unlit]);
}

#[test]
fn only_show_adjusted_envelopes_keeps_the_list_open_and_drops_entries_without_a_lane() {
    let mut app = app_with(mixed_project());
    send(&mut app, Inspect::ChooseDevice(TrackId(1), 0, bop()));
    send(
        &mut app,
        Inspect::OpenChooser(TrackId(1), 0, chooser::Which::Control),
    );
    send(&mut app, Inspect::OnlyAdjusted(TrackId(1), 0));
    assert!(matches!(app.overlay, Some(Overlay::Chooser(_))));
    assert!(choice(&app).only_adjusted);
    let labels: Vec<String> = chooser_rows(&app).into_iter().map(|r| r.0).collect();
    assert!(!labels.contains(&"Position x".to_owned()));
    assert!(labels.contains(&"Position y".to_owned()));
    send(&mut app, Inspect::OnlyAdjusted(TrackId(1), 0));
    assert!(!choice(&app).only_adjusted);
}

/// A settings file of its own for one test, removed on drop.
struct SettingsFile(std::path::PathBuf);
impl SettingsFile {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "qtable-lane-view-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir.join("config.ron"))
    }
}
impl Drop for SettingsFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

/// The Control chooser's *Show other envelopes* row: whether it is ticked, and its press.
fn others_row(app: &App) -> (bool, Inspect) {
    let Some(Overlay::Chooser(open)) = app.overlay else {
        panic!("a chooser is open");
    };
    let row = super::chooser::rows(app, open)
        .into_iter()
        .find(|row| row.label == "Show other envelopes")
        .expect("the Control chooser has the row");
    (row.checked, row.press.expect("the row takes a press"))
}

#[test]
fn show_other_envelopes_is_on_by_default_and_its_row_toggles_it_for_every_clip_and_saves_it() {
    let file = SettingsFile::new("others");
    let mut app = app_with(mixed_project());
    app.remote.use_settings_file(file.0.clone()).unwrap();
    let (revision, project) = (app.project_revision(), app.project().clone());
    send(&mut app, Inspect::ChooseDevice(TrackId(1), 0, bop()));
    send(
        &mut app,
        Inspect::OpenChooser(TrackId(1), 0, chooser::Which::Control),
    );
    // Second in the list, under *Only show adjusted envelopes*, ticked while on: the default.
    let labels: Vec<String> = chooser_rows(&app).into_iter().map(|r| r.0).collect();
    assert_eq!(
        labels[..2],
        ["Only show adjusted envelopes", "Show other envelopes"]
    );
    assert!(app.remote.show_other_envelopes());
    let (ticked, press) = others_row(&app);
    assert!(ticked);
    // The row's own press turns it off; the list stays open, unticked.
    send(&mut app, press);
    assert!(matches!(app.overlay, Some(Overlay::Chooser(_))));
    assert!(!app.remote.show_other_envelopes());
    let (ticked, press) = others_row(&app);
    assert!(!ticked);
    // It is not the clip's choice: the clip's own options are untouched, and the project is clean.
    assert!(!choice(&app).only_adjusted);
    assert!(!app.is_dirty());
    assert_eq!(app.project_revision(), revision);
    assert_eq!(app.project(), &project);
    assert_eq!(app.status.errors_reported(), 0);
    // Saved on this computer: a fresh app reading the same file starts with it off.
    let mut second = app_with(mixed_project());
    assert!(second.remote.show_other_envelopes());
    second.remote.use_settings_file(file.0.clone()).unwrap();
    assert!(!second.remote.show_other_envelopes());
    // And on again.
    send(&mut app, press);
    assert!(app.remote.show_other_envelopes());
    assert!(others_row(&app).0);
    let mut third = app_with(mixed_project());
    third.remote.use_settings_file(file.0.clone()).unwrap();
    assert!(third.remote.show_other_envelopes());
}

#[test]
fn show_other_envelopes_that_cannot_be_saved_holds_for_the_session_and_says_so() {
    let mut app = app_with(mixed_project());
    // No settings file was loaded, as when the file is unreadable.
    send(&mut app, Inspect::ChooseDevice(TrackId(1), 0, bop()));
    send(
        &mut app,
        Inspect::OpenChooser(TrackId(1), 0, chooser::Which::Control),
    );
    let (_, press) = others_row(&app);
    send(&mut app, press);
    assert!(!app.remote.show_other_envelopes());
    assert_eq!(app.status.errors_reported(), 1, "the status bar reports it");
    assert!(!app.is_dirty());
}

#[test]
fn choosing_a_device_picks_its_first_lane_else_its_first_argument_and_never_adds_a_lane() {
    let mut app = app_with(mixed_project());
    let before = lanes(&app);
    send(&mut app, Inspect::ChooseDevice(TrackId(1), 0, bop()));
    assert_eq!(choice(&app).one_lane(), Some(&argument("opacity", "value")));
    assert_eq!(choice(&app).tab, EditorTab::Envelopes);
    assert_eq!(lanes(&app), before);

    // No lane for Opacity or any other argument on the device: its first argument, Device On,
    // still shows.
    let mut project = mixed_project();
    project.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .retain(|l| l.envelope().is_none());
    let mut app = app_with(project);
    send(&mut app, Inspect::ChooseDevice(TrackId(1), 0, bop()));
    assert_eq!(
        choice(&app).one_lane(),
        Some(&argument(DEVICE_ON, DEVICE_ON_FIELD))
    );
}

#[test]
fn picking_an_argument_without_a_lane_browses_without_adding_one() {
    let mut app = app_with(mixed_project());
    let before = lanes(&app);
    send(
        &mut app,
        Inspect::OpenChooser(TrackId(1), 0, chooser::Which::Control),
    );
    send(
        &mut app,
        Inspect::ChooseControl(TrackId(1), 0, argument("position", "x")),
    );
    assert!(app.overlay.is_none());
    assert_eq!(choice(&app).one_lane(), Some(&argument("position", "x")));
    assert_eq!(choice(&app).device, Some(bop()));
    assert_eq!(lanes(&app), before);
    assert_eq!(app.clip_view.editor.envelope_for(key(&app)), None);
}

#[test]
fn picking_a_laned_argument_selects_its_lane_on_the_envelopes_tab() {
    let mut app = app_with(mixed_project());
    send(&mut app, Inspect::ChooseControl(TrackId(1), 0, volume()));
    assert_eq!(app.clip_view.editor.envelope_for(key(&app)), Some(volume()));
    assert_eq!(choice(&app).device, Some(bop()));
    assert_eq!(choice(&app).tab, EditorTab::Envelopes);
}

#[test]
fn each_clip_keeps_its_own_choice_and_a_removed_clip_is_forgotten() {
    let mut app = app_with(mixed_project());
    send(&mut app, Inspect::ChooseDevice(TrackId(1), 0, bop()));
    let id = clip_id(&app);
    // Another clip's key finds All lanes; this clip's choice is still there.
    let views = &app.clip_view.editor.views;
    assert_eq!(
        views.choice(app.project(), TrackId(1), ClipId(99)),
        Choice::default()
    );
    assert!(
        views
            .choice(app.project(), TrackId(1), id)
            .one_lane()
            .is_some()
    );
    // Deselecting and reselecting the clip (reconcile's owner change) keeps it.
    app.selection.clip = None;
    super::super::event_editor::reconcile(&mut app);
    app.selection.clip = Some(crate::grid::Selection {
        track: TrackId(1),
        slot: 0,
    });
    super::super::event_editor::reconcile(&mut app);
    assert!(choice(&app).one_lane().is_some());
    // The clip going away drops its entry.
    let mut project = app.project().clone();
    project.tracks[0].slots[0].clip = None;
    app.clip_view.editor.views.retain_existing(&project);
    assert_eq!(
        app.clip_view.editor.views.choice(&project, TrackId(1), id),
        Choice::default()
    );
}

#[test]
fn a_choice_naming_a_device_that_is_gone_forgets_it_and_envelopes_falls_back_to_the_first_pick() {
    let project = mixed_project();
    let stale = Choice {
        tab: EditorTab::Overview,
        device: Some(DeviceRef::Chain(DeviceId(77))),
        argument: Some(argument("opacity", "value")),
        only_adjusted: true,
    };
    let resolved = stale.resolved(&project, TrackId(1), Some(0));
    assert_eq!(resolved.tab, EditorTab::Overview);
    assert_eq!(resolved.device, None);
    assert_eq!(resolved.argument, None);
    assert!(
        resolved.only_adjusted,
        "the filter is a preference, not a lane"
    );
    // On the Envelopes tab the clip's first envelope stands in, as when the tab first opens.
    let on_envelopes = Choice {
        tab: EditorTab::Envelopes,
        ..stale
    };
    let resolved = on_envelopes.resolved(&project, TrackId(1), Some(0));
    assert_eq!(resolved.one_lane(), Some(&argument("opacity", "value")));
    // An argument of another device does not stand for this one.
    let mut with_another = project.clone();
    with_another.tracks[0]
        .devices
        .push(qtable_engine::model::Device::new(
            DeviceId(2),
            qtable_engine::model::DeviceKind::Probe(qtable_engine::model::ProbeDevice::default()),
        ));
    let mixed_up = Choice {
        tab: EditorTab::Envelopes,
        device: Some(DeviceRef::Chain(DeviceId(2))),
        argument: Some(argument("opacity", "value")),
        only_adjusted: false,
    };
    assert_eq!(
        mixed_up
            .resolved(&with_another, TrackId(1), Some(0))
            .argument,
        None
    );
}

#[test]
fn changing_the_chosen_lane_makes_every_earlier_key_stale_like_a_clip_change() {
    let mut app = app_with(mixed_project());
    send(&mut app, Inspect::ChooseDevice(TrackId(1), 0, bop()));
    let old = PointTarget {
        key: key(&app),
        revision: app.project_revision(),
        target: argument("opacity", "value"),
    };
    let before = points(&app, &old.target).unwrap();
    send(
        &mut app,
        Inspect::ChooseControl(TrackId(1), 0, argument("steps", "value")),
    );
    // A release that began on the earlier lane commits nothing.
    send(
        &mut app,
        Inspect::Timeline(Action::SetPoints(old.clone(), vec![], None)),
    );
    assert_eq!(points(&app, &old.target).unwrap(), before);
    assert_eq!(app.clip_view.editor.point_for(key(&app)), None);
}

fn first_point(value: f64) -> Vec<Breakpoint> {
    vec![Breakpoint::new(BeatTime(480), value)]
}

#[test]
fn the_first_point_creates_the_lane_in_two_edits_and_selects_it() {
    let mut app = app_with(mixed_project());
    let target = argument("position", "x");
    send(
        &mut app,
        Inspect::ChooseControl(TrackId(1), 0, target.clone()),
    );
    let (before, revision) = (lanes(&app), app.project_revision());
    let lane = PointTarget {
        key: key(&app),
        revision,
        target: target.clone(),
    };
    send(
        &mut app,
        Inspect::Timeline(Action::StartEnvelope(lane, first_point(40.0), Some(0))),
    );
    assert_eq!(lanes(&app), before + 1);
    assert_eq!(points(&app, &target), Some(vec![(480, 40.0)]));
    // `EnvelopeEdit::Add` and `SetPoints`: two revisions.
    assert_eq!(app.project_revision(), revision + 2);
    assert_eq!(
        app.clip_view.editor.envelope_for(key(&app)),
        Some(target.clone())
    );
    assert_eq!(app.clip_view.editor.point_for(key(&app)), Some(0));
    assert!(matches!(
        app.project().clip(TrackId(1), 0).unwrap().lanes.last(),
        Some(Lane::Envelope(e)) if e.target == target
    ));
}

#[test]
fn a_refused_second_edit_leaves_an_empty_lane_and_an_error_in_the_status_bar() {
    let mut app = app_with(mixed_project());
    let target = argument("position", "x");
    send(
        &mut app,
        Inspect::ChooseControl(TrackId(1), 0, target.clone()),
    );
    let lane = PointTarget {
        key: key(&app),
        revision: app.project_revision(),
        target: target.clone(),
    };
    // Position x runs 0 to 100.
    send(
        &mut app,
        Inspect::Timeline(Action::StartEnvelope(lane, first_point(500.0), Some(0))),
    );
    assert_eq!(points(&app, &target), Some(vec![]));
    assert_eq!(app.status.severity(), crate::status::Severity::Error);
    assert!(app.status.message().is_some());
    assert_eq!(app.clip_view.editor.envelope_for(key(&app)), Some(target));
}

#[test]
fn starting_an_envelope_is_refused_when_the_lane_exists_or_the_revision_moved() {
    let mut app = app_with(mixed_project());
    let target = argument("opacity", "value");
    let have = points(&app, &target).unwrap();
    let mut lane = PointTarget {
        key: key(&app),
        revision: app.project_revision(),
        target,
    };
    send(
        &mut app,
        Inspect::Timeline(Action::StartEnvelope(
            lane.clone(),
            first_point(0.5),
            Some(0),
        )),
    );
    assert_eq!(
        points(&app, &lane.target).unwrap(),
        have,
        "an existing lane is not restarted"
    );

    let mut app = app_with(without_lane("steps"));
    lane.target = argument("steps", "value");
    lane.revision = app.project_revision() + 1;
    lane.key = key(&app);
    let before = lanes(&app);
    send(
        &mut app,
        Inspect::Timeline(Action::StartEnvelope(lane, first_point(3.0), Some(0))),
    );
    assert_eq!(lanes(&app), before, "a stale revision publishes no edit");
}

#[test]
fn removing_the_chosen_lane_keeps_the_argument_chosen_so_the_view_invites_a_new_envelope() {
    let mut app = app_with(mixed_project());
    send(&mut app, Inspect::ChooseControl(TrackId(1), 0, volume()));
    crate::edit_actions::execute_structural_edit(
        &mut app,
        qtable_engine::engine::Command::Edit(qtable_engine::edit::ProjectEdit::EditEnvelope {
            track: TrackId(1),
            slot: 0,
            edit: qtable_engine::edit::EnvelopeEdit::Remove { target: volume() },
        }),
    );
    assert_eq!(points(&app, &volume()), None);
    assert_eq!(choice(&app).one_lane(), Some(&volume()));
}

#[test]
fn the_chosen_row_is_the_clips_lane_or_an_empty_one_of_the_same_axis_and_range() {
    let project = mixed_project();
    let clip = project.clip(TrackId(1), 0).unwrap();
    let model = super::super::lane_model::LaneModel::build(&project, TrackId(1), clip);
    let opacity = chosen_row(&project, TrackId(1), &model, &argument("opacity", "value"));
    assert_eq!(opacity.points.len(), 4);
    let empty = chosen_row(&project, TrackId(1), &model, &argument("position", "x"));
    assert!(empty.points.is_empty());
    assert_eq!((empty.min, empty.max), (0.0, 100.0));
    assert_eq!(
        (empty.axis, opacity.axis),
        (Axis::Continuous, Axis::Continuous)
    );
    assert_eq!((opacity.min, opacity.max), (0.0, 1.0));
    let steps = chosen_row(&project, TrackId(1), &model, &argument("steps", "value"));
    assert_eq!(
        (steps.axis, steps.min, steps.max),
        (Axis::Stepped, 0.0, 8.0)
    );
    let strobe = chosen_row(&project, TrackId(1), &model, &argument("strobe", "value"));
    assert_eq!(strobe.axis, Axis::Discrete);
    let mode = chosen_row(&project, TrackId(1), &model, &argument("mode", "value"));
    assert_eq!((mode.axis, mode.labels.len()), (Axis::Discrete, 4));
}

#[test]
fn the_choosers_close_when_the_clip_selection_moves_away() {
    let mut app = app_with(mixed_project());
    send(
        &mut app,
        Inspect::OpenChooser(TrackId(1), 0, chooser::Which::Device),
    );
    assert!(app.overlay.is_some());
    app.selection.clip = None;
    app.validate_overlay();
    assert!(app.overlay.is_none());
}

/// The *Show Envelope* entry of the control menu for `subject`: whether it is enabled, its
/// message and its help id; `None` when the menu does not list it.
fn show_envelope_entry(
    app: &App,
    subject: &crate::info::Subject,
) -> Option<(bool, Root, crate::info::Id)> {
    use crate::context_menu::{Entry, MenuTarget, current_entries};
    let revision = app.project_revision();
    current_entries(
        app,
        MenuTarget::Argument {
            subject: subject.clone(),
            revision,
        },
    )
    .into_iter()
    .find_map(|entry| match entry {
        Entry::Command {
            label: "Show Envelope",
            enabled,
            message,
            info,
            ..
        } => Some((enabled, message, info)),
        _ => None,
    })
}

/// The subject of the Surface face's first argument, Opacity.
fn face_subject() -> crate::info::Subject {
    let field = field_of(&argument("opacity", "value"));
    crate::info::Subject::SurfaceField(
        crate::info::EntryRef::Parameter(field.parameter),
        field.field,
    )
}

fn field_of(argument: &ArgumentRef) -> qtable_engine::model::FieldRef {
    argument.on(TrackId(1))
}

#[test]
fn show_envelope_opens_the_selected_clip_s_lane_from_the_face() {
    use crate::info::Id;
    let cases = [(face_subject(), argument("opacity", "value"))];
    for (subject, target) in cases {
        let mut app = app_with(mixed_project());
        app.selection.inspector_tab = crate::inspector_panel::Tab::Track;
        app.chrome.detail_open = false;
        let (enabled, message, info) = show_envelope_entry(&app, &subject).expect("listed");
        assert!(enabled && info == Id::ShowEnvelope);
        assert!(matches!(&message, Root::ShowEnvelope(f) if *f == field_of(&target)));
        let _ = crate::update::update(&mut app, message);
        assert_eq!(choice(&app).one_lane(), Some(&target));
        assert_eq!(
            app.selection.inspector_tab,
            crate::inspector_panel::Tab::Clip
        );
        assert!(app.chrome.detail_open);
        assert_eq!(
            app.selection.clip.map(|s| (s.track, s.slot)),
            Some((TrackId(1), 0))
        );
    }
}

#[test]
fn show_envelope_closes_the_menu_and_adds_no_lane_for_an_argument_without_one() {
    let mut app = app_with(without_lane("opacity"));
    let before = lanes(&app);
    let revision = app.project_revision();
    app.open_overlay(Overlay::Context(crate::context_menu::OpenMenu {
        at: iced::Point::ORIGIN,
        target: crate::context_menu::MenuTarget::Argument {
            subject: face_subject(),
            revision,
        },
    }));
    let _ = crate::update::update(
        &mut app,
        Root::ShowEnvelope(field_of(&argument("opacity", "value"))),
    );
    assert!(app.overlay.is_none());
    assert_eq!(choice(&app).one_lane(), Some(&argument("opacity", "value")));
    assert_eq!((lanes(&app), app.project_revision()), (before, revision));
}

#[test]
fn show_envelope_is_disabled_with_a_reason_without_the_selected_clip_on_the_track() {
    use crate::info::Id;
    let mut project = mixed_project();
    project
        .tracks
        .push(qtable_engine::model::Track::new(TrackId(2), "Other", 1));
    let mut app = app_with(project);
    // Another slot playing does not stand in for a selection.
    app.snapshot
        .tracks
        .push(qtable_engine::engine::TrackSnapshot {
            id: TrackId(1),
            playing_slot: Some(0),
            triggered: None,
            play_position_beats: Some(0.0),
            pass_progress: Some(0.0),
            next_follow_beat: None,
            queued_follow_slot: None,
            empty_route: false,
        });
    {
        let subject = face_subject();
        app.selection.clip = None;
        let (enabled, message, info) = show_envelope_entry(&app, &subject).expect("listed");
        assert!(!enabled && info == Id::ShowEnvelopeNoClip);
        assert!(matches!(message, Root::CloseOverlay));

        app.selection.clip = Some(crate::grid::Selection {
            track: TrackId(2),
            slot: 0,
        });
        let (enabled, _, info) = show_envelope_entry(&app, &subject).expect("listed");
        assert!(!enabled && info == Id::ShowEnvelopeOtherTrack);
    }
    // Were it pressed anyway, nothing opens and no clip gets selected.
    let selected = app.selection.clip;
    let _ = crate::update::update(
        &mut app,
        Root::ShowEnvelope(field_of(&argument("opacity", "value"))),
    );
    assert_eq!(choice(&app), Choice::default());
    assert_eq!(app.selection.clip, selected);
}

#[test]
fn tracks_without_clip_slots_do_not_offer_show_envelope() {
    let app = app_with(mixed_project());
    let main = app.project().main.id;
    let subject = crate::info::Subject::SurfaceField(
        crate::info::EntryRef::Parameter(qtable_engine::model::ParameterRef::probe_level(main)),
        qtable_engine::model::FieldKey("value".into()),
    );
    assert!(show_envelope_entry(&app, &subject).is_none());
}

#[test]
fn each_show_envelope_help_text_gives_its_reason() {
    use crate::info::Id;
    assert!(
        Id::ShowEnvelopeNoClip
            .entry()
            .text
            .contains("no clip is selected")
    );
    assert!(
        Id::ShowEnvelopeOtherTrack
            .entry()
            .text
            .contains("another track")
    );
}

fn tab(app: &mut App, tab: EditorTab) {
    send(app, Inspect::ChooseTab(TrackId(1), 0, tab));
}

#[test]
fn envelopes_opened_without_a_pick_shows_the_clips_first_envelope_and_adds_no_lane() {
    // The clip's first envelope, here Volume after its event lane: not the first device's.
    let mut project = mixed_project();
    project.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .retain(|l| l.envelope().is_none_or(|e| e.target == volume()));
    let mut app = app_with(project);
    let (before, revision) = (lanes(&app), app.project_revision());
    tab(&mut app, EditorTab::Envelopes);
    assert_eq!(choice(&app).tab, EditorTab::Envelopes);
    assert_eq!(choice(&app).one_lane(), Some(&volume()));
    assert_eq!(app.clip_view.editor.envelope_for(key(&app)), Some(volume()));
    assert_eq!((lanes(&app), app.project_revision()), (before, revision));
}

#[test]
fn envelopes_without_any_envelope_shows_the_first_devices_first_control_device_on() {
    let mut project = mixed_project();
    project.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .retain(|l| l.envelope().is_none());
    let mut app = app_with(project.clone());
    tab(&mut app, EditorTab::Envelopes);
    assert_eq!(
        choice(&app).one_lane(),
        Some(&argument(DEVICE_ON, DEVICE_ON_FIELD))
    );
    assert_eq!(app.clip_view.editor.envelope_for(key(&app)), None);

    // A Surface with no parameters of its own still has Device On to automate.
    let id = project.tracks[0].devices[0].id;
    project.definition_of_mut(id).unwrap().parameters.clear();
    // Values held for the removed parameters go with them.
    let definition = project.definition_of(id).unwrap().clone();
    project.tracks[0].devices[0]
        .surface_mut()
        .unwrap()
        .values
        .conform(&definition);
    let mut app = app_with(project);
    tab(&mut app, EditorTab::Envelopes);
    assert_eq!(
        choice(&app).one_lane(),
        Some(&argument(DEVICE_ON, DEVICE_ON_FIELD))
    );
}

#[test]
fn overview_and_events_share_the_hit_selection_and_keep_every_key() {
    let mut app = app_with(mixed_project());
    let start = key(&app);
    send(&mut app, Inspect::Timeline(Action::Select(start, Some(1))));
    assert_eq!(app.clip_view.editor.selected_for(start), Some(1));
    tab(&mut app, EditorTab::Events);
    assert_eq!(choice(&app).tab, EditorTab::Events);
    assert_eq!(choice(&app).one_lane(), None);
    assert_eq!(key(&app), start, "no gesture or selection goes stale");
    assert_eq!(app.clip_view.editor.selected_for(start), Some(1));
    tab(&mut app, EditorTab::Overview);
    assert_eq!(choice(&app), Choice::default());
    assert_eq!(app.clip_view.editor.selected_for(start), Some(1));
}

/// An envelope's header selected on Overview doesn't follow to Events: its lane isn't there, so
/// the Message row stays the empty field and takes typing, not a read-out for a hidden lane.
#[test]
fn an_envelope_header_selected_on_overview_leaves_the_message_row_empty_on_events() {
    use crate::inspector::event_editor::lanes::Identity;
    let mut app = app_with(mixed_project());
    let start = key(&app);
    app.clip_view
        .editor
        .select_lane(start, Identity::Envelope(volume()));
    let row = |app: &App| {
        let clip = app.project().clip(TrackId(1), 0).unwrap();
        crate::inspector::message_line::of_tab(
            app.project(),
            &app.clip_view.editor,
            key(app),
            clip,
            &choice(app),
        )
        .unwrap()
    };
    let on_overview = row(&app);
    assert!(
        !on_overview.editable,
        "on Overview the header reads out its lane"
    );
    assert!(on_overview.piece.is_some());
    tab(&mut app, EditorTab::Events);
    let on_events = row(&app);
    assert!(on_events.editable, "the Message field, not a read-out");
    assert_eq!(on_events.piece, None, "no hidden envelope's address");
    let clip = app.project().clip(TrackId(1), 0).unwrap();
    assert_eq!(app.clip_view.editor.message_for(key(&app), clip), None);
}

#[test]
fn leaving_envelopes_keeps_its_pick_for_next_time_and_starts_a_new_epoch_each_way() {
    let mut app = app_with(mixed_project());
    send(
        &mut app,
        Inspect::ChooseControl(TrackId(1), 0, argument("steps", "value")),
    );
    let on_envelopes = key(&app);
    tab(&mut app, EditorTab::Overview);
    assert_ne!(
        key(&app),
        on_envelopes,
        "a gesture on the lane can't commit"
    );
    assert_eq!(choice(&app).one_lane(), None);
    assert_eq!(choice(&app).argument, Some(argument("steps", "value")));
    let on_overview = key(&app);
    tab(&mut app, EditorTab::Events);
    tab(&mut app, EditorTab::Envelopes);
    assert_ne!(key(&app), on_overview);
    assert_eq!(choice(&app).one_lane(), Some(&argument("steps", "value")));
    assert_eq!(
        app.clip_view.editor.envelope_for(key(&app)),
        Some(argument("steps", "value"))
    );
}

#[test]
fn pressing_the_shown_tab_changes_nothing_and_any_press_closes_an_open_chooser() {
    let mut app = app_with(mixed_project());
    tab(&mut app, EditorTab::Envelopes);
    let shown = (choice(&app), key(&app));
    send(
        &mut app,
        Inspect::OpenChooser(TrackId(1), 0, chooser::Which::Control),
    );
    tab(&mut app, EditorTab::Envelopes);
    assert!(app.overlay.is_none());
    assert_eq!((choice(&app), key(&app)), shown);
}

#[test]
fn show_envelope_from_overview_or_events_lands_on_the_envelopes_tab() {
    for from in [EditorTab::Overview, EditorTab::Events] {
        let mut app = app_with(mixed_project());
        tab(&mut app, from);
        let _ = crate::update::update(&mut app, Root::ShowEnvelope(field_of(&volume())));
        assert_eq!(choice(&app).tab, EditorTab::Envelopes);
        assert_eq!(choice(&app).one_lane(), Some(&volume()));
    }
}

#[test]
fn each_clip_keeps_its_own_tab() {
    let mut app = app_with(mixed_project());
    tab(&mut app, EditorTab::Events);
    let views = &app.clip_view.editor.views;
    assert_eq!(
        views.choice(app.project(), TrackId(1), ClipId(99)).tab,
        EditorTab::Overview,
        "a clip seen for the first time opens on Overview"
    );
    assert_eq!(
        views.choice(app.project(), TrackId(1), clip_id(&app)).tab,
        EditorTab::Events
    );
}

#[test]
fn the_tab_capture_hook_presses_each_tab_through_its_handler() {
    let mut app = app_with(mixed_project());
    for tab in EditorTab::ALL {
        capture(&mut app, tab.name());
        assert_eq!(choice(&app).tab, tab);
    }
    assert_eq!(choice(&app).one_lane(), None);
    capture(&mut app, "tab-envelopes");
    assert_eq!(choice(&app).one_lane(), Some(&argument("opacity", "value")));
}

#[test]
fn the_chooser_capture_hooks_open_each_chooser_on_the_envelopes_tab() {
    for (scenario, which) in [
        ("device-chooser", chooser::Which::Device),
        ("control-chooser", chooser::Which::Control),
    ] {
        let mut app = app_with(mixed_project());
        capture(&mut app, scenario);
        assert_eq!(choice(&app).one_lane(), Some(&argument("opacity", "value")));
        let _ = capture_chooser(&mut app, scenario);
        assert!(matches!(app.overlay, Some(Overlay::Chooser(open)) if open.which == which));
    }
}

/// In the narrowest window the Envelopes bar's choosers and Linked stand inside the clip editor, one
/// after another. The choosers have narrowed, and are still wide enough for a name.
#[test]
fn the_envelopes_bar_stays_inside_the_narrowest_window() {
    use crate::control_focus::{ControlOwner, View};
    use crate::device_chain::typing_tests::Window;
    use crate::dividers::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH};
    use crate::drafts::ControlId;
    use crate::style::detail;
    for scenario in ["opacity", "opacity-unlinked"] {
        let mut app = app_with(mixed_project());
        capture(&mut app, scenario);
        let size = iced::Size::new(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT);
        let window = Window::new(app).sized(size);
        let owner = ControlOwner::ClipSlot(TrackId(1), 0);
        let [device, control, link] = ["device-chooser", "control-chooser", "lane-link"]
            .map(|name| window.bounds(ControlId::action(View::Clip, name, owner)));
        let end = MIN_WINDOW_WIDTH - f32::from(detail::PANEL_INSET);
        assert!(link.x + link.width <= end, "{scenario}: {link:?}");
        assert!(control.x + control.width < link.x, "{control:?} {link:?}");
        assert!(
            device.x + device.width < control.x,
            "{device:?} {control:?}"
        );
        assert!(
            device.width >= 55.0 && control.width == device.width,
            "{device:?}"
        );
    }
}

#[test]
fn each_tab_has_its_own_help() {
    let help: Vec<_> = EditorTab::ALL.iter().map(|t| t.help()).collect();
    assert_eq!(
        help,
        [
            crate::info::Id::EditorTabEvents,
            crate::info::Id::EditorTabEnvelopes,
            crate::info::Id::EditorTabOverview,
            crate::info::Id::EditorTabScript,
        ]
    );
    for tab in EditorTab::ALL {
        assert!(tab.help().entry().title.starts_with(tab.label()));
    }
}

fn open_chooser_state(app: &App) -> chooser::OpenChooser {
    let Some(Overlay::Chooser(open)) = app.overlay else {
        panic!("a chooser is open");
    };
    open
}

#[test]
fn a_chooser_opens_pending_and_takes_its_place_when_its_face_is_measured() {
    let mut app = app_with(mixed_project());
    send(
        &mut app,
        Inspect::OpenChooser(TrackId(1), 0, chooser::Which::Control),
    );
    assert!(open_chooser_state(&app).pending, "no list is drawn yet");
    let face = iced::Rectangle::new(iced::Point::new(120.0, 300.0), iced::Size::new(110.0, 20.0));
    // An answer for the other chooser, or for none, changes nothing.
    let other = Root::ChooserAnchored(TrackId(1), 0, chooser::Which::Device, Some(face));
    let _ = crate::update::update(&mut app, other);
    assert!(open_chooser_state(&app).pending);
    let answer = Root::ChooserAnchored(TrackId(1), 0, chooser::Which::Control, Some(face));
    let _ = crate::update::update(&mut app, answer);
    let open = open_chooser_state(&app);
    assert!(!open.pending);
    assert_eq!(
        open.at,
        crate::control::menu::Anchor::below(face, chooser::FACE_GAP)
    );
}

#[test]
fn a_chooser_whose_face_cannot_be_found_closes() {
    let mut app = app_with(mixed_project());
    send(
        &mut app,
        Inspect::OpenChooser(TrackId(1), 0, chooser::Which::Device),
    );
    let lost = Root::ChooserAnchored(TrackId(1), 0, chooser::Which::Device, None);
    let _ = crate::update::update(&mut app, lost);
    assert!(app.overlay.is_none());
}

/// Where the list of `rows` rows opens for a face at `face` in a window of `window`.
fn list_corner(
    face: iced::Rectangle,
    window: iced::Size,
    rows: usize,
) -> (iced::Point, iced::Size) {
    let open =
        chooser::OpenChooser::at_click(TrackId(1), 0, chooser::Which::Control, face.position())
            .anchored(face);
    let content = crate::control::menu::capped_height(std::iter::repeat_n(true, rows), 14);
    let size = iced::Size::new(
        190.0,
        crate::control::menu::panel_height(crate::control::pixels::Pixels::UNFITTED, content),
    );
    (open.at.place(size, window), size)
}

#[test]
fn a_chooser_list_hangs_below_its_face_with_the_left_edges_aligned() {
    let window = iced::Size::new(1400.0, 760.0);
    let face = iced::Rectangle::new(iced::Point::new(264.0, 300.0), iced::Size::new(110.0, 20.0));
    let (at, size) = list_corner(face, window, 8);
    assert_eq!(at.x, face.x);
    assert!(at.y >= face.y + face.height, "below the face, not over it");
    assert!(at.y + size.height <= window.height);
}

#[test]
fn a_chooser_list_near_the_bottom_edge_opens_above_its_face_and_inside_the_window() {
    let window = iced::Size::new(1400.0, 760.0);
    // The bottom bar's faces at 1400 x 760: the Control chooser's list is 14 rows tall.
    for y in [700.0, 718.0, 735.0] {
        let face = iced::Rectangle::new(iced::Point::new(378.0, y), iced::Size::new(110.0, 20.0));
        let (at, size) = list_corner(face, window, 20);
        assert!(
            at.y >= 0.0 && at.y + size.height <= window.height,
            "inside the window at y={y}"
        );
        assert!(
            at.y + size.height <= face.y - chooser::FACE_GAP,
            "clear of the face by its gap, above it, at y={y}: list {}..{} face {}",
            at.y,
            at.y + size.height,
            face.y
        );
        assert!(at.x + size.width <= window.width);
    }
}
