//! The message line, state by state, as the design of 2026-12-14 draws it ("B, state by
//! state"), against a set built here: output A (`/all`) and, where two are wanted, an inactive
//! output B (`/viz`); track `/point`; one Surface with the Path `/one`, whose definition holds an
//! event `/start` (a String `file`), an absolute event `/abs/go` (an Int `n`), a Nil event
//! `/bang`, a one-argument parameter `/opacity` and a two-argument parameter `/pos` declared `y`
//! (an Int, held at 7) then `x` (a Float). The clip holds two hits on `/start`, one on
//! `/abs/go`, a message lane and its hit, and envelopes on `opacity` and `pos x`. Variables
//! come from the example set (`/{box}`, `/debug/id`).
use super::*;
use crate::inspector::event_editor::{PointSelection, PointTarget, content, lanes};
use qtable_engine::model::*;
// Named here, so the model's glob doesn't shadow them.
use super::{ArgumentInk, Line, Source, State, Value};

impl Line {
    /// The address at the first destination (the line's), resolved as playback resolves it. The
    /// tests check it against the entry's addresses; the drawn line uses `segments`.
    pub(crate) fn address(&self) -> String {
        let prefix = self
            .destinations
            .first()
            .map_or(&[][..], |d| d.prefix.as_slice());
        self.resolve(prefix)
    }

    /// The whole line as text: the address at the first destination, then the arguments.
    pub(crate) fn text(&self) -> String {
        let arguments = self.arguments_text();
        let address = self.address();
        if arguments.is_empty() {
            address
        } else {
            format!("{address} {arguments}")
        }
    }
}

const TRACK: TrackId = TrackId(1);
const DEVICE: DeviceId = DeviceId(1);
const A: TrackId = TrackId(201);
const B: TrackId = TrackId(202);

fn beats(n: u64) -> BeatTime {
    BeatTime::from_beats(n).unwrap()
}

fn named(key: &str, kind: FieldType, parameter: bool) -> FieldDef {
    let mut field = FieldDef::new(FieldKey(key.into()), kind, parameter);
    field.name = key.into();
    field
}

pub(crate) fn start() -> EventRef {
    EventRef {
        device: DEVICE,
        key: EntryKey("start".into()),
    }
}

fn go() -> EventRef {
    EventRef {
        device: DEVICE,
        key: EntryKey("go".into()),
    }
}

pub(crate) fn argument(parameter: &str, field: &str) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(DEVICE),
        parameter: ParameterKey(parameter.into()),
        field: FieldKey(field.into()),
    }
}

fn hit(position: u64, definition: HitRef, arguments: Vec<OscArgument>) -> Event {
    Event {
        position: beats(position),
        definition,
        arguments,
        variables: Default::default(),
        chance: Default::default(),
    }
}

fn envelope(target: ArgumentRef, values: &[f64]) -> Lane {
    Lane::Envelope(AutomationEnvelope {
        region: None,
        target,
        points: values
            .iter()
            .enumerate()
            .map(|(i, &value)| Breakpoint::new(beats(i as u64), value))
            .collect(),
    })
}

/// The set described above, its track routed to `outputs`, output A on `port`.
pub(crate) fn project_on(outputs: &[TrackId], port: u16) -> Project {
    project_with(outputs, port, Vec::new())
}

