//! Tests of the Particles face: its layout on the device guideline's grid, what an edit from it
//! does to the model, and the late and fault readout's seam.
use super::change::{Change, Source, apply, apply_text};
use super::layout::{self, Draw, Part};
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

pub(super) fn app_with_particles() -> (App, DeviceId) {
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

pub(super) fn set(app: &mut App, device: DeviceId, parameter: P, value: f64) {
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
fn every_parameter_has_one_home_across_the_face_and_the_editor_and_only_orbit_hides_shared_ones() {
    assert_eq!(P::ALL.len(), 27);
    let edited = layout::OUTPUT.map(|part| part.parameter);
    for mode in ParticleMotion::ALL {
        let mut seen: Vec<P> = layout::parts(mode).iter().map(|p| p.parameter).collect();
        seen.extend(edited);
        seen.sort_by_key(|p| p.index());
        let hidden = [P::CentreX, P::CentreY, P::Spread];
        let mut wanted: Vec<P> = (P::ALL.iter().copied())
            .filter(|p| p.applies_to(mode))
            .filter(|p| mode != ParticleMotion::Orbit || !hidden.contains(p))
            .collect();
        wanted.sort_by_key(|p| p.index());
        assert_eq!(seen, wanted, "{mode:?}");
    }
}

#[test]
fn the_columns_stand_a_gutter_apart_and_nothing_in_them_overlaps() {
    let right = |r: Rectangle| r.x + r.width;
    let bottom = |r: Rectangle| r.y + r.height;
    let mut column = layout::PICTURE;
    for (_, heading) in layout::HEADINGS {
        assert_eq!(heading.x, right(column) + layout::GUTTER);
        column = heading;
    }
    assert_eq!(right(column), layout::WIDTH - detail::DEVICE_BODY_INSET);
    assert_eq!(right(layout::FOOT), right(column));
    for mode in ParticleMotion::ALL {
        let parts = layout::parts(mode);
        let labels = parts.iter().filter_map(|p| p.label.map(|(place, _)| place));
        let mut all: Vec<Rectangle> = parts.iter().map(|p| p.place).chain(labels).collect();
        all.extend(layout::STEPS);
        all.extend([layout::SAY, layout::SPACE_RULE, layout::PICTURE]);
        all.extend(layout::HEADINGS.map(|(_, place)| place));
        for (index, place) in all.iter().enumerate() {
            let own = place.y >= layout::HEADINGS[0].1.y && bottom(*place) <= layout::COLUMN_FOOT;
            assert!(own, "{mode:?}: {place:?} leaves its column");
            for other in &all[index + 1..] {
                // A dial's canvas is a square round a circle: Size's stands under its label's foot.
                let meet = place.intersection(other).filter(|meet| meet.height > 1.0);
                assert_eq!(meet, None, "{mode:?}: {place:?} and {other:?}");
            }
        }
        // Each column's last control ends with the picture.
        for (heading, column) in layout::HEADINGS {
            let own = |p: &&Part| p.place.x >= column.x && right(p.place) <= right(column);
            let foot = parts.iter().filter(own).map(|p| bottom(p.place));
            let foot = foot.fold(0.0, f32::max);
            assert_eq!(foot, layout::COLUMN_FOOT, "{mode:?} {heading}");
        }
    }
    const { assert!(layout::FOOT.y >= layout::COLUMN_FOOT + detail::CONTROL_GAP) };
}

#[test]
fn space_and_points_share_their_rows() {
    let parts = layout::parts(ParticleMotion::Drift);
    let row = |parameter: P| {
        let part = parts.iter().find(|p| p.parameter == parameter).unwrap();
        (part.label.unwrap().0.y, part.place.y)
    };
    assert_eq!(row(P::Count), (19.0, 35.0));
    assert_eq!(layout::SAY.y, 19.0);
    assert_eq!(parts[0].parameter, P::Spread);
    assert_eq!(parts[0].place.y, 35.0);
    for parameter in [P::CentreX, P::CentreY, P::SizeSpread] {
        assert_eq!(row(parameter), (61.0, 77.0), "{parameter:?}");
    }
    let size = parts.iter().find(|p| p.parameter == P::Size).unwrap();
    assert_eq!(size.label.unwrap().0.y, 61.0);
    assert_eq!(size.place.center_y(), 77.0 + detail::CONTROL_HEIGHT / 2.0);
}

/// In the app's font, with nothing cut.
#[test]
fn every_word_on_the_face_fits_its_place() {
    use crate::control::measure::{Face, width_kept};
    let face = Face::canvas(detail::TEXT_SIZE as f32);
    let fits = |words: &str, room: f32| {
        let width = width_kept(words, face);
        assert!(width <= room, "{words} is {width} of {room} px");
    };
    for mode in ParticleMotion::ALL {
        fits(layout::say(mode), layout::SAY.width);
        for part in layout::parts(mode) {
            if let Some((place, _)) = part.label {
                fits(part.name, place.width);
            }
        }
        // Inside a tab, clear of the lines beside it.
        fits(mode.label(), 58.0 - 5.0);
    }
}

#[test]
fn a_mode_moves_nothing_it_shares_with_another() {
    let shared = |mode| -> Vec<(P, Rectangle, Option<Rectangle>)> {
        let parts = layout::parts(mode).into_iter();
        parts
            .filter(|p| p.parameter.mode().is_none())
            .map(|p| (p.parameter, p.place, p.label.map(|(place, _)| place)))
            .collect()
    };
    let drift = shared(ParticleMotion::Drift);
    for mode in ParticleMotion::ALL {
        for part in shared(mode) {
            assert!(drift.contains(&part), "{mode:?}: {part:?}");
        }
    }
    // Orbit's own ring and centre stand where the others' do.
    let places = |mode| {
        layout::parts(mode)[..3]
            .iter()
            .map(|p| p.place)
            .collect::<Vec<_>>()
    };
    assert_eq!(places(ParticleMotion::Orbit), places(ParticleMotion::Drift));
}

/// Folds the device. An edit refreshes the snapshot, so it comes before a test sets the
/// automation it wants the face to read.
pub(super) fn collapse(app: &mut App, device: DeviceId) {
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

/// What the collapsed face draws while `motion` is the mode.
fn expected_for(motion: ParticleMotion) -> Vec<P> {
    let mut parameters: Vec<P> = layout::parts(motion).iter().map(|p| p.parameter).collect();
    parameters.sort_by_key(|p| p.index());
    parameters
}

#[test]
fn the_face_draws_each_modes_controls_at_their_places() {
    let (mut app, device) = app_with_particles();
    collapse(&mut app, device);
    for (index, motion) in ParticleMotion::ALL.into_iter().enumerate() {
        set(&mut app, device, P::Motion, index as f64);
        let mut drawn = drawn(&app, device);
        for part in layout::parts(motion) {
            let own = drawn.iter().position(|(p, _)| *p == part.parameter);
            let (_, place) = drawn.swap_remove(own.expect("it is drawn"));
            assert_eq!(place, part.place, "{motion:?}: {:?}", part.parameter);
        }
        assert_eq!(drawn, vec![], "{motion:?}");
    }
}

#[test]
fn an_envelope_on_motion_moves_the_dials_with_the_tabs() {
    let (mut app, device) = app_with_particles();
    let track = app.project().tracks[0].id;
    collapse(&mut app, device);
    // Drift is stored; an envelope is playing Orbit.
    assert_eq!(values(&app, device).motion_mode(), ParticleMotion::Drift);
    app.snapshot.automation = vec![qtable_engine::scheduler::AutomationValue {
        field: super::reference(track, device, P::Motion),
        value: 2.0,
        state: qtable_engine::scheduler::AutomationState::Following,
        clip: None,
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
        clip: None,
    }];
    assert_eq!(values(&app, device).clear, 0.0);
    assert_eq!(word(&app), "Cleared");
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
    assert_eq!(collapsed, layout::WIDTH);
    assert_eq!(super::column_count(), 4);
    assert_eq!(collapsed, 676.0);
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device,
            expanded: true,
        }),
    );
    let device_ref = app.project().device(device).unwrap().1;
    let expanded = super::width(device_ref);
    assert_eq!(expanded, collapsed + super::editor::WIDTH);
    assert_eq!(expanded, 1323.0);
    let mut element = super::view(&app, device_ref, View::Track);
    let widest = boxes(&mut element)
        .iter()
        .map(|b| b.x + b.width)
        .fold(0.0, f32::max);
    assert!(widest <= expanded + 0.5, "{widest} within {expanded}");
}

