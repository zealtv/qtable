//! A set that uses the expression language whole, held through everything that moves or rewrites a
//! message: saving and opening, copying, duplicating, moving and pasting its clip and its devices, and
//! undo and redo of each. Every message comes back as typed; one that names nothing where it landed is
//! flagged, and never lost or refused when the set opens.
use qtable_engine::edit::{self, Carried, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::model::*;

/// Holds the Surface, the list and the clip.
const HOME: TrackId = TrackId(1);
/// Has a Surface of the same name, definition and variable, and no list.
const TWIN: TrackId = TrackId(2);
/// Has no device.
const BARE: TrackId = TrackId(3);
const OUT: TrackId = TrackId(201);
const SURFACE: DeviceId = DeviceId(11);
const LIST: DeviceId = DeviceId(12);
const TWIN_SURFACE: DeviceId = DeviceId(21);

/// A comment, setters (one with a right side of two words, one of a path variable), a Surface
/// read by name and by key, a path variable in an address, draw names and a time read.
const LANE: &str = r#"-- next cue, "quoted" {and braced}
surface("Layer A").look = "soft light"
surface.cue += 1
path.box = pick(0..3; a)
/{path.box}/go {surface("Layer A").cue} {pick(0..48; a)}
abs /wave {sin(clip.phase)} {surface.cue * 0.5}"#;
/// Its setter takes text that is arithmetic without its quotes.
const ROW: &str = r#"-- a pad
surface("Layer A").look = "1/4"
path.box = 2
/{path.box}/pad {surface("Layer A").cue} {rand(0, 1.0; b)} {set.beat}"#;

fn definition() -> DefinitionData {
    let parameter = |key: &str, field: FieldDef| ParameterDef {
        key: EntryKey(key.into()),
        name: String::new(),
        path: OscAddress::Relative(format!("/{key}")),
        description: String::new(),
        fields: vec![field],
        send_mode: SendMode::Continuous,
        source: None,
    };
    let mut cue = FieldDef::new(FieldKey("f1".into()), FieldType::Float, true);
    cue.range = Some([0.0, 100.0]);
    let mut look = FieldDef::new(FieldKey("f1".into()), FieldType::String, true);
    look.control = Control::Enum;
    look.options = ["add", "soft light", "1/4"]
        .into_iter()
        .map(|o| EnumOption {
            label: o.into(),
            value: OscArgument::String(o.into()),
        })
        .collect();
    look.default = OscArgument::String("add".into());
    DefinitionData {
        parameters: vec![parameter("cue", cue), parameter("look", look)],
        ..DefinitionData::new(DefinitionId(1), "Layer")
    }
}

/// A one-beat clip that hits a lane of `LANE` at a Chance of 40 and a row of `ROW` at 25.
fn project() -> Project {
    let mut definitions = Definitions::default();
    let layer = definitions.add(definition());
    let track = |id: TrackId, name: &str, devices: Vec<Device>| {
        let mut track = Track::new(id, name, 3);
        track.route = Route::single(OUT);
        track.devices = devices;
        track
    };
    let surface = |id| Device::new_surface(id, "Layer A", SurfaceDevice::new(layer));
    let mut list = TriggersDevice::default();
    let row = TriggerRow::parse(list.fresh_key(), "Pad", ROW).unwrap();
    let hit_row = HitRef::Event(EventRef {
        device: LIST,
        key: row.key.clone(),
    });
    list.entries.push(row);
    let mut home = track(
        HOME,
        "Home",
        vec![
            surface(SURFACE),
            Device::new(LIST, DeviceKind::Triggers(list)),
        ],
    );
    let length = BeatTime::from_beats(1).unwrap();
    let mut clip = Clip::new(ClipId(1), "Cue", length, LIVE_CLIP_PALETTE[0]).unwrap();
    let key = MessageKey("m1".into());
    let lane = MessageLane::parse(key.clone(), LANE).unwrap();
    clip.lanes = vec![Lane::Message(lane)];
    let hit = |definition, at, chance| Event {
        position: BeatTime(at),
        definition,
        arguments: vec![],
        variables: Default::default(),
        chance: Chance::new(chance).unwrap(),
    };
    clip.events = vec![hit(HitRef::Message(key), 0, 40), hit(hit_row, 480, 25)];
    home.slots[0].clip = Some(clip);
    let mut p = Project {
        tracks: vec![
            home,
            track(TWIN, "Twin", vec![surface(TWIN_SURFACE)]),
            track(BARE, "Bare", vec![]),
        ],
        definitions,
        outputs: vec![Track::new_output(OUT, "Out", "127.0.0.1", 9000)],
        scenes: (1..=3).map(|n| Scene::new(SceneId(n), "")).collect(),
        ..Project::default()
    };
    for device in [SURFACE, TWIN_SURFACE] {
        let edit = edit::SurfaceEdit::AddVariable {
            name: "box".into(),
            values: VariableValues::parse("0..9").unwrap(),
        };
        edit::apply(&mut p, ProjectEdit::EditSurface { device, edit }).unwrap();
    }
    // As a set that opens has them: a value for every argument.
    p.seed_values();
    p.validate().expect("the rig is a valid set");
    assert_eq!(p.dangling_messages(), 0, "the rig names what its track has");
    p
}

/// The messages of the clip in a slot, top lane first, and the Chance of each hit.
fn clip(p: &Project, (track, slot): (TrackId, usize)) -> (Vec<String>, Vec<Chance>) {
    let clip = p.clip(track, slot).unwrap();
    let lanes = clip.lanes.iter().filter_map(Lane::message);
    let chances = clip.events.iter().map(|hit| hit.chance).collect();
    (lanes.map(|lane| lane.text()).collect(), chances)
}

/// The rows of every Triggers list on a track, in chain order.
fn rows(p: &Project, track: TrackId) -> Vec<String> {
    let lists = p[track].devices.iter().filter_map(Device::triggers);
    lists
        .flat_map(|list| list.entries.iter().map(|row| row.block.text()))
        .collect()
}

fn chances() -> Vec<Chance> {
    [40, 25].map(|c| Chance::new(c).unwrap()).to_vec()
}

fn through_the_file(name: &str, p: &Project) -> Project {
    let name = format!("qtable-expression-seams-{name}-{}.ron", std::process::id());
    let path = std::env::temp_dir().join(name);
    file::save(&path, p).unwrap();
    let loaded = file::load(&path);
    let _ = std::fs::remove_file(&path);
    loaded.unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Make `edits`, each one undo step, and leave `flagged` messages naming nothing. The set opens as it
/// was saved after them, one undo each puts the start back and one redo each what they made.
fn held(name: &str, edits: Vec<ProjectEdit>, flagged: usize) -> Project {
    let mut engine = Engine::new(project()).unwrap();
    let start = engine.project().clone();
    let steps = edits.len();
    for edit in edits {
        let made = engine.execute(Command::Edit(edit));
        made.unwrap_or_else(|error| panic!("{name}: {error:?}"));
    }
    let made = engine.project().clone();
    assert_eq!(made.dangling_messages(), flagged, "{name}");
    let opened = through_the_file(name, &made);
    assert_eq!(opened.tracks, made.tracks, "{name}: saved and opened");
    assert_eq!(opened.dangling_messages(), flagged, "{name}: opened");
    for _ in 0..steps {
        engine.execute(Command::Undo).unwrap();
    }
    assert_eq!(*engine.project(), start, "{name}: undone");
    for _ in 0..steps {
        engine.execute(Command::Redo).unwrap();
    }
    assert_eq!(*engine.project(), made, "{name}: redone");
    // The clip and the list it all came from are as they were typed.
    if made.clip(HOME, 0).is_some() {
        assert_eq!(clip(&made, (HOME, 0)), (vec![LANE.into()], chances()));
    }
    assert_eq!(rows(&made, HOME)[0], ROW, "{name}");
    made
}

#[test]
fn a_set_opens_as_it_was_typed() {
    let p = project();
    let opened = through_the_file("typed", &p);
    assert_eq!(opened.tracks, p.tracks);
    assert_eq!(clip(&opened, (HOME, 0)), (vec![LANE.into()], chances()));
    assert_eq!(rows(&opened, HOME), [ROW]);
    assert_eq!(opened.dangling_messages(), 0);
}

/// On its own track a copy hits the same row. Elsewhere the row's message goes with the clip as a lane
/// of its own, and both read the Surface there, or name nothing and are flagged.
#[test]
fn a_clip_copied_duplicated_and_moved_keeps_its_messages() {
    let made = held(
        "duplicate-clip",
        vec![ProjectEdit::DuplicateClip {
            track: HOME,
            slot: 0,
        }],
        0,
    );
    assert_eq!(clip(&made, (HOME, 1)), (vec![LANE.into()], chances()));

    for (to, flagged) in [(TWIN, 0), (BARE, 2)] {
        for copy in [true, false] {
            let name = format!("clip-to-{}-{copy}", to.0);
            let moves = vec![((HOME, 0), (to, 1))];
            let edit = ProjectEdit::MoveClipsAcross { moves, copy };
            let made = held(&name, vec![edit], flagged);
            let both = vec![LANE.to_string(), ROW.to_string()];
            assert_eq!(clip(&made, (to, 1)), (both, chances()), "{name}");
            assert_eq!(made.clip(HOME, 0).is_some(), copy, "{name}");
        }
        // And back: it reads its own track again.
        let moves = |from, to| ProjectEdit::MoveClipsAcross {
            moves: vec![(from, to)],
            copy: false,
        };
        let there = moves((HOME, 0), (to, 1));
        let back = moves((to, 1), (HOME, 2));
        let made = held(&format!("clip-back-{}", to.0), vec![there, back], 0);
        let both = vec![LANE.to_string(), ROW.to_string()];
        assert_eq!(clip(&made, (HOME, 2)), (both, chances()));
    }
}

/// A list duplicated on its track, or pasted on another, keeps its rows, and they read the Surface of
/// the track they land on. A Surface duplicated under one name leaves its readers flagged, and one
/// removed does too; neither loses them.
#[test]
fn devices_copied_and_moved_keep_the_messages_that_read_them() {
    let duplicate = |devices| vec![ProjectEdit::DuplicateDevices { devices }];
    let made = held("duplicate-list", duplicate(vec![LIST]), 0);
    assert_eq!(rows(&made, HOME), [ROW, ROW]);
    // Two of one name: the lane and the row have two to choose from.
    held("duplicate-surface", duplicate(vec![SURFACE]), 2);
    // Both at once: the lane and two rows.
    let made = held("duplicate-both", duplicate(vec![SURFACE, LIST]), 3);
    assert_eq!(rows(&made, HOME), [ROW, ROW]);

    let start = project();
    let device = |id| start[HOME].device(id).unwrap().clone();
    for (track, devices, flagged) in [
        (TWIN, vec![device(LIST)], 0),
        (BARE, vec![device(LIST)], 1),
        (BARE, vec![device(SURFACE), device(LIST)], 0),
    ] {
        let name = format!("paste-{}-{}", devices.len(), track.0);
        let paste = ProjectEdit::PasteDevices {
            track,
            definitions: start.definitions.used_by(&devices),
            devices,
            at: None,
        };
        let made = held(&name, vec![paste], flagged);
        assert_eq!(rows(&made, track), [ROW], "{name}");
    }

    let before = Some(SURFACE);
    let device = LIST;
    held("move", vec![ProjectEdit::MoveDevice { device, before }], 0);
    let devices = vec![SURFACE];
    held("remove", vec![ProjectEdit::RemoveDevices { devices }], 2);
}

/// The clip pasted into a set each older format saved: that set keeps every line, flagged where its
/// track has no such Surface, and opens again as saved.
#[test]
fn a_set_from_each_older_format_takes_the_clip_and_opens_again() {
    let from = project();
    let source = from.clip(HOME, 0).unwrap();
    let carried = Carried::from_clip(&from.definitions, &from[HOME], source);
    for format in 24..=28 {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("tests/fixtures/format-{format}/messages.ron"));
        let old = file::load(&path).unwrap();
        let again = through_the_file(&format!("old-{format}"), &old);
        assert_eq!(again, old, "format {format}: opened, saved and opened");

        let mut p = old;
        let flagged = p.dangling_messages();
        let track = p.tracks.iter().find(|t| !t.slots.is_empty()).unwrap().id;
        let paste = ProjectEdit::PasteClip {
            track,
            slot: 0,
            clip: Box::new(source.clone()),
            carried: carried.clone(),
        };
        edit::apply(&mut p, paste).unwrap();
        let both = vec![LANE.to_string(), ROW.to_string()];
        let opened = through_the_file(&format!("pasted-{format}"), &p);
        assert_eq!(clip(&opened, (track, 0)), (both, chances()), "{format}");
        assert_eq!(opened.dangling_messages(), flagged + 2, "{format}");
    }
}