/// `project_on`, the Surface holding `more` parameters after `/pos`.
fn project_with(outputs: &[TrackId], port: u16, more: Vec<ParameterDef>) -> Project {
    let mut track = Track::new(TRACK, "Point", 1).with_path("/point");
    track.route = Route::Outputs(outputs.to_vec());
    let mut definitions = Definitions::default();
    let mut device = track.first_surface_mut_or_insert(&mut definitions, || DEVICE);
    device.instance_mut().path = Path::new("/one").unwrap();
    let definition = device.into_definition();
    let mut file = named("file", FieldType::String, false);
    file.default = OscArgument::String("clicks".into());
    let event = |key: &str, path: OscAddress, fields: Vec<FieldDef>| EventDef {
        key: EntryKey(key.into()),
        name: String::new(),
        path,
        description: String::new(),
        fields,
        trigger_encoding: TriggerEncoding::Bare,
        source: None,
    };
    definition.events = vec![
        event("start", OscAddress::Relative("/start".into()), vec![file]),
        event(
            "go",
            OscAddress::Absolute("/abs/go".into()),
            vec![named("n", FieldType::Int, false)],
        ),
        EventDef {
            trigger_encoding: TriggerEncoding::Nil,
            ..event("bang", OscAddress::Relative("/bang".into()), vec![])
        },
    ];
    let mut y = named("y", FieldType::Int, true);
    y.range = Some([0.0, 10.0]);
    let parameter = |key: &str, fields: Vec<FieldDef>| ParameterDef {
        key: EntryKey(key.into()),
        name: key.into(),
        path: OscAddress::Relative(format!("/{key}")),
        description: String::new(),
        fields,
        send_mode: SendMode::default(),
        source: None,
    };
    definition.parameters = vec![
        parameter("opacity", vec![named("value", FieldType::Float, true)]),
        // Declared y before x, so definition order and key order differ.
        parameter("pos", vec![y, named("x", FieldType::Float, true)]),
    ];
    definition.parameters.extend(more);
    let mut clip = Clip::new(ClipId(1), "Clip", beats(4), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.looping = false;
    clip.lanes = vec![
        Lane::Message(MessageLane::parse(MessageKey("m1".into()), "/trig/gain lfo 0.2").unwrap()),
        envelope(argument("opacity", "value"), &[0.9, 0.9, 0.4]),
        envelope(argument("pos", "x"), &[0.25, 0.25]),
    ];
    clip.events = vec![
        hit(
            0,
            start().into(),
            vec![OscArgument::String("clicks".into())],
        ),
        hit(1, start().into(), vec![OscArgument::String("snare".into())]),
        hit(2, HitRef::Message(MessageKey("m1".into())), vec![]),
        hit(3, go().into(), vec![OscArgument::Int(3)]),
    ];
    track.slots[0].clip = Some(clip);
    let mut b = Track::new_output(B, "B", "127.0.0.1", 9001).with_path("/viz");
    b.mixer.active = false;
    let mut project = Project {
        tracks: vec![track],
        outputs: vec![
            Track::new_output(A, "A", "127.0.0.1", port).with_path("/all"),
            b,
        ],
        scenes: vec![Scene {
            id: SceneId(1),
            name: "Scene".into(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        }],
        definitions,
        ..Project::default()
    };
    project.seed_values();
    project.tracks[0].devices[0]
        .surface_mut()
        .unwrap()
        .values
        .set_number(&EntryKey("pos".into()), &FieldKey("y".into()), 7.0);
    project
}

pub(crate) fn project() -> Project {
    project_on(&[A], 9000)
}

fn key(project: &Project) -> ClipKey {
    ClipKey {
        track: TRACK,
        slot: 0,
        id: project.clip(TRACK, 0).unwrap().id,
        epoch: 0,
    }
}

fn line(project: &Project, state: &State) -> Option<Line> {
    of_selection(
        project,
        state,
        key(project),
        project.clip(TRACK, 0).unwrap(),
    )
}

/// The state with one lane's header selected.
fn header(project: &Project, lane: lanes::Identity) -> State {
    let mut state = State::default();
    state.select_lane(key(project), lane);
    state
}

/// The state with one hit selected, as a click selects it.
fn one_hit(project: &Project, index: usize) -> State {
    let mut state = State::default();
    state.select_hit(project.clip(TRACK, 0).unwrap(), key(project), Some(index));
    state
}

/// The state with a time selection over the whole clip on `lanes`.
fn range(project: &Project, lanes: Vec<lanes::Identity>) -> State {
    let mut selection = content::Selection::time(key(project), beats(0)..beats(4), lanes);
    selection.resolve(project.clip(TRACK, 0).unwrap());
    State {
        content: Some(selection),
        ..State::default()
    }
}

/// Each segment as `label path ink`, ink as `dim`, `mid` or `bright`.
fn inks(line: &Line) -> Vec<String> {
    line.segments()
        .iter()
        .map(|s| {
            let ink = match s.ownership {
                Ownership::Inherited => "dim",
                Ownership::Parent => "mid",
                Ownership::Own => "bright",
            };
            format!("{} {} {ink}", s.label, s.path)
        })
        .collect()
}

fn argument_inks(line: &Line) -> Vec<(String, ArgumentInk)> {
    line.arguments
        .iter()
        .map(|a| (a.text().into_owned(), a.ink))
        .collect()
}

#[test]
fn nothing_selected_is_the_empty_message_field_after_the_tracks_paths() {
    let project = project();
    let line = line(&project, &State::default()).unwrap();
    assert!(line.editable);
    assert_eq!(line.piece, None);
    assert_eq!(inks(&line), ["Output /all dim", "Track /point mid"]);
    assert_eq!(line.text(), "/all/point");
    assert_eq!(line.subject, None);
}

#[test]
fn a_message_lane_or_its_hit_is_the_field_holding_its_message() {
    let project = project();
    let lane = lanes::Identity::Message(MessageKey("m1".into()));
    for (state, items) in [
        (header(&project, lane.clone()), Vec::new()),
        (one_hit(&project, 2), vec![2]),
    ] {
        let line = line(&project, &state).unwrap();
        assert!(line.editable);
        assert_eq!(
            inks(&line),
            [
                "Output /all dim",
                "Track /point mid",
                "Message /trig/gain bright"
            ]
        );
        assert_eq!(line.text(), "/all/point/trig/gain lfo 0.2");
        assert_eq!(line.arguments[1].ink, ArgumentInk::Text);
        assert_eq!(
            line.subject,
            Some(Subject::Line(Source {
                track: TRACK,
                slot: 0,
                lane: lane.clone(),
                items,
            }))
        );
    }
}

#[test]
fn a_surface_event_header_reads_out_its_address_and_names_its_arguments_dim() {
    let project = project();
    let line = line(&project, &header(&project, lanes::Identity::Event(start()))).unwrap();
    assert!(!line.editable);
    assert_eq!(
        inks(&line),
        [
            "Output /all dim",
            "Track /point dim",
            "Control Surface /one mid",
            "Event /start bright"
        ]
    );
    assert_eq!(line.text(), "/all/point/one/start file");
    assert_eq!(
        argument_inks(&line),
        [("file".to_owned(), ArgumentInk::Dim)]
    );
    assert_eq!(line.arguments[0].value, Value::Unset);
    assert_eq!(line.sends(), "Sends s: file");
    // Info View leaves a header's names to the Sends line, where they can't read as values.
    assert_eq!(
        crate::info::line_lines(&project, line.subject.as_ref().unwrap()).unwrap(),
        [
            "A: /all/point/one/start",
            "Output /all · Track /point · Control Surface /one · Event /start",
            "Sends s: file",
        ]
    );
}

#[test]
fn one_surface_hit_reads_out_its_own_values() {
    let project = project();
    let line = line(&project, &one_hit(&project, 0)).unwrap();
    assert!(!line.editable);
    assert_eq!(line.text(), "/all/point/one/start clicks");
    assert_eq!(
        argument_inks(&line),
        [("clicks".to_owned(), ArgumentInk::Text)]
    );
    assert_eq!(line.sends(), "Sends s: file clicks");
    assert_eq!(
        line.subject,
        Some(Subject::Line(Source {
            track: TRACK,
            slot: 0,
            lane: lanes::Identity::Event(start()),
            items: vec![0],
        }))
    );
}

#[test]
fn the_text_carries_each_values_type() {
    let mut project = project();
    let clip = project.clip_mut(TRACK, 0).unwrap();
    clip.events[0].arguments = vec![OscArgument::String("1".into())];
    clip.events[3].arguments = vec![OscArgument::Float(2.0)];
    // A String that would read as a number keeps its quotes; a Float keeps its point.
    assert_eq!(
        line(&project, &one_hit(&project, 0)).unwrap().text(),
        "/all/point/one/start \"1\""
    );
    let float = line(&project, &one_hit(&project, 3)).unwrap();
    assert_eq!(float.text(), "/abs/go 2.0");
    assert_eq!(float.arguments[0].tag, "f");
}

#[test]
fn several_hits_on_one_lane_show_mixed_where_they_differ() {
    let mut project = project();
    let line_now = |project: &Project| {
        line(
            project,
            &range(project, vec![lanes::Identity::Event(start())]),
        )
    };
    let several = line_now(&project).unwrap();
    assert_eq!(several.text(), "/all/point/one/start mixed");
    assert_eq!(several.arguments[0].value, Value::Mixed);
    assert_eq!(several.sends(), "Sends s: file mixed");
    // Values that agree read as the value.
    project.clip_mut(TRACK, 0).unwrap().events[1].arguments =
        vec![OscArgument::String("clicks".into())];
    assert_eq!(
        line_now(&project).unwrap().text(),
        "/all/point/one/start clicks"
    );
}

#[test]
fn several_lanes_show_nothing_and_take_no_typing() {
    let project = project();
    let both = range(
        &project,
        vec![
            lanes::Identity::Event(start()),
            lanes::Identity::Message(MessageKey("m1".into())),
        ],
    );
    assert_eq!(line(&project, &both), None);
    let mut headers = State::default();
    headers.lanes = Some(lanes::Selection {
        key: key(&project),
        anchor: lanes::Identity::Event(start()),
        items: vec![
            lanes::Identity::Event(start()),
            lanes::Identity::Envelope(argument("opacity", "value")),
        ],
        headers: true,
    });
    assert_eq!(line(&project, &headers), None);
}

#[test]
fn an_envelope_lane_names_its_argument_in_automation_red_and_a_point_gives_its_value() {
    let project = project();
    let target = argument("opacity", "value");
    let lane = line(
        &project,
        &header(&project, lanes::Identity::Envelope(target.clone())),
    )
    .unwrap();
    assert!(!lane.editable);
    assert_eq!(
        inks(&lane),
        [
            "Output /all dim",
            "Track /point dim",
            "Control Surface /one mid",
            "Param /opacity bright"
        ]
    );
    assert_eq!(lane.text(), "/all/point/one/opacity opacity");
    assert_eq!(
        argument_inks(&lane),
        [("opacity".to_owned(), ArgumentInk::Automation)]
    );
    // A point selected on the lane, as a click on it selects one.
    let mut state = header(&project, lanes::Identity::Envelope(target.clone()));
    state.point = Some(PointSelection {
        lane: PointTarget {
            key: key(&project),
            revision: 0,
            target: target.clone(),
        },
        index: 2,
    });
    let point = line(&project, &state).unwrap();
    assert_eq!(point.text(), "/all/point/one/opacity 0.4");
    assert_eq!(
        argument_inks(&point),
        [("0.4".to_owned(), ArgumentInk::Text)]
    );
    assert_eq!(point.sends(), "Sends f: opacity 0.4");
    // Points picked by a time selection: the same value reads as it, different ones as mixed.
    let mut picked = content::Selection::time(key(&project), beats(0)..beats(0), vec![]);
    picked.picks = Some(
        [0, 1]
            .into_iter()
            .map(|ordinal| content::Item {
                lane: lanes::Identity::Envelope(target.clone()),
                time: beats(ordinal),
                ordinal: 0,
            })
            .collect(),
    );
    picked.resolve(project.clip(TRACK, 0).unwrap());
    let state = State {
        content: Some(picked.clone()),
        ..State::default()
    };
    assert_eq!(
        line(&project, &state).unwrap().text(),
        "/all/point/one/opacity 0.9"
    );
    let all = range(&project, vec![lanes::Identity::Envelope(target)]);
    assert_eq!(
        line(&project, &all).unwrap().text(),
        "/all/point/one/opacity mixed"
    );
}

/// A parameter whose Send Mode is Off keeps its address, all of it dim (decided 2027-01-01).
#[test]
fn an_envelope_lane_of_a_parameter_on_off_dims_its_whole_address() {
    let mut project = project();
    let ids: Vec<_> = project.definitions.iter().map(|d| d.id).collect();
    for id in ids {
        let parameters = &mut project.definitions.get_mut(id).unwrap().parameters;
        for parameter in parameters.iter_mut() {
            parameter.send_mode = SendMode::Off;
        }
    }
    let lane = lanes::Identity::Envelope(argument("opacity", "value"));
    let lane = line(&project, &header(&project, lane)).unwrap();
    assert_eq!(
        inks(&lane),
        [
            "Output /all dim",
            "Track /point dim",
            "Control Surface /one dim",
            "Param /opacity dim"
        ]
    );
    assert_eq!(lane.text(), "/all/point/one/opacity opacity");
}

#[test]
fn a_parameter_with_two_arguments_sends_both_the_other_at_its_current_value_dim() {
    let project = project();
    let target = argument("pos", "x");
    let lane = line(
        &project,
        &header(&project, lanes::Identity::Envelope(target.clone())),
    )
    .unwrap();
    assert_eq!(lane.text(), "/all/point/one/pos 7 x");
    assert_eq!(
        argument_inks(&lane),
        [
            ("7".to_owned(), ArgumentInk::Dim),
            ("x".to_owned(), ArgumentInk::Automation)
        ]
    );
    let point = of_source(
        &project,
        &Source {
            track: TRACK,
            slot: 0,
            lane: lanes::Identity::Envelope(target),
            items: vec![0],
        },
    )
    .unwrap();
    assert_eq!(point.text(), "/all/point/one/pos 7 0.25");
    assert_eq!(point.sends(), "Sends i f: y 7, x 0.25");
}

#[test]
fn two_outputs_keep_one_line_with_a_count_and_the_info_view_lists_both() {
    let project = project_on(&[A, B], 9000);
    let line = line(&project, &one_hit(&project, 0)).unwrap();
    assert_eq!(line.text(), "/all/point/one/start clicks");
    assert_eq!(line.more(), 1);
    assert_eq!(
        crate::info::line_lines(&project, line.subject.as_ref().unwrap()).unwrap(),
        [
            "A: /all/point/one/start clicks",
            "Output /all · Track /point · Control Surface /one · Event /start",
            "B: /viz/point/one/start clicks (off)",
            "Output /viz · Track /point · Control Surface /one · Event /start",
            "Sends s: file clicks",
        ]
    );
    // Outputs whose Paths agree give one address, and no count.
    let mut same = project.clone();
    same.outputs[1].path = Path::new("/all").unwrap();
    assert_eq!(
        of_source(
            &same,
            &Source {
                track: TRACK,
                slot: 0,
                lane: lanes::Identity::Event(start()),
                items: vec![0],
            }
        )
        .unwrap()
        .more(),
        0
    );
}

#[test]
fn an_absolute_entry_shows_its_address_alone() {
    let project = project_on(&[A, B], 9000);
    let header = line(&project, &header(&project, lanes::Identity::Event(go()))).unwrap();
    assert!(header.absolute);
    assert_eq!(inks(&header), ["Event /abs/go bright"]);
    assert_eq!(header.text(), "/abs/go n");
    assert_eq!(header.more(), 0);
    let hit = line(&project, &one_hit(&project, 3)).unwrap();
    assert_eq!(hit.text(), "/abs/go 3");
    assert_eq!(
        crate::info::line_lines(&project, hit.subject.as_ref().unwrap()).unwrap(),
        ["/abs/go 3", "Event /abs/go (Absolute)", "Sends i: n 3"]
    );
}

#[test]
fn a_nil_event_says_its_trigger_and_a_lane_that_sends_nothing_has_no_line() {
    let project = project();
    let bang = EventRef {
        device: DEVICE,
        key: EntryKey("bang".into()),
    };
    let line = line(&project, &header(&project, lanes::Identity::Event(bang))).unwrap();
    assert_eq!(line.text(), "/all/point/one/bang");
    assert_eq!(line.sends(), "Sends N");
    // Device On has no address: nothing to read out.
    let device_on = ArgumentRef {
        device: DeviceRef::Chain(DEVICE),
        parameter: ParameterKey(DEVICE_ON.into()),
        field: FieldKey(DEVICE_ON.into()),
    };
    assert_eq!(
        of_source(
            &project,
            &Source {
                track: TRACK,
                slot: 0,
                lane: lanes::Identity::Envelope(device_on),
                items: vec![],
            }
        ),
        None
    );
}

/// Every entry's line, header or envelope lane, resolves at each destination to what
/// `Project::entry_addresses` (the composition playback uses) says, and so does one hit.
#[test]
fn the_lines_address_is_the_entrys_address_at_every_destination() {
    let project = project_on(&[A, B], 9000);
    let definition = project.tracks[0].devices[0].definition_id().unwrap();
    let expected = project.entry_addresses(definition);
    assert!(expected.len() >= 10, "{expected:?}");
    let name = |id: TrackId| project.destination(id).unwrap().name.clone();
    for entry in &expected {
        let view = project.surface_view(entry.device).unwrap();
        let lane = if let Some(event) = view.event(&entry.entry) {
            lanes::Identity::Event(EventRef {
                device: entry.device,
                key: event.key.clone(),
            })
        } else {
            let parameter = view
                .parameter(&ParameterKey(entry.entry.0.clone()))
                .unwrap();
            lanes::Identity::Envelope(ArgumentRef {
                device: DeviceRef::Chain(entry.device),
                parameter: ParameterKey(parameter.key.0.clone()),
                field: parameter.fields[0].key.clone(),
            })
        };
        let line = of_source(
            &project,
            &Source {
                track: TRACK,
                slot: 0,
                lane,
                items: vec![],
            },
        )
        .unwrap();
        let addresses = line.addresses();
        let found = addresses
            .iter()
            .find(|a| {
                a.destination
                    .is_none_or(|d| d.name == name(entry.recipient))
            })
            .unwrap_or_else(|| panic!("no address for {entry:?} in {addresses:?}"));
        assert_eq!(found.address, entry.address, "{entry:?}");
    }
    // One hit with no variables sends to the entry's address.
    let hit = line(&project, &one_hit(&project, 0)).unwrap();
    assert_eq!(
        hit.address(),
        expected
            .iter()
            .find(|e| e.entry == start().key && e.recipient == A)
            .unwrap()
            .address
    );
}

fn variables() -> Project {
    crate::inspector::hit_path::tests::example()
}

fn variable_line(project: &Project, slot: usize, items: Vec<usize>) -> Line {
    let track = project.tracks[0].id;
    let event = project.clip(track, slot).unwrap().events[0]
        .definition
        .event()
        .unwrap()
        .clone();
    of_source(
        project,
        &Source {
            track,
            slot,
            lane: lanes::Identity::Event(event),
            items,
        },
    )
    .unwrap()
}

#[test]
fn a_pinned_path_variable_resolves_in_the_line_as_the_hit_sends_it() {
    let project = variables();
    let line = variable_line(&project, 0, vec![2]);
    assert_eq!(line.text(), "/2/debug/id");
    assert_eq!(
        line.segments().last().map(|s| (s.label, s.path.as_str())),
        Some(("Event", "/debug/id"))
    );
    let target = line
        .segments()
        .into_iter()
        .find(|s| s.label == "Control Surface");
    assert_eq!(
        target.map(|s| (s.path, s.ownership)),
        Some(("/2".into(), Ownership::Parent))
    );
    // The engine's own composition for that hit agrees.
    let track = project.tracks[0].id;
    let clip = project.clip(track, 0).unwrap();
    let hit = &clip.events[2];
    let (device, definition) = project
        .event_def(track, hit.definition.event().unwrap())
        .unwrap();
    let piece = device
        .surface_view(&project.definitions)
        .unwrap()
        .piece_for(&definition.path, &hit.variables);
    let destination = project.path_destinations(track)[0].id;
    assert_eq!(
        project.resolve_event_address(track, destination, &piece),
        Some(line.address())
    );
}

#[test]
fn a_following_path_variable_takes_the_clips_envelope_else_the_surfaces_value() {
    let mut project = variables();
    // The second clip's hits pin nothing; its stepped envelope gives box 2 at the third.
    assert_eq!(variable_line(&project, 1, vec![2]).text(), "/2/debug/id");
    assert_eq!(variable_line(&project, 1, vec![0]).text(), "/0/debug/id");
    let track = project.tracks[0].id;
    project.clip_mut(track, 1).unwrap().lanes.clear();
    assert_eq!(variable_line(&project, 1, vec![2]).text(), "/0/debug/id");
}

#[test]
fn a_header_or_several_hits_keep_the_braces() {
    let project = variables();
    assert_eq!(variable_line(&project, 0, vec![]).text(), "/{box}/debug/id");
    assert_eq!(
        variable_line(&project, 0, vec![0, 1, 2, 3]).text(),
        "/{box}/debug/id"
    );
    // The envelope on the variable itself sends nothing of its own.
    let track = project.tracks[0].id;
    let target = project
        .clip(track, 1)
        .unwrap()
        .lanes
        .iter()
        .find_map(|l| l.envelope())
        .unwrap()
        .target
        .clone();
    assert_eq!(
        of_source(
            &project,
            &Source {
                track,
                slot: 1,
                lane: lanes::Identity::Envelope(target),
                items: vec![0],
            }
        ),
        None
    );
}

/// An argument that takes a variable reads as what goes out for it: the hit's pin, the clip's
/// envelope at its beat, or the Surface's value, never the 7 the hit keeps for itself.
#[test]
fn an_argument_that_takes_a_variable_shows_the_value_that_goes() {
    let mut project = crate::inspector::hit_path::tests::linked_example();
    assert_eq!(
        variable_line(&project, 0, vec![2]).text(),
        "/debug/id 2 0.5"
    );
    assert_eq!(
        variable_line(&project, 1, vec![2]).text(),
        "/debug/id 2 0.5"
    );
    assert_eq!(
        variable_line(&project, 0, vec![1, 2]).text(),
        "/debug/id mixed 0.5"
    );
    let track = project.tracks[0].id;
    project.clip_mut(track, 1).unwrap().lanes.clear();
    assert_eq!(
        variable_line(&project, 1, vec![2]).text(),
        "/debug/id 0 0.5"
    );
}

/// A long selection is read on every view: the event's variables are looked up once for all its
/// hits, and hits none of whose arguments takes a variable are only borrowed.
#[test]
fn a_long_selection_looks_its_variables_up_once_and_copies_nothing_it_need_not() {
    use crate::inspector::hit_path::tests::{LOOKUPS, linked_example};
    let mut project = linked_example();
    let track = project.tracks[0].id;
    let clip = project.clip_mut(track, 1).unwrap();
    // The slot whose envelope steps to box 2: the first hit and the rest differ.
    let last = clip.events.last().unwrap().clone();
    clip.events.extend(std::iter::repeat_n(last, 1996));
    let count = clip.events.len();
    LOOKUPS.set(0);
    let line = variable_line(&project, 1, (0..count).collect());
    assert_eq!(line.text(), "/debug/id mixed 0.5");
    assert_eq!(LOOKUPS.get(), 1);

    let hits: Vec<&Event> = project.clip(track, 1).unwrap().events.iter().collect();
    let own = [named("a", FieldType::Int, false)];
    let surface = project.tracks[0].devices[0].surface_view(&project.definitions);
    let sent = sent_arguments(surface.as_ref(), &own, &hits, |_| panic!("none is linked"));
    assert!(sent.iter().all(|hit| matches!(hit, Cow::Borrowed(_))));
}

/// The same for a parameter's envelope: `y` takes the Surface's variable, which holds 3, and the
/// line names `x`, the only control left, as its lane does.
#[test]
fn an_envelope_beside_an_argument_that_takes_a_variable_matches_its_packet() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let mut project = project_on(&[A], receiver.addr().port());
    let definition = project.definition_of_mut(DEVICE).unwrap();
    let pos = definition
        .parameters
        .iter_mut()
        .find(|p| p.key.0 == "pos")
        .unwrap();
    pos.fields[0].variable = Some("seat".into());
    let surface = project.tracks[0].devices[0].kind.surface_mut().unwrap();
    let mut seat = PathVariable::new(
        VariableKey("seat".into()),
        "seat",
        VariableValues::range(0, 9),
    );
    seat.set_current(PathValue::Int(3));
    surface.variables.push(seat);
    let target = argument("pos", "x");
    let (line, sent) = envelope_line_and_packet(project, &receiver, &target);
    assert_eq!(sent[0], OscArgument::Int(3));
    assert_eq!(shown_arguments(&line), sent);
    assert_eq!(line.arguments[1].name, "pos");
}

/// The line of the one envelope on `target` (its first point), and the arguments of the packet
/// the engine sends to the line's address once the clip launches, with only that envelope
/// playing. Loopback UDP: run unsandboxed.
fn envelope_line_and_packet(
    mut project: Project,
    receiver: &qtable_test_support::TestReceiver,
    target: &ArgumentRef,
) -> (Line, Vec<OscArgument>) {
    use qtable_engine::engine::{Command, Engine};
    // Only the envelope plays: no hits, no message lane, no other envelope.
    let clip = project.clip_mut(TRACK, 0).unwrap();
    clip.events.clear();
    clip.lanes
        .retain(|l| l.envelope().is_some_and(|e| e.target == *target));
    assert_eq!(
        clip.lanes.len(),
        1,
        "the clip holds the envelope on {target:?}"
    );
    let line = of_source(
        &project,
        &Source {
            track: TRACK,
            slot: 0,
            lane: lanes::Identity::Envelope(target.clone()),
            items: vec![0],
        },
    )
    .unwrap();
    let mut engine = Engine::new(project).unwrap();
    engine
        .execute(Command::LaunchClip {
            track: TRACK,
            slot: 0,
        })
        .unwrap();
    // Every parameter of the Surface sends; the one under the envelope goes to the line's address.
    let mut seen = Vec::new();
    let message = loop {
        let batch = receiver
            .wait_for_messages(1, std::time::Duration::from_secs(2))
            .unwrap_or_else(|e| panic!("no packet to {}: {e}; saw {seen:?}", line.address()));
        let (_, message) = batch.into_iter().next().unwrap();
        if message.addr == line.address() {
            break message;
        }
        seen.push(message.addr);
    };
    let sent = message
        .args
        .iter()
        .map(|arg| match arg {
            qtable_engine::sent::OscType::Int(v) => OscArgument::Int(*v),
            qtable_engine::sent::OscType::Float(v) => OscArgument::Float(*v),
            qtable_engine::sent::OscType::String(v) => OscArgument::String(v.clone()),
            qtable_engine::sent::OscType::Bool(v) => OscArgument::Bool(*v),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    (line, sent)
}

/// The arguments a line shows, which must all be values.
fn shown_arguments(line: &Line) -> Vec<OscArgument> {
    line.arguments
        .iter()
        .map(|a| match &a.value {
            Value::Sent(argument) => argument.clone(),
            other => panic!("{other:?}"),
        })
        .collect()
}

/// The packet a two-argument parameter's envelope sends carries its arguments in definition
/// order (`y` then `x`, though `x` is the one enveloped), as the line lists them, at the line's
/// address. Settles the order the design of 2026-12-14 assumed. Loopback UDP: run unsandboxed.
#[test]
fn a_multi_argument_parameters_packet_matches_the_line_in_order_and_values() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let project = project_on(&[A], receiver.addr().port());
    let (line, sent) = envelope_line_and_packet(project, &receiver, &argument("pos", "x"));
    assert_eq!(sent, shown_arguments(&line));
    assert_eq!(sent, [OscArgument::Int(7), OscArgument::Float(0.25)]);
}

/// The Surface's `flag` (a Toggle) and `mode` (an Enum of three String options) parameters.
fn discrete_parameters() -> Vec<ParameterDef> {
    let parameter = |key: &str, field: FieldDef| ParameterDef {
        key: EntryKey(key.into()),
        name: key.into(),
        path: OscAddress::Relative(format!("/{key}")),
        description: String::new(),
        fields: vec![field],
        send_mode: SendMode::default(),
        source: None,
    };
    let mut flag = named("value", FieldType::Bool, true);
    flag.control = qtable_engine::model::Control::Toggle;
    let mut mode = named("value", FieldType::String, true);
    mode.control = qtable_engine::model::Control::Enum;
    mode.options = ["slow", "fast", "off"]
        .map(|label| EnumOption {
            label: label.into(),
            value: OscArgument::String(label.into()),
        })
        .to_vec();
    mode.default = mode.options[0].value.clone();
    vec![parameter("flag", flag), parameter("mode", mode)]
}

/// `project`'s clip with a constant envelope on `target`, at `value` through two points.
fn with_envelope(mut project: Project, target: &ArgumentRef, value: f64) -> Project {
    project
        .clip_mut(TRACK, 0)
        .unwrap()
        .lanes
        .push(envelope(target.clone(), &[value, value]));
    project
}

/// A Toggle's Bool, an Enum's option and a mapped parameter's value reach the wire through the
/// same value step the line reads its "sent" values by (`wire_input`): each packet carries what
/// the line shows, and what the control value selects. Loopback UDP: run unsandboxed.
#[test]
fn a_toggles_packet_matches_the_line() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let target = argument("flag", "value");
    let project = with_envelope(
        project_with(&[A], receiver.addr().port(), discrete_parameters()),
        &target,
        1.0,
    );
    let (line, sent) = envelope_line_and_packet(project, &receiver, &target);
    assert_eq!(sent, [OscArgument::Bool(true)]);
    assert_eq!(shown_arguments(&line), sent);
}

#[test]
fn an_enums_packet_matches_the_line() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let target = argument("mode", "value");
    let project = with_envelope(
        project_with(&[A], receiver.addr().port(), discrete_parameters()),
        &target,
        1.0,
    );
    let (line, sent) = envelope_line_and_packet(project, &receiver, &target);
    assert_eq!(sent, [OscArgument::String("fast".into())]);
    assert_eq!(shown_arguments(&line), sent);
}

