//! Tests of the Particles face: its layout on the device guideline's grid, what an edit from it
//! does to the model, and the late and fault readout's seam.
use super::change::{Change, Source, apply, apply_text};
use super::layout::{self, Body};
use super::{Action, update};
use crate::app::App;
use crate::control_focus::View;
use crate::drafts::{DraftKey, ParticlesField};
use crate::messages::Message;
use crate::style::detail;
use iced::advanced::layout::{Limits, Node};
use iced::advanced::widget::Tree;
use iced::{Element, Rectangle, Size};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{
    DeviceId, FieldType, NewDevice, OscAddress, OscArgument, ParticleForm, ParticleMotion,
    ParticleOutput, ParticleParameter as P, ParticlesSettings, PointField, TemplateArgument,
};

fn app_with_particles() -> (App, DeviceId) {
    let mut app = App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    );
    let track = app.project().tracks[0].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Particles,
            at: None,
        }),
    );
    let device = app.project().track(track).unwrap().devices[0].id;
    (app, device)
}

fn values(app: &App, device: DeviceId) -> qtable_engine::model::ParticleValues {
    app.project()
        .device(device)
        .unwrap()
        .1
        .particles()
        .unwrap()
        .values
        .clone()
}

fn settings(app: &App, device: DeviceId) -> ParticlesSettings {
    app.project()
        .device(device)
        .unwrap()
        .1
        .particles()
        .unwrap()
        .settings
        .clone()
}

fn set(app: &mut App, device: DeviceId, parameter: P, value: f64) {
    let _ = update(app, Action::Value(device, parameter, value, true));
}

fn type_into(app: &mut App, device: DeviceId, field: ParticlesField, text: &str) {
    let key = DraftKey::Particles(device, field);
    let _ = update(app, Action::Draft(key, text.into()));
    let _ = update(app, Action::Submit(key));
}

/// Every box the element lays out, in tree order.
fn boxes(element: &mut Element<'_, Message>) -> Vec<Rectangle> {
    fn walk(node: &Node, origin: iced::Point, out: &mut Vec<Rectangle>) {
        let bounds = node.bounds();
        let at = iced::Point::new(origin.x + bounds.x, origin.y + bounds.y);
        out.push(Rectangle::new(at, bounds.size()));
        for child in node.children() {
            walk(child, at, out);
        }
    }
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&*element);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &Limits::new(Size::ZERO, Size::new(1400.0, detail::DEVICE_BODY_HEIGHT)),
    );
    let mut out = Vec::new();
    walk(&node, iced::Point::ORIGIN, &mut out);
    out
}

fn face_boxes(app: &App, device: DeviceId) -> Vec<Rectangle> {
    let device = app.project().device(device).unwrap().1;
    let mut element = super::view(app, device, View::Track);
    boxes(&mut element)
}

// --- the grid ---------------------------------------------------------------------------------

#[test]
fn every_parameter_has_exactly_one_home_across_the_face_and_the_editor() {
    let mut seen = layout::face_parameters();
    seen.extend(layout::OUTPUT_ROW.parameters());
    let mut all: Vec<P> = P::ALL.to_vec();
    assert_eq!(all.len(), 27);
    seen.sort_by_key(|p| p.index());
    all.sort_by_key(|p| p.index());
    assert_eq!(seen, all);
}

#[test]
fn every_cell_fits_the_body() {
    for cell in layout::COLUMNS.iter().flat_map(|column| column.iter()) {
        assert!(
            cell.needed() <= layout::BODY,
            "{} needs {} of {}",
            cell.title,
            cell.needed(),
            layout::BODY
        );
    }
    // The tallest page sets the Motion cell's need: Orbit's five rows.
    let motion = layout::COLUMNS[2][0];
    assert_eq!(layout::COLUMNS[2].len(), 1);
    assert_eq!(motion.rows_needed(), 124.0);
    // The View cell: the display, a rule between 4 px, and the two count lines.
    assert_eq!(layout::COLUMNS[3][0].rows_needed(), 135.0);
}

#[test]
fn every_box_the_expanded_device_lays_out_stays_inside_the_body() {
    let (mut app, device) = app_with_particles();
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device,
            expanded: true,
        }),
    );
    app.snapshot.generators = vec![status(device)];
    // Output holds three labelled rows (Form, Rate | Keep-alive, Seed | Id Offset) in a cell as
    // tall as the body, as Bounds and Messages are.
    let rects = face_boxes(&app, device);
    let output = layout::BODY;
    // The editor's second column, after the face, the divider and the first column.
    let output_left = layout::face_width()
        + 1.0
        + detail::DEVICE_BODY_INSET
        + detail::DEVICE_CELL_WIDTH
        + detail::CONTROL_GAP;
    assert!(
        rects.iter().any(|r| r.width == detail::DEVICE_CELL_WIDTH
            && (r.x - output_left).abs() < 0.5
            && (r.height - output).abs() < 0.5),
        "the Output cell at {output_left} is not {output} tall (the body)"
    );
    assert!(
        rects
            .iter()
            .any(|r| r.width == detail::PARTICLES_MESSAGES_WIDTH
                && (r.height - layout::BODY).abs() < 0.5)
    );
    // The three templates, with their default arguments: the face, Bounds, Output (with three
    // rows) and Messages (with five argument rows), none past the body's bottom edge.
    for output in ParticleOutput::ALL {
        if output != ParticleOutput::Update {
            let _ = update(&mut app, Action::Change(device, Change::On(output, true)));
        }
        let _ = update(&mut app, Action::Template(device, output));
        for rect in face_boxes(&app, device) {
            assert!(
                rect.y + rect.height <= detail::DEVICE_BODY_HEIGHT + 0.5,
                "{output:?}: {rect:?} runs past the body"
            );
        }
    }
}

#[test]
fn a_motion_page_holds_exactly_that_modes_parameters() {
    for cell in layout::COLUMNS.iter().flat_map(|column| column.iter()) {
        match cell.body {
            Body::Pages { chooser, pages } => {
                assert_eq!(chooser, P::Motion);
                assert_eq!(pages.len(), ParticleMotion::ALL.len());
                for motion in ParticleMotion::ALL {
                    let page: Vec<P> = cell
                        .body
                        .rows(motion)
                        .iter()
                        .flat_map(|row| row.parameters())
                        .collect();
                    let mut expected: Vec<P> = P::ALL
                        .iter()
                        .copied()
                        .filter(|p| p.mode() == Some(motion))
                        .collect();
                    let mut page_sorted = page.clone();
                    page_sorted.sort_by_key(|p| p.index());
                    expected.sort_by_key(|p| p.index());
                    assert_eq!(page_sorted, expected, "{motion:?}'s page");
                }
            }
            Body::Rows(_) => {
                for p in cell.body.parameters() {
                    assert_eq!(p.mode(), None, "{} in {}", p.key(), cell.title);
                }
            }
            Body::View => assert!(cell.body.parameters().is_empty()),
        }
    }
}

#[test]
fn the_template_list_has_room_for_five_rows() {
    use crate::style::detail;
    let five = 5.0 * detail::CONTROL_HEIGHT + 4.0 * detail::DEVICE_ROW_GAP;
    assert!(
        super::editor::list_room() >= five,
        "{} px for the list, {five} px for five rows",
        super::editor::list_room()
    );
    // The default Update message has five arguments.
    assert_eq!(ParticlesSettings::default().update.arguments.len(), 5);
}

