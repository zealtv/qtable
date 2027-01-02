//! The section's rows, and what is known of their files.
use super::*;
use crate::browser::presets::Action as Presets;

/// The section's rows as drawn, their glyphs included.
fn drawn(app: &App) -> Vec<String> {
    let texts = rendered_texts(crate::browser::content(app)).into_iter();
    let texts = texts.skip_while(|text| text != "Scripts").skip(1);
    texts.take_while(|text| text != "Reference").collect()
}

fn told(app: &App, item: &Item) -> Vec<String> {
    let subject = match item {
        Item::Script(place) => Subject::Script(place.clone()),
        Item::ScriptFolder(place) => Subject::ScriptFolder(place.clone()),
        _ => unreachable!(),
    };
    let lines = presets::info_lines(&app.presets, &subject).into_iter();
    lines.map(|(line, _)| line).collect()
}

/// Chooses a row, which reads its file, and lets go.
fn choose(app: &mut App, item: &Item) {
    app.browser.last_press = None;
    browser(app, BrowserAction::Press(item.clone()));
    browser(app, BrowserAction::Cancel);
}

#[test]
fn the_rows_are_what_the_disk_holds_after_the_devices() {
    let shelf = Shelf::new("rows");
    let mut app = open(&shelf, &["A"]);
    // The shipped ones are in a folder of their own.
    assert_eq!(drawn(&app), ["▶", "Examples"]);
    shelf.put("Drums/Kick", BEAT);
    shelf.put("Drums/Fills/Roll", BEAT);
    shelf.put("arp", BEAT);
    send(&mut app, Message::Presets(Presets::Rescan));
    assert_eq!(drawn(&app), ["▶", "Drums", "▶", "Examples", "arp"]);
    let all = rendered_texts(crate::browser::content(&app));
    let at = |name: &str| all.iter().position(|text| text == name).unwrap();
    assert!(at("Modulators") < at("Scripts"));
    assert!(at("Scripts") < at("Reference") && at("Reference") < at("Receivers"));

    // The arrows open, go through and close the rows, as they do the presets'.
    app.browser.selected = Some(folder("Drums"));
    key(&mut app, Named::ArrowRight);
    assert_eq!(
        drawn(&app),
        ["▼", "Drums", "▶", "Fills", "Kick", "▶", "Examples", "arp"]
    );
    key(&mut app, Named::ArrowDown);
    assert_eq!(app.browser.selected, Some(folder("Drums/Fills")));
    key(&mut app, Named::Enter);
    key(&mut app, Named::ArrowDown);
    assert_eq!(app.browser.selected, Some(script("Drums/Fills/Roll")));
    // Closing over the chosen row chooses the folder that closed.
    send(&mut app, Message::Presets(Presets::Toggle(folder("Drums"))));
    assert_eq!(app.browser.selected, Some(folder("Drums")));
    assert_eq!(drawn(&app), ["▶", "Drums", "▶", "Examples", "arp"]);
    // A folder holds nothing to drop.
    browser(&mut app, BrowserAction::Press(folder("Drums")));
    assert!(app.device_drag.is_none());
}

#[test]
fn a_row_is_where_the_list_scrolls_to() {
    let shelf = Shelf::new("top");
    shelf.put("Drums/Kick", BEAT);
    shelf.put("arp", BEAT);
    let mut app = open(&shelf, &["A"]);
    send(&mut app, Message::Presets(Presets::Toggle(folder("Drums"))));
    let texts = placed_texts(crate::browser::content(&app), Size::new(300.0, 900.0));
    for (item, name) in [
        (
            Item::Device(qtable_engine::model::NewDevice::Surface),
            "▣ Control Surface",
        ),
        (Item::Device(qtable_engine::model::NewDevice::Lfo), "▣ LFO"),
        (folder("Drums"), "Drums"),
        (script("Drums/Kick"), "Kick"),
        (script("arp"), "arp"),
    ] {
        let top = crate::browser::row_top(&app, &item).unwrap();
        let (_, at) = texts.iter().find(|(text, _)| text == name).expect(name);
        let row = top..top + crate::browser::tree_row::HEIGHT;
        assert!(row.contains(&at.center_y()), "{name}: {row:?}, {at:?}");
    }
}

