use super::*;
use crate::inspector::event_editor::content::{Item, Move, Selection};
use crate::inspector::lane_model::tests::mixed_project;
use qtable_engine::model::{AutomationEnvelope, Axis};

fn setup() -> (App, ClipKey) {
    setup_project(mixed_project())
}
fn setup_project(project: qtable_engine::model::Project) -> (App, ClipKey) {
    let mut app = App::new(
        qtable_engine::engine::Engine::new(project).unwrap(),
        "120".into(),
        None,
    );
    app.selection.clip = Some(crate::grid::Selection {
        track: TrackId(1),
        slot: 0,
    });
    app.selection.inspector_tab = crate::inspector_panel::Tab::Clip;
    app.chrome.detail_open = true;
    app.focus = crate::focus::Focus::Detail;
    reconcile(&mut app);
    let key = ClipKey {
        track: TrackId(1),
        slot: 0,
        id: app.project().clip(TrackId(1), 0).unwrap().id,
        epoch: app.clip_view.editor.epoch,
    };
    (app, key)
}
fn range(app: &mut App, key: ClipKey, span: Range<BeatTime>) {
    let clip = clip_owned(app, key).unwrap();
    let lanes = lanes::identities(&clip)
        .iter()
        .filter_map(|i| i.owned())
        .collect();
    content::apply(app, Selection::time(key, span, lanes));
}
fn gesture(app: &App, key: ClipKey, dt: f32, dv: f32, copy: bool) -> Move {
    Move {
        key,
        revision: app.project_revision(),
        from: iced::Point::ORIGIN,
        to: iced::Point::new(dt, dv),
        copy,
        moved: true,
        time_scale: 1.0,
        value_scale: 0.01,
        row: 0,
    }
}

#[test]
fn events_paste_from_a_mixed_clipboard_pastes_hits_only() {
    let (mut app, key) = setup();
    range(&mut app, key, BeatTime(480)..BeatTime(2880));
    shortcut(&mut app, Shortcut::Copy);
    let original = clip_owned(&app, key).unwrap();
    crate::inspector::lane_view::choose_tab(
        &mut app,
        key.track,
        key.slot,
        crate::inspector::lane_view::EditorTab::Events,
    );
    let reference = original.events[0].definition.clone();
    content::apply(
        &mut app,
        Selection::time(
            key,
            BeatTime(0)..BeatTime(0),
            vec![lanes::Identity::Event(reference.event().unwrap().clone())],
        ),
    );
    shortcut(&mut app, Shortcut::Paste);
    let after = clip_owned(&app, key).unwrap();
    assert_ne!(after.events, original.events);
    assert_eq!(after.lanes, original.lanes);
    assert!(
        app.clip_view
            .editor
            .content
            .as_ref()
            .unwrap()
            .points
            .is_empty()
    );
}
#[test]
fn range_delete_and_cut_keep_edge_points_and_add_none_in_one_revision() {
    for start in [BeatTime::ZERO, BeatTime(960)] {
        for command in [Shortcut::Delete, Shortcut::Cut] {
            let (mut app, key) = setup();
            let before = clip_owned(&app, key).unwrap();
            range(&mut app, key, start..BeatTime(2880));
            shortcut(&mut app, command);
            assert_eq!(app.project_revision(), 1);
            let after = clip_owned(&app, key).unwrap();
            assert!(
                after
                    .events
                    .iter()
                    .all(|e| !(start..BeatTime(2880)).contains(&e.position))
            );
            for old in before.lanes.iter().filter_map(|l| l.envelope()) {
                assert_eq!(
                    points(&after, &old.target),
                    old.points
                        .iter()
                        .filter(|p| p.time <= start || p.time >= BeatTime(2880))
                        .cloned()
                        .collect::<Vec<_>>()
                );
            }
            assert_eq!(
                app.clip_view.editor.clipboard.is_some(),
                command == Shortcut::Cut
            );
        }
    }
}
#[test]
fn duplicate_overwrites_following_range_and_selects_copy_without_changing_clipboard() {
    let (mut app, key) = setup();
    range(&mut app, key, BeatTime(960)..BeatTime(1920));
    let selection = app.clip_view.editor.content.clone().unwrap();
    let before = clip_owned(&app, key).unwrap();
    shortcut(&mut app, Shortcut::Duplicate);
    assert_eq!(app.project_revision(), 1);
    let after = clip_owned(&app, key).unwrap();
    assert_eq!(
        after
            .events
            .iter()
            .filter(|e| (BeatTime(1920)..BeatTime(2880)).contains(&e.position))
            .map(|e| (&e.definition, e.position, e.arguments.clone()))
            .collect::<Vec<_>>(),
        selection
            .hits
            .iter()
            .map(|i| {
                let e = &before.events[*i];
                (
                    &e.definition,
                    BeatTime(e.position.ticks() + 960),
                    e.arguments.clone(),
                )
            })
            .collect::<Vec<_>>()
    );
    assert_eq!(
        app.clip_view.editor.content.as_ref().unwrap().range,
        BeatTime(1920)..BeatTime(2880)
    );
    assert!(app.clip_view.editor.clipboard.is_none());
}
#[test]
fn duplicate_and_paste_over_a_jump_pair_keep_the_arriving_and_incoming_values() {
    for command in [Shortcut::Duplicate, Shortcut::Paste] {
        let (mut app, key) = setup();
        range(&mut app, key, BeatTime::ZERO..BeatTime(1920));
        if command == Shortcut::Paste {
            shortcut(&mut app, Shortcut::Copy);
            range(&mut app, key, BeatTime(1920)..BeatTime(1920));
        }
        shortcut(&mut app, command);
        assert_eq!(app.project_revision(), 1, "{command:?}");
        let after = clip_owned(&app, key).unwrap();
        after.validate().unwrap();
        let mode = after
            .lanes
            .iter()
            .filter_map(|l| l.envelope())
            .find(|e| e.target.parameter.0 == "mode")
            .unwrap();
        assert_eq!(
            mode.points
                .iter()
                .filter(|p| p.time == BeatTime(1920))
                .map(|p| p.value)
                .collect::<Vec<_>>(),
            vec![2.0, 0.0]
        );
        assert_eq!(
            app.clip_view.editor.content.as_ref().unwrap().range,
            BeatTime(1920)..BeatTime(3840)
        );
    }
}