/// Every box a cell's column lays out, the column's own and the cell's: boxes as wide as a cell
/// whose left edge is the column's, in tree order. Nothing is dropped as a repeat, so a cell that
/// stops filling the column shows as a missing box.
fn column_boxes(app: &App, device: DeviceId, column: usize) -> Vec<Rectangle> {
    let left = detail::DEVICE_BODY_INSET
        + column as f32 * (detail::DEVICE_CELL_WIDTH + detail::CONTROL_GAP);
    face_boxes(app, device)
        .into_iter()
        .filter(|r| r.width == detail::DEVICE_CELL_WIDTH && r.x == left)
        .collect()
}

/// The boxes without repeats: a container and the column inside it lay out to the same box.
fn distinct(boxes: Vec<Rectangle>) -> Vec<Rectangle> {
    let mut out: Vec<Rectangle> = Vec::new();
    for rect in boxes {
        if !out.contains(&rect) {
            out.push(rect);
        }
    }
    out
}

#[test]
fn choosing_a_motion_mode_moves_nothing_and_the_motion_cell_keeps_its_size() {
    let (mut app, device) = app_with_particles();
    // The scheduler's status arrives on its own time; pin it, so only the mode changes.
    let boxes_now = |app: &mut App| {
        app.snapshot.generators = vec![status(device)];
        (0..layout::COLUMNS.len())
            .map(|column| column_boxes(app, device, column))
            .collect::<Vec<_>>()
    };
    let before = boxes_now(&mut app);
    for (index, _) in ParticleMotion::ALL.iter().enumerate() {
        set(&mut app, device, P::Motion, index as f64);
        assert_eq!(values(&app, device).motion, index as f64);
        assert_eq!(boxes_now(&mut app), before, "mode {index}");
    }
    // And the Motion cell is the body's height in every mode: the column's box and the cell's.
    let motion = &before[2];
    assert!(
        motion
            .iter()
            .filter(|r| (r.height - layout::BODY).abs() < 0.5)
            .count()
            >= 2,
        "{motion:?}"
    );
}

/// Folds the device. An edit refreshes the snapshot, so it comes before a test sets the
/// automation it wants the face to read.
fn collapse(app: &mut App, device: DeviceId) {
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device,
            expanded: false,
        }),
    );
}

/// The parameters the collapsed face draws, by the controls it registers, with their boxes.
fn drawn(app: &App, device: DeviceId) -> Vec<(P, Rectangle)> {
    let device_ref = app.project().device(device).unwrap().1;
    let mut element = super::view(app, device_ref, View::Track);
    crate::control_focus::test_registry::rectangles_in::<_, DraftKey>(
        &mut element,
        Size::new(1400.0, detail::DEVICE_BODY_HEIGHT),
    )
    .into_iter()
    .filter_map(|(id, rect)| match id.field_key()? {
        DraftKey::Particles(_, ParticlesField::Parameter(p)) => Some((p, rect)),
        _ => None,
    })
    .collect()
}

fn drawn_parameters(app: &App, device: DeviceId) -> Vec<P> {
    let mut parameters: Vec<P> = drawn(app, device).into_iter().map(|(p, _)| p).collect();
    parameters.sort_by_key(|p| p.index());
    parameters
}

/// What the collapsed face draws while `motion` is the mode: the shared cells' parameters, the
/// chooser and that mode's page.
fn expected_for(motion: ParticleMotion) -> Vec<P> {
    let mut parameters: Vec<P> = layout::face_parameters()
        .into_iter()
        .filter(|p| p.mode().is_none_or(|mode| mode == motion))
        .collect();
    parameters.sort_by_key(|p| p.index());
    parameters
}

#[test]
fn the_face_draws_the_chosen_modes_page_and_the_shared_cells() {
    let (mut app, device) = app_with_particles();
    collapse(&mut app, device);
    for (index, motion) in ParticleMotion::ALL.into_iter().enumerate() {
        set(&mut app, device, P::Motion, index as f64);
        assert_eq!(
            drawn_parameters(&app, device),
            expected_for(motion),
            "{motion:?}"
        );
    }
}

#[test]
fn an_envelope_on_motion_moves_the_page_with_the_chooser() {
    let (mut app, device) = app_with_particles();
    let track = app.project().tracks[0].id;
    collapse(&mut app, device);
    // Drift is stored; an envelope is playing Orbit.
    assert_eq!(values(&app, device).motion_mode(), ParticleMotion::Drift);
    app.snapshot.automation = vec![qtable_engine::scheduler::AutomationValue {
        field: super::reference(track, device, P::Motion),
        value: 2.0,
        state: qtable_engine::scheduler::AutomationState::Following,
    }];
    assert_eq!(
        drawn_parameters(&app, device),
        expected_for(ParticleMotion::Orbit)
    );
    assert_eq!(values(&app, device).motion_mode(), ParticleMotion::Drift);
}

#[test]
fn an_envelope_on_clear_reads_cleared_in_the_state_word() {
    let (mut app, device) = app_with_particles();
    let track = app.project().tracks[0].id;
    let word = |app: &App| {
        let (track, particles) = super::particles_of(app, device).unwrap();
        let device = app.project().device(device).unwrap().1;
        super::display::state_word(super::display::standing(app, device, particles, track))
    };
    app.snapshot.playing = true;
    assert_eq!(word(&app), "");
    app.snapshot.automation = vec![qtable_engine::scheduler::AutomationValue {
        field: super::reference(track, device, P::Clear),
        value: 1.0,
        state: qtable_engine::scheduler::AutomationState::Following,
    }];
    assert_eq!(values(&app, device).clear, 0.0);
    assert_eq!(word(&app), "Cleared");
}

#[test]
fn the_motion_chooser_is_inset_from_the_cells_edge_like_the_other_strips() {
    let (mut app, device) = app_with_particles();
    collapse(&mut app, device);
    let chooser = drawn(&app, device)
        .into_iter()
        .find(|(p, _)| *p == P::Motion)
        .unwrap()
        .1;
    let cell_left =
        detail::DEVICE_BODY_INSET + 2.0 * (detail::DEVICE_CELL_WIDTH + detail::CONTROL_GAP);
    let strip_end = cell_left + detail::DEVICE_CELL_WIDTH - detail::DEVICE_CELL_EDGE;
    assert!(
        chooser.x + chooser.width <= strip_end - detail::DEVICE_CELL_PADDING + 0.5,
        "{chooser:?} ends past {}",
        strip_end - detail::DEVICE_CELL_PADDING
    );
    assert_eq!(chooser.width, detail::PARTICLES_CHOOSER_WIDTH);
    assert_eq!(chooser.height, detail::DEVICE_STRIP_CONTROL_HEIGHT);
}

#[test]
fn clear_sits_beside_count_with_its_top_on_the_field_line() {
    let (app, device) = app_with_particles();
    let rects = face_boxes(&app, device);
    let half = detail::DEVICE_NUMBER_WIDTH;
    let rects = distinct(rects);
    let halves: Vec<&Rectangle> = rects
        .iter()
        .filter(|r| r.width == half && r.height == detail::CONTROL_HEIGHT && r.x < 130.0)
        .collect();
    // In the first column, the first row's two halves: Count's field, then Clear.
    let row_top = halves.iter().map(|r| r.y).fold(f32::MAX, f32::min);
    let first: Vec<&&Rectangle> = halves.iter().filter(|r| r.y == row_top).collect();
    assert_eq!(
        first.len(),
        2,
        "Count and Clear share the first row: {halves:?}"
    );
    assert!(first[0].x < first[1].x);
    assert_eq!(first[0].y, first[1].y);
}

