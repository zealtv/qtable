//! Script presets: plain text, in a tree beside the devices'.
use super::super::scripts::{EXTENSION, LONGEST, folder, read, save, save_beside};
use super::*;
use crate::script::MAX_LINES;

const SHIP: &[Shipped] = &[
    Shipped {
        path: "Drums/Kick",
        text: "x... /kick",
    },
    Shipped {
        path: "Pulse",
        text: "x /pulse",
    },
];

fn put(scratch: &Scratch, place: &str, held: impl AsRef<[u8]>) -> PresetFile {
    let path = folder(&scratch.0).join(format!("{place}.{EXTENSION}"));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, held).unwrap();
    PresetFile {
        name: place.to_owned(),
        source: PresetSource::User(path),
    }
}

/// The tree, a line for each folder and preset, by its place.
fn places(at: &PresetFolder, above: &str) -> Vec<String> {
    let folders = at.folders.iter().flat_map(|folder| {
        let place = format!("{above}{}/", folder.name);
        let mut under = places(folder, &place);
        under.insert(0, place);
        under
    });
    let presets = at.presets.iter().map(|preset| {
        let shipped = matches!(preset.source, PresetSource::Shipped(_));
        format!(
            "{above}{}{}",
            preset.name,
            if shipped { " (shipped)" } else { "" }
        )
    });
    folders.chain(presets).collect()
}

#[test]
fn the_scripts_are_a_tree_of_their_own_laid_over_the_shipped_ones() {
    let scratch = Scratch::new("scripts-tree");
    put(&scratch, "Drums/Kick", "mine");
    put(&scratch, "Drums/Fills/Roll", "x");
    put(&scratch, "arp", "x");
    fs::create_dir_all(folder(&scratch.0).join("Empty")).unwrap();
    // Neither tree lists the other's files.
    fs::write(folder(&scratch.0).join("Seat.qpreset"), "").unwrap();
    fs::write(folder(&scratch.0).join("notes.txt"), "").unwrap();
    scratch.file("Triggers/Cues.qscript");
    let library = scan_over(Some(&scratch.0), &[], SHIP);
    assert_eq!(
        places(&library.scripts, ""),
        [
            "Drums/",
            "Drums/Fills/",
            "Drums/Fills/Roll",
            "Drums/Kick",
            "Empty/",
            "arp",
            "Pulse (shipped)"
        ]
    );
    assert!(library.devices.iter().all(|(_, folder)| folder.is_empty()));
    assert_eq!(library.unreadable, []);

    let shipped = scan_over(None, &[], SHIP).scripts;
    assert_eq!(
        places(&shipped, ""),
        ["Drums/", "Drums/Kick (shipped)", "Pulse (shipped)"]
    );
    assert_eq!(read(&shipped.presets[0]).unwrap(), "x /pulse");
}

#[test]
fn a_file_is_the_text_and_nothing_else() {
    let scratch = Scratch::new("scripts-text");
    let text = "-- Ünder\r\ncontrol busy 70 0..100\n\nx... /kick \"é\"  \n";
    let path = save(&scratch.0, "Beat", text).unwrap();
    assert_eq!(path, folder(&scratch.0).join("Beat.qscript"));
    assert_eq!(fs::read(&path).unwrap(), text.as_bytes());
    let library = scan_over(Some(&scratch.0), &[], &[]);
    assert_eq!(read(&library.scripts.presets[0]).unwrap(), text);
    // What can't play is kept as it is, for a later build or a later edit.
    for text in ["lua\nplay()", "x..? ("] {
        assert_eq!(read(&put(&scratch, "Odd", text)).unwrap(), text);
    }
}

#[test]
fn a_save_never_replaces_a_preset_and_takes_a_name_a_file_can_have() {
    let scratch = Scratch::new("scripts-save");
    let saved = |name: &str| {
        let path = save_beside(&scratch.0, name, "x /a", SHIP).unwrap();
        assert_eq!(path.parent(), Some(&*folder(&scratch.0)));
        path.file_stem().unwrap().to_string_lossy().into_owned()
    };
    assert_eq!(saved("Beat"), "Beat");
    assert_eq!(saved("Beat"), "Beat 2");
    // One that ships at the top has its name too, and one in a folder doesn't.
    assert_eq!(saved("pulse"), "pulse 2");
    assert_eq!(saved("Kick"), "Kick");
    assert_eq!(saved("a/b: c"), "a-b- c");
    assert_eq!(saved("  "), "Script");
    assert_eq!(saved(""), "Script 2");
}

#[test]
fn what_cannot_be_a_script_is_refused_with_the_reason() {
    let scratch = Scratch::new("scripts-refused");
    let refused = |held: &[u8]| read(&put(&scratch, "Bad", held)).unwrap_err();
    assert_eq!(refused(b"x... /kick \xff\xfe"), "it isn't UTF-8 text");
    assert_eq!(refused(b" \n\t\n"), "it holds no text");
    assert_eq!(refused(b""), "it holds no text");
    assert_eq!(
        refused("\n".repeat(MAX_LINES).as_bytes()),
        "it holds no text"
    );
    let most = format!("{}x /a 1", "\n".repeat(MAX_LINES - 1));
    assert_eq!(read(&put(&scratch, "Most", &most)).unwrap(), most);
    assert_eq!(
        refused(format!("\n{most}").as_bytes()),
        "a script takes at most 65535 lines"
    );
    let most = "-".repeat(LONGEST);
    assert_eq!(read(&put(&scratch, "Most", &most)).unwrap(), most);
    assert_eq!(
        refused(format!("{most}-").as_bytes()),
        "it is longer than 1024 KB, the most a script preset may be"
    );
    // A byte order mark is no part of the text.
    let marked = put(&scratch, "Marked", "\u{feff}x /a");
    assert_eq!(read(&marked).unwrap(), "x /a");
    let gone = PresetFile {
        name: "Gone".into(),
        source: PresetSource::User(scratch.0.join("gone.qscript")),
    };
    assert!(read(&gone).is_err());
}

/// The table holds every file of `library/Scripts`, and nothing else, and each plays.
#[test]
fn every_kept_script_ships_and_plays() {
    let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("library/Scripts");
    let mut files = Vec::new();
    if kept.is_dir() {
        kept_files(&kept, "", ".qscript", &mut files);
    }
    files.sort();
    let mut ships: Vec<_> = crate::library::scripts::SHIPPED
        .iter()
        .map(|shipped| {
            let wrong = crate::clip_script::unplayable(shipped.text);
            assert!(wrong.is_none(), "{}: {wrong:?}", shipped.path);
            shipped.path
        })
        .collect();
    ships.sort_unstable();
    assert_eq!(
        ships, files,
        "a file the binary leaves out, or a second entry"
    );
}
