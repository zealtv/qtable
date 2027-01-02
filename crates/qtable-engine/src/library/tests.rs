use super::*;

/// An empty library folder of its own, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("qtable-library-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// Make an empty file at `place` under `Presets`, with its folders.
    fn file(&self, place: &str) -> PathBuf {
        let path = self.0.join(PRESETS).join(place);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "").unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const SOME: &[Shipped] = &[
    Shipped {
        path: "Control Surface/Desk/Song",
        text: "shipped song",
    },
    Shipped {
        path: "Control Surface/Desk/Clip",
        text: "shipped clip",
    },
    Shipped {
        path: "Particles/Drift",
        text: "shipped drift",
    },
];

/// The tree as lines: a folder ends in `/`, a shipped preset is marked, each level is indented.
fn drawn(library: &Library) -> String {
    fn draw(folder: &PresetFolder, depth: usize, out: &mut String) {
        let indent = " ".repeat(depth);
        *out += &format!("{indent}{}/\n", folder.name);
        for folder in &folder.folders {
            draw(folder, depth + 1, out);
        }
        for preset in &folder.presets {
            let mark = match preset.source {
                PresetSource::User(_) => "",
                PresetSource::Shipped(_) => " (shipped)",
            };
            *out += &format!("{indent} {}{mark}\n", preset.name);
        }
    }
    let mut out = String::new();
    for (_, folder) in &library.devices {
        draw(folder, 0, &mut out);
    }
    out
}

fn device(library: &Library, kind: NewDevice) -> &PresetFolder {
    &library.devices.iter().find(|(k, _)| *k == kind).unwrap().1
}

mod scripts;

#[test]
fn every_device_with_presets_has_a_folder_and_a_missing_library_is_an_empty_one() {
    let library = scan_over(Some(Path::new("/nowhere/at/all")), &[], &[]);
    assert_eq!(
        drawn(&library),
        "Control Surface/\nTriggers/\nParticles/\nRemap/\n"
    );
    assert!(library.devices.iter().all(|(_, folder)| folder.is_empty()));
    assert_eq!(library.unreadable, []);
    assert_eq!(scan_over(None, &[], &[]), library);
}

#[test]
fn the_users_tree_lies_over_the_shipped_one_and_a_file_of_theirs_replaces_a_shipped_preset() {
    let scratch = Scratch::new("over");
    let song = scratch.file("Control Surface/Desk/Song.qpreset");
    scratch.file("Control Surface/Desk/mine.qpreset");
    scratch.file("Control Surface/Lighting.qpreset");
    scratch.file("Control Surface/bopOS/Rows/Seat.qpreset");
    // The same name in another folder replaces nothing.
    scratch.file("Particles/Old/Drift.qpreset");
    let library = scan_over(Some(&scratch.0), SOME, &[]);
    assert_eq!(
        drawn(&library),
        "\
Control Surface/
 bopOS/
  Rows/
   Seat
 Desk/
  Clip (shipped)
  mine
  Song
 Lighting
Triggers/
Particles/
 Old/
  Drift
 Drift (shipped)
Remap/
"
    );
    let surfaces = device(&library, NewDevice::Surface);
    let desk = &surfaces.folders[1];
    assert_eq!(desk.presets[2].source, PresetSource::User(song));
    // A folder knows where it is on disk only when the user has one there.
    assert_eq!(
        desk.path,
        Some(device_folder(&scratch.0, NewDevice::Surface).join("Desk"))
    );
    let shipped_only = scan_over(None, SOME, &[]);
    let desk = &device(&shipped_only, NewDevice::Surface).folders[0];
    assert_eq!((desk.name.as_str(), &desk.path), ("Desk", &None));
}