#[test]
fn the_face_is_as_wide_as_its_columns_and_the_expanded_editor_adds_its_own() {
    let (mut app, device) = app_with_particles();
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device,
            expanded: false,
        }),
    );
    let collapsed = super::width(app.project().device(device).unwrap().1);
    assert_eq!(collapsed, layout::face_width());
    assert_eq!(super::column_count(), 4);
    assert_eq!(collapsed, 492.0);
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device,
            expanded: true,
        }),
    );
    let device_ref = app.project().device(device).unwrap().1;
    let expanded = super::width(device_ref);
    assert_eq!(expanded, collapsed + 1.0 + super::editor::WIDTH);
    assert_eq!(super::editor::WIDTH, 492.0);
    assert_eq!(expanded, 985.0);
    let mut element = super::view(&app, device_ref, View::Track);
    let widest = boxes(&mut element)
        .iter()
        .map(|b| b.x + b.width)
        .fold(0.0, f32::max);
    assert!(widest <= expanded + 0.5, "{widest} within {expanded}");
}

#[test]
fn the_cells_a_face_lays_out_all_fill_the_body() {
    let (app, device) = app_with_particles();
    // One top, one height: the cells of a band share both, each as tall as the body. A column
    // lays out two boxes that tall, its own and its cell's.
    for column in 0..layout::COLUMNS.len() {
        let tall = column_boxes(&app, device, column)
            .into_iter()
            .filter(|r| (r.height - layout::BODY).abs() < 0.5)
            .count();
        assert!(
            tall >= 2,
            "column {column} has {tall} boxes the body's height"
        );
    }
}

#[test]
fn a_cell_names_its_parameter_without_repeating_its_group() {
    assert_eq!(super::view::short_name(P::DriftSpeed, "Drift"), "Speed");
    assert_eq!(
        super::view::short_name(P::BounceHeadingSpread, "Bounce"),
        "Heading Spread"
    );
    assert_eq!(
        super::view::short_name(P::OrbitCentreX, "Orbit"),
        "Centre X"
    );
    assert_eq!(super::view::short_name(P::Motion, "Motion"), "Motion");
    assert_eq!(
        super::view::short_name(P::SizeSpread, "Points"),
        "Size Spread"
    );
}

// --- parameters ---------------------------------------------------------------------------------

#[test]
fn a_slider_publishes_one_edit_of_the_stored_value() {
    let (mut app, device) = app_with_particles();
    set(&mut app, device, P::Size, 2.0);
    assert_eq!(values(&app, device).size, 2.0);
}

#[test]
fn a_value_outside_the_range_is_refused_in_the_status_bar() {
    let (mut app, device) = app_with_particles();
    let before = values(&app, device);
    set(&mut app, device, P::CentreX, 99.0);
    assert_eq!(values(&app, device), before);
    assert!(app.status.message().is_some_and(|m| m.contains("Centre X")));
}

#[test]
fn a_typed_number_lands_on_return_and_its_draft_goes() {
    let (mut app, device) = app_with_particles();
    type_into(&mut app, device, ParticlesField::Parameter(P::Count), "5");
    assert_eq!(values(&app, device).count, 5.0);
    assert!(app.drafts.values.is_empty() && app.drafts.errors.is_empty());
}

#[test]
fn a_typed_number_past_the_range_gives_its_end_and_text_stays_for_correction() {
    let (mut app, device) = app_with_particles();
    let key = DraftKey::Particles(device, ParticlesField::Parameter(P::Count));
    type_into(&mut app, device, ParticlesField::Parameter(P::Count), "500");
    assert_eq!(values(&app, device).count, 64.0);
    assert!(app.drafts.values.is_empty() && app.drafts.errors.is_empty());
    type_into(&mut app, device, ParticlesField::Parameter(P::Count), "few");
    assert_eq!(values(&app, device).count, 64.0);
    assert!(app.drafts.errors.contains_key(&key));
    assert_eq!(app.drafts.values.get(&key).map(String::as_str), Some("few"));
    assert_eq!(app.status.severity(), crate::status::Severity::Error);
}

#[test]
fn ranges_follow_the_bounds_when_they_change() {
    let (mut app, device) = app_with_particles();
    set(&mut app, device, P::CentreX, 8.0);
    type_into(&mut app, device, ParticlesField::XMax, "4");
    let spec = P::CentreX.spec(&settings(&app, device).bounds);
    assert_eq!((spec.min, spec.max), (0.0, 4.0));
    // The stored value came inside the new range, as one edit.
    assert_eq!(values(&app, device).centre_x, 4.0);
    // And the control refuses what the old range allowed.
    set(&mut app, device, P::CentreX, 8.0);
    assert_eq!(values(&app, device).centre_x, 4.0);
}

#[test]
fn bounds_the_model_refuses_leave_the_device_and_report_in_the_status_bar() {
    let (mut app, device) = app_with_particles();
    let before = settings(&app, device);
    type_into(&mut app, device, ParticlesField::XMin, "1e100");
    assert_eq!(settings(&app, device), before);
    assert!(
        app.drafts
            .errors
            .contains_key(&DraftKey::Particles(device, ParticlesField::XMin))
    );
    assert_eq!(app.status.severity(), crate::status::Severity::Error);
    assert!(app.status.message().is_some());
}

#[test]
fn a_bound_typed_past_the_other_slides_it_and_says_so() {
    let (mut app, device) = app_with_particles();
    let before = settings(&app, device).bounds;
    assert_eq!((before.x_min, before.x_max), (0.0, 10.0));
    for (field, text, expected, notice) in [
        // X Min past X Max: X Max keeps the 10-wide span.
        (
            ParticlesField::XMin,
            "50",
            (50.0, 60.0),
            "X Max moved to 60.00",
        ),
        (
            ParticlesField::XMax,
            "20",
            (10.0, 20.0),
            "X Min moved to 10.00",
        ),
    ] {
        type_into(&mut app, device, field, text);
        let bounds = settings(&app, device).bounds;
        assert_eq!((bounds.x_min, bounds.x_max), expected);
        assert_eq!(app.status.message(), Some(notice));
        assert_eq!(app.status.severity(), crate::status::Severity::Notice);
    }
    // The Y axis follows the same rule, and a bound that fits moves nothing.
    type_into(&mut app, device, ParticlesField::YMax, "-3");
    let bounds = settings(&app, device).bounds;
    assert_eq!((bounds.y_min, bounds.y_max), (-11.0, -3.0));
    type_into(&mut app, device, ParticlesField::YMin, "-20");
    assert_eq!(settings(&app, device).bounds.y_max, -3.0);
    assert_eq!(app.status.message(), None);
}

fn through_update(app: &mut App, action: Action) {
    let _ = crate::update::update(
        app,
        crate::messages::Message::Device(crate::device_chain::Action::Particles(action)),
    );
}