#[test]
fn repeated_duplicate_on_volume_collapses_equal_value_pairs() {
    let (mut app, key) = setup();
    let clip = clip_owned(&app, key).unwrap();
    let target = clip
        .lanes
        .iter()
        .filter_map(|l| l.envelope())
        .find(|e| e.target.parameter.0 == "level")
        .unwrap()
        .target
        .clone();
    content::apply(
        &mut app,
        Selection::time(
            key,
            BeatTime::ZERO..BeatTime(960),
            vec![lanes::Identity::Envelope(target.clone())],
        ),
    );
    for revision in 1..=4 {
        shortcut(&mut app, Shortcut::Duplicate);
        assert_eq!(app.project_revision(), revision);
        let clip = clip_owned(&app, key).unwrap();
        let points = points(&clip, &target);
        clip.validate().unwrap();
        assert!(
            points
                .windows(2)
                .all(|w| w[0].time != w[1].time || w[0].value != w[1].value)
        );
        if revision == 4 {
            // Each copy overwrites what follows and steps back at its end, as Live's ⌘D does:
            // the flat 0.7 runs on to 4800, then jumps back to the held 0.9.
            let at = |time| {
                points
                    .iter()
                    .filter(|p| p.time == BeatTime(time))
                    .map(|p| p.value)
                    .collect::<Vec<_>>()
            };
            assert_eq!(at(3840), vec![0.7]);
            assert_eq!(at(4800), vec![0.7, 0.9]);
        }
        assert_eq!(
            app.clip_view.editor.content.as_ref().unwrap().range,
            BeatTime(revision * 960)..BeatTime((revision + 1) * 960)
        );
    }
}

#[test]
fn one_lane_envelope_copy_pastes_onto_parameter_in_view() {
    let (mut app, key) = setup();
    let clip = clip_owned(&app, key).unwrap();
    let targets: Vec<_> = clip
        .lanes
        .iter()
        .filter_map(|l| l.envelope())
        .map(|e| e.target.clone())
        .collect();
    let source = targets[0].clone();
    // Position y has an empty, continuous 0..100 envelope.
    let destination = targets[4].clone();
    content::apply(
        &mut app,
        Selection::time(
            key,
            BeatTime(960)..BeatTime(2880),
            vec![lanes::Identity::Envelope(source.clone())],
        ),
    );
    shortcut(&mut app, Shortcut::Copy);
    crate::inspector::lane_view::choose_control(&mut app, key.track, key.slot, destination.clone());
    let key = ClipKey {
        epoch: app.clip_view.editor.epoch,
        ..key
    };
    content::apply(
        &mut app,
        Selection::time(
            key,
            BeatTime(3840)..BeatTime(3840),
            vec![lanes::Identity::Envelope(destination.clone())],
        ),
    );
    shortcut(&mut app, Shortcut::Paste);
    let after = clip_owned(&app, key).unwrap();
    assert_eq!(points(&after, &source), points(&clip, &source));
    assert_eq!(
        points(&after, &destination)
            .iter()
            .map(|p| p.time)
            .collect::<Vec<_>>(),
        // Besides its two points, the copy carries the line's values at the range edges (Live).
        vec![
            BeatTime(3840),
            BeatTime(4080),
            BeatTime(5280),
            BeatTime(5760)
        ]
    );
    assert_eq!(app.project_revision(), 1);
}
#[test]
fn picked_delete_removes_only_one_equal_time_point_and_one_hit() {
    let (mut app, key) = setup();
    let clip = clip_owned(&app, key).unwrap();
    let picks: Vec<Item> = Selection::items(&clip)
        .into_iter()
        .map(|(i, _)| i)
        .filter(|i| {
            matches!(&i.lane,lanes::Identity::Envelope(t) if t.parameter.0=="mode")
                && i.time == BeatTime(1920)
                && i.ordinal == 1
        })
        .collect();
    assert_eq!(picks.len(), 1);
    let target = match &picks[0].lane {
        lanes::Identity::Envelope(t) => t.clone(),
        _ => unreachable!(),
    };
    let mut selection = Selection::time(key, BeatTime(1920)..BeatTime(1921), vec![]);
    selection.picks = Some(picks);
    content::apply(&mut app, selection);
    shortcut(&mut app, Shortcut::Delete);
    let after = clip_owned(&app, key).unwrap();
    assert_eq!(after.events, clip.events);
    assert_eq!(
        points(&after, &target)
            .iter()
            .filter(|p| p.time == BeatTime(1920))
            .map(|p| p.value)
            .collect::<Vec<_>>(),
        vec![2.0]
    );
    assert_eq!(app.project_revision(), 1);
}
#[test]
fn mixed_move_preview_matches_release_preserves_gap_and_is_one_edit() {
    let (mut app, key) = setup();
    range(&mut app, key, BeatTime(960)..BeatTime(1500));
    let clip = clip_owned(&app, key).unwrap();
    let selection = app.clip_view.editor.content.clone().unwrap();
    let model = LaneModel::build(app.project(), key.track, &clip);
    let drag = gesture(&app, key, 1920.0, -10.0, false);
    let (preview, _, _) = super::preview(&model, &clip, &selection, &drag, Grid::Off, false);
    assert_eq!(app.project_revision(), 0);
    app.clip_view.editor.grid = Grid::Off;
    commit_move(&mut app, drag);
    assert_eq!(clip_owned(&app, key).unwrap(), preview);
    assert_eq!(app.project_revision(), 1);
    // Untouched hits between source and destination survive the union write.
    for e in clip
        .events
        .iter()
        .filter(|e| e.position >= BeatTime(1500) && e.position < BeatTime(2880))
    {
        assert!(preview.events.contains(e));
    }
}
#[test]
fn alt_drag_keeps_source_and_leftward_motion_clamps_selection_as_a_unit() {
    let (mut app, key) = setup();
    range(&mut app, key, BeatTime(960)..BeatTime(1500));
    let before = clip_owned(&app, key).unwrap();
    let drag = gesture(&app, key, 1920.0, 0.0, true);
    commit_move(&mut app, drag);
    let after = clip_owned(&app, key).unwrap();
    for e in before
        .events
        .iter()
        .filter(|e| (BeatTime(960)..BeatTime(1500)).contains(&e.position))
    {
        assert!(after.events.contains(e));
    }
    let selection = app.clip_view.editor.content.as_ref().unwrap();
    let drag = gesture(&app, key, -99999.0, 0.0, false);
    assert_eq!(deltas(selection, &drag, Grid::Sixteenth, false).0, -2880);
}
#[test]
fn invalid_destination_is_atomic_and_reports_only_status() {
    let (mut app, key) = setup();
    range(&mut app, key, BeatTime(960)..BeatTime(2880));
    shortcut(&mut app, Shortcut::Copy);
    // Invalid identity cannot create a new event definition through ReplaceRange.
    let clipboard = app.clip_view.editor.clipboard.as_mut().unwrap();
    for (key, data) in &mut clipboard.lanes {
        if let (LaneKey::Events(r), LaneContent::Hits(hits)) = (key, data) {
            r.key = qtable_engine::model::EntryKey("gone".into());
            for h in hits {
                h.definition = r.clone().into();
            }
        }
    }
    let before = app.project().clone();
    let selection = app.clip_view.editor.content.clone();
    shortcut(&mut app, Shortcut::Paste);
    assert_eq!(app.project(), &before);
    assert_eq!(app.clip_view.editor.content, selection);
    assert!(app.status.message().is_some());
}

