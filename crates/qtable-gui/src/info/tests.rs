use super::*;
use crate::drafts::TrackField;
use crate::{app::App, drafts::DraftKey, files, grid, update::update};
use qtable_engine::engine::Engine;

#[test]
fn every_registered_control_has_plain_nonempty_help() {
    for &id in Id::ALL {
        let entry = id.entry();
        assert!(!entry.title.trim().is_empty(), "{id:?}");
        assert!(!entry.text.trim().is_empty(), "{id:?}");
        assert!(!entry.text.contains('\n'), "{id:?}");
        assert!(entry.text.len() < 200, "{id:?} help should be short");
    }
}

#[test]
fn an_outputs_delay_field_is_helped_under_the_row_name() {
    let entry = Id::OutputLatency.entry();
    assert_eq!(entry.title, Id::TrackDelay.entry().title);
    assert!(
        entry.text.contains("latency"),
        "says what it is on an output"
    );
}

#[test]
fn exits_cannot_clear_another_widget_even_with_the_same_help_entry() {
    let a = Source::new();
    let b = Source::new();
    let mut state = State::default();
    state.update(Hover::Enter(a, Id::ClipColour, None));
    state.update(Hover::Enter(b, Id::ClipColour, None));
    state.update(Hover::Leave(a));
    assert_eq!(state.current, Some((b, Id::ClipColour, None)));
    state.update(Hover::Leave(b));
    assert_eq!(state.id(), Id::InfoView);
    state.update(Hover::Enter(a, Id::ClipLaunch, None));
    state.update(Hover::Clear);
    assert_eq!(state.id(), Id::InfoView);
}

#[test]
fn widget_and_canvas_hover_leave_pending_fields_and_the_engine_untouched() {
    let project = files::new_project();
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    let revision = app.project_revision();
    let key = DraftKey::Tempo;
    app.pending_field = Some(key);
    app.tempo_input = "not yet a tempo".into();
    let owner = Source::new();
    for message in [
        Message::Info(Hover::Enter(owner, Id::Tempo, None)),
        Message::Grid(grid::Action::Info(Hover::Enter(
            owner,
            Id::ClipLaunch,
            None,
        ))),
        Message::Info(Hover::Leave(owner)),
    ] {
        let _ = update(&mut app, message);
        assert_eq!(app.project_revision(), revision);
        assert_eq!(app.pending_field, Some(key));
        assert_eq!(app.tempo_input, "not yet a tempo");
        assert!(app.drafts.errors.is_empty());
        assert!(app.status.message().is_none());
        assert!(!app.snapshot.playing);
    }
}

fn two_destination_project() -> qtable_engine::model::Project {
    use qtable_engine::model::*;
    let mut p = Project::default();
    p.outputs
        .push(Track::new_output(TrackId(201), "A", "127.0.0.1", 9000).with_path("/bop"));
    let mut off = Track::new_output(TrackId(202), "B", "127.0.0.1", 9001).with_path("/viz");
    off.mixer.active = false;
    p.outputs.push(off);
    let mut track = Track::new(TrackId(1), "Member", 0).with_path("/kick");
    track.route = Route::Outputs(vec![TrackId(201), TrackId(202)]);
    p.tracks = vec![track];
    p
}

#[test]
fn path_subjects_list_one_line_per_destination_and_mark_inactive_ones() {
    let p = two_destination_project();
    let track = qtable_engine::model::TrackId(1);
    assert_eq!(
        addresses(&p, &Subject::Path(track)).unwrap(),
        ["A: /bop/kick", "B: /viz/kick (off)"]
    );
}

#[test]
fn a_subject_without_destinations_says_so_and_a_stale_one_shows_nothing() {
    let mut p = two_destination_project();
    let track = qtable_engine::model::TrackId(1);
    p.tracks[0].route = qtable_engine::model::Route::empty();
    assert_eq!(
        addresses(&p, &Subject::Path(track)).unwrap(),
        ["No destination configured."]
    );
    let gone = qtable_engine::model::TrackId(99);
    assert_eq!(addresses(&p, &Subject::Path(gone)), None);
    let event = qtable_engine::model::EventRef {
        device: qtable_engine::model::DeviceId(1),
        key: qtable_engine::model::EntryKey("hit".into()),
    };
    let lane = Subject::Lane {
        track,
        scene: qtable_engine::model::SceneId(1),
        event: event.clone(),
    };
    assert_eq!(addresses(&p, &lane), None, "no clip in slot");
    let gone = Subject::Lane {
        track,
        scene: qtable_engine::model::SceneId(99),
        event,
    };
    assert_eq!(addresses(&p, &gone), None, "no such scene");
}

