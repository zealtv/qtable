//! The scripts that ship: each opens with what to change, and plays by itself on a track with no control.
use super::*;
use qtable_engine::library::{self, PresetFile};
use std::collections::BTreeSet;

pub(super) fn examples() -> Vec<PresetFile> {
    let scripts = library::scan(None).scripts;
    assert!(scripts.presets.is_empty(), "the top is for the user's own");
    let [examples] = <[_; 1]>::try_from(scripts.folders).unwrap();
    assert_eq!(examples.name, "Examples");
    examples.presets
}

pub(super) fn text(name: &str) -> String {
    let all = examples();
    let file = all.iter().find(|file| file.name == name);
    library::scripts::read(file.unwrap_or_else(|| panic!("no script {name}"))).unwrap()
}

#[test]
fn each_says_what_to_change_has_what_it_names_and_sends_from_its_first_bar() {
    let all = examples();
    assert_eq!(all.len(), 8);
    for file in all {
        let (name, text) = (&file.name, library::scripts::read(&file).unwrap());
        let note: Vec<_> = text
            .lines()
            .take_while(|line| line.starts_with("-- "))
            .collect();
        // The Info View tells of four lines at most.
        assert!((2..=4).contains(&note.len()), "{name}: {note:?}");
        assert!(
            note.iter().any(|line| line.contains(" first")),
            "{name}: {note:?}"
        );
        let widest = text.lines().map(str::len).max().unwrap();
        assert!(
            widest <= 76,
            "{name} is {widest} wide: the tab shows 76 at its least"
        );
        let program = read(&text).unwrap_or_else(|mistakes| panic!("{name}: {mistakes:?}"));
        assert!(
            program.notices().is_empty(),
            "{name}: {:?}",
            program.notices()
        );
        for named in program.reads() {
            assert!(
                named.control.is_some(),
                "{name}: no control line for {}",
                named.name.text()
            );
        }
        let sends = |bar: f64| {
            let all = play(&text, 16);
            let of = all
                .into_iter()
                .filter(|(beat, _)| (bar..bar + 4.0).contains(beat));
            of.filter(|(_, text)| text.starts_with('/')).count()
        };
        assert!(sends(0.0) > 0 && sends(4.0) > 0, "{name}");
    }
}

#[test]
fn the_addresses_are_plain_ones() {
    let mut addresses = BTreeSet::new();
    for file in examples() {
        for (_, sent) in play(&library::scripts::read(&file).unwrap(), 16) {
            let address = sent.split(' ').next().unwrap();
            addresses.insert(address.to_owned());
        }
    }
    let wanted = [
        "/bass",
        "/bell",
        "/chord",
        "/filter",
        "/hat",
        "/kick",
        "/note",
        "/snare",
        "/wood",
        "surface.busy",
    ];
    assert!(addresses.iter().eq(wanted), "{addresses:?}");
}

#[test]
fn the_fill_comes_in_the_fourth_bar() {
    let snares = beats(&play(&text("Beat with a Fill"), 16), "/snare");
    assert_eq!(
        snares,
        [
            1.0, 3.0, 5.0, 7.0, 9.0, 11.0, 13.0, 14.5, 15.0, 15.25, 15.5, 15.75
        ]
    );
}

#[test]
fn the_bass_follows_the_chords() {
    let all = play(&text("Chords and Bass"), 16);
    let chords = [
        &[62., 65., 69., 72.][..],
        &[70., 74., 77.],
        &[65., 69., 72.],
        &[69., 73., 76., 79.],
    ];
    assert_eq!(firsts(&all, "/chord"), chords.concat());
    let bass = [
        [38., 38., 45.],
        [46., 46., 53.],
        [41., 41., 48.],
        [45., 45., 52.],
    ];
    assert_eq!(firsts(&all, "/bass"), bass.concat());
}

/// The voicings are somebody's own, and stay as they were written.
#[test]
fn the_moving_chords_keep_their_notes() {
    let all = play(&text("Moving Chords"), 16);
    let notes = [
        [60., 67., 72., 76.],
        [65., 69., 72., 77.],
        [64., 69., 72., 76.],
        [62., 67., 71., 74.],
    ];
    assert_eq!(firsts(&all, "/chord"), notes.concat());
}

#[test]
fn the_build_up_sets_what_its_hats_read() {
    let all = play(&text("Build-up"), 16);
    let sets: Vec<_> = all
        .iter()
        .filter(|(_, text)| text.starts_with("surface."))
        .collect();
    let first = &(0.0, "surface.busy = 10.0".to_owned());
    assert_eq!(sets, [first, &(16.0, "surface.busy = 100.0".to_owned())]);
    // With no control to set, the hats stay at the default: about 13 of 64.
    let hats = beats(&all, "/hat").len();
    assert!((4..26).contains(&hats), "{hats}");
}