#[test]
fn picked_zero_point_delete_and_cut_succeed_in_one_mixed_transaction() {
    for command in [Shortcut::Delete, Shortcut::Cut] {
        let (mut app, key) = setup();
        let clip = clip_owned(&app, key).unwrap();
        let mut picks: Vec<_> = Selection::items(&clip)
            .into_iter()
            .map(|(i, _)| i)
            .filter(|i| matches!(i.lane, lanes::Identity::Envelope(_)) && i.time == BeatTime::ZERO)
            .take(1)
            .collect();
        let target = match &picks[0].lane {
            lanes::Identity::Envelope(t) => t.clone(),
            _ => unreachable!(),
        };
        picks.push(
            Selection::items(&clip)
                .into_iter()
                .map(|(i, _)| i)
                .find(|i| matches!(i.lane, lanes::Identity::Event(_)))
                .unwrap(),
        );
        let mut selection = Selection::time(key, BeatTime::ZERO..BeatTime(1), vec![]);
        selection.picks = Some(picks);
        content::apply(&mut app, selection);
        let selection = app.clip_view.editor.content.clone().unwrap();
        let copied = copy(&clip, &selection, app.clip_view.editor.grid.ticks(), |_| {
            None
        });
        shortcut(&mut app, command);
        assert_eq!(app.project_revision(), 1);
        let mut expected = clip.clone();
        expected.events.remove(selection.hits[0]);
        let envelope = expected
            .lanes
            .iter_mut()
            .find_map(|l| match l {
                qtable_engine::model::Lane::Envelope(e) if e.target == target => Some(e),
                _ => None,
            })
            .unwrap();
        envelope.points.remove(0);
        assert_eq!(clip_owned(&app, key).unwrap(), expected);
        assert_eq!(
            app.clip_view.editor.clipboard.as_ref(),
            (command == Shortcut::Cut).then_some(&copied)
        );
        assert_eq!(
            app.clip_view.editor.content.as_ref().unwrap().insert_mark(),
            Some(BeatTime::ZERO)
        );
    }
}

#[test]
fn picked_zero_point_move_preview_matches_release_and_preserves_other_content() {
    // Move away from zero, back to zero, vertically at zero, and copy from zero.
    for (from, dt, dv, copy) in [
        (0, 960.0, 0.0, false),
        (1200, -1200.0, 0.0, false),
        (0, 0.0, -10.0, false),
        (0, 960.0, 0.0, true),
    ] {
        let (mut app, key) = setup();
        let clip = clip_owned(&app, key).unwrap();
        let item = Selection::items(&clip)
            .into_iter()
            .map(|(i, _)| i)
            .find(|i| {
                matches!(&i.lane, lanes::Identity::Envelope(t) if t.parameter.0 == "opacity")
                    && i.time == BeatTime(from)
            })
            .unwrap();
        let target = match &item.lane {
            lanes::Identity::Envelope(t) => t.clone(),
            _ => unreachable!(),
        };
        let mut selection = Selection::time(key, item.time..BeatTime(from + 1), vec![]);
        selection.picks = Some(vec![item]);
        content::apply(&mut app, selection);
        let selection = app.clip_view.editor.content.clone().unwrap();
        let model = LaneModel::build(app.project(), key.track, &clip);
        let drag = gesture(&app, key, dt, dv, copy);
        let (preview, _, next) = super::preview(&model, &clip, &selection, &drag, Grid::Off, false);
        app.clip_view.editor.grid = Grid::Off;
        commit_move(&mut app, drag);
        assert_eq!(app.project_revision(), 1);
        assert_eq!(clip_owned(&app, key).unwrap(), preview);
        assert_eq!(app.clip_view.editor.content.as_ref().unwrap(), &next);
        assert_eq!(next.count(), 1);
        assert_eq!(next.range.start, BeatTime((from as i64 + dt as i64) as u64));
        let mut expected = points(&clip, &target);
        let mut moved = expected
            .iter()
            .find(|p| p.time == BeatTime(from))
            .unwrap()
            .clone();
        if !copy {
            expected.retain(|p| p.time != moved.time);
        }
        moved.time = next.range.start;
        moved.value -= f64::from(dv) * 0.01;
        expected.push(moved);
        expected.sort_by_key(|p| p.time);
        assert_eq!(points(&preview, &target), expected);
        assert_eq!(preview.events, clip.events);
        for e in clip
            .lanes
            .iter()
            .filter_map(|l| l.envelope())
            .filter(|e| e.target != target)
        {
            assert_eq!(points(&preview, &e.target), e.points);
        }
    }
}