#[test]
fn lane_subjects_follow_the_lane_and_absolute_lanes_show_one_line() {
    use qtable_engine::model::*;
    let mut p = crate::files::new_project();
    p.outputs
        .push(Track::new_output(TrackId(201), "A", "127.0.0.1", 9000).with_path("/bop"));
    let track = p.tracks[0].id;
    p.tracks[0].route = Route::single(TrackId(201));
    let mut clip = Clip::new(ClipId(1), "C", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes = [
        OscAddress::Relative("/hit".into()),
        OscAddress::Absolute("/abs/x".into()),
    ]
    .into_iter()
    .map(|path| {
        qtable_engine::model::Lane::Events(EventLane {
            definition: p.ensure_event(track, path, &[]).unwrap(),
        })
    })
    .collect();
    let events: Vec<_> = clip.lane_refs();
    p.tracks[0].slots[0].clip = Some(clip);
    let scene = p.scenes[0].id;
    let lane = |event: &EventRef| Subject::Lane {
        track,
        scene,
        event: event.clone(),
    };
    let name = p.tracks[0].path.as_str().to_owned();
    assert_eq!(
        addresses(&p, &lane(&events[0])).unwrap(),
        [format!("A: /bop{name}/hit")]
    );
    assert_eq!(addresses(&p, &lane(&events[1])).unwrap(), ["/abs/x"]);
    let other = EventRef {
        device: events[0].device,
        key: EntryKey("gone".into()),
    };
    assert_eq!(addresses(&p, &lane(&other)), None, "unknown event");
}

#[test]
fn a_hovered_lane_shows_nothing_once_its_lane_leaves_the_list() {
    use qtable_engine::model::*;
    let mut p = crate::files::new_project();
    p.outputs
        .push(Track::new_output(TrackId(201), "A", "127.0.0.1", 9000).with_path("/bop"));
    let track = p.tracks[0].id;
    p.tracks[0].route = Route::single(TrackId(201));
    let mut clip = Clip::new(ClipId(1), "C", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes = ["/first", "/second"]
        .into_iter()
        .map(|path| {
            Lane::Events(EventLane {
                definition: p
                    .ensure_event(track, OscAddress::Relative(path.into()), &[])
                    .unwrap(),
            })
        })
        .collect();
    let events = clip.lane_refs();
    p.tracks[0].slots[0].clip = Some(clip);
    let scene = p.scenes[0].id;
    let hovered = Subject::Lane {
        track,
        scene,
        event: events[1].clone(),
    };
    assert_eq!(label(&p, &hovered).as_deref(), Some("/second"));
    // The first lane goes: the hovered event moves up to position 0. A positional ref would
    // now name another lane or none; the stable ref keeps naming its own event.
    p.tracks[0].slots[0].clip.as_mut().unwrap().lanes.remove(0);
    assert_eq!(label(&p, &hovered).as_deref(), Some("/second"));
    // The hovered lane goes too: nothing resolves, and nothing else stands in for it.
    p.tracks[0].slots[0].clip.as_mut().unwrap().lanes.clear();
    assert_eq!(label(&p, &hovered), None);
    assert_eq!(addresses(&p, &hovered), None);
    // A different clip shown under the same position does not borrow the old lane.
    p.tracks[0].slots[0].clip = None;
    assert_eq!(label(&p, &hovered), None);
}

#[test]
fn a_lane_subject_names_its_event_by_label() {
    use qtable_engine::model::TrackId;
    let p = qtable_engine::file::load("../qtable-engine/tests/fixtures/v6-lanes.ron").unwrap();
    let refs = p.tracks[0].clip(0).unwrap().lane_refs();
    let scene = p.scenes[0].id;
    let lane = |event: &EventRef| Subject::Lane {
        track: TrackId(1),
        scene,
        event: event.clone(),
    };
    assert_eq!(label(&p, &lane(&refs[2])).as_deref(), Some("/kick (f)"));
    assert_eq!(label(&p, &lane(&refs[3])).as_deref(), Some("abs /kick"));
    let stale = EventRef {
        device: refs[0].device,
        key: EntryKey("gone".into()),
    };
    assert_eq!(label(&p, &lane(&stale)), None, "stale event");
    assert_eq!(label(&p, &Subject::Path(TrackId(1))), None);
}

#[test]
fn hovering_a_path_field_records_its_subject_and_the_view_builds() {
    use crate::control::{PathField, SizeRole, path_field::Prefix};
    use crate::drafts::{Control, Controls};
    use crate::drafts::{ControlFocus, ControlId};
    use iced::advanced::{layout, renderer::Headless, widget::Tree};
    use iced::{Event, Point, Rectangle, Renderer, Size, mouse};
    let mut future = std::pin::pin!(Renderer::new(
        iced::Font::default(),
        iced::Pixels(crate::style::detail::TEXT_SIZE as f32),
        Some("tiny-skia")
    ));
    let std::task::Poll::Ready(Some(renderer)) = std::future::Future::poll(
        future.as_mut(),
        &mut std::task::Context::from_waker(std::task::Waker::noop()),
    ) else {
        panic!("software renderer must be available");
    };
    let track = qtable_engine::model::TrackId(1);
    let key = DraftKey::Track(track, TrackField::Path);
    let focus = ControlFocus::default();
    let controls = Controls::new(crate::control::LIVE_DARK, &focus);
    let mut field = controls.path(
        Control::new(
            ControlId::field(crate::control_focus::View::Track, key),
            Id::Path,
            PathField {
                placeholder: "/kick",
                prefix: Prefix::default(),
                absolute: None,
                subject: Subject::Path(track),
            },
        )
        .role(SizeRole::Fill),
        "/kick",
        |_| Message::Tick,
        Message::Tick,
        Message::Tick,
        None,
    );
    let mut tree = Tree::new(&field);
    let size = Size::new(200.0, 40.0);
    let node =
        field
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    let point = Point::new(100.0, 8.0);
    let mut messages = vec![];
    field.as_widget_mut().update(
        &mut tree,
        &Event::Mouse(mouse::Event::CursorMoved { position: point }),
        iced::advanced::Layout::new(&node),
        mouse::Cursor::Available(point),
        &renderer,
        &mut iced::advanced::clipboard::Null,
        &mut iced::advanced::Shell::new(&mut messages),
        &Rectangle::with_size(size),
    );
    let mut state = State::default();
    for message in messages {
        if let Message::Info(hover) = message {
            state.update(hover);
        }
    }
    assert_eq!(state.id(), Id::Path);
    assert_eq!(state.subject(), Some(&Subject::Path(track)));
    let project = two_destination_project();
    let _ = view(&state, &project, &Default::default());
}

#[test]
fn breakdowns_share_ordered_levels_and_absolute_entries_skip_the_ancestors() {
    use qtable_engine::model::*;
    let mut project = two_destination_project();
    let mut group = Track::new_group(TrackId(10), "Drums", 0).with_path("/drums");
    group.route = project.tracks[0].route.clone();
    project.tracks[0].group = Some(group.id);
    project.tracks[0].route = Route::Group;
    project.tracks.insert(0, group);
    let track = TrackId(1);
    let reference = project
        .ensure_event(track, OscAddress::Relative("/hit".into()), &[])
        .unwrap();
    let device = project.device_mut(reference.device).unwrap();
    let target = device.target_mut().unwrap();
    target.path = Path::new("/mypath").unwrap();
    let subject = Subject::TargetEntry(EntryRef::Event {
        track,
        event: reference.clone(),
    });
    let lines = address_details(&project, &subject).unwrap();
    assert_eq!(lines[0].address, "A: /bop/drums/kick/mypath/hit");
    assert_eq!(
        lines[0].breakdown,
        "Output /bop · Group /drums · Track /kick · Target /mypath · Event /hit"
    );
    assert_eq!(
        lines[1].breakdown,
        "Output /viz · Group /drums · Track /kick · Target /mypath · Event /hit"
    );
    assert!(lines[1].address.ends_with(" (off)"));
    let strip = address_details(&project, &Subject::Path(track)).unwrap();
    assert_eq!(
        strip[0].breakdown,
        "Output /bop · Group /drums · Track /kick"
    );
    project.definition_of_mut(reference.device).unwrap().events[0].path =
        OscAddress::Absolute("/direct".into());
    let absolute = address_details(&project, &subject).unwrap();
    assert_eq!(absolute.len(), 1);
    assert_eq!(absolute[0].address, "/direct");
    assert_eq!(absolute[0].breakdown, "Event /direct (Absolute)");
}

#[test]
fn breakdowns_omit_empty_pieces_and_do_not_repeat_a_destinations_own_path() {
    use qtable_engine::model::*;
    let project = two_destination_project();
    let lines = address_details(&project, &Subject::Path(TrackId(201))).unwrap();
    assert_eq!(lines[0].breakdown, "Output /bop");
    let mut project = project;
    project.tracks[0].path = Path::default();
    let lines = address_details(&project, &Subject::Path(TrackId(1))).unwrap();
    assert_eq!(lines[0].breakdown, "Output /bop");
}

#[test]
fn info_reads_the_descriptions_a_definition_holds_as_plain_text() {
    use qtable_engine::model::{DeviceId, TrackId};
    let project =
        qtable_engine::file::load("../qtable-engine/tests/fixtures/v19-imported.ron").unwrap();
    let (track, device) = (TrackId(1), DeviceId(1));
    let entry = |parameter: bool, key: &str| {
        EntryRef::target(parameter, track, device, &EntryKey(key.into()))
    };
    // An event shows its own description, line break kept.
    let nil = Subject::TargetEntry(entry(false, "nil"));
    assert_eq!(descriptions(&project, &nil), ["Does nil\nTwice"]);
    // An argument shows its own, then its entry's.
    let angle = Subject::TargetField(entry(true, "position"), FieldKey("arg_1".into()));
    assert_eq!(
        descriptions(&project, &angle),
        ["Angle in degrees", "Position in spherical coordinates"]
    );
    // An entry without one says nothing, and a Target's Path shows the definition's.
    let mode = Subject::TargetEntry(entry(true, "mode"));
    assert!(descriptions(&project, &mode).is_empty());
    assert_eq!(
        descriptions(&project, &Subject::TargetPath(track, device)),
        ["Receiver geometry"]
    );
    // A stale subject, and one that stands for no definition, show nothing.
    let gone = Subject::TargetEntry(entry(false, "gone"));
    assert!(descriptions(&project, &gone).is_empty());
    assert!(descriptions(&project, &Subject::Path(track)).is_empty());
    // The panel builds around it.
    let mut state = State::default();
    state.show(Id::InfoView, angle);
    let _ = view(&state, &project, &Default::default());
}

#[test]
fn the_info_view_tells_a_variable_s_span_and_a_hit_s_value_and_address() {
    let project = crate::inspector::hit_path::tests::example();
    let track = project.tracks[0].id;
    let device = project.tracks[0].devices[0].id;
    // The Target Path: its addresses show the braces as typed, then the variable's span.
    let path = Subject::TargetPath(track, device);
    assert_eq!(addresses(&project, &path).unwrap(), ["Boxes: /{box}"]);
    assert_eq!(
        variable_spans(&project, &path),
        ["box: 0 to 3, 4 addresses"]
    );
    let event = Subject::TargetEntry(EntryRef::target(
        false,
        track,
        device,
        &EntryKey("id".into()),
    ));
    assert_eq!(
        variable_spans(&project, &event),
        ["box: 0 to 3, 4 addresses"]
    );
    // The variable itself (its PATH cell, Name and Values).
    let variable = Subject::TargetField(
        EntryRef::target(true, track, device, &EntryKey(TARGET_PATH.into())),
        FieldKey("box".into()),
    );
    assert_eq!(
        variable_lines(&project, &variable),
        ["Path variable box", "box: 0 to 3, 4 addresses", "Value: 0"]
    );
    // A pinned hit, and a following one: the second clip's hits follow under a stepped
    // envelope, which gives hit 2 the value 2 at its beat.
    let hit = |slot, hits: &[usize]| Subject::Hit {
        track,
        slot,
        hits: hits.to_vec(),
        variable: VariableKey("box".into()),
    };
    assert_eq!(
        variable_lines(&project, &hit(0, &[2])),
        ["Path variable box", "This hit: 2"]
    );
    assert_eq!(
        addresses(&project, &hit(0, &[2])).unwrap(),
        ["Boxes: /2/debug/id"]
    );
    // One hit's address is the whole line: no breakdown repeats it.
    assert!(
        address_details(&project, &hit(0, &[2]))
            .unwrap()
            .iter()
            .all(|line| line.breakdown.is_empty())
    );
    assert_eq!(
        variable_lines(&project, &hit(1, &[2])),
        [
            "Path variable box",
            "This hit: follows the Target, 2 by this clip's envelope"
        ]
    );
    assert_eq!(
        addresses(&project, &hit(1, &[2])).unwrap(),
        ["Boxes: /2/debug/id"]
    );
    // Several hits say so, and show the address with its braces.
    assert_eq!(
        variable_lines(&project, &hit(0, &[0, 1, 2, 3])),
        ["Path variable box", "4 selected hits: their values differ"]
    );
    assert_eq!(
        addresses(&project, &hit(0, &[0, 1, 2, 3])).unwrap(),
        ["Boxes: /{box}/debug/id"]
    );
    assert_eq!(
        variable_lines(&project, &hit(1, &[0, 3])),
        ["Path variable box", "2 selected hits follow the Target"]
    );
    let mut pinned_alike = project.clone();
    for event in &mut pinned_alike.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .events
    {
        event.variables.insert(
            VariableKey("box".into()),
            qtable_engine::model::PathValue::Int(2),
        );
    }
    assert_eq!(
        variable_lines(&pinned_alike, &hit(0, &[1, 3])),
        ["Path variable box", "2 selected hits: 2"]
    );
    // Without an envelope a following hit takes the stored value.
    let mut bare = project.clone();
    bare.tracks[0].slots[1]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .retain(|lane| !matches!(lane, qtable_engine::model::Lane::Envelope(_)));
    assert_eq!(
        variable_lines(&bare, &hit(1, &[2])),
        ["Path variable box", "This hit: follows the Target (0)"]
    );
    assert_eq!(
        addresses(&bare, &hit(1, &[2])).unwrap(),
        ["Boxes: /0/debug/id"]
    );
    // A parameter under the variable path shows the span, as an event does: it follows the
    // variable, so there is no "for now" line.
    let add = qtable_engine::edit::ProjectEdit::edit_definition_of(
        &project,
        device,
        qtable_engine::edit::DefinitionEdit::AddParameter {
            path: OscAddress::Relative("/gain".into()),
            name: "Gain".into(),
        },
    )
    .unwrap();
    let mut engine = Engine::new(project).unwrap();
    engine
        .execute(qtable_engine::engine::Command::Edit(add))
        .unwrap();
    let mut project = engine.project().clone();
    let gain = target_of(&project, track, device)
        .unwrap()
        .1
        .parameters()
        .iter()
        .find(|p| p.name == "Gain")
        .map(|p| p.key.clone())
        .unwrap();
    assert_eq!(
        variable_spans(
            &project,
            &Subject::TargetEntry(EntryRef::target(true, track, device, &gain))
        ),
        ["box: 0 to 3, 4 addresses"]
    );
    // A long list of names shows its first few and counts the rest, on one short line.
    let mut many = project.clone();
    many.tracks[0].devices[0]
        .kind
        .target_mut()
        .unwrap()
        .variables[0]
        .values = qtable_engine::model::VariableValues::names((1..=256).map(|n| format!("n{n}")));
    assert_eq!(
        variable_spans(&many, &path),
        ["box: n1, n2, n3, n4, n5, n6 and 250 more, 256 addresses"]
    );
    // Mixed values read part by part, a range as its ends; past six parts the rest is counted
    // in values.
    for (values, said) in [
        ("0..49, all, g1", "box: 0 to 49, all, g1, 52 addresses"),
        (
            "a, b, c, d, e, 0..9, f, 10..19",
            "box: a, b, c, d, e, 0 to 9 and 11 more, 26 addresses",
        ),
    ] {
        many.tracks[0].devices[0]
            .kind
            .target_mut()
            .unwrap()
            .variables[0]
            .values = qtable_engine::model::VariableValues::parse(values).unwrap();
        assert_eq!(variable_spans(&many, &path), [said], "{values}");
    }
    // A huge range is counted, never listed.
    let target = project.tracks[0].devices[0].kind.target_mut().unwrap();
    target.variables[0].values = qtable_engine::model::VariableValues::range(0, u32::MAX);
    assert_eq!(
        variable_spans(&project, &path),
        ["box: 0 to 4294967295, 4294967296 addresses"]
    );
}

fn messages_fixture() -> qtable_engine::model::Project {
    qtable_engine::file::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/messages.ron"),
    )
    .unwrap()
}

fn message_subject(key: &str) -> Subject {
    Subject::Message {
        track: TrackId(1),
        slot: 0,
        key: MessageKey(key.into()),
    }
}

#[test]
fn a_message_lane_lists_its_whole_message_per_destination_and_what_it_sends() {
    let project = messages_fixture();
    let relative = message_subject("m2");
    let lines = address_details(&project, &relative).unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].address,
        "bopOS: /all/trig/gain lfo sine 0.2 1.0 4s"
    );
    assert_eq!(lines[0].breakdown, "Track /all · Message /trig/gain");
    assert_eq!(
        message_sends(&project, &relative).as_deref(),
        Some("Sends s s f f s: lfo, sine, 0.2, 1.0, 4s")
    );
    // An absolute lane skips every Path; Ints and Bools show their own tags.
    let absolute = message_subject("m3");
    let lines = address_details(&project, &absolute).unwrap();
    assert_eq!(lines[0].address, "/bop/master 0.8");
    assert_eq!(lines[0].breakdown, "Message /bop/master (Absolute)");
    assert_eq!(
        message_sends(&project, &message_subject("m1")).as_deref(),
        Some("Sends i i i: 0, 1, 2000")
    );
    // A lane that has gone resolves to nothing.
    assert!(address_details(&project, &message_subject("m9")).is_none());
    assert!(message_sends(&project, &message_subject("m9")).is_none());
}