/// A Probe's Level over 0 to 1 with a mapping onto 10 to 20: the envelope's 0.5 reaches the wire
/// as 15, in the receiver's units.
#[test]
fn a_mapped_parameters_packet_matches_the_line_in_the_receivers_units() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let mut project = project_on(&[A], receiver.addr().port());
    project.tracks[0].devices.push(Device::new(
        probe_id(TRACK),
        DeviceKind::Probe(ProbeDevice {
            level_only: true,
            level_output: ParameterOutput {
                enabled: true,
                address: "/level".into(),
                mapping: Mapping::new([0.0, 1.0], [10.0, 20.0], 1.0, 0.0).unwrap(),
                ..ParameterOutput::default()
            },
            ..ProbeDevice::default()
        }),
    ));
    let level = ArgumentRef::probe_level(TRACK);
    let (line, sent) =
        envelope_line_and_packet(with_envelope(project, &level, 0.5), &receiver, &level);
    assert_eq!(sent, [OscArgument::Float(15.0)]);
    assert_eq!(shown_arguments(&line), sent);
}

/// The Envelopes tab reads out the argument its choosers show, whatever else is selected, with
/// the points selected on that argument's lane.
#[test]
fn the_envelopes_tab_reads_out_its_chosen_argument_with_the_points_selected_on_it() {
    let project = project();
    let target = argument("opacity", "value");
    let chosen = |state: &State| of_chosen(&project, state, key(&project), &target).unwrap();
    // No point: the argument by name in automation red, as the lane's header reads.
    let named = chosen(&State::default());
    assert!(!named.editable);
    assert_eq!(named.text(), "/all/point/one/opacity opacity");
    assert_eq!(
        argument_inks(&named),
        [("opacity".to_owned(), ArgumentInk::Automation)]
    );
    assert_eq!(
        named.subject,
        Some(Subject::Line(Source {
            track: TRACK,
            slot: 0,
            lane: lanes::Identity::Envelope(target.clone()),
            items: vec![],
        }))
    );
    // A hit selected elsewhere doesn't change it: the choosers pick the line.
    assert_eq!(chosen(&one_hit(&project, 0)), named);
    // The selected point on the chosen lane gives its value; one on another lane doesn't.
    let point = |target: ArgumentRef| State {
        point: Some(PointSelection {
            lane: PointTarget {
                key: key(&project),
                revision: 0,
                target,
            },
            index: 2,
        }),
        ..State::default()
    };
    assert_eq!(
        chosen(&point(target.clone())).text(),
        "/all/point/one/opacity 0.4"
    );
    assert_eq!(chosen(&point(argument("pos", "x"))), named);
    // A time selection over the lane: its points, mixed where they differ.
    let all = range(&project, vec![lanes::Identity::Envelope(target.clone())]);
    assert_eq!(chosen(&all).text(), "/all/point/one/opacity mixed");
    // Each tab's line for the same selection (a hit): Events and Overview read the hit,
    // Envelopes its chosen argument, or nothing while it has none.
    let hit = one_hit(&project, 0);
    let clip = project.clip(TRACK, 0).unwrap();
    let tab = |tab, argument: Option<ArgumentRef>| {
        let choice = crate::inspector::lane_view::Choice {
            tab,
            device: Some(target.device),
            argument,
            only_adjusted: false,
        };
        of_tab(&project, &hit, key(&project), clip, &choice)
    };
    use crate::inspector::lane_view::EditorTab;
    for shown in [EditorTab::Events, EditorTab::Overview] {
        assert_eq!(tab(shown, Some(target.clone())), line(&project, &hit));
    }
    assert_ne!(line(&project, &hit), Some(named.clone()));
    assert_eq!(tab(EditorTab::Envelopes, Some(target.clone())), Some(named));
    assert_eq!(tab(EditorTab::Envelopes, None), None);
}