#[test]
fn moving_second_equal_time_pick_selects_its_new_ordinal() {
    let (mut app, key) = setup();
    let clip = clip_owned(&app, key).unwrap();
    let item = Selection::items(&clip)
        .into_iter()
        .map(|(i, _)| i)
        .find(|i| {
            matches!(&i.lane,lanes::Identity::Envelope(t) if t.parameter.0=="mode")
                && i.time == BeatTime(1920)
                && i.ordinal == 1
        })
        .unwrap();
    let mut selection = Selection::time(key, item.time..BeatTime(1921), vec![]);
    selection.picks = Some(vec![item]);
    content::apply(&mut app, selection);
    let drag = gesture(&app, key, 480.0, 0.0, false);
    commit_move(&mut app, drag);
    let selection = app.clip_view.editor.content.as_ref().unwrap();
    assert_eq!(selection.count(), 1);
    assert_eq!(selection.picks.as_ref().unwrap()[0].ordinal, 0);
    assert_eq!(selection.range.start, BeatTime(2400));
}

#[test]
fn hit_menu_keeps_the_selected_region_for_copy_and_delete() {
    let (mut app, key) = setup();
    range(&mut app, key, BeatTime(960)..BeatTime(2880));
    let selection = app.clip_view.editor.content.clone().unwrap();
    let clip = clip_owned(&app, key).unwrap();
    let click = menu::Click {
        key,
        revision: app.project_revision(),
        lane: lanes::Identity::Event(
            clip.events[selection.hits[0]]
                .definition
                .event()
                .unwrap()
                .clone(),
        ),
        under: menu::Under::Hit(selection.hits[0]),
    };
    let open = |app: &mut App| {
        let target = menu::open(app, click.clone()).unwrap();
        assert!(app.overlay.is_some());
        target
    };
    let target = open(&mut app);
    assert_eq!(app.clip_view.editor.content, Some(selection.clone()));
    assert_eq!(target.clicked, menu::Clicked::TimeSelection);
    menu::command(&mut app, target, menu::ContentCommand::Key(Shortcut::Copy));
    assert_eq!(
        app.clip_view.editor.clipboard.as_ref().unwrap().lanes.len(),
        selection.lanes.len()
    );
    let target = open(&mut app);
    menu::command(
        &mut app,
        target,
        menu::ContentCommand::Key(Shortcut::Delete),
    );
    assert_eq!(app.project_revision(), 1);
    let clip = clip_owned(&app, key).unwrap();
    assert!(
        clip.events
            .iter()
            .all(|e| !selection.range.contains(&e.position))
    );
}

#[test]
fn all_lanes_paste_filters_unlinked_destinations_and_reports_when_none_remain() {
    let mut project = mixed_project();
    let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
    let region = clip.region();
    let envelope = clip
        .lanes
        .iter_mut()
        .find_map(|l| match l {
            qtable_engine::model::Lane::Envelope(e) => Some(e),
            _ => None,
        })
        .unwrap();
    envelope.region = Some(region);
    let target = envelope.target.clone();
    let (mut app, key) = setup_project(project);
    crate::inspector::lane_view::choose_control(&mut app, key.track, key.slot, target.clone());
    let key = ClipKey {
        epoch: app.clip_view.editor.epoch,
        ..key
    };
    content::apply(
        &mut app,
        Selection::time(
            key,
            BeatTime::ZERO..BeatTime(960),
            vec![lanes::Identity::Envelope(target.clone())],
        ),
    );
    shortcut(&mut app, Shortcut::Copy);
    let copied = app.clip_view.editor.clipboard.clone().unwrap();
    assert_eq!(copied.lanes.len(), 1);
    crate::inspector::lane_view::choose_tab(
        &mut app,
        key.track,
        key.slot,
        crate::inspector::lane_view::EditorTab::Overview,
    );
    let key = ClipKey {
        epoch: app.clip_view.editor.epoch,
        ..key
    };
    range(&mut app, key, BeatTime(2880)..BeatTime(2880));
    let before = app.project().clone();
    let selection = app.clip_view.editor.content.clone();
    shortcut(&mut app, Shortcut::Paste);
    assert_eq!(app.project(), &before);
    assert_eq!(app.project_revision(), 0);
    assert_eq!(app.clip_view.editor.content, selection);
    assert_eq!(app.clip_view.editor.clipboard, Some(copied.clone()));
    assert_eq!(
        app.status.message(),
        Some("Unlinked lanes can only be pasted in their One lane view")
    );
    assert_eq!(app.status.severity(), crate::status::Severity::Notice);

    // A mixed clipboard still pastes its editable lanes, without touching the unlinked one.
    let clip = clip_owned(&app, key).unwrap();
    range(&mut app, key, BeatTime::ZERO..BeatTime(960));
    shortcut(&mut app, Shortcut::Copy);
    app.clip_view
        .editor
        .clipboard
        .as_mut()
        .unwrap()
        .lanes
        .extend(copied.lanes);
    range(&mut app, key, BeatTime(2880)..BeatTime(2880));
    shortcut(&mut app, Shortcut::Paste);
    assert_eq!(app.project_revision(), 1);
    assert_eq!(
        points(&clip_owned(&app, key).unwrap(), &target),
        points(&clip, &target)
    );
    assert!(
        !app.clip_view
            .editor
            .content
            .as_ref()
            .unwrap()
            .lanes
            .contains(&lanes::Identity::Envelope(target))
    );
}

/// The mixed project with Volume as `points` (time, value, curve), and that lane alone in a
/// time selection over `span`.
fn volume_ramp(points: &[(u64, f64, f32)], span: Range<BeatTime>) -> (App, ClipKey, ArgumentRef) {
    let mut project = mixed_project();
    let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
    let volume = clip
        .lanes
        .iter_mut()
        .filter_map(|l| match l {
            qtable_engine::model::Lane::Envelope(e) => Some(e),
            _ => None,
        })
        .find(|e| e.target.parameter.0 == "level")
        .unwrap();
    volume.points = points
        .iter()
        .map(|&(t, value, curve)| Breakpoint::new(BeatTime(t), value).curved(curve))
        .collect();
    let target = volume.target.clone();
    let (mut app, key) = setup_project(project);
    content::apply(
        &mut app,
        Selection::time(key, span, vec![lanes::Identity::Envelope(target.clone())]),
    );
    (app, key, target)
}
fn listed(app: &App, key: ClipKey, target: &ArgumentRef) -> Vec<(u64, f64)> {
    points(&clip_owned(app, key).unwrap(), target)
        .iter()
        .map(|p| (p.time.ticks(), (p.value * 1e6).round() / 1e6))
        .collect()
}

