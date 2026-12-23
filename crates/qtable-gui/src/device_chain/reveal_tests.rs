//! Clicking a source reveals it (`reveal_source`): the track is selected and the control, bang
//! or clip is picked out with the looks the GUI already has. A gone source or an Output's own
//! send does nothing.
use super::*;
use crate::inspector_panel::Tab;
use qtable_engine::engine::Engine;
use qtable_engine::model::{
    BeatTime, Clip, ClipId, Control, EntryKey, EventRef, FieldDef, FieldKey, FieldType,
    LIVE_CLIP_PALETTE, OscAddress, ParameterDef, ParameterKey, ParameterRef, Project, Route,
    SendMode,
};
use qtable_engine::source::Source;

const LEAD: TrackId = TrackId(1);
const PAD: TrackId = TrackId(2);
const OUT: TrackId = TrackId(1001);
const DEVICE: DeviceId = DeviceId(7);

/// "Lead" (empty) and "Pad": Pad's device 7 holds a Dial parameter "cutoff" and a bang "hit",
/// and its slot 2 holds clip 5. Lead is selected first, as a Monitor on another track would
/// leave it.
fn app() -> (App, EventRef) {
    let mut lead = Track::new(LEAD, "Lead", 3);
    lead.route = Route::single(OUT);
    let mut pad = Track::new(PAD, "Pad", 3);
    pad.route = Route::single(OUT);
    let mut definitions = qtable_engine::model::Definitions::default();
    let device = pad.first_surface_mut_or_insert(&mut definitions, || DEVICE);
    let mut cutoff = ParameterDef {
        key: EntryKey("cutoff".into()),
        name: "cutoff".into(),
        path: OscAddress::Relative("/cutoff".into()),
        fields: vec![FieldDef::new(FieldKey("f".into()), FieldType::Float, true)],
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    };
    cutoff.fields[0].control = Control::Dial;
    device.into_definition().parameters.push(cutoff);
    let hit = pad.hit(
        &mut definitions,
        BeatTime::ZERO,
        OscAddress::Relative("/hit".into()),
        vec![],
        || DEVICE,
    );
    pad.slots[2].clip =
        Some(Clip::new(ClipId(5), "", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap());
    let scene = |id| qtable_engine::model::Scene {
        id: qtable_engine::model::SceneId(id),
        name: format!("scene {id}"),
        follow_actions: qtable_engine::model::SceneFollowActions::default(),
        tempo: None,
        time_signature: None,
    };
    let project = Project {
        scenes: vec![scene(1), scene(2), scene(3)],
        tracks: vec![lead, pad],
        outputs: vec![Track::new_output(OUT, "Rig", "127.0.0.1", 9000)],
        definitions,
        ..Project::default()
    };
    let mut project = project;
    project.seed_values();
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(LEAD, false)),
    );
    // Folded, so a reveal's opening of the device shows.
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device: DEVICE,
            expanded: false,
        }),
    );
    (app, hit.definition.event().unwrap().clone())
}

fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}

fn reveal(app: &mut App, source: Source) {
    send(app, Message::Device(Action::RevealSource(source)));
}

fn parameter(key: &str) -> Source {
    ParameterRef {
        track: PAD,
        device: DeviceRef::Chain(DEVICE),
        key: ParameterKey(key.into()),
    }
    .source()
}

fn expanded(app: &App) -> bool {
    app.project().device(DEVICE).unwrap().1.expanded
}

#[test]
fn revealing_a_parameter_selects_its_track_and_picks_out_its_control_in_the_device() {
    let (mut app, _) = app();
    assert!(!expanded(&app));
    reveal(&mut app, parameter("cutoff"));
    assert_eq!(app.selection.tracks, vec![PAD]);
    assert_eq!(app.selection.inspector_tab, Tab::Track);
    assert!(app.chrome.detail_open);
    assert!(expanded(&app), "the device opens");
    assert_eq!(app.selection.devices, vec![DEVICE]);
    // The control carries the Surface face's own selection: the entry, and its argument tab.
    assert_eq!(
        surface_face::edited_field(&app, DEVICE),
        Some((EntryKey("cutoff".into()), FieldKey("f".into())))
    );
    assert_eq!(shown_track(&app), Some(PAD));
    assert!(
        app.selection.clip.is_none(),
        "no clip is opened for a control"
    );
}

#[test]
fn revealing_a_bang_selects_its_track_and_its_event_in_the_device() {
    let (mut app, hit) = app();
    reveal(&mut app, Source::control(PAD, &hit));
    assert_eq!(app.selection.tracks, vec![PAD]);
    assert_eq!(app.selection.inspector_tab, Tab::Track);
    assert!(expanded(&app));
    assert_eq!(surface_face::selected(&app, DEVICE), Some(hit.key));
}