#[test]
fn a_message_lanes_expressions_read_as_typed_with_the_types_they_send() {
    let mut project = project();
    let clip = project.clip_mut(TRACK, 0).unwrap();
    clip.lanes[0] = Lane::Message(
        MessageLane::parse(
            MessageKey("m1".into()),
            "/{pick(0..48)}/debug/id 1 {rand(0.2, 0.8)} { truepick(intro, verse) }",
        )
        .unwrap(),
    );
    let lane = lanes::Identity::Message(MessageKey("m1".into()));
    for state in [header(&project, lane), one_hit(&project, 2)] {
        let line = line(&project, &state).unwrap();
        assert!(line.editable, "a message lane is the field");
        // The address keeps its braces: which box a send picks depends on the launch.
        assert_eq!(
            line.piece.as_ref().map(|p| p.path.as_str()),
            Some("/{pick(0..48)}/debug/id")
        );
        assert_eq!(
            line.text(),
            "/all/point/{pick(0..48)}/debug/id 1 {rand(0.2, 0.8)} { truepick(intro, verse) }"
        );
        let tags: Vec<_> = line.arguments.iter().map(|a| a.tag.as_str()).collect();
        assert_eq!(tags, ["i", "f", "s"], "each fixed when typed");
        assert_eq!(
            line.arguments[1].value,
            Value::Drawn("rand(0.2, 0.8)".into())
        );
        assert!(line.arguments.iter().all(|a| a.ink == ArgumentInk::Text));
        assert_eq!(
            line.sends(),
            "Sends i f s: 1, rand(0.2, 0.8), truepick(intro, verse)"
        );
    }
}