#[test]
fn a_range_between_points_copies_the_line_and_repeated_duplicate_builds_a_sawtooth() {
    // Live 12 (recording): ⌘D on a 16th in
    // the middle of a ramp inserts a copy rising from the curve's value at the selection start
    // to its value at the end, then steps back to the curve.
    let (mut app, key, volume) = volume_ramp(&[(0, 0.0, 0.0), (3840, 1.0, 0.0)], {
        BeatTime(960)..BeatTime(1200)
    });
    shortcut(&mut app, Shortcut::Copy);
    let copied = app.clip_view.editor.clipboard.clone().unwrap();
    assert_eq!(
        copied.lanes[0].1,
        LaneContent::Points(vec![
            Breakpoint::new(BeatTime(0), 0.25),
            Breakpoint::new(BeatTime(240), 0.3125),
        ])
    );
    for revision in 1..=3 {
        shortcut(&mut app, Shortcut::Duplicate);
        assert_eq!(app.project_revision(), revision);
        clip_owned(&app, key).unwrap().validate().unwrap();
    }
    assert_eq!(
        listed(&app, key, &volume),
        [
            (0, 0.0),
            (1200, 0.3125),
            (1200, 0.25),
            (1440, 0.3125),
            (1440, 0.25),
            (1680, 0.3125),
            (1680, 0.25),
            (1920, 0.3125),
            (1920, 0.5),
            (3840, 1.0),
        ]
    );
    assert_eq!(
        app.clip_view.editor.content.as_ref().unwrap().range,
        BeatTime(1680)..BeatTime(1920)
    );
}

#[test]
fn a_curved_segment_cut_by_the_range_keeps_its_shape_on_both_sides() {
    let (mut app, key, volume) = volume_ramp(
        &[(0, 0.0, 0.5), (3840, 1.0, 0.0)],
        BeatTime(960)..BeatTime(1920),
    );
    let before = AutomationEnvelope {
        region: None,
        target: volume.clone(),
        points: points(&clip_owned(&app, key).unwrap(), &volume),
    };
    shortcut(&mut app, Shortcut::Copy);
    content::apply(
        &mut app,
        Selection::time(
            key,
            BeatTime(2880)..BeatTime(2880),
            vec![lanes::Identity::Envelope(volume.clone())],
        ),
    );
    shortcut(&mut app, Shortcut::Paste);
    let after = AutomationEnvelope {
        region: None,
        target: volume.clone(),
        points: points(&clip_owned(&app, key).unwrap(), &volume),
    };
    let value = |e: &AutomationEnvelope, t: u64| e.value_at(t as f64, Axis::Continuous).unwrap();
    // Before the paste the curve is untouched: its first point still shapes it exactly.
    for t in (0..2880).step_by(120) {
        assert!((value(&after, t) - value(&before, t)).abs() < 1e-12, "{t}");
    }
    // The pasted copy follows the copied stretch of the curve (a fitted split, within 3%).
    for x in (0..960).step_by(60) {
        let error = (value(&after, 2880 + x) - value(&before, 960 + x)).abs();
        assert!(error < 0.03, "{x}: {error}");
    }
    // It ends on the copied end value, then steps back to the lane's own end point.
    let at_end: Vec<_> = after
        .points
        .iter()
        .filter(|p| p.time == BeatTime(3840))
        .map(|p| p.value)
        .collect();
    assert_eq!(at_end, vec![value(&before, 1920), 1.0]);
}

#[test]
fn a_range_paste_puts_back_hits_and_points_at_its_end() {
    // The write reaches one tick past the paste end; whatever stood there stays.
    let (mut app, key) = setup();
    let before = clip_owned(&app, key).unwrap();
    range(&mut app, key, BeatTime::ZERO..BeatTime(960));
    shortcut(&mut app, Shortcut::Copy);
    let lanes = lanes::identities(&before)
        .iter()
        .filter_map(|i| i.owned())
        .collect();
    content::apply(
        &mut app,
        Selection::time(key, BeatTime(960)..BeatTime(960), lanes),
    );
    shortcut(&mut app, Shortcut::Paste);
    let after = clip_owned(&app, key).unwrap();
    after.validate().unwrap();
    let at = |clip: &Clip| {
        clip.events
            .iter()
            .filter(|e| e.position == BeatTime(1920))
            .count()
    };
    assert_eq!(at(&after), at(&before));
    // Mode's jump pair at 1920 survives whole.
    let mode = |clip: &Clip| {
        clip.lanes
            .iter()
            .filter_map(|l| l.envelope())
            .find(|e| e.target.parameter.0 == "mode")
            .unwrap()
            .points
            .iter()
            .filter(|p| p.time == BeatTime(1920))
            .map(|p| p.value)
            .collect::<Vec<_>>()
    };
    assert_eq!(mode(&after).last(), mode(&before).last());
}

#[test]
fn message_hits_pasted_into_another_clip_bring_their_messages() {
    use qtable_engine::model::{HitRef, Lane, Scene, SceneId, Slot};
    let mut project = qtable_engine::file::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/messages.ron"),
    )
    .unwrap();
    project.scenes.push(Scene::new(SceneId(2), "Scene 2"));
    let source = project.clip(TrackId(1), 0).unwrap();
    let mut empty = Clip::new(
        qtable_engine::model::ClipId(2),
        "Empty",
        source.length(),
        source.colour,
    )
    .unwrap();
    empty.events.clear();
    project.tracks[0].slots.push(Slot {
        clip: Some(empty),
        has_stop_button: true,
    });
    let (mut app, key) = setup_project(project);
    // Copy the second bar: m2's hit at 2880 and the Surface's stop at 3600.
    range(&mut app, key, BeatTime(1920)..BeatTime(3840));
    shortcut(&mut app, Shortcut::Copy);
    let copied = app.clip_view.editor.clipboard.clone().unwrap();
    assert_eq!(
        copied.carried.len(),
        3,
        "each copied message lane rides along"
    );
    // Paste at the start of the other clip, which holds no message lanes.
    app.selection.clip = Some(crate::grid::Selection {
        track: TrackId(1),
        slot: 1,
    });
    reconcile(&mut app);
    let other = ClipKey {
        track: TrackId(1),
        slot: 1,
        id: app.project().clip(TrackId(1), 1).unwrap().id,
        epoch: app.clip_view.editor.epoch,
    };
    content::apply(
        &mut app,
        Selection::time(other, BeatTime(0)..BeatTime(0), vec![]),
    );
    shortcut(&mut app, Shortcut::Paste);
    let pasted = clip_owned(&app, other).unwrap();
    let lane = pasted
        .lanes
        .iter()
        .filter_map(Lane::message)
        .find(|m| m.text() == "/trig/gain lfo sine 0.2 1.0 4s")
        .expect("m2's message came with its hit");
    let hits: Vec<_> = pasted
        .events
        .iter()
        .filter(|e| e.definition == HitRef::Message(lane.key.clone()))
        .map(|e| e.position)
        .collect();
    assert_eq!(hits, vec![BeatTime(960)]);
    // Only m2 held a hit in the copied bar: m1's and m3's lanes, copied empty, add nothing.
    assert_eq!(
        pasted.lanes.iter().filter_map(Lane::message).count(),
        1,
        "no empty message lane arrives"
    );
}