#[test]
fn revealing_a_generators_stream_selects_its_track_and_opens_its_device() {
    let (mut app, _) = app();
    let particles = DeviceId(9);
    let pad = app.project().track(PAD).unwrap().clone();
    let mut with = pad.clone();
    with.devices.insert(
        0,
        qtable_engine::model::Device::new(
            particles,
            qtable_engine::model::DeviceKind::Particles(Box::default()),
        ),
    );
    let mut project = app.project().clone();
    project.tracks[1] = with;
    app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    // Folded, so the reveal's opening of the device shows.
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device: particles,
            expanded: false,
        }),
    );
    assert!(!app.project().device(particles).unwrap().1.expanded);
    reveal(&mut app, Source::generator(PAD, particles, "update"));
    assert_eq!(app.selection.tracks, vec![PAD]);
    assert_eq!(app.selection.inspector_tab, Tab::Track);
    assert!(app.project().device(particles).unwrap().1.expanded);
    // A stream whose output the device doesn't declare reveals nothing.
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(LEAD, false)),
    );
    reveal(&mut app, Source::generator(PAD, particles, "nope"));
    assert_eq!(app.selection.tracks, vec![LEAD]);
}

#[test]
fn revealing_a_clip_selects_its_slot_and_opens_the_clip_in_the_detail_view() {
    let (mut app, _) = app();
    app.chrome.detail_open = false;
    reveal(&mut app, Source::clip(PAD, ClipId(5), 2));
    assert_eq!(
        app.selection.clip,
        Some(crate::grid::Selection {
            track: PAD,
            slot: 2
        })
    );
    assert_eq!(app.selection.tracks, vec![PAD]);
    assert_eq!(app.selection.inspector_tab, Tab::Clip);
    assert!(app.chrome.detail_open);
}

#[test]
fn a_clip_is_found_where_it_sits_now_not_where_it_sat_when_it_sent() {
    let (mut app, _) = app();
    // The send named slot 0; the clip has since moved to slot 2.
    reveal(&mut app, Source::clip(PAD, ClipId(5), 0));
    assert_eq!(app.selection.clip.map(|c| c.slot), Some(2));
}

#[test]
fn revealing_closes_the_popup_it_was_clicked_in_and_leaves_the_session_view_scroll_alone() {
    let (mut app, _) = app();
    app.open_overlay(crate::overlay::Overlay::MeterPopup(
        crate::meter_popup::Open {
            at: iced::Point::ORIGIN,
            strip: OUT,
            target: crate::meter_popup::Target::Overview,
        },
    ));
    app.grid_scroll_x = 120;
    let before = (app.grid_scroll_x, app.output_scroll_x);
    reveal(&mut app, parameter("cutoff"));
    assert!(app.overlay.is_none());
    assert_eq!((app.grid_scroll_x, app.output_scroll_x), before);
}

#[test]
fn a_source_that_has_gone_reveals_nothing() {
    let (mut app, _) = app();
    let gone = [
        parameter("deleted"),
        Source::clip(PAD, ClipId(99), 0),
        Source::Parameter {
            track: TrackId(77),
            device: DeviceRef::Chain(DEVICE),
            key: qtable_engine::source::KeyId::of("cutoff"),
        },
    ];
    for source in gone {
        reveal(&mut app, source);
        assert_eq!(app.selection.tracks, vec![LEAD], "{source:?}");
        assert!(!expanded(&app), "{source:?}");
        assert_eq!(app.selection.inspector_tab, Tab::Track);
    }
}

#[test]
fn an_outputs_own_send_reveals_nothing() {
    let (mut app, _) = app();
    reveal(&mut app, Source::Output(OUT));
    assert_eq!(app.selection.tracks, vec![LEAD]);
}

/// The first argument may take a variable, and has no control to pick out: the next one is.
#[test]
fn revealing_a_parameter_whose_first_argument_takes_a_variable_picks_out_its_own_control() {
    use qtable_engine::edit::{DefinitionEdit, FieldVariable};
    let (mut app, _) = app();
    let entry = EntryKey("cutoff".into());
    let add = DefinitionEdit::AddField {
        entry: entry.clone(),
        value_type: FieldType::Float,
    };
    let link = DefinitionEdit::SetFieldVariable {
        entry: entry.clone(),
        field: FieldKey("f".into()),
        variable: FieldVariable::New,
    };
    for edit in [add, link] {
        let edit = ProjectEdit::edit_definition_of(app.project(), DEVICE, edit).unwrap();
        crate::edit_actions::run_edit(&mut app, Command::Edit(edit));
    }
    let fields = &app.project().definition_of(DEVICE).unwrap().parameters[0].fields;
    assert!(!fields[0].has_control() && fields[1].has_control());
    let own = fields[1].key.clone();
    reveal(&mut app, parameter("cutoff"));
    assert_eq!(surface_face::edited_field(&app, DEVICE), Some((entry, own)));
}
