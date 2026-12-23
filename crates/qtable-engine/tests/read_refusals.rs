//! What a refused read says once the track is known (decided 2026-12-21): an event's key, a
//! shown name typed as a key, a key typed with no scope, brackets after a key, a hyphen and a
//! number after a key, each key once where two Surfaces sit on a track; and the notice for an
//! argument spelled like a read outside braces. What parses doesn't change.
use qtable_engine::edit::{self, LaneEdit, NewTriggerRow, ProjectEdit, TriggersEdit};
use qtable_engine::model::*;

const ONE: TrackId = TrackId(1);
const TWICE: TrackId = TrackId(2);
const BARE: TrackId = TrackId(3);
const OUT: TrackId = TrackId(201);
const DEFINITION: DefinitionId = DefinitionId(1);

fn key(k: &str) -> EntryKey {
    EntryKey(k.into())
}

fn argument(k: &str, control: Control) -> FieldDef {
    let mut field = FieldDef::new(FieldKey(k.into()), FieldType::Float, true);
    field.control = control;
    field.range = Some([0.0, 1.0]);
    field
}

fn parameter(k: &str, name: &str, fields: Vec<FieldDef>) -> ParameterDef {
    ParameterDef {
        key: key(k),
        name: name.into(),
        path: OscAddress::Relative(format!("/{k}")),
        description: String::new(),
        fields,
        send_mode: SendMode::Continuous,
        source: None,
    }
}

/// `/opacity`, `/cutoff` shown as "Cut Off", `/gain` and `/pos` (x, y, r), and an event `/flash`.
fn definition() -> DefinitionData {
    let pos = ["x", "y", "r"]
        .into_iter()
        .map(|k| argument(k, Control::Slider))
        .collect();
    let mut data = DefinitionData::new(DEFINITION, "Layer");
    data.parameters = vec![
        parameter("opacity", "", vec![argument("f1", Control::Slider)]),
        parameter("cutoff", "Cut Off", vec![argument("f1", Control::Slider)]),
        parameter("gain", "", vec![argument("f1", Control::Slider)]),
        parameter("pos", "", pos),
    ];
    data.events.push(EventDef {
        key: key("flash"),
        name: String::new(),
        path: OscAddress::Relative("/flash".into()),
        description: String::new(),
        fields: vec![FieldDef::new(
            FieldKey("level".into()),
            FieldType::Float,
            false,
        )],
        trigger_encoding: Default::default(),
        source: None,
    });
    data
}

fn clip(id: u64) -> Clip {
    Clip::new(
        ClipId(id),
        "Fade",
        BeatTime::from_beats(8).unwrap(),
        LIVE_CLIP_PALETTE[0],
    )
    .unwrap()
}

/// Track 1 holds one Surface and a clip; track 2 holds two Surfaces of the one definition;
/// track 3 holds none.
fn project() -> Project {
    let mut definitions = Definitions::default();
    assert_eq!(definitions.add(definition()), DEFINITION);
    let track = |id: TrackId, name: &str| {
        let mut track = Track::new(id, name, 2);
        track.route = Route::single(OUT);
        track
    };
    let surface =
        |id: u64| Device::new_surface(DeviceId(id), "Layer", SurfaceDevice::new(DEFINITION));
    let mut one = track(ONE, "One");
    one.devices.push(surface(11));
    one.slots[0].clip = Some(clip(7));
    let mut twice = track(TWICE, "Twice");
    twice.devices.push(surface(12));
    twice.devices.push(surface(13));
    twice.slots[0].clip = Some(clip(8));
    let mut bare = track(BARE, "Bare");
    bare.slots[0].clip = Some(clip(9));
    let project = Project {
        definitions,
        tracks: vec![one, twice, bare],
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", 9000)],
        scenes: vec![
            Scene::new(SceneId(1), "Scene"),
            Scene::new(SceneId(2), "Scene 2"),
        ],
        ..Project::default()
    };
    project.validate().expect("the rig is a valid set");
    project
}

fn add(project: &mut Project, track: TrackId, text: &str) -> Result<edit::EditReport, String> {
    edit::apply(
        project,
        ProjectEdit::EditLane {
            track,
            slot: 0,
            edit: LaneEdit::AddMessage(text.into()),
        },
    )
    .map_err(|e| e.0)
}

fn refusal(track: TrackId, text: &str) -> String {
    add(&mut project(), track, text).expect_err(text)
}

const KEYS: &str = "opacity, cutoff, gain, pos";