/// Slot 0 is the mixed clip with a message lane m1 = `/a 1` holding a hit at 0. Slot 1 holds
/// m1 = `/b 2` and m2 = `/a 1`, the same message under another key, and one hit at 960 on
/// `end_hit_on`. Copies bar 1 of slot 0 across all lanes (envelopes included, so the paste
/// reaches its end tick) and pastes it at the start of slot 1.
fn paste_onto_colliding_keys(end_hit_on: &str) -> (App, ClipKey) {
    use qtable_engine::model::{
        Event, HitRef, Lane, MessageKey, MessageLane, Scene, SceneId, Slot,
    };
    let message = |k: &str, text: &str| {
        Lane::Message(MessageLane::parse(MessageKey(k.into()), text).unwrap())
    };
    let bang = |at: u64, k: &str| Event {
        position: BeatTime(at),
        definition: HitRef::Message(MessageKey(k.into())),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    };
    let mut project = mixed_project();
    project.scenes.push(Scene::new(SceneId(2), "Scene 2"));
    let source = project.tracks[0].slots[0].clip.as_mut().unwrap();
    source.lanes.insert(1, message("m1", "/a 1"));
    source.events.insert(0, bang(0, "m1"));
    let mut other = Clip::new(
        qtable_engine::model::ClipId(2),
        "Other",
        BeatTime(3840),
        source.colour,
    )
    .unwrap();
    other.lanes = vec![message("m1", "/b 2"), message("m2", "/a 1")];
    other.events = vec![bang(960, end_hit_on)];
    project.tracks[0].slots.push(Slot {
        clip: Some(other),
        has_stop_button: true,
    });
    project.validate().unwrap();
    let (mut app, key) = setup_project(project);
    range(&mut app, key, BeatTime::ZERO..BeatTime(960));
    shortcut(&mut app, Shortcut::Copy);
    assert!(app.clip_view.editor.clipboard.as_ref().unwrap().ranged);
    app.selection.clip = Some(crate::grid::Selection {
        track: TrackId(1),
        slot: 1,
    });
    reconcile(&mut app);
    let other = ClipKey {
        track: TrackId(1),
        slot: 1,
        id: app.project().clip(TrackId(1), 1).unwrap().id,
        epoch: app.clip_view.editor.epoch,
    };
    content::apply(
        &mut app,
        Selection::time(other, BeatTime(0)..BeatTime(0), vec![]),
    );
    shortcut(&mut app, Shortcut::Paste);
    (app, other)
}
fn message_hits(clip: &Clip, k: &str) -> Vec<u64> {
    use qtable_engine::model::{HitRef, MessageKey};
    clip.events
        .iter()
        .filter(|e| e.definition == HitRef::Message(MessageKey(k.into())))
        .map(|e| e.position.ticks())
        .collect()
}

#[test]
fn a_paste_onto_another_clips_message_keys_keeps_what_stood_at_its_end() {
    use qtable_engine::model::MessageKey;
    // `/b`'s hit at the paste end stays on `/b`; `/a` gains none.
    let (app, other) = paste_onto_colliding_keys("m1");
    let after = clip_owned(&app, other).unwrap();
    after.validate().unwrap();
    assert_eq!(after.lanes.iter().filter_map(|l| l.message()).count(), 2);
    assert_eq!(
        message_hits(&after, "m1"),
        vec![960],
        "/b keeps its own hit"
    );
    assert_eq!(
        message_hits(&after, "m2"),
        vec![0],
        "/a has only the pasted hit"
    );
    // The selection names the lane the copy landed on, `/a` (m2 here), not `/b`.
    let selection = app.clip_view.editor.content.as_ref().unwrap();
    assert!(
        selection
            .lanes
            .contains(&lanes::Identity::Message(MessageKey("m2".into())))
    );
    assert!(
        !selection
            .lanes
            .contains(&lanes::Identity::Message(MessageKey("m1".into())))
    );
    // `/a`'s own hit at the paste end stays.
    let (app, other) = paste_onto_colliding_keys("m2");
    let after = clip_owned(&app, other).unwrap();
    assert_eq!(message_hits(&after, "m1"), Vec::<u64>::new());
    assert_eq!(
        message_hits(&after, "m2"),
        vec![0, 960],
        "/a keeps its own hit"
    );
}