#[test]
fn an_empty_number_box_restores_and_a_click_away_refusal_names_the_box() {
    let (mut app, device) = app_with_particles();
    let before = settings(&app, device);
    let key = DraftKey::Particles(device, ParticlesField::XMin);
    // Empty: the stored value comes back, with no error.
    through_update(&mut app, Action::Draft(key, "".into()));
    through_update(&mut app, Action::Submit(key));
    assert!(!app.drafts.values.contains_key(&key));
    assert!(!app.drafts.errors.contains_key(&key));
    assert_ne!(app.status.severity(), crate::status::Severity::Error);
    // A refusal on Enter keeps the text and the field pending.
    through_update(&mut app, Action::Draft(key, "1e100".into()));
    through_update(&mut app, Action::Submit(key));
    assert!(app.drafts.errors.contains_key(&key));
    assert_eq!(app.pending_field, Some(key));
    // Clicking away puts the stored value back and says which box.
    let message = crate::messages::Message::FieldFocusChecked(
        key,
        "1e100".into(),
        app.project_generation,
        false,
    );
    let _ = crate::update::update(&mut app, message);
    assert!(!app.drafts.values.contains_key(&key));
    assert!(!app.drafts.errors.contains_key(&key));
    assert_eq!(settings(&app, device), before);
    assert_eq!(app.status.severity(), crate::status::Severity::Error);
    assert!(
        app.status
            .message()
            .is_some_and(|m| m.starts_with("X Min: ")),
        "{:?}",
        app.status.message()
    );
}

#[test]
fn seed_and_id_offset_are_whole_numbers() {
    let (mut app, device) = app_with_particles();
    type_into(&mut app, device, ParticlesField::Seed, "42");
    type_into(&mut app, device, ParticlesField::IdOffset, "100");
    assert_eq!(
        (
            settings(&app, device).seed,
            settings(&app, device).id_offset
        ),
        (42, 100)
    );
    // A fraction rounds; text that is no number stays refused.
    type_into(&mut app, device, ParticlesField::IdOffset, "1.6");
    assert_eq!(settings(&app, device).id_offset, 2);
    type_into(&mut app, device, ParticlesField::IdOffset, "ten");
    assert_eq!(settings(&app, device).id_offset, 2);
    type_into(&mut app, device, ParticlesField::IdOffset, "-1");
    assert_eq!(settings(&app, device).id_offset, 0);
    type_into(&mut app, device, ParticlesField::Seed, "-1");
    assert_eq!(settings(&app, device).seed, 0);
}

// --- the templates -----------------------------------------------------------------------------

#[test]
fn the_default_templates_read_as_the_editor_shows_them() {
    let defaults = ParticlesSettings::default();
    assert_eq!(defaults.update.arguments.len(), 5);
    assert_eq!(
        Source::of(&defaults.update.arguments[0]),
        Source::Point(PointField::Id)
    );
    assert_eq!(Source::of(&defaults.update.arguments[4]), Source::Constant);
}

#[test]
fn start_and_end_switch_on_and_off_and_update_cannot_be_switched_off() {
    let mut s = ParticlesSettings::default();
    assert!(s.start.is_none());
    apply(&mut s, &Change::On(ParticleOutput::Start, true)).unwrap();
    let start = s.start.clone().unwrap();
    assert_eq!(start.address, OscAddress::Relative("/pt/start".into()));
    assert_eq!(start.arguments.len(), 4);
    apply(&mut s, &Change::On(ParticleOutput::End, false)).unwrap();
    assert!(s.end.is_none());
    assert!(apply(&mut s, &Change::On(ParticleOutput::Update, false)).is_err());
    assert!(s.validate().is_ok());
}

#[test]
fn a_source_and_a_type_change_one_argument_each() {
    let mut s = ParticlesSettings::default();
    let u = ParticleOutput::Update;
    apply(&mut s, &Change::Source(u, 1, Source::Point(PointField::Vx))).unwrap();
    assert_eq!(
        s.update.arguments[1],
        TemplateArgument::point(PointField::Vx)
    );
    apply(&mut s, &Change::Type(u, 1, FieldType::Int)).unwrap();
    assert_eq!(
        s.update.arguments[1],
        TemplateArgument::Point {
            field: PointField::Vx,
            value_type: FieldType::Int
        }
    );
    apply(&mut s, &Change::Source(u, 1, Source::Constant)).unwrap();
    assert_eq!(
        s.update.arguments[1],
        TemplateArgument::Constant(OscArgument::Int(0))
    );
    apply(&mut s, &Change::Type(u, 4, FieldType::Float)).unwrap();
    assert_eq!(
        s.update.arguments[4],
        TemplateArgument::Constant(OscArgument::Float(1.0))
    );
    apply(&mut s, &Change::Type(u, 4, FieldType::String)).unwrap();
    assert_eq!(
        s.update.arguments[4],
        TemplateArgument::Constant(OscArgument::String("1.00".into()))
    );
    apply(&mut s, &Change::Type(u, 4, FieldType::Bool)).unwrap();
    assert_eq!(
        s.update.arguments[4],
        TemplateArgument::Constant(OscArgument::Bool(true))
    );
    apply(&mut s, &Change::Bool(u, 4, false)).unwrap();
    assert_eq!(
        s.update.arguments[4],
        TemplateArgument::Constant(OscArgument::Bool(false))
    );
}

#[test]
fn arguments_add_with_an_unused_field_and_remove_by_place() {
    let mut s = ParticlesSettings::default();
    let u = ParticleOutput::Update;
    apply(&mut s, &Change::Add(u)).unwrap();
    assert_eq!(
        s.update.arguments[5],
        TemplateArgument::point(PointField::Vx)
    );
    apply(&mut s, &Change::Remove(u, 0)).unwrap();
    assert_eq!(s.update.arguments.len(), 5);
    assert_eq!(
        Source::of(&s.update.arguments[0]),
        Source::Point(PointField::X)
    );
    assert!(apply(&mut s, &Change::Remove(u, 9)).is_err());
    assert!(apply(&mut s, &Change::Add(ParticleOutput::Start)).is_err());
}

#[test]
fn a_constant_reads_its_text_as_a_surfaces_argument_does() {
    let mut s = ParticlesSettings::default();
    let field = ParticlesField::Constant(ParticleOutput::Update, 4);
    apply_text(&mut s, field, "7").unwrap();
    assert_eq!(
        s.update.arguments[4],
        TemplateArgument::Constant(OscArgument::Int(7))
    );
    assert!(apply_text(&mut s, field, "seven").is_err());
    // A fraction rounds, as in any whole-number box.
    apply_text(&mut s, field, "1.5").unwrap();
    assert_eq!(
        s.update.arguments[4],
        TemplateArgument::Constant(OscArgument::Int(2))
    );
    // A point's field has no constant to type into.
    let point = ParticlesField::Constant(ParticleOutput::Update, 0);
    assert!(apply_text(&mut s, point, "1").is_err());
}

#[test]
fn the_address_keeps_whether_it_is_absolute() {
    let mut s = ParticlesSettings::default();
    let field = ParticlesField::Address(ParticleOutput::Update);
    apply_text(&mut s, field, "/dots").unwrap();
    assert_eq!(s.update.address, OscAddress::Relative("/dots".into()));
    apply(&mut s, &Change::ToggleAbsolute(ParticleOutput::Update)).unwrap();
    assert_eq!(s.update.address, OscAddress::Absolute("/dots".into()));
    apply_text(&mut s, field, "/pts").unwrap();
    assert_eq!(s.update.address, OscAddress::Absolute("/pts".into()));
}

