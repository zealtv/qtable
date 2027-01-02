//! Unattended captures of the Browser's presets, chosen by `QTABLE_CAPTURE_PRESETS`:
//!
//! - `folded`: the device rows, each with presets under it but closed;
//! - `open`: Control Surface and its `bopOS` folder open, a preset chosen, its Info View showing;
//! - `unreadable`: the same, after pointing at a file that can't be read: dim, and why in the Info
//!   View;
//! - `menu`: the menu a right-click on a preset opens;
//! - `drag`: a preset held over the second track (`QTABLE_CAPTURE_DROP_OVER` as for any drag);
//! - `save-menu`: a new Particles device's title bar menu, with Save Preset;
//! - `saved`: that device saved, twice: the second shows in the Browser, numbered;
//! - `shipped-Song`, `shipped-Track`, `shipped-Clip`: that AbletonOSC preset loaded there, its
//!   folder open;
//! - `loaded`: that preset loaded on the first track with clips.
//!
//! The library is made here, in the empty folder `QTABLE_LIBRARY_PATH` names, which
//! `tools/gui-capture.sh` makes for each run. A folder that holds anything is left as it is, and
//! shown.
use super::*;
use crate::browser::DropTarget;
use qtable_engine::edit::{DefinitionEdit, apply as edit};
use qtable_engine::model::{Path as OscPath, Project};

const PRESET: [&str; 2] = ["bopOS", "Seat"];
const BROKEN: [&str; 1] = ["Half written"];

fn step() -> Option<String> {
    std::env::var("QTABLE_CAPTURE_PRESETS").ok()
}

fn surface(path: &[&str]) -> Place {
    Place {
        kind: NewDevice::Surface,
        path: path.iter().map(|part| (*part).to_owned()).collect(),
    }
}

/// The preset `drag` holds, if that is the step.
pub(crate) fn held(app: &App) -> Option<Item> {
    let item = Item::Preset(surface(&PRESET));
    (step().as_deref() == Some("drag") && app.presets.holds(&item)).then_some(item)
}

/// A preset of a new `kind` called `name`, sending to bopOS.
pub(crate) fn preset(kind: NewDevice, name: &str) -> Preset {
    let mut set = Project::default();
    let mut change = |change| edit(&mut set, change).expect("a preset's own edits hold");
    change(ProjectEdit::AddTrack { name: name.into() });
    change(ProjectEdit::AddOutput {
        name: "bopOS".into(),
        host: "127.0.0.1".into(),
        port: 9001,
    });
    let (track, output) = (set.tracks[0].id, set.outputs[0].id);
    set.tracks[0].route = qtable_engine::model::Route::single(output);
    edit(
        &mut set,
        ProjectEdit::AddDevice {
            track,
            kind,
            at: None,
        },
    )
    .expect("a clip track takes any kind with presets");
    let device = &mut set.tracks[0].devices[0];
    device.name = name.into();
    let id = device.id;
    if let Some(definition) = device.definition_id() {
        let entry = |name: &str| (OscAddress::Relative(format!("/{name}")), name.to_owned());
        let ((cue, cue_name), (level, level_name)) = (entry("cue"), entry("level"));
        for change in [
            DefinitionEdit::AddEvent {
                path: cue,
                name: cue_name,
            },
            DefinitionEdit::AddParameter {
                path: level,
                name: level_name,
            },
        ] {
            let change = ProjectEdit::EditDefinition {
                definition,
                edit: change,
            };
            edit(&mut set, change).expect("a new definition takes entries");
        }
        let mut surface = set.surface_view_mut(id).expect("just added");
        surface.instance_mut().path = OscPath::new("/seat/3").expect("a path");
        surface.definition_mut().description = "One seat of the room: its level and a cue.".into();
    }
    Preset::of(&set, id).expect("a kind with presets")
}

/// Fill the library at `root` if there is nothing in it.
fn fill(root: &Path) -> std::io::Result<()> {
    if std::fs::read_dir(root).is_ok_and(|mut entries| entries.next().is_some()) {
        return Ok(());
    }
    for (kind, folder, name) in [
        (NewDevice::Surface, "bopOS", "Seat"),
        (NewDevice::Surface, "bopOS", "Group"),
        (NewDevice::Surface, "", "Lighting desk"),
        (NewDevice::Particles, "", "Slow drift"),
        (NewDevice::Particles, "", "Flock 32"),
        (NewDevice::Triggers, "", "Show cues"),
    ] {
        let folder = library::device_folder(root, kind).join(folder);
        std::fs::create_dir_all(&folder)?;
        library::write(
            folder.join(format!("{name}.{}", library::EXTENSION)),
            &preset(kind, name),
        )
        .map_err(std::io::Error::other)?;
    }
    let surfaces = library::device_folder(root, NewDevice::Surface);
    std::fs::create_dir_all(surfaces.join("Resolume"))?;
    std::fs::write(
        surfaces.join(format!("{}.{}", BROKEN[0], library::EXTENSION)),
        "(\n    version: 35,\n    project: (",
    )
}