/// The mixed project with an XY on Position, its lane holding `points` (time, X, Y, each number 0 to
/// 100), and that lane's target.
pub(in crate::inspector) fn project_with_a_path(
    points: &[(u64, f64, f64)],
) -> (qtable_engine::model::Project, ArgumentRef) {
    use qtable_engine::edit::{DefinitionEdit, ProjectEdit, apply};
    use qtable_engine::model::{EntryKey, FieldKey, JointControl, JointKind, JointLane, Lane};
    let mut project = mixed_project();
    let device = project.tracks[0].devices[0].id;
    let definition = project.definition_of(device).unwrap().id;
    let edit = DefinitionEdit::SetFieldJoint {
        entry: EntryKey("position".into()),
        field: FieldKey("x".into()),
        joint: Some(JointControl {
            lane: JointLane::One,
            ..JointControl::new(JointKind::Xy, 2)
        }),
    };
    apply(
        &mut project,
        ProjectEdit::EditDefinition { definition, edit },
    )
    .unwrap();
    let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
    let lane = clip
        .lanes
        .iter_mut()
        .filter_map(|lane| match lane {
            Lane::Envelope(e) => Some(e),
            _ => None,
        })
        .find(|e| e.target.parameter.0 == "position")
        .unwrap();
    lane.points = points
        .iter()
        .map(|&(time, x, y)| Breakpoint::new(BeatTime(time), x).with_rest([y]))
        .collect();
    let target = lane.target.clone();
    project.validate().unwrap();
    (project, target)
}

fn places(app: &App, key: ClipKey, target: &ArgumentRef) -> Vec<(u64, f64, f64)> {
    points(&clip_owned(app, key).unwrap(), target)
        .iter()
        .map(|p| (p.time.ticks(), p.value, p.rest[0]))
        .collect()
}

#[test]
fn a_range_of_a_controls_lane_is_copied_pasted_and_cleared_whole() {
    let (project, target) = project_with_a_path(&[(0, 0.0, 80.0), (1920, 40.0, 0.0)]);
    let (mut app, key) = setup_project(project);
    let lane = vec![lanes::Identity::Envelope(target.clone())];
    let half = BeatTime(480)..BeatTime(960);
    content::apply(&mut app, Selection::time(key, half, lane.clone()));
    shortcut(&mut app, Shortcut::Duplicate);
    assert_eq!(
        places(&app, key, &target),
        [
            (0, 0.0, 80.0),
            (960, 20.0, 40.0),
            (960, 10.0, 60.0),
            (1440, 20.0, 40.0),
            (1440, 30.0, 20.0),
            (1920, 40.0, 0.0),
        ]
    );
    let inside = BeatTime(480)..BeatTime(1500);
    content::apply(&mut app, Selection::time(key, inside, lane));
    shortcut(&mut app, Shortcut::Delete);
    assert_eq!(
        places(&app, key, &target),
        [(0, 0.0, 80.0), (1920, 40.0, 0.0)]
    );
}

#[test]
fn a_place_pasted_on_a_sliders_lane_is_refused_with_the_reason() {
    let (project, target) = project_with_a_path(&[(0, 0.0, 80.0), (1920, 40.0, 0.0)]);
    let (mut app, key) = setup_project(project);
    let range = BeatTime(0)..BeatTime(480);
    let lane = vec![lanes::Identity::Envelope(target)];
    content::apply(&mut app, Selection::time(key, range, lane));
    shortcut(&mut app, Shortcut::Copy);
    let mut copied = app.clip_view.editor.clipboard.clone().unwrap();
    let before = clip_owned(&app, key).unwrap();
    let slider = before
        .lanes
        .iter()
        .filter_map(|l| l.envelope())
        .find(|e| e.target.parameter.0 == "opacity")
        .unwrap();
    copied.lanes[0].0 = LaneKey::Envelope(slider.target.clone());
    paste(&mut app, key, BeatTime(960), copied, false);
    assert_eq!(clip_owned(&app, key).unwrap(), before);
    let said = app.status.message().unwrap();
    assert!(
        said.contains("A Place point can't be pasted on a slider's lane"),
        "{said}"
    );
}

#[test]
fn a_range_of_a_smooth_path_pasted_where_it_was_copied_changes_nothing() {
    let (mut project, target) =
        project_with_a_path(&[(0, 0.0, 80.0), (960, 90.0, 10.0), (1920, 40.0, 0.0)]);
    let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
    let lanes = clip.lanes.iter_mut().filter_map(|lane| match lane {
        qtable_engine::model::Lane::Envelope(e) => Some(e),
        _ => None,
    });
    for lane in lanes.filter(|lane| lane.target == target) {
        lane.points[1].way = qtable_engine::model::Way::Smooth;
    }
    let (mut app, key) = setup_project(project);
    let before = points(&clip_owned(&app, key).unwrap(), &target);
    let lane = vec![lanes::Identity::Envelope(target.clone())];
    for range in [480..720, 480..1200] {
        let range = BeatTime(range.start)..BeatTime(range.end);
        content::apply(&mut app, Selection::time(key, range, lane.clone()));
        shortcut(&mut app, Shortcut::Copy);
        shortcut(&mut app, Shortcut::Paste);
        assert_eq!(points(&clip_owned(&app, key).unwrap(), &target), before);
    }
}

/// `volume_ramp`'s lane after a drag of its time selection by `dt` ticks, and up by a tenth.
fn dragged(points: &[(u64, f64, f32)], span: Range<u64>, dt: f32) -> Vec<(u64, f64)> {
    let (mut app, key, volume) = volume_ramp(points, BeatTime(span.start)..BeatTime(span.end));
    app.clip_view.editor.grid = Grid::Off;
    let clip = clip_owned(&app, key).unwrap();
    let selection = app.clip_view.editor.content.clone().unwrap();
    let model = LaneModel::build(app.project(), key.track, &clip);
    let drag = gesture(&app, key, dt, -10.0, false);
    let (preview, _, next) = super::preview(&model, &clip, &selection, &drag, Grid::Off, false);
    commit_move(&mut app, drag);
    let after = clip_owned(&app, key).unwrap();
    after.validate().unwrap();
    assert_eq!(after, preview, "the preview is what the release writes");
    assert_eq!(app.clip_view.editor.content, Some(next));
    assert_eq!(app.project_revision(), 1);
    listed(&app, key, &volume)
}

/// Seen in Live 12.1.1 on 2026-12-30: a point on an end splits in two, and the inner one moves.
#[test]
fn single_points_on_both_ends_of_a_dragged_selection_split_in_two() {
    let flat = [
        (0, 0.5, 0.0),
        (960, 0.5, 0.0),
        (1920, 0.5, 0.0),
        (3840, 0.5, 0.0),
    ];
    let split = [(960, 0.5), (960, 0.6), (1920, 0.6), (1920, 0.5)];
    let whole = [&[(0, 0.5)][..], &split, &[(3840, 0.5)]].concat();
    assert_eq!(dragged(&flat, 960..1920, 0.0), whole);
    // Of two at an end already, only the inner one moves.
    let jumps = [
        (0, 0.1, 0.0),
        (960, 0.2, 0.0),
        (960, 0.4, 0.0),
        (1920, 0.5, 0.0),
        (1920, 0.7, 0.0),
    ];
    assert_eq!(
        dragged(&jumps, 960..1920, 0.0),
        [(0, 0.1), (960, 0.2), (960, 0.5), (1920, 0.6), (1920, 0.7)]
    );
}