#[test]
fn a_template_edit_from_the_editor_is_one_undoable_edit() {
    let (mut app, device) = app_with_particles();
    // Each input is its own step, as the app makes it: a boundary between them.
    crate::gesture_steps::boundary(&mut app);
    let before = settings(&app, device);
    let _ = update(
        &mut app,
        Action::Change(device, Change::On(ParticleOutput::Start, true)),
    );
    assert!(settings(&app, device).start.is_some());
    crate::gesture_steps::boundary(&mut app);
    type_into(
        &mut app,
        device,
        ParticlesField::Address(ParticleOutput::Start),
        "/appear",
    );
    assert_eq!(
        settings(&app, device).start.unwrap().address,
        OscAddress::Relative("/appear".into())
    );
    crate::gesture_steps::boundary(&mut app);
    let _ = update(
        &mut app,
        Action::Change(device, Change::Form(ParticleForm::Frame)),
    );
    assert_eq!(settings(&app, device).form, ParticleForm::Frame);
    for _ in 0..3 {
        app.engine.execute(Command::Undo).unwrap();
    }
    app.snapshot = app.engine.snapshot();
    assert_eq!(settings(&app, device), before);
}

#[test]
fn a_template_stops_growing_where_the_model_says_and_the_status_bar_says_so() {
    let (mut app, device) = app_with_particles();
    for _ in 0..12 {
        let _ = update(
            &mut app,
            Action::Change(device, Change::Add(ParticleOutput::Update)),
        );
    }
    assert_eq!(
        settings(&app, device).update.arguments.len(),
        qtable_engine::model::MAX_TEMPLATE_ARGUMENTS
    );
    assert_eq!(app.status.severity(), crate::status::Severity::Error);
}

#[test]
fn the_editor_shows_the_chosen_template_and_the_view_builds_for_each() {
    let (mut app, device) = app_with_particles();
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device,
            expanded: true,
        }),
    );
    for output in ParticleOutput::ALL {
        let _ = update(&mut app, Action::Template(device, output));
        assert_eq!(
            app.device_chain.particles.template.get(&device),
            Some(&output)
        );
        let device_ref = app.project().device(device).unwrap().1;
        let mut element = super::view(&app, device_ref, View::Track);
        assert!(!boxes(&mut element).is_empty());
    }
}

// --- the frame form's notice -------------------------------------------------------------------

#[test]
fn the_frame_forms_datagram_warning_reaches_the_status_bar_once() {
    let (mut app, device) = app_with_particles();
    let _ = update(
        &mut app,
        Action::Change(device, Change::Form(ParticleForm::Frame)),
    );
    assert!(app.status.message().is_none_or(|m| !m.contains("datagram")));
    set(&mut app, device, P::Count, 64.0);
    let message = app.status.message().unwrap().to_owned();
    assert!(message.contains("outgrow one datagram"), "{message}");
    assert_eq!(app.status.severity(), crate::status::Severity::Notice);
    // The same warning is not posted again by the next edit that leaves it standing.
    app.status.clear_transient();
    set(&mut app, device, P::Size, 2.0);
    assert!(app.status.message().is_none_or(|m| !m.contains("datagram")));
}

#[test]
fn a_set_that_opens_with_an_oversize_frame_opens_with_the_warning() {
    let (mut app, device) = app_with_particles();
    let _ = update(
        &mut app,
        Action::Change(device, Change::Form(ParticleForm::Frame)),
    );
    set(&mut app, device, P::Count, 64.0);
    let status = crate::status::StatusLine::for_project(app.project());
    assert!(
        status
            .message()
            .is_some_and(|m| m.contains("outgrow one datagram"))
    );
}

// --- the readout's seam --------------------------------------------------------------------------

#[test]
fn a_device_with_no_running_stream_has_no_counts_and_the_readout_keeps_its_place() {
    let (mut app, device) = app_with_particles();
    assert_eq!(super::readout::counts(&app, device), None);
    // The cell is as tall with counts as without, so the editor does not jump when they arrive.
    let before = face_boxes(&app, device);
    app.snapshot.generators = vec![status(device)];
    assert_eq!(face_boxes(&app, device).len(), before.len());
    assert_eq!(face_boxes(&app, device)[0], before[0]);
}

fn status(device: DeviceId) -> qtable_engine::scheduler::GeneratorStatus {
    let mut faults = qtable_engine::generator::Faults::default();
    faults.add(qtable_engine::generator::Fault::Overrun);
    faults.add(qtable_engine::generator::Fault::Overrun);
    qtable_engine::scheduler::GeneratorStatus {
        track: qtable_engine::model::TrackId(1),
        device,
        faults,
        late: 7,
        stalls: 1,
        skipped: 4_321,
        failed: false,
        lost: 0,
    }
}

#[test]
fn the_snapshots_counts_for_this_device_fill_the_readout() {
    let (mut app, device) = app_with_particles();
    app.snapshot.generators = vec![status(DeviceId(device.0 + 1)), status(device)];
    assert_eq!(
        super::readout::counts(&app, device),
        Some(super::readout::StreamCounts {
            late: 7,
            skipped: 4_321,
            overruns: 2,
            lost: 0,
            faulted: false,
        })
    );
    app.snapshot.generators[1].failed = true;
    assert!(super::readout::counts(&app, device).unwrap().faulted);
}

#[test]
fn counts_are_shown_short_and_never_above_what_they_are() {
    let short = super::readout::short;
    assert_eq!(short(0), "0");
    assert_eq!(short(999), "999");
    assert_eq!(short(1_000), "1.0k");
    assert_eq!(short(9_999), "9.9k");
    assert_eq!(short(10_000), "10k");
    assert_eq!(short(999_999), "999k");
    assert_eq!(short(1_000_000), "1.0M");
    assert_eq!(short(1_250_000), "1.2M");
    assert!(short(u64::MAX).ends_with('M'));
}

#[test]
fn the_readout_lines_draw_once_counts_exist_and_take_two_rows() {
    let (app, _) = app_with_particles();
    let counts = super::readout::StreamCounts {
        late: 3,
        skipped: 1,
        overruns: 0,
        lost: 0,
        faulted: false,
    };
    for counts in [Some(counts), None] {
        let mut element = super::readout::lines(&app, counts);
        let rects = boxes(&mut element);
        assert_eq!(rects[0].height, super::readout::ROWS_HEIGHT);
    }
}

// --- the view cell -------------------------------------------------------------------------------

/// The View cell's display for `device` as the face builds it now.
fn scene_of(app: &App, device: DeviceId) -> crate::control::points_display::Scene {
    let (track, particles) = super::particles_of(app, device).unwrap();
    let device = app.project().device(device).unwrap().1;
    let motion = ParticleMotion::from_value(
        crate::parameter_gesture::shown_value(app, &super::reference(track, device.id, P::Motion))
            .unwrap_or(particles.values.motion),
    );
    super::points::scene(app, device, particles, track, motion, true)
}

#[test]
fn the_default_room_draws_at_100_by_80_in_the_displays_box() {
    let (app, device) = app_with_particles();
    let room = scene_of(&app, device).room;
    let rect = crate::control::points_display::room_rect(&room, super::display::display_size());
    assert_eq!((rect.width, rect.height), (100.0, 80.0));
    assert_eq!(
        super::display::display_size(),
        Size::new(110.0, detail::PARTICLES_DISPLAY_HEIGHT)
    );
}