#[test]
fn only_preset_files_are_listed_and_an_empty_folder_is_kept() {
    let scratch = Scratch::new("only");
    for place in [
        "Triggers/Cues.qpreset",
        "Triggers/Loud.QPRESET",
        "Triggers/set.ron",
        "Triggers/set.qtpreset",
        "Triggers/Cues.qpreset.tmp",
        "Triggers/qpreset",
        "Triggers/._Cues.qpreset",
        "Triggers/.hidden/Cue.qpreset",
        "Stray.qpreset",
        "Monitor/View.qpreset",
    ] {
        scratch.file(place);
    }
    fs::create_dir_all(scratch.0.join("Presets/Triggers/Later")).unwrap();
    let library = scan_over(Some(&scratch.0), &[], &[]);
    assert_eq!(
        drawn(&library),
        "Control Surface/\nTriggers/\n Later/\n Cues\n Loud\nParticles/\nRemap/\n"
    );
    assert!(!device(&library, NewDevice::Triggers).is_empty());
}

#[cfg(unix)]
#[test]
fn a_linked_folder_is_followed_but_not_round_a_loop() {
    let scratch = Scratch::new("links");
    scratch.file("Triggers/Real/Cue.qpreset");
    let triggers = scratch.0.join("Presets/Triggers");
    std::os::unix::fs::symlink(triggers.join("Real"), triggers.join("Linked")).unwrap();
    std::os::unix::fs::symlink(&triggers, triggers.join("Real/Up")).unwrap();
    let library = scan_over(Some(&scratch.0), &[], &[]);
    let expected = "\
Control Surface/
Triggers/
 Linked/
  Up/
  Cue
 Real/
  Up/
  Cue
Particles/
Remap/
";
    assert_eq!(drawn(&library), expected);
}

#[test]
fn a_folder_that_cannot_be_read_says_so() {
    let scratch = Scratch::new("unreadable");
    // A file where the device's folder should be.
    let place = scratch.file("Triggers");
    let library = scan_over(Some(&scratch.0), SOME, &[]);
    assert_eq!(library.unreadable.len(), 1);
    assert_eq!(library.unreadable[0].0, place);
    assert!(!library.unreadable[0].1.is_empty());
    assert!(!device(&library, NewDevice::Surface).is_empty());
}

#[test]
fn a_shipped_preset_reads_from_its_text() {
    let mut set = Project::default();
    edit::apply(&mut set, ProjectEdit::AddTrack { name: "T".into() }).unwrap();
    let track = set.tracks[0].id;
    let kind = NewDevice::Triggers;
    edit::apply(
        &mut set,
        ProjectEdit::AddDevice {
            track,
            kind,
            at: None,
        },
    )
    .unwrap();
    let scratch = Scratch::new("text");
    let path = scratch.0.join("cues.qpreset");
    let preset = Preset::of(&set, set.tracks[0].devices[0].id).unwrap();
    write(&path, &preset).unwrap();
    let text: &'static str = fs::read_to_string(&path).unwrap().leak();
    let shipped = PresetFile {
        name: "cues".into(),
        source: PresetSource::Shipped(text),
    };
    assert_eq!(shipped.read().unwrap(), read(&path).unwrap());
    let user = PresetFile {
        name: "cues".into(),
        source: PresetSource::User(path),
    };
    assert_eq!(user.read().unwrap(), shipped.read().unwrap());
}

#[test]
fn the_library_is_in_documents_unless_the_variable_moves_it() {
    let at = |chosen: Option<&str>, home: Option<&str>| {
        user_folder_from(chosen.map(OsStr::new), home.map(OsStr::new))
    };
    let documents = Some(PathBuf::from("/home/me/Documents/qtable/User Library"));
    assert_eq!(at(None, Some("/home/me")), documents);
    assert_eq!(at(Some(""), Some("/home/me")), documents);
    assert_eq!(
        at(Some("/synced/lib"), Some("/home/me")),
        Some("/synced/lib".into())
    );
    assert_eq!(at(None, None), None);
}

/// A preset of a new `kind` whose device is called `name`.
fn named(kind: NewDevice, name: &str) -> Preset {
    let mut set = Project::default();
    edit::apply(&mut set, ProjectEdit::AddTrack { name: "T".into() }).unwrap();
    let track = set.tracks[0].id;
    let add = ProjectEdit::AddDevice {
        track,
        kind,
        at: None,
    };
    edit::apply(&mut set, add).unwrap();
    set.tracks[0].devices[0].name = name.into();
    Preset::of(&set, set.tracks[0].devices[0].id).unwrap()
}