#[test]
fn an_events_key_is_answered_as_an_event_not_as_a_missing_parameter() {
    assert_eq!(
        refusal(ONE, "/x {surface.flash}"),
        format!("flash is an event; a read takes a parameter: {KEYS}")
    );
    // Whatever scope word was typed, and the event's own argument too.
    assert_eq!(
        refusal(ONE, "/x {target.flash.level}"),
        format!("flash is an event; a read takes a parameter: {KEYS}")
    );
    // A key that is nothing keeps the old wording.
    assert_eq!(
        refusal(ONE, "/x {surface.flush}"),
        format!("no parameter 'flush' on this track's Surface: {KEYS}")
    );
}

#[test]
fn device_on_and_the_scope_and_spaces_are_answered_in_their_own_words() {
    for (text, error) in [
        (
            "/x {surface.device_on}",
            "Device On can't be read in a message",
        ),
        (
            "/x {Surface.opacity}",
            "the scope is lowercase: surface.opacity",
        ),
        (
            "/x {surface. opacity}",
            "a read has no spaces in it: surface.opacity",
        ),
        (
            "/x {surface.pos .y}",
            "a read has no spaces in it: surface.pos.y",
        ),
    ] {
        assert_eq!(refusal(ONE, text), error, "{text}");
    }
    // On a track with no Surface the same words apply: they need no Surface.
    assert_eq!(
        refusal(BARE, "/x {Surface.opacity}"),
        "the scope is lowercase: surface.opacity"
    );
}

#[test]
fn brackets_after_a_key_are_answered_with_the_argument_keys_that_work() {
    assert_eq!(
        refusal(ONE, "/x {surface.pos[1]}"),
        "name an argument by its key: surface.pos.x, surface.pos.y, surface.pos.r"
    );
    assert_eq!(
        refusal(ONE, "/x {target.pos[1]}"),
        "name an argument by its key: target.pos.x, target.pos.y, target.pos.r"
    );
    // Not a key on this track: the parser's wording, with an example.
    assert_eq!(
        refusal(ONE, "/x {surface.nope[1]}"),
        "name an argument by its key: surface.nope.y"
    );
}

#[test]
fn a_hyphen_and_a_number_after_a_key_offers_the_subtraction() {
    assert_eq!(
        refusal(ONE, "/x {surface.gain-2}"),
        format!(
            "no parameter 'gain-2' on this track's Surface: {KEYS}; to subtract, write surface.gain - 2"
        )
    );
    assert_eq!(
        refusal(ONE, "/x {target.opacity-10}"),
        format!(
            "no parameter 'opacity-10' on this track's Surface: {KEYS}; to subtract, write target.opacity - 10"
        )
    );
    // No parameter before the hyphen, or no number after it: no offer.
    for text in [
        "/x {surface.nope-2}",
        "/x {surface.gain-x}",
        "/x {surface.gain-}",
    ] {
        let error = refusal(ONE, text);
        assert!(!error.contains("subtract"), "{text}: {error}");
    }
}

#[test]
fn a_shown_name_typed_as_a_key_is_answered_with_its_key() {
    assert_eq!(
        refusal(ONE, "/x {surface.Cut Off}"),
        "Cut Off's key is cutoff: {surface.cutoff}"
    );
    assert_eq!(
        refusal(ONE, "/x {target.cut off}"),
        "Cut Off's key is cutoff: {target.cutoff}"
    );
    // A block names its line.
    assert_eq!(
        refusal(ONE, "/a 1\n/x {surface.Cut Off}"),
        "Line 2: Cut Off's key is cutoff: {surface.cutoff}"
    );
    // A name that matches nothing keeps the parser's wording.
    assert_eq!(
        refusal(ONE, "/x {surface.my param}"),
        "nothing may follow surface.my inside its braces"
    );
}

#[test]
fn a_key_typed_with_no_scope_is_answered_with_did_you_mean() {
    for (text, error) in [
        ("/x {opacity}", "did you mean {surface.opacity}?"),
        (
            "/x {pos}",
            "did you mean {surface.pos.x} or {surface.pos.y} or {surface.pos.r}?",
        ),
        ("/x {pos.y}", "did you mean {surface.pos.y}?"),
        ("/a\n/x 1 {gain}", "Line 2: did you mean {surface.gain}?"),
    ] {
        assert_eq!(refusal(ONE, text), error, "{text}");
    }
    // Where the track has no such key, or no Surface, the parser's wording stands.
    for (track, text) in [
        (ONE, "/x {nothing}"),
        (BARE, "/x {opacity}"),
        (ONE, "/x {pos.z}"),
    ] {
        assert_eq!(
            refusal(track, text),
            format!(
                "a plain value needs no braces: {}",
                &text[4..text.len() - 1]
            ),
            "{text}"
        );
    }
}