#[test]
fn a_message_lane_shows_control_characters_as_their_pictures() {
    let mut project = messages_fixture();
    let clip = project.clip_mut(TrackId(1), 0).unwrap();
    let Some(qtable_engine::model::Lane::Message(lane)) = clip.lanes.get_mut(0) else {
        panic!("the fixture's first lane is a message");
    };
    lane.arguments = vec![
        qtable_engine::model::OscArgument::String("two\nlines".into()).into(),
        qtable_engine::model::OscArgument::Bool(true).into(),
    ];
    let subject = message_subject("m1");
    assert_eq!(
        message_sends(&project, &subject).as_deref(),
        Some("Sends s T: two␊lines, true")
    );
    assert_eq!(
        address_details(&project, &subject).unwrap()[0].address,
        "bopOS: /all/trig/gain \"two␊lines\" true"
    );
}

#[test]
fn a_message_lanes_expressions_each_get_a_line_saying_what_they_draw_from() {
    let mut project = messages_fixture();
    let clip = project.clip_mut(TrackId(1), 0).unwrap();
    let mut set = |key: &str, text: &str| {
        let lane = clip
            .lanes
            .iter_mut()
            .find_map(|l| match l {
                qtable_engine::model::Lane::Message(m) if m.key.0 == key => Some(m),
                _ => None,
            })
            .unwrap_or_else(|| panic!("the fixture holds message lane {key}"));
        *lane = MessageLane::parse(lane.key.clone(), text).unwrap();
    };
    set(
        "m1",
        "/{pick(0..48)}/debug/id 1 {rand(0.2, 0.8)} {truepick(intro, verse)}",
    );
    set(
        "m2",
        "/box{rand(1, 4)}/in {rand(0, 127)} {pick(7)} {shuffle(0..48)} {trueshuffle(a, b)}",
    );
    let first = message_subject("m1");
    let lines = address_details(&project, &first).unwrap();
    assert_eq!(
        lines[0].address,
        "bopOS: /all/{pick(0..48)}/debug/id 1 {rand(0.2, 0.8)} {truepick(intro, verse)}",
        "the address keeps its expressions in their braces"
    );
    assert_eq!(
        lines[0].breakdown,
        "Track /all · Message /{pick(0..48)}/debug/id"
    );
    assert_eq!(
        expression_lines(&project, &first),
        [
            "pick(0..48): one of 49 values, chosen at each send",
            "rand(0.2, 0.8): a Float from 0.2 to 0.8, chosen at each send",
            "truepick(intro, verse): one of 2 values, chosen at each send, different every session",
        ]
    );
    assert_eq!(
        message_sends(&project, &first).as_deref(),
        Some("Sends i f s: 1, rand(0.2, 0.8), truepick(intro, verse)")
    );
    // A whole-number rand in an address makes text; as an argument it sends an Int.
    assert_eq!(
        expression_lines(&project, &message_subject("m2")),
        [
            "rand(1, 4): a whole number from 1 to 4, chosen at each send",
            "rand(0, 127): an Int from 0 to 127, chosen at each send",
            "pick(7): one of 1 value, chosen at each send",
            "shuffle(0..48): each of 49 values once, then reshuffled",
            "trueshuffle(a, b): each of 2 values once, then reshuffled, different every session",
        ]
    );
    // A constant lane, a gone lane and another subject have none.
    assert!(expression_lines(&project, &message_subject("m3")).is_empty());
    assert!(expression_lines(&project, &message_subject("m9")).is_empty());
    assert!(expression_lines(&project, &Subject::Path(TrackId(1))).is_empty());
}