#[test]
fn a_save_makes_its_devices_folder_and_never_replaces_a_preset() {
    let scratch = Scratch::new("save");
    let saved = |kind: NewDevice, name: &str| {
        let path = save_beside(&scratch.0, &named(kind, name), SOME).unwrap();
        assert_eq!(path.parent().unwrap(), device_folder(&scratch.0, kind));
        assert_eq!(
            read(&path).unwrap().device.name,
            name,
            "the device keeps its name"
        );
        path.file_stem().unwrap().to_string_lossy().into_owned()
    };
    assert_eq!(saved(NewDevice::Surface, "Seat"), "Seat");
    let first = fs::read(device_folder(&scratch.0, NewDevice::Surface).join("Seat.qpreset"));
    assert_eq!(saved(NewDevice::Surface, "Seat"), "Seat 2");
    assert_eq!(saved(NewDevice::Surface, "Seat"), "Seat 3");
    // Another device's folder has names of its own.
    assert_eq!(saved(NewDevice::Triggers, "Seat"), "Seat");
    // One that ships at the top of the folder has its name too; one deeper in doesn't.
    assert_eq!(saved(NewDevice::Particles, "drift"), "drift 2");
    assert_eq!(saved(NewDevice::Surface, "Song"), "Song");
    let still = fs::read(device_folder(&scratch.0, NewDevice::Surface).join("Seat.qpreset"));
    assert_eq!(first.unwrap(), still.unwrap());
}

#[test]
fn saves_of_one_name_at_one_time_each_keep_a_file() {
    const AT_ONCE: usize = 8;
    let scratch = Scratch::new("at-once");
    let preset = named(NewDevice::Surface, "Seat");
    for round in 1..=3 {
        let gate = std::sync::Barrier::new(AT_ONCE);
        std::thread::scope(|scope| {
            for _ in 0..AT_ONCE {
                scope.spawn(|| {
                    gate.wait();
                    save(&scratch.0, &preset).unwrap();
                });
            }
        });
        let library = scan_over(Some(&scratch.0), &[], &[]);
        let saved = &device(&library, NewDevice::Surface).presets;
        assert_eq!(saved.len(), round * AT_ONCE);
        assert!(saved.iter().all(|file| file.read().unwrap() == preset));
    }
}

#[test]
fn a_save_that_fails_leaves_no_file_with_its_name() {
    let scratch = Scratch::new("fails");
    let folder = device_folder(&scratch.0, NewDevice::Surface);
    // A folder where the writer's temporary file goes.
    fs::create_dir_all(folder.join("Seat.qpreset.tmp")).unwrap();
    let preset = named(NewDevice::Surface, "Seat");
    assert!(matches!(save(&scratch.0, &preset), Err(FileError::Io(_))));
    let left: Vec<_> = fs::read_dir(&folder).unwrap().collect();
    assert_eq!(left.len(), 1, "{left:?}");
}

#[test]
fn a_device_name_a_file_cannot_carry_is_made_one_it_can() {
    let name = |name: &str| name_for_file(name, "Control Surface");
    assert_eq!(name("bopOS seat"), "bopOS seat");
    assert_eq!(name("v1.2"), "v1.2");
    assert_eq!(name("in/out: a\\b\n"), "in-out- a-b-");
    assert_eq!(name(" ..hidden "), "hidden");
    for nothing in ["", "  ", "..."] {
        assert_eq!(name(nothing), "Control Surface");
    }
    let long = name(&"é".repeat(300));
    assert_eq!(long.len(), 200);
    // The dots and the length hold on disk too.
    let scratch = Scratch::new("names");
    for name in ["v1.2", "../../out", &"é".repeat(300)] {
        let path = save(&scratch.0, &named(NewDevice::Surface, name)).unwrap();
        assert!(path.is_file());
    }
    let library = scan(Some(&scratch.0));
    let folder = device(&library, NewDevice::Surface);
    assert_eq!(folder.presets.len(), 3, "{folder:?}");
}