/// Add a Particles device to the first track with clips, and open its menu or save it twice.
fn capture_save(app: &mut App, root: &Path, done: bool) {
    let particles = Item::Device(NewDevice::Particles);
    let track = (app.project().tracks.iter())
        .map(|track| track.id)
        .find(|&track| {
            super::super::landing::landing(app, &particles, DropTarget::Column(track)).is_ok()
        });
    let Some(track) = track else {
        return;
    };
    let _ = super::super::load(app, &particles, DropTarget::Column(track));
    let Some(&device) = app.selection.devices.first() else {
        return;
    };
    if !done {
        let at = iced::Point::new(500.0, 560.0);
        let menu = crate::device_chain::Action::Menu(device, at);
        let _ = crate::device_chain::update(app, menu);
        return;
    }
    let preset = Preset::of(app.project(), device).expect("Particles has presets");
    for _ in 0..2 {
        // What the task `save` starts does, without a runtime to run it in.
        let written = library::save(root, &preset).map_err(|error| error.to_string());
        let _ = saved(app, "Particles", NewDevice::Particles, written);
    }
    scanned(app, library::scan(Some(root)), &Changed::default());
    let _ = show_saved(app);
}

/// What the task that reads a row's file does, without a runtime to run it in.
fn read_now(app: &App, place: &Place) -> Option<Read> {
    let file = app.presets.preset(place)?.clone();
    Some(read_file(place.kind, file))
}

/// Load the preset at `place` on the first track that takes it.
fn load_first(app: &mut App, place: &Place) {
    let item = Item::Preset(place.clone());
    let track = (app.project().tracks.iter())
        .map(|track| track.id)
        .find(|&track| {
            super::super::landing::landing(app, &item, DropTarget::Column(track)).is_ok()
        });
    if let Some((track, read)) = track.zip(read_now(app, place)) {
        loaded(
            app,
            Load::new(app, place, Onto::Track { track, at: None }),
            read,
        );
    }
}

/// Set the app up as the step says, before the first frame.
pub(crate) fn apply(app: &mut App) {
    let Some(step) = step() else {
        return;
    };
    // Named by the variable or not at all: a capture never touches the user's own library.
    let Some(root) = std::env::var_os("QTABLE_LIBRARY_PATH").map(PathBuf::from) else {
        eprintln!("QTABLE_CAPTURE_PRESETS needs QTABLE_LIBRARY_PATH");
        return;
    };
    if let Err(error) = fill(&root) {
        eprintln!("the capture's library: {error}");
    }
    crate::sidebar::show(app, crate::sidebar::ColumnView::Browser);
    app.chrome.info_open = true;
    app.focus = crate::focus::Focus::Browser;
    scanned(app, library::scan(Some(&root)), &Changed::default());
    if step == "folded" {
        return;
    }
    if step == "save-menu" || step == "saved" {
        capture_save(app, &root, step == "saved");
        return;
    }
    expand(app, &Item::Device(NewDevice::Surface), Some(true));
    expand(app, &Item::Folder(surface(&PRESET[..1])), Some(true));
    if let Some(name) = step.strip_prefix("shipped-") {
        let place = surface(&["AbletonOSC", name]);
        expand(app, &Item::Folder(surface(&PRESET[..1])), Some(false));
        expand(app, &Item::Folder(surface(&["AbletonOSC"])), Some(true));
        app.browser.selected = Some(Item::Preset(place.clone()));
        load_first(app, &place);
        crate::capture::turn_from_receivers(app);
        app.info.show(Id::Preset, Subject::Preset(place));
        return;
    }
    let shown = surface(if step == "unreadable" {
        &BROKEN
    } else {
        &PRESET
    });
    let item = Item::Preset(surface(&PRESET));
    app.browser.selected = Some(item.clone());
    // As the Info View does while the pointer rests on it.
    if let Some(held) = read_now(app, &shown) {
        read(app, shown.clone(), app.presets.serial, held);
    }
    match step.as_str() {
        "menu" => {
            // Beside the tree, as a click on the preset's name opens it.
            app.cursor = iced::Point::new(90.0, 142.0);
            menu(app, item);
            app.info.show(Id::ShowInFinder, Subject::Preset(shown));
        }
        "loaded" => load_first(app, &shown),
        _ => app.info.show(Id::Preset, Subject::Preset(shown)),
    }
}