#[test]
fn each_key_is_listed_once_where_two_surfaces_sit_on_a_track() {
    assert_eq!(
        refusal(TWICE, "/x {surface.opacty}"),
        format!("no parameter 'opacty' on this track's Surface: {KEYS}")
    );
    // A key both have is refused as before.
    assert_eq!(
        refusal(TWICE, "/x {surface.opacity}"),
        "two Surfaces on this track have a parameter 'opacity'"
    );
}

#[test]
fn an_argument_spelled_like_a_read_outside_braces_is_accepted_and_reported() {
    let mut project = project();
    // Accepted as it always was, and reported as typed.
    let report = add(&mut project, ONE, "/a surface.opacity").unwrap();
    assert_eq!(report.bare_reads, ["surface.opacity"]);
    let lane = project.clip(ONE, 0).unwrap().lanes[0]
        .message()
        .unwrap()
        .clone();
    assert_eq!(lane.text(), "/a surface.opacity", "kept as typed, as text");
    // Both words, a keyed argument, and a block: each on its own line.
    let report = add(
        &mut project,
        ONE,
        "/b target.pos.y 2\n-- surface.gain in a comment\n/c 1 surface.nothing",
    )
    .unwrap();
    assert_eq!(report.bare_reads, ["target.pos.y", "surface.nothing"]);
    // Every read of the language, not a Surface's alone (decided 2026-12-22).
    for read in [
        "clip.phase",
        "clip.beat",
        "set.beat",
        "set.tempo",
        "hit.n",
        "path.x",
        "var.x",
    ] {
        let text = format!("/r 1 {read}");
        let report = add(&mut project, ONE, &text).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(report.bare_reads, [read]);
        let clip = project.clip(ONE, 0).unwrap();
        let lane = clip.lanes.iter().filter_map(Lane::message).next_back();
        assert_eq!(lane.unwrap().text(), text, "kept as typed, as text");
    }
    // Not reported: quoted, in braces, inside a larger word, and no scope or no such read.
    for text in [
        "/d \"clip.phase\"",
        "/d {clip.phase}",
        "/d clip.phase/x",
        "/d clip.bar",
        "/d set.tempo.x",
        "/d hit.n%8",
        "/d clip",
        "/d \"surface.opacity\"",
        "/d {surface.opacity}",
        "/d surface.opacity/x",
        "/d surface.Opacity",
        "/d surface.pos.y.z",
        "/d surface",
        "/d opacity",
        "/d \"a b\" surface",
    ] {
        let report = add(&mut project, ONE, text).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert!(
            report.bare_reads.is_empty(),
            "{text}: {:?}",
            report.bare_reads
        );
    }
    // Retyping a lane says so too, and a clean message says nothing.
    let key = project.clip(ONE, 0).unwrap().lanes[0]
        .message()
        .unwrap()
        .key
        .clone();
    let retype = |project: &mut Project, text: &str| {
        edit::apply(
            project,
            ProjectEdit::EditLane {
                track: ONE,
                slot: 0,
                edit: LaneEdit::SetMessage {
                    lane: key.clone(),
                    text: text.into(),
                },
            },
        )
        .unwrap()
    };
    assert_eq!(
        retype(&mut project, "/a 1 target.opacity").bare_reads,
        ["target.opacity"]
    );
    assert!(retype(&mut project, "/a 1").bare_reads.is_empty());
}

#[test]
fn a_message_clip_and_a_triggers_row_report_a_bare_read_too() {
    let mut project = project();
    let report = edit::apply(
        &mut project,
        ProjectEdit::CreateMessageClip {
            track: ONE,
            slot: 1,
            text: "/a surface.opacity".into(),
        },
    )
    .unwrap();
    assert_eq!(report.bare_reads, ["surface.opacity"]);
    project.tracks[0].devices.push(Device {
        id: DeviceId(21),
        name: "Triggers".into(),
        active: true,
        expanded: false,
        kind: DeviceKind::Triggers(TriggersDevice::default()),
    });
    let add_row = |project: &mut Project, text: &str| {
        edit::apply(
            project,
            ProjectEdit::EditTriggers {
                device: DeviceId(21),
                edit: TriggersEdit::Add {
                    before: None,
                    rows: vec![NewTriggerRow::message(text)],
                },
            },
        )
        .unwrap()
    };
    assert_eq!(
        add_row(&mut project, "/go target.pos.x").bare_reads,
        ["target.pos.x"]
    );
    assert!(add_row(&mut project, "/go 1").bare_reads.is_empty());
}