#[test]
fn the_state_word_names_why_the_points_stand_still_first_match_wins() {
    use super::display::{Standing, standing_of};
    use qtable_engine::model::Valve::{DeviceOff, Open, TrackSilent};
    assert_eq!(standing_of(false, Open, true, false), None);
    assert_eq!(
        standing_of(true, DeviceOff, false, true),
        Some(Standing::Faulted)
    );
    // The device's own switch before its track's.
    assert_eq!(
        standing_of(false, DeviceOff, false, true),
        Some(Standing::Off)
    );
    assert_eq!(
        standing_of(false, TrackSilent, false, true),
        Some(Standing::Muted)
    );
    assert_eq!(standing_of(false, Open, false, true), Some(Standing::Held));
    assert_eq!(
        standing_of(false, Open, true, true),
        Some(Standing::Cleared)
    );
    let words: Vec<&str> = [
        Standing::Faulted,
        Standing::Off,
        Standing::Muted,
        Standing::Held,
        Standing::Cleared,
    ]
    .map(Standing::word)
    .to_vec();
    assert_eq!(words, ["Faulted", "Off", "Muted", "Held", "Cleared"]);
}

#[test]
fn the_points_draw_in_the_value_ink_only_while_they_move() {
    use super::display::{Standing, moving};
    assert!(moving(None));
    // Clear shrinks them out, so they are still moving.
    assert!(moving(Some(Standing::Cleared)));
    for standing in [
        Standing::Faulted,
        Standing::Off,
        Standing::Muted,
        Standing::Held,
    ] {
        assert!(!moving(Some(standing)), "{standing:?}");
    }
}

#[test]
fn the_state_word_asks_the_engines_valve_rule_and_keeps_no_copy_of_it() {
    let source = include_str!("display.rs");
    assert!(source.contains("stream_valve_on("));
    assert!(!source.contains("track_sends("));
    assert!(!source.contains("device.active"));
}

#[test]
fn the_state_word_reads_the_app() {
    let (mut app, device) = app_with_particles();
    let track = app.project().tracks[0].id;
    let word = |app: &App| {
        let (track, particles) = super::particles_of(app, device).unwrap();
        let device = app.project().device(device).unwrap().1;
        super::display::state_word(super::display::standing(app, device, particles, track))
    };
    // Before the first Play no tick has rendered: Held.
    app.snapshot.playing = false;
    assert_eq!(word(&app), "Held");
    app.snapshot.playing = true;
    assert_eq!(word(&app), "");
    // An edit refreshes the snapshot, so the transport is set again after it.
    set(&mut app, device, P::Clear, 1.0);
    app.snapshot.playing = true;
    assert_eq!(word(&app), "Cleared");
    set(&mut app, device, P::Clear, 0.0);
    // The track off: Muted. The device off as well: Off, whatever its track does.
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetActive {
            strips: vec![track],
            active: false,
        }),
    );
    app.snapshot.playing = true;
    assert_eq!(word(&app), "Muted");
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDevicesActive {
            devices: vec![device],
            active: false,
        }),
    );
    app.snapshot.playing = true;
    assert_eq!(word(&app), "Off");
    app.snapshot.generators = vec![{
        let mut s = status(device);
        s.failed = true;
        s
    }];
    assert_eq!(word(&app), "Faulted");
}

/// A generator's Device On is a parameter too (decided 2026-12-11): while an envelope holds
/// Particles off, the switch shows it off with the automation LED and the state word reads Off,
/// though the stored switch is on. A click sets Device On flipped from what the switch shows,
/// through `SetParameter`, overriding the envelope, and the points move again.
#[test]
fn an_envelope_holds_particles_off_and_the_switch_overrides_it() {
    use qtable_engine::scheduler::{AutomationState, AutomationValue};
    let (mut app, device) = app_with_particles();
    let track = app.project().tracks[0].id;
    let stored = app.project().device(device).unwrap().1.clone();
    let field = crate::device_chain::device_on_field(track, &stored);
    app.snapshot.playing = true;
    app.snapshot.automation = vec![AutomationValue {
        field: field.clone(),
        value: 0.0,
        state: AutomationState::Following,
    }];
    let word = |app: &App| {
        let (track, particles) = super::particles_of(app, device).unwrap();
        let device = app.project().device(device).unwrap().1;
        super::display::state_word(super::display::standing(app, device, particles, track))
    };
    let shown = |app: &App| {
        let device = app.project().device(device).unwrap().1;
        crate::device_chain::shown_on(app, device)
    };
    assert!(stored.active, "stored on");
    assert!(!shown(&app), "the envelope has it off");
    assert_eq!(word(&app), "Off");
    assert_eq!(
        crate::parameter_gesture::mark(crate::parameter_gesture::automation_state(&app, &field)),
        Some(crate::control::automation_mark::Mark::Following),
        "the switch wears the LED"
    );
    let _ = crate::update::update(
        &mut app,
        Message::Device(crate::device_chain::Action::Toggle(device)),
    );
    assert!(app.project().device(device).unwrap().1.active);
    assert!(shown(&app), "the click turned it on as shown");
    app.snapshot.playing = true;
    assert_eq!(word(&app), "");
}

#[test]
fn health_counts_show_without_expanding_the_device() {
    let (mut app, device) = app_with_particles();
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device,
            expanded: false,
        }),
    );
    let collapsed = face_boxes(&app, device);
    app.snapshot.generators = vec![status(device)];
    // The readout's two lines show in the View cell's column of the collapsed face.
    let view_left =
        detail::DEVICE_BODY_INSET + 3.0 * (detail::DEVICE_CELL_WIDTH + detail::CONTROL_GAP);
    let mut lines: Vec<f32> = collapsed
        .iter()
        .filter(|r| r.x >= view_left && r.height == detail::CONTROL_HEIGHT)
        .map(|r| r.y)
        .collect();
    lines.sort_by(f32::total_cmp);
    lines.dedup();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        collapsed
            .iter()
            .any(|r| r.width == detail::DEVICE_CONTROL_WIDTH
                && r.height == detail::PARTICLES_DISPLAY_HEIGHT)
    );
}

// --- the points ----------------------------------------------------------------------------------

use super::points::{self, Feed};
use qtable_engine::generator::{PointsView, ViewPoint};
use qtable_engine::points::ViewRead;

/// A view after tick `tick` with `points` as (x, y, size).
fn view_of(tick: u64, points: &[(f32, f32, f32)]) -> PointsView {
    let mut view = PointsView::EMPTY;
    view.clear(tick);
    for &(x, y, size) in points {
        view.push(ViewPoint { x, y, size });
    }
    view
}

#[test]
fn a_read_changes_the_picture_only_when_the_points_differ_whatever_the_tick() {
    let mut feed = Feed::default();
    let device = DeviceId(1);
    let ring = [(1.0, 1.0, 1.0), (2.0, 2.0, 1.0)];
    assert!(feed.dots(device).is_empty());
    assert!(feed.absorb(device, ViewRead::View(view_of(10, &ring))));
    let shown = feed.dots(device);
    assert_eq!(shown.len(), 2);
    // The same points under a later tick: nothing to redraw, and the same dots are kept.
    assert!(!feed.absorb(device, ViewRead::View(view_of(11, &ring))));
    assert!(std::sync::Arc::ptr_eq(&shown, &feed.dots(device)));
    // The same tick number with other points (the number restarts after a load, or a delete and
    // Undo): shown, though the number says nothing changed.
    assert!(feed.absorb(device, ViewRead::View(view_of(11, &[(3.0, 3.0, 1.0)]))));
    assert_eq!(feed.dots(device).len(), 1);
    // A lower tick with other points, after a restart: shown too.
    assert!(feed.absorb(device, ViewRead::View(view_of(1, &ring))));
    assert_eq!(feed.dots(device).len(), 2);
    // A read that missed keeps the picture; an empty one (nothing rendered in this watch)
    // draws no points, once.
    assert!(!feed.absorb(device, ViewRead::Missed));
    assert_eq!(feed.dots(device).len(), 2);
    assert!(feed.absorb(device, ViewRead::Empty));
    assert!(feed.dots(device).is_empty());
    assert!(!feed.absorb(device, ViewRead::Empty));
}

