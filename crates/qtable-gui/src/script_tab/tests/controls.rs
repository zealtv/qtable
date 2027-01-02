//! Add controls, and what is said of a control that is missing or on another scale.
use super::*;

use qtable_engine::model::{OscArgument, ParameterKey, SendMode};

const TEXT_OF_TWO: &str = "control busy 70 0..100\ncontrol tone 0.5\nx... /kick {surface.busy}";

/// A clip on a track with no device, holding `script`.
fn bare(script: &str) -> Tab {
    let mut tab = Tab::open(script);
    let (track, _) = tab.place(tab.clip);
    let devices = &tab.window.app.project().track(track).unwrap().devices;
    let devices: Vec<_> = devices.iter().map(|device| device.id).collect();
    if !devices.is_empty() {
        tab.edit(ProjectEdit::RemoveDevices { devices });
    }
    tab
}

impl Tab {
    fn track(&self) -> &qtable_engine::model::Track {
        let (track, _) = self.place(self.clip);
        self.window.app.project().track(track).unwrap()
    }

    /// The controls of the track's Surfaces.
    fn controls(&self) -> Vec<String> {
        let definitions = &self.window.app.project().definitions;
        let surfaces = self.track().surfaces(definitions);
        let keys = surfaces.flat_map(|surface| surface.parameters());
        keys.map(|made| made.key.0.clone()).collect()
    }

    /// Puts `text` in place of what is typed.
    fn put(&mut self, text: &str) {
        self.send(said_of(self.clip, Action::SelectAll));
        self.send(said_of(self.clip, Action::Pasted(Some(text.into()))));
    }

    fn lit(&self) -> bool {
        let page = self.pages().page(self.clip).unwrap();
        let declared = &page.changed.of(page).controls;
        super::super::controls::any_missing(self.window.app.project(), self.track().id, declared)
    }
}

#[test]
fn the_button_makes_a_surface_in_one_step() {
    let mut tab = bare(TEXT_OF_TWO);
    assert!(tab.lit());
    tab.click(ADD);
    assert_eq!(tab.controls(), ["busy", "tone"]);
    let name = tab.track().name.clone();
    let said = format!("Made a Surface on {name} with busy and tone, Send Mode Off");
    assert_eq!(tab.status(), Some(&*said));
    assert!(!tab.lit());
    tab.click(ADD);
    assert_eq!(tab.track().devices.len(), 1, "it is off");
    tab.undo_app();
    assert!(tab.track().devices.is_empty());
    assert!(tab.lit());
}

#[test]
fn a_line_not_applied_counts_and_stays_an_edit() {
    let mut tab = bare("control busy 70 0..100");
    tab.click(ADD);
    tab.focus();
    tab.window
        .chord(Key::Named(Named::ArrowDown), Modifiers::COMMAND);
    // The row after it is half typed, and refused if applied.
    tab.send(said_of(
        tab.clip,
        Action::Pasted(Some("\ncontrol tone 0.5\nx..? (".into())),
    ));
    assert!(tab.lit());
    tab.click(ADD);
    assert_eq!(tab.controls(), ["busy", "tone"]);
    let surface = tab.track().devices[0].name.clone();
    let said = format!("Added tone to {surface}, Send Mode Off");
    assert_eq!(tab.status(), Some(&*said));
    assert!(tab.edited(tab.clip));
    assert_eq!(tab.applied(tab.clip), "control busy 70 0..100");
}

#[test]
fn it_is_off_with_nothing_to_make() {
    for text in [
        "",
        "x... /kick {surface.tone}",
        "-- control tone 0.5",
        "lua\ncontrol tone 0.5",
    ] {
        assert!(!bare(text).lit(), "{text}");
    }
}

#[test]
fn what_is_made_sends_nothing_of_its_own() {
    let mut tab = bare(TEXT_OF_TWO);
    tab.click(ADD);
    let definitions = &tab.window.app.project().definitions;
    let surface = tab.track().surfaces(definitions).next().unwrap();
    for made in surface.parameters() {
        assert_eq!(made.send_mode, SendMode::Off, "{}", made.key.0);
    }
    let busy = surface.parameter(&ParameterKey("busy".into())).unwrap();
    assert_eq!(busy.fields[0].default, OscArgument::Int(70));
}

#[test]
fn applying_names_the_controls_that_are_missing() {
    let mut tab = bare("");
    tab.put(TEXT_OF_TWO);
    tab.apply();
    assert_eq!(tab.applied(tab.clip), TEXT_OF_TWO);
    let said = "Script: Add controls makes busy and tone, which the track lacks";
    assert_eq!(tab.status(), Some(said));
}

#[test]
fn applying_says_so_of_another_scale_or_kind() {
    let mut tab = bare("control busy 0.5");
    tab.click(ADD);
    tab.focus();
    let on = tab.track().devices[0].name.clone();
    for (text, said) in [
        (
            "control busy 70 0..100",
            "runs 0 to 1; this script expects 0 to 100",
        ),
        (
            "control busy off",
            "is a number; this script expects a switch",
        ),
        (
            "control busy 0.5 0.5",
            "is a number; this script expects a pad",
        ),
    ] {
        tab.put(text);
        tab.apply();
        assert_eq!(tab.status(), Some(&*format!("Script: busy on {on} {said}")));
    }
    tab.put("control busy 0.2");
    tab.apply();
    assert_eq!(tab.status(), None, "another default is no other scale");
}

fn said_of(clip: ClipId, action: Action) -> Message {
    super::super::said(clip, action)
}

#[test]
fn a_read_with_no_control_line_is_named_too() {
    let mut tab = bare("");
    tab.window.type_text("x... /kick {surface.tone}");
    tab.apply();
    assert_eq!(tab.status(), Some("Script: this track has no Surface"));
}