/// The control a hand finds, whatever the parameter's own kind is where it is listed or mapped.
#[test]
fn typing_opens_a_field_over_the_sliders_and_dials_only() {
    for &parameter in P::ALL {
        let over = matches!(
            layout::draw(parameter),
            Draw::Slider | Draw::Dial | Draw::SmallDial
        );
        assert_eq!(super::typed_over(parameter), over, "{parameter:?}");
    }
    assert!(super::typed_over(P::Size));
    assert!(!super::typed_over(P::CentreX), "a number box in the face");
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

// --- the view cell -------------------------------------------------------------------------------

/// The display for `device` as the face builds it now.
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
fn the_default_room_is_as_wide_as_the_display_lets_it_be() {
    let (app, device) = app_with_particles();
    let room = scene_of(&app, device).room;
    let rect = crate::control::points_display::room_rect(&room, super::display::display_size());
    assert_eq!((rect.width, rect.height), (168.0, 134.0));
    assert_eq!(super::display::display_size(), Size::new(180.0, 138.0));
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
        clip: None,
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
    // They stand on the line at the foot, as wide as the cells and under them, in the same place
    // before the stream runs.
    let foot = |boxes: &[Rectangle]| {
        let wide = layout::WIDTH - 2.0 * detail::DEVICE_BODY_INSET;
        let line = |r: &&Rectangle| r.width == wide && r.height == layout::FOOT.height;
        *boxes.iter().find(line).expect("the foot line")
    };
    let at = foot(&face_boxes(&app, device));
    assert_eq!(at, foot(&collapsed));
    assert_eq!(at.y, layout::FOOT.y);
    assert_eq!(
        at.y + at.height + detail::DEVICE_BODY_INSET,
        detail::DEVICE_BODY_HEIGHT
    );
}

#[test]
fn the_counts_keep_their_places_from_none_to_99_and_only_a_count_above_0_stands_out() {
    let (mut app, device) = app_with_particles();
    collapse(&mut app, device);
    // The brightest ink of each column on the counts' part of the foot line.
    let columns = |app: &App| -> Vec<u8> {
        let (pixels, width, _) = rendered_face(app, device);
        let top = layout::FOOT.y as usize;
        let brightest = |x| {
            (top + 2..top + layout::FOOT.height as usize - 2)
                .map(|y| pixels[(y * width + x) * 4])
                .max()
        };
        (width - 232..width - 12)
            .map(|x| brightest(x).unwrap())
            .collect()
    };
    let with = |app: &mut App, late: u64, lost: u64| {
        let mut status = status(device);
        status.faults = Default::default();
        (status.late, status.skipped, status.lost) = (late, 0, lost);
        app.snapshot.generators = vec![status];
    };
    let differ = |a: &[u8], b: &[u8]| (0..a.len()).filter(|&x| a[x] != b[x]).count();
    with(&mut app, 0, 0);
    let still = columns(&app);
    // Two figures in the last place, or its word brighter: nothing before Lost changes.
    with(&mut app, 0, 99);
    let lost = columns(&app);
    let word = still.len() - 45;
    assert_eq!(differ(&still[..word], &lost[..word]), 0);
    let bright = |columns: &[u8]| columns.iter().copied().max().unwrap();
    assert!(
        bright(&lost[word..]) > bright(&still) + 20,
        "a loss stands out"
    );
    // Two figures in the first place: nothing after Late changes.
    with(&mut app, 99, 0);
    let late = columns(&app);
    let last = (0..late.len()).rfind(|&x| late[x] != still[x]).unwrap();
    assert!(last < 60, "Late's own part, not {last} px along");
}

// --- the points ----------------------------------------------------------------------------------

use super::points::{self, Feed};
use qtable_engine::generator::{PointsView, ViewPoint};
use qtable_engine::points::ViewRead;

/// A view after tick `tick` with `points` as (x, y, size).
pub(super) fn view_of(tick: u64, points: &[(f32, f32, f32)]) -> PointsView {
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
        clip: None,
    }];
    let moved = scene_of(&app, device);
    assert_ne!(moved, with_points);
    assert_eq!(moved.guide.unwrap().radius, 4.0);
    app.snapshot.automation.clear();
    set(&mut app, device, P::Spread, 3.0);
    assert_eq!(scene_of(&app, device).guide.unwrap().radius, 3.0);
}