/// Every file under `folder` that ends in `extension`, by its place there without it.
fn kept_files(folder: &Path, above: &str, extension: &str, found: &mut Vec<String>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if path.is_dir() {
            kept_files(&path, &format!("{above}{name}/"), extension, found);
        } else if let Some(name) = name.strip_suffix(extension) {
            found.push(format!("{above}{name}"));
        }
    }
}

#[test]
fn every_kept_preset_ships_loads_in_the_current_format_and_places_on_a_track() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("library/Presets");
    let mut kept = Vec::new();
    kept_files(&folder, "", ".qpreset", &mut kept);
    kept.sort();
    let mut ships: Vec<_> = SHIPPED.iter().map(|preset| preset.path).collect();
    ships.sort_unstable();
    assert_eq!(
        ships, kept,
        "a file the binary leaves out, or a second entry"
    );

    let current = format!("version: {},", file::FORMAT_VERSION);
    for shipped in SHIPPED {
        let path = shipped.path;
        assert!(
            shipped.text.contains(&current),
            "{path} is in an older format: run the kept sets' test with QTABLE_BLESS=1"
        );
        let preset = preset_in(&file::parse(shipped.text).unwrap()).unwrap();
        let device = path.split('/').next().unwrap();
        assert_eq!(preset.device.kind.default_name(), device, "{path}");
        assert_eq!(preset.outputs.len(), 1, "{path} names where it sends");
        let mut set = Project::default();
        edit::apply(&mut set, ProjectEdit::AddTrack { name: "T".into() }).unwrap();
        let load = ProjectEdit::LoadPreset {
            track: set.tracks[0].id,
            preset: Box::new(preset),
            at: None,
        };
        edit::apply(&mut set, load).unwrap();
        set.validate().unwrap();
    }
}

/// What each AbletonOSC preset sends: `key address arguments`, an argument as its key and type. A
/// key here never changes, so a new address changes a line and never its first word or its
/// arguments' names.
const ABLETONOSC: &[(&str, &str)] = &[
    (
        "Clip",
        "\
launch-slot /live/clip_slot/fire track:Int scene:Int
launch /live/clip/fire track:Int clip:Int
stop /live/clip/stop track:Int clip:Int
stop-track /live/track/stop_all_clips track:Int
select /live/view/set/selected_clip track:Int scene:Int
mute /live/clip/set/muted track:Int clip:Int on:Int
transpose /live/clip/set/pitch_coarse track:Int clip:Int semitones:Int
",
    ),
    (
        "Song",
        "\
play /live/song/start_playing
continue /live/song/continue_playing
stop /live/song/stop_playing
stop-all-clips /live/song/stop_all_clips
launch-scene /live/scene/fire scene:Int
launch-selected /live/scene/fire_selected
tap-tempo /live/song/tap_tempo
previous-cue /live/song/jump_to_prev_cue
next-cue /live/song/jump_to_next_cue
capture-midi /live/song/capture_midi
session-record /live/song/trigger_session_record
tempo /live/song/set/tempo bpm:Float
metronome /live/song/set/metronome on:Int
loop /live/song/set/loop on:Int
quantisation /live/song/set/clip_trigger_quantization value:Int
",
    ),
    (
        "Track",
        "\
stop-clips /live/track/stop_all_clips track:Int
select /live/view/set/selected_track track:Int
volume /live/track/set/volume track:Int volume:Float
pan /live/track/set/panning track:Int pan:Float
send /live/track/set/send track:Int send:Int amount:Float
mute /live/track/set/mute track:Int on:Int
solo /live/track/set/solo track:Int on:Int
arm /live/track/set/arm track:Int on:Int
",
    ),
];