#[test]
fn the_display_redraws_for_new_points_or_a_guide_that_moved_and_not_for_a_tick() {
    let (mut app, device) = app_with_particles();
    let track = app.project().tracks[0].id;
    let before = scene_of(&app, device);
    app.points
        .absorb(device, ViewRead::View(view_of(5, &[(5.0, 4.0, 1.0)])));
    let with_points = scene_of(&app, device);
    assert_ne!(with_points, before);
    // The same points, a later tick: the same scene, so the canvas's cache stands.
    app.points
        .absorb(device, ViewRead::View(view_of(6, &[(5.0, 4.0, 1.0)])));
    assert_eq!(scene_of(&app, device), with_points);
    // A guide that moved: the ring is Spread as the face's slider shows it, so an envelope
    // playing it moves the ring, and so does the slider's own edit.
    app.snapshot.automation = vec![qtable_engine::scheduler::AutomationValue {
        field: super::reference(track, device, P::Spread),
        value: 4.0,
        state: qtable_engine::scheduler::AutomationState::Following,
    }];
    let moved = scene_of(&app, device);
    assert_ne!(moved, with_points);
    assert!(moved.guides.iter().any(|guide| matches!(
        guide,
        crate::control::points_display::Guide::Ring { radius, .. } if *radius == 4.0
    )));
    app.snapshot.automation.clear();
    set(&mut app, device, P::Spread, 3.0);
    assert!(scene_of(&app, device).guides.iter().any(|guide| matches!(
        guide,
        crate::control::points_display::Guide::Ring { radius, .. } if *radius == 3.0
    )));
}

#[test]
fn the_guides_are_centre_and_spread_and_in_orbit_the_orbits_own_centre_and_radius() {
    use crate::control::points_display::Guide;
    let value = |parameter: P| match parameter {
        P::CentreX => 1.0,
        P::CentreY => 2.0,
        P::Spread => 3.0,
        P::OrbitCentreX => 4.0,
        P::OrbitCentreY => 5.0,
        P::OrbitRadius => 6.0,
        _ => f32::NAN,
    };
    for motion in [
        ParticleMotion::Drift,
        ParticleMotion::Bounce,
        ParticleMotion::Flock,
    ] {
        assert_eq!(
            points::guides(motion, value),
            vec![
                Guide::Cross { x: 1.0, y: 2.0 },
                Guide::Ring {
                    x: 1.0,
                    y: 2.0,
                    radius: 3.0
                }
            ],
            "{motion:?}"
        );
    }
    assert_eq!(
        points::guides(ParticleMotion::Orbit, value),
        vec![
            Guide::Cross { x: 4.0, y: 5.0 },
            Guide::Ring {
                x: 4.0,
                y: 5.0,
                radius: 6.0
            }
        ]
    );
}

#[test]
fn the_gui_holds_one_watch_while_the_set_has_a_particles_device_shown_or_not() {
    let mut app = App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    );
    points::poll(&mut app);
    assert!(!app.points.watching(), "no Particles device, no watch");
    let (mut app, device) = app_with_particles();
    // No face on screen: the Clip view shows, not a track's devices.
    app.selection.inspector_tab = crate::inspector_panel::Tab::Clip;
    assert!(crate::device_chain::shown_track(&app).is_none());
    points::poll(&mut app);
    assert!(app.points.watching());
    points::poll(&mut app);
    assert!(app.points.watching());
    // The last Particles device goes, and the watch with it.
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::RemoveDevices {
            devices: vec![device],
        }),
    );
    points::poll(&mut app);
    assert!(!app.points.watching());
}

#[test]
fn a_new_set_forgets_the_old_sets_pictures_and_keeps_the_watch() {
    let (mut app, device) = app_with_particles();
    points::poll(&mut app);
    app.points
        .absorb(device, ViewRead::View(view_of(3, &[(1.0, 1.0, 1.0)])));
    assert!(!app.points.dots(device).is_empty());
    app.reset_for_project();
    assert!(app.points.dots(device).is_empty());
    assert!(
        app.points.watching(),
        "the engine keeps feeding the new set"
    );
}

#[test]
fn the_picture_of_a_device_that_is_gone_is_forgotten_while_another_remains() {
    let (mut app, first) = app_with_particles();
    let track = app.project().tracks[0].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Particles,
            at: None,
        }),
    );
    let second = app.project().track(track).unwrap().devices[1].id;
    assert_ne!(first, second);
    points::poll(&mut app);
    for device in [first, second] {
        app.points
            .absorb(device, ViewRead::View(view_of(3, &[(1.0, 1.0, 1.0)])));
    }
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::RemoveDevices {
            devices: vec![first],
        }),
    );
    points::poll(&mut app);
    assert!(app.points.watching(), "one Particles device remains");
    assert!(app.points.dots(first).is_empty());
    assert!(!app.points.dots(second).is_empty());
}

/// Tick the app until `done`, waiting for the engine's threads.
fn tick_until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    for _ in 0..300 {
        let _ = crate::update::update(app, Message::Tick);
        if done(app) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("gave up waiting for {what}");
}

#[test]
fn a_face_opened_while_stopped_shows_the_points_held() {
    let (mut app, device) = app_with_particles();
    let track = app.project().tracks[0].id;
    // No face on screen yet: ticks hold the watch but read nothing.
    app.selection.inspector_tab = crate::inspector_panel::Tab::Clip;
    let _ = crate::update::update(&mut app, Message::Tick);
    assert!(app.points.watching());
    let _ = crate::update::update(&mut app, Message::Play);
    tick_until(&mut app, "the transport to play", |app| {
        app.snapshot.playing
    });
    // Let the generator render a few ticks.
    std::thread::sleep(std::time::Duration::from_millis(500));
    let _ = crate::update::update(&mut app, Message::Stop);
    tick_until(&mut app, "the transport to stop", |app| {
        !app.snapshot.playing
    });
    assert!(
        app.points.dots(device).is_empty(),
        "nothing was read while no face showed"
    );
    // Open the face: select the track and show its devices.
    app.selection.inspector_tab = crate::inspector_panel::Tab::Track;
    app.selection.anchor = Some(track);
    assert_eq!(crate::device_chain::shown_track(&app), Some(track));
    tick_until(&mut app, "the held points", |app| {
        !app.points.dots(device).is_empty()
    });
    let held = scene_of(&app, device);
    assert!(!held.dots.is_empty());
    // They hold: later ticks change nothing while stopped.
    std::thread::sleep(std::time::Duration::from_millis(200));
    let _ = crate::update::update(&mut app, Message::Tick);
    assert_eq!(scene_of(&app, device).dots, held.dots);
}