#[test]
fn a_point_of_a_controls_one_lane_gives_every_number_it_holds() {
    use crate::inspector::lane_kind::tests::{at, place, placed};
    let points = vec![at(0, [20.0, 80.0]), at(960, [60.0, 40.0])];
    let mixed = crate::inspector::lane_model::tests::mixed_project();
    let project = placed(mixed, points);
    let track = project.tracks[0].id;
    let clip = project.clip(track, 0).unwrap();
    let read = |items| {
        let source = Source {
            track,
            slot: 0,
            lane: lanes::Identity::Envelope(place("x")),
            items,
        };
        let line = super::envelope(&project, &source, clip, &place("x")).unwrap();
        let arguments = line.arguments.iter();
        let read = arguments.map(|argument| (argument.text().into_owned(), argument.ink));
        read.collect::<Vec<_>>()
    };
    let both = |x: &str, y: &str, ink| vec![(x.to_owned(), ink), (y.to_owned(), ink)];
    assert_eq!(read(vec![1]), both("60.0", "40.0", ArgumentInk::Text));
    assert_eq!(read(vec![0, 1]), both("mixed", "mixed", ArgumentInk::Text));
    assert_eq!(read(vec![]), both("x", "y", ArgumentInk::Automation));
}

#[test]
fn a_colours_chosen_point_shows_what_its_arguments_are_sent() {
    use crate::inspector::lane_kind::tests::{glow, glowing, lit};
    let lanes = std::path::Path::new("tests/fixtures/lanes.ron");
    let line = |model, items| {
        let green = lit(0, [120.0, 1.0, 0.5, 1.0], Way::Plain);
        let blue = lit(960, [240.0, 1.0, 0.5, 1.0], Way::Plain);
        let project = qtable_engine::file::load(lanes).unwrap();
        let project = glowing(project, (model, 3), vec![green, blue]);
        let source = Source {
            track: TRACK,
            slot: 0,
            lane: lanes::Identity::Envelope(glow("r")),
            items,
        };
        of_source(&project, &source).unwrap().text()
    };
    assert_eq!(line(ColourModel::Rgb, vec![0]), "/glow 0.0 0.5 0.0");
    assert_eq!(line(ColourModel::Hsv, vec![1]), "/glow 0.6666667 1.0 0.5");
    assert_eq!(line(ColourModel::Rgb, vec![0, 1]), "/glow 0.0 mixed mixed");
}