#[test]
fn a_dragged_selection_with_no_points_on_its_ends_leaves_the_line_outside_as_it_was() {
    let ramp = [(0, 0.0, 0.0), (3840, 0.8, 0.0)];
    let cut = [
        (0, 0.0),
        (960, 0.2),
        (960, 0.3),
        (1920, 0.5),
        (1920, 0.4),
        (3840, 0.8),
    ];
    assert_eq!(dragged(&ramp, 960..1920, 0.0), cut);
}

#[test]
fn a_selection_dragged_from_the_clips_very_start_leaves_one_point_there() {
    let flat = [(0, 0.5, 0.0), (1920, 0.5, 0.0), (3840, 0.5, 0.0)];
    let one = [(0, 0.6), (1920, 0.6), (1920, 0.5), (3840, 0.5)];
    assert_eq!(dragged(&flat, 0..1920, 0.0), one);
    // Nor where it begins with no point, or with two.
    let late = [(960, 0.5, 0.0), (3840, 0.5, 0.0)];
    let one = [(0, 0.6), (960, 0.6), (1920, 0.6), (1920, 0.5), (3840, 0.5)];
    assert_eq!(dragged(&late, 0..1920, 0.0), one);
    let two = [(0, 0.1, 0.0), (0, 0.5, 0.0), (3840, 0.5, 0.0)];
    let one = [(0, 0.6), (1920, 0.6), (1920, 0.5), (3840, 0.5)];
    assert_eq!(dragged(&two, 0..1920, 0.0), one);
}

#[test]
fn a_selection_dragged_later_takes_both_its_ends_along() {
    let flat = [
        (0, 0.5, 0.0),
        (960, 0.5, 0.0),
        (1200, 0.5, 0.0),
        (3840, 0.5, 0.0),
    ];
    let moved = [
        (0, 0.5),
        (960, 0.5),
        (1200, 0.5),
        (1920, 0.5),
        (1920, 0.6),
        (2160, 0.6),
        (2160, 0.5),
        (3840, 0.5),
    ];
    assert_eq!(dragged(&flat, 960..1200, 960.0), moved);
}

/// A lane that holds each level to the next point has no line to cut, so the points on the end stay; but at
/// the clip's start only the point that moved is left.
#[test]
fn a_selection_dragged_on_a_lane_of_levels_takes_the_points_short_of_its_end() {
    let (mut app, key) = setup();
    let clip = clip_owned(&app, key).unwrap();
    let mode = (clip.lanes.iter().filter_map(|lane| lane.envelope()))
        .find(|lane| lane.target.parameter.0 == "mode")
        .unwrap()
        .target
        .clone();
    let lane = lanes::Identity::Envelope(mode.clone());
    let selection = Selection::time(key, BeatTime(0)..BeatTime(1920), vec![lane]);
    content::apply(&mut app, selection);
    app.clip_view.editor.grid = Grid::Off;
    let drag = gesture(&app, key, 0.0, -40.0, false);
    commit_move(&mut app, drag);
    let after = listed(&app, key, &mode);
    assert_eq!(after, [(0, 1.0), (1920, 2.0), (1920, 3.0), (3840, 1.0)]);
}

/// Hue goes once round the wheel. Wherever the selection doesn't land, in the gap it leaves too, the colours
/// stay, while it is dragged and after.
#[test]
fn a_selection_dragged_on_the_long_way_round_the_wheel_leaves_the_other_colours_as_they_were() {
    use crate::inspector::lane_kind::tests::{glow, glowing, lit};
    use qtable_engine::model::{ColourModel, Way};
    let round = [(0, Way::WheelLong), (3840, Way::Plain)]
        .map(|(time, way)| lit(time, [0.0, 1.0, 1.0, 1.0], way));
    for (span, dt, dv) in [
        (1920..2880, -960.0, 0.0),
        (480..960, 960.0, 0.0),
        (960..1920, 0.0, 10.0),
    ] {
        let project = glowing(mixed_project(), (ColourModel::Rgb, 3), round.to_vec());
        let (mut app, key) = setup_project(project);
        app.clip_view.editor.grid = Grid::Off;
        let lane = vec![lanes::Identity::Envelope(glow("r"))];
        let ends = BeatTime(span.start)..BeatTime(span.end);
        content::apply(&mut app, Selection::time(key, ends, lane));
        let clip = clip_owned(&app, key).unwrap();
        let selection = app.clip_view.editor.content.clone().unwrap();
        let model = LaneModel::build(app.project(), key.track, &clip);
        let drag = gesture(&app, key, dt, dv, false);
        let (preview, _, next) = super::preview(&model, &clip, &selection, &drag, Grid::Off, false);
        commit_move(&mut app, drag);
        assert_eq!(app.project_revision(), 1);
        let after = clip_owned(&app, key).unwrap();
        let track = app.project().track(key.track).unwrap();
        let held = track.lane_numbers(&app.project().definitions, &glow("r"));
        let held = held.unwrap();
        let hue = |points: &[Breakpoint], time: u64| {
            let colour = held.reader(points).colour(points, time as f64);
            colour.unwrap().numbers()[0]
        };
        for clip in [&preview, &after] {
            let points = points(clip, &glow("r"));
            let lands = next.range.start.ticks()..=next.range.end.ticks();
            for time in (0..3840).step_by(60).filter(|time| !lands.contains(time)) {
                let (was, now) = (hue(&round, time), hue(&points, time));
                let apart = (now - was + 180.0).rem_euclid(360.0) - 180.0;
                assert!(apart.abs() < 1e-6, "{span:?} at {time}: {was} is {now}");
            }
        }
        assert_eq!(after, preview, "the preview is what the release writes");
    }
}