#[test]
fn the_info_view_tells_what_a_script_is_for() {
    let shelf = Shelf::new("info");
    let note = "-- Hats that thin out\n--\n-- with busy\n";
    shelf.put("Drums/Hats", format!("{note}{WANTS}"));
    shelf.put("Drums/Drift", "lua\nplay()");
    shelf.put("Drums/Torn", "x..? (");
    let mut app = open(&shelf, &["A"]);
    let hats = script("Drums/Hats");
    let whose = |name: &str| format!("In your library: Scripts/Drums/{name}.qscript");
    assert_eq!(told(&app, &hats), [whose("Hats")], "not read yet");
    choose(&mut app, &hats);
    assert_eq!(
        told(&app, &hats),
        [
            "Hats that thin out",
            "with busy",
            "Controls: busy 0 to 100, tone",
            &whose("Hats")
        ]
    );
    choose(&mut app, &script("Drums/Drift"));
    assert_eq!(
        told(&app, &script("Drums/Drift")),
        ["Lua doesn't play yet", &whose("Drift")]
    );
    choose(&mut app, &script("Drums/Torn"));
    let torn = told(&app, &script("Drums/Torn"));
    assert!(torn[0].starts_with("It doesn't play. Line 1: "), "{torn:?}");
    assert_eq!(
        told(&app, &folder("Drums")),
        ["0 folders, 3 presets", "In your library: Scripts/Drums"]
    );
}

#[test]
fn a_file_that_changes_is_read_again_and_one_that_goes_leaves_nothing_in_the_hand() {
    let shelf = Shelf::new("rescan");
    let path = shelf.put("arp", BEAT);
    let mut app = open(&shelf, &["A"]);
    choose(&mut app, &script("arp"));
    let known = |app: &App| app.presets.scripts.files.known(&place("arp")).cloned();
    assert!(known(&app).unwrap().is_ok());
    fs::write(&path, b"\xff\xff\xff").unwrap();
    send(&mut app, Message::Presets(Presets::Rescan));
    assert_eq!(known(&app), Some(Err("it isn't UTF-8 text".to_owned())));
    browser(&mut app, BrowserAction::Press(script("arp")));
    assert!(app.device_drag.is_some());
    fs::remove_file(&path).unwrap();
    send(&mut app, Message::Presets(Presets::Rescan));
    assert!(app.device_drag.is_none());
    assert_eq!(app.browser.selected, None);
    assert_eq!(known(&app), None);
}

#[test]
fn a_rows_menu_shows_its_file_and_a_shipped_one_has_none() {
    let shelf = Shelf::new("menu");
    shelf.put("arp", BEAT);
    let mut app = open(&shelf, &["A"]);
    send(&mut app, Message::Presets(Presets::Menu(script("arp"))));
    assert!(app.overlay.is_some(), "the menu stays open over its row");
    let enabled = |app: &App, item: &Item| {
        let entries = presets::menu_entries(app, item);
        matches!(entries[..], [Entry::Command { enabled, .. }] if enabled)
    };
    assert!(enabled(&app, &script("arp")));
    let shipped = PresetFile {
        name: "Ours".into(),
        source: qtable_engine::library::PresetSource::Shipped(BEAT),
    };
    app.presets.library.scripts.presets.push(shipped);
    assert!(!enabled(&app, &script("Ours")));
    let a = track(&app, "A");
    drop_on(&mut app, script("Ours"), slot((a, 0)));
    assert_eq!(held(&app, (a, 0)), Some(("Ours", BEAT)));
}