#[test]
fn selecting_a_track_reads_its_points_at_once_not_at_the_next_tick() {
    let (mut app, device) = app_with_particles();
    let track = app.project().tracks[0].id;
    app.selection.inspector_tab = crate::inspector_panel::Tab::Clip;
    let _ = crate::update::update(&mut app, Message::Tick);
    let _ = crate::update::update(&mut app, Message::Play);
    tick_until(&mut app, "the transport to play", |app| {
        app.snapshot.playing
    });
    std::thread::sleep(std::time::Duration::from_millis(500));
    let _ = crate::update::update(&mut app, Message::Stop);
    tick_until(&mut app, "the transport to stop", |app| {
        !app.snapshot.playing
    });
    // A picture kept from when the face last showed, long out of date.
    app.points
        .absorb(device, ViewRead::View(view_of(1, &[(9.0, 9.0, 1.0)])));
    app.selection.inspector_tab = crate::inspector_panel::Tab::Track;
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    assert_eq!(crate::device_chain::shown_track(&app), Some(track));
    // No tick has run since: the selection itself read the stream.
    let dots = app.points.dots(device);
    assert!(!dots.is_empty());
    assert!(
        dots.iter().all(|dot| (dot.x, dot.y) != (9.0, 9.0)),
        "{dots:?}"
    );
}

#[test]
fn the_bounds_and_output_cells_are_as_tall_as_the_cells_beside_them() {
    let (app, device) = app_with_particles();
    let boxes = face_boxes(&app, device);
    let cell_width =
        |w: f32| w == detail::DEVICE_CELL_WIDTH || w == detail::PARTICLES_MESSAGES_WIDTH;
    // A cell and the container around it lay out the same box: one per distinct left edge.
    let mut cells: Vec<&Rectangle> = boxes
        .iter()
        .filter(|r| cell_width(r.width) && r.height > 100.0)
        .collect();
    cells.dedup_by(|a, b| a.x == b.x);
    // Points, Space, Motion, View, Bounds, Output and Messages: seven cells.
    assert_eq!(cells.len(), 7, "{cells:?}");
    let first = cells[0];
    for cell in &cells {
        assert_eq!(
            (cell.y, cell.height),
            (first.y, first.height),
            "every cell shares its top and bottom edge: {cells:?}"
        );
    }
}

/// The face drawn on the software renderer: its pixels (RGBA) and size, with where the display
/// box stands in it.
fn rendered_face(app: &App, device: DeviceId) -> (Vec<u8>, usize, Rectangle) {
    use iced::advanced::renderer::Headless;
    use iced::advanced::{Layout, layout};
    let device_ref = app.project().device(device).unwrap().1;
    let mut element = super::view(app, device_ref, View::Track);
    let limits = layout::Limits::new(Size::ZERO, Size::new(1400.0, detail::DEVICE_BODY_HEIGHT));
    let mut renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let size = node.size();
    element.as_widget().draw(
        &tree,
        &mut renderer,
        &iced::Theme::Dark,
        &iced::advanced::renderer::Style::default(),
        Layout::new(&node),
        iced::mouse::Cursor::Unavailable,
        &Rectangle::with_size(size),
    );
    let width = size.width.ceil() as usize;
    let pixels = renderer.screenshot(
        Size::new(width as u32, size.height.ceil() as u32),
        1.0,
        iced::Color::BLACK,
    );
    let display = boxes(&mut super::view(app, device_ref, View::Track))
        .into_iter()
        .find(|r| {
            r.width == detail::PARTICLES_DISPLAY_WIDTH
                && r.height == detail::PARTICLES_DISPLAY_HEIGHT
        })
        .expect("the display box");
    (pixels, width, display)
}

#[test]
fn the_view_cell_draws_the_points_in_the_ink_that_says_whether_they_move() {
    let (mut app, device) = app_with_particles();
    collapse(&mut app, device);
    // One point in the middle of the default 10 x 8 room: its dot at pixels 54 and 55 across,
    // 41 and 42 down, in the display.
    app.points
        .absorb(device, ViewRead::View(view_of(3, &[(5.0, 4.0, 2.0)])));
    let theme = crate::control::LIVE_DARK;
    let ink_at = |app: &App| {
        let (pixels, width, display) = rendered_face(app, device);
        let (x, y) = (display.x as usize + 55, display.y as usize + 42);
        let at = (y * width + x) * 4;
        [pixels[at], pixels[at + 1], pixels[at + 2]]
    };
    let want =
        |colour: iced::Color| [colour.r, colour.g, colour.b].map(|c| (c * 255.0).round() as u8);
    let close = |got: [u8; 3], want: [u8; 3]| got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 2);
    // Stopped: held, in the inactive ink.
    app.snapshot.playing = false;
    assert!(
        close(ink_at(&app), want(theme.value_arc_inactive)),
        "{:?}",
        ink_at(&app)
    );
    // Playing: moving, in the value ink.
    app.snapshot.playing = true;
    assert!(
        close(ink_at(&app), want(theme.value_arc)),
        "{:?}",
        ink_at(&app)
    );
    // No picture at all: the dot is gone and the guide's cross shows where it stood.
    app.points.absorb(device, ViewRead::Empty);
    assert!(
        close(ink_at(&app), want(theme.display_guide)),
        "{:?}",
        ink_at(&app)
    );
}

#[test]
fn the_display_the_state_word_and_the_health_lines_each_have_info_text() {
    use iced::advanced::{Layout, Shell, layout};
    use iced::{Event, mouse};
    let (mut app, device) = app_with_particles();
    collapse(&mut app, device);
    // Stopped: the strip says Held, so the word has a box to hover.
    app.snapshot.playing = false;
    app.snapshot.generators = vec![status(device)];
    let device_ref = app.project().device(device).unwrap().1;
    let mut element = super::view(&app, device_ref, View::Track);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let size = Size::new(1400.0, detail::DEVICE_BODY_HEIGHT);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, size),
    );
    fn centres(layout: Layout<'_>, points: &mut Vec<iced::Point>) {
        points.push(layout.bounds().center());
        for child in layout.children() {
            centres(child, points);
        }
    }
    let mut points = vec![];
    centres(Layout::new(&node), &mut points);
    let mut seen = vec![];
    for point in points {
        let mut messages = vec![];
        element.as_widget_mut().update(
            &mut tree,
            &Event::Mouse(mouse::Event::CursorMoved { position: point }),
            Layout::new(&node),
            mouse::Cursor::Available(point),
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut Shell::new(&mut messages),
            &Rectangle::with_size(size),
        );
        for message in messages {
            if let Message::Info(crate::info::Hover::Enter(_, id, _)) = message {
                seen.push(id);
            }
        }
    }
    for id in [
        crate::info::Id::ParticlesDisplay,
        crate::info::Id::ParticlesState,
        crate::info::Id::ParticlesHealth,
    ] {
        assert!(seen.contains(&id), "no hover reached {id:?}: {seen:?}");
    }
}

// --- the principle -----------------------------------------------------------------------------

#[test]
fn nothing_here_names_a_receiver() {
    for source in [
        include_str!("../particles_face.rs"),
        include_str!("change.rs"),
        include_str!("display.rs"),
        include_str!("points.rs"),
        include_str!("editor.rs"),
        include_str!("layout.rs"),
        include_str!("readout.rs"),
        include_str!("view.rs"),
    ] {
        assert!(!source.to_lowercase().contains("bopos"));
    }
}