/// What each Resolume preset sends, as `ABLETONOSC` has it. An address that starts with a word goes under the
/// preset's Target Path, given first. `press` and `unit` are variables of one value: 1, and the letter `a`.
const RESOLUME: &[(&str, &str, &str)] = &[
    (
        "Clip",
        "/composition/layers/{layer}/clips/{clip}",
        "\
launch connect press:Int
select select press:Int
opacity video/opacity opacity:Float
position transport/position position:Float
speed transport/position/behaviour/speed unit:String speed:Float
position-x video/effects/transform/positionx unit:String pixels:Float
position-y video/effects/transform/positiony unit:String pixels:Float
scale video/effects/transform/scale unit:String percent:Float
rotation video/effects/transform/rotationz unit:String degrees:Float
",
    ),
    (
        "Composition",
        "/composition/columns/{column}",
        "\
launch-column connect press:Int
next-column /composition/connectnextcolumn press:Int
previous-column /composition/connectprevcolumn press:Int
disconnect-all /composition/disconnectall press:Int
tap-tempo /composition/tempocontroller/tempotap press:Int
resync /composition/tempocontroller/resync press:Int
tempo /composition/tempocontroller/tempo unit:String bpm:Float
master /composition/master level:Float
opacity /composition/video/opacity opacity:Float
volume /composition/audio/volume unit:String db:Float
speed /composition/speed unit:String speed:Float
crossfader /composition/crossfader/phase phase:Float
",
    ),
    (
        "Layer",
        "/composition/layers/{layer}",
        "\
next-clip connectnextclip press:Int
previous-clip connectprevclip press:Int
clear clear press:Int
select select press:Int
master master level:Float
opacity video/opacity opacity:Float
volume audio/volume unit:String db:Float
speed speed unit:String speed:Float
transition transition/duration duration:Float
bypass bypassed on:Int
solo solo on:Int
",
    ),
];

/// A shipped preset, and `key address arguments` for each entry, an argument as its key and type.
fn sent_by(folder: &str, name: &str) -> (Preset, String) {
    let place = format!("Control Surface/{folder}/{name}");
    let shipped = SHIPPED.iter().find(|preset| preset.path == place).unwrap();
    let preset = preset_in(&file::parse(shipped.text).unwrap()).unwrap();
    let surface = preset.device.surface_view(&preset.definitions).unwrap();
    let events = (surface.events().iter()).map(|e| (&e.key, &e.path, &e.fields));
    let parameters = (surface.parameters().iter()).map(|p| (&p.key, &p.path, &p.fields));
    let mut sends = String::new();
    for (key, path, fields) in events.chain(parameters) {
        let address = match path {
            crate::model::OscAddress::Absolute(address) => address,
            crate::model::OscAddress::Relative(address) => address.trim_start_matches('/'),
        };
        sends += &format!("{} {address}", key.0);
        for field in fields {
            sends += &format!(" {}:{:?}", field.key.0, field.value_type);
        }
        sends.push('\n');
    }
    (preset, sends)
}

/// Where a shipped preset sends, and what its definition says it was made from.
fn goes_to(preset: &Preset) -> (&str, u16, &str) {
    let to = &preset.outputs[0].output.destination;
    let surface = preset.device.surface_view(&preset.definitions).unwrap();
    (&to.host, to.port, &surface.definition.description)
}

#[test]
fn the_abletonosc_presets_keep_their_keys_and_send_whole_addresses() {
    for (name, wanted) in ABLETONOSC {
        let (preset, sends) = sent_by("AbletonOSC", name);
        // Whole, so that no Path of a track or an Output can come before `/live`.
        assert_eq!(sends, *wanted, "{name}");
        let (host, port, about) = goes_to(&preset);
        assert_eq!((host, port), ("127.0.0.1", 11000), "{name}");
        assert!(
            about.contains("AbletonOSC"),
            "says what it was made from: {about}"
        );
    }
}

#[test]
fn the_resolume_presets_keep_their_keys_and_go_where_their_variables_point() {
    for (name, target, wanted) in RESOLUME {
        let (preset, sends) = sent_by("Resolume", name);
        assert_eq!(sends, *wanted, "{name}");
        let surface = preset.device.surface_view(&preset.definitions).unwrap();
        assert_eq!(surface.instance.path.as_str(), *target, "{name}");
        assert!(!surface.instance.send_at_play, "{name}");
        let (host, port, about) = goes_to(&preset);
        assert_eq!((host, port), ("127.0.0.1", 7000), "{name}");
        assert!(about.contains("Resolume"), "{about}");
    }
}