#[test]
fn the_guide_stands_for_the_modes_own_centre_and_is_dashed_where_it_only_starts_points() {
    use crate::control::points_display::Line;
    let value = |parameter: P| match parameter {
        P::CentreX => 1.0,
        P::CentreY => 2.0,
        P::Spread => 3.0,
        P::OrbitCentreX => 4.0,
        P::OrbitCentreY => 5.0,
        P::OrbitRadius => 6.0,
        _ => f64::NAN,
    };
    let read = |motion| {
        let guide = points::guide(motion, value);
        ([guide.x, guide.y, guide.radius], guide.line)
    };
    let own = [1.0, 2.0, 3.0];
    assert_eq!(read(ParticleMotion::Drift), (own, Line::Solid));
    assert_eq!(read(ParticleMotion::Bounce), (own, Line::Dashed("start")));
    assert_eq!(read(ParticleMotion::Flock), (own, Line::Dashed("start")));
    assert_eq!(read(ParticleMotion::Orbit), ([4.0, 5.0, 6.0], Line::Solid));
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
pub(super) fn tick_until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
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
fn the_picture_draws_the_points_in_the_ink_that_says_whether_they_move() {
    let (mut app, device) = app_with_particles();
    collapse(&mut app, device);
    // One point clear of the guide, at (2, 2) in the 10 x 8 room.
    app.points
        .absorb(device, ViewRead::View(view_of(3, &[(2.0, 2.0, 2.0)])));
    let theme = crate::control::LIVE_DARK;
    let ink_at = |app: &App| {
        let (pixels, width, display) = rendered_face(app, device);
        let room = scene_of(app, device).room;
        let room = crate::control::points_display::room_rect(&room, display.size());
        let x = (display.x + room.x + room.width * 0.2) as usize;
        let y = (display.y + room.y + room.height * 0.25) as usize;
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
    // No picture at all: the dot is gone.
    app.points.absorb(device, ViewRead::Empty);
    assert!(
        close(ink_at(&app), want(theme.display_background)),
        "{:?}",
        ink_at(&app)
    );
}

#[test]
fn the_display_the_state_word_and_the_foot_line_each_have_info_text() {
    use iced::advanced::{Layout, Shell, layout};
    use iced::{Event, mouse};
    let (mut app, device) = app_with_particles();
    collapse(&mut app, device);
    // Stopped: the display says Held on a plate at its top right.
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
    let display = boxes(&mut super::view(&app, device_ref, View::Track))
        .into_iter()
        .find(|r| r.size() == super::display::display_size())
        .expect("the display");
    points.push(iced::Point::new(
        display.x + display.width - 12.0,
        display.y + 10.0,
    ));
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
        crate::info::Id::ParticlesMessage,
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
        include_str!("foot.rs"),
        include_str!("layout.rs"),
        include_str!("readout.rs"),
        include_str!("view.rs"),
    ] {
        assert!(!source.to_lowercase().contains("bopos"));
    }
}
