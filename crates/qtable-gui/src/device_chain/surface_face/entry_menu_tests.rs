//! Rename and Delete on the face's right-click menu (decided 2026-12-23), in the whole window: on names,
//! pads, keys and wells, with the editor open and closed.
use super::display_tests::voice;
use super::message_tests::track_preset;
use super::*;
use crate::context_menu::{Entry as Row, MenuTarget, current_entries};
use crate::control_focus::View;
use crate::device_chain::Renaming;
use crate::device_chain::typing_tests::{SIZE, Window};
use crate::drafts::ControlId;
use crate::messages::Message;
use crate::style::detail;
use iced::keyboard::{Key, key::Named};
use iced::{Point, Size, mouse};
use qtable_engine::edit::{LaneContent, LaneEdit, LaneKey, PointReplacement, SurfaceEdit};
use qtable_engine::engine::Engine;
use qtable_engine::model::{
    ArgumentRef, BeatTime, Breakpoint, DeviceRef, EnumOption, EventRef, FieldKey, OscArgument,
    ParameterKey, PathValue, TrackId, VariableValues,
};

fn act(app: &mut App, action: Action) {
    let message = crate::device_chain::Action::Surface(action);
    let _ = crate::update::update(app, Message::Device(message));
}

fn edit(app: &mut App, edit: ProjectEdit) {
    assert!(crate::edit_actions::run_edit(app, Command::Edit(edit)));
}

fn key(name: &str) -> EntryKey {
    EntryKey(name.into())
}

/// The Track preset in a window, open or closed.
fn track(expanded: bool) -> (Window, DeviceId) {
    let (mut app, id) = track_preset();
    if expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    (Window::new(app).sized(Size::new(2400.0, 900.0)), id)
}

fn face(window: &Window, id: DeviceId, parameter: bool, entry: &str, field: usize) -> ControlId {
    let (_, found) = surface(&window.app, id).unwrap();
    let index = if parameter {
        let mut all = found.parameters().iter();
        all.position(|p| p.key.0 == entry).unwrap()
    } else {
        let mut all = found.events().iter();
        all.position(|e| e.key.0 == entry).unwrap()
    };
    let draft = DraftKey::Surface(id, SurfaceField::Face(parameter, index, field));
    ControlId::field(View::Track, draft)
}

fn pad(window: &Window, id: DeviceId, entry: &str) -> Point {
    let field = face(window, id, false, entry, 0).field_key().unwrap();
    let pad = ControlId::field_action(View::Track, field, "fire");
    window.bounds(pad).center()
}

/// The labels of the open menu, a rule as a dash.
fn labels(app: &App) -> Vec<String> {
    let Some(menu) = app.context_menu() else {
        return Vec::new();
    };
    let rows = current_entries(app, menu.target).into_iter();
    rows.map(|row| match row {
        Row::Command { label, .. } | Row::Heading(label) => label.to_owned(),
        Row::Choice { label, .. } => label,
        Row::Separator => "-".to_owned(),
        Row::Palette { .. } => "?".to_owned(),
    })
    .collect()
}

#[test]
fn names_pads_keys_and_wells_all_offer_rename_and_delete_below_todays_rows() {
    let own = ["Rename", "Delete"].map(str::to_owned);
    for expanded in [false, true] {
        let (mut window, id) = track(expanded);
        let well = window.bounds(face(&window, id, true, "volume", 1));
        let name = Point::new(
            well.x + 20.0,
            well.y - detail::DEVICE_ROW_GAP - detail::DEVICE_CELL_STRIP / 2.0,
        );
        let toggle = window.bounds(face(&window, id, true, "mute", 1));
        let on_toggle = Point::new(toggle.x + 20.0, toggle.y + 8.0);
        let pad = pad(&window, id, "stop-clips");
        let steps = window.app.project_revision();
        let chosen = selected(&window.app, id);
        for (what, at, entry, control) in [
            ("name", name, "volume", false),
            ("well", well.center(), "volume", true),
            ("key's name", on_toggle, "mute", true),
            ("key", toggle.center(), "mute", true),
            ("pad", pad, "stop-clips", false),
        ] {
            window.click_with(at, mouse::Button::Right);
            let shown = labels(&window.app);
            let what = format!("{what}, open {expanded}: {shown:?}");
            let from = shown.iter().position(|row| *row == own[0]).expect(&what);
            assert!(shown[from..].starts_with(&own), "{what}");
            // Below them, only what modulates a number: a key's switch takes none.
            let modulated: &[&str] = if what.starts_with("well") {
                &["-", "Show in Mod", "Modulate with", "New LFO"]
            } else {
                &[]
            };
            assert_eq!(shown[from + own.len()..], *modulated, "{what}");
            if control {
                assert_eq!(shown[0], "Re-Enable Automation", "{what}");
                assert_eq!(shown[1], "Copy Reference", "{what}");
                assert_eq!(shown[from - 1], "-", "{what}");
            } else {
                assert_eq!(shown, own, "{what}");
                let target = MenuTarget::SurfaceEntry(id, key(entry));
                assert_eq!(window.app.menu_target(), Some(target));
            }
            window.app.close_overlay();
        }
        assert_eq!(window.app.project_revision(), steps, "nothing is set");
        assert_eq!(selected(&window.app, id), chosen, "nothing is selected");
    }
    // A well over an event's pad only sets what the pad sends: it has no rows of its own.
    let (app, id) = voice();
    let mut window = Window::new(app).sized(Size::new(2400.0, 900.0));
    let entry = surface_keys(&window.app, id)[0].clone();
    let well = window.bounds(face(&window, id, false, &entry.0, 0));
    window.click_with(well.center(), mouse::Button::Right);
    assert_eq!(labels(&window.app), own);
}

/// A control's own menu, the argument's, opens as it did before.
#[test]
fn names_and_pads_open_no_menu_while_map_mode_picks() {
    for expanded in [false, true] {
        let (mut window, id) = track(expanded);
        // The mappings open beside the Detail View and move the face: these are the places after.
        window.app.map_mode.on = true;
        let well = window.bounds(face(&window, id, true, "volume", 1));
        let name = Point::new(well.x + 20.0, well.y - 12.0);
        for at in [name, pad(&window, id, "stop-clips")] {
            window.click_with(at, mouse::Button::Right);
            assert_eq!(labels(&window.app), [""; 0], "{at:?}, open {expanded}");
        }
        window.app.map_mode.on = false;
        let pad = pad(&window, id, "stop-clips");
        window.click_with(pad, mouse::Button::Right);
        assert_eq!(labels(&window.app), ["Rename", "Delete"]);
    }
}

#[test]
fn a_variables_control_keeps_todays_rows_alone() {
    let (mut window, id) = track(true);
    let number = DraftKey::Surface(id, SurfaceField::Variable(0));
    let number = window.bounds(ControlId::field(View::Track, number));
    window.click_with(number.center(), mouse::Button::Right);
    let shown = labels(&window.app);
    assert_eq!(shown[0], "Re-Enable Automation");
    assert!(!shown.iter().any(|row| row == "Delete"), "{shown:?}");
}

/// Clicks row `index` of the two an open entry menu has.
fn choose(window: &mut Window, at: Point, index: usize) {
    let row = crate::control::menu::content_height(1, 0);
    let y = at.y + row * (index as f32 + 0.6);
    window.click(Point::new(at.x + 30.0, y));
}

#[test]
fn rename_opens_the_name_in_place_and_lands_as_one_step() {
    for expanded in [false, true] {
        let (mut window, id) = track(expanded);
        let at = pad(&window, id, "stop-clips");
        window.click_with(at, mouse::Button::Right);
        choose(&mut window, at, 0);
        assert!(window.app.overlay.is_none(), "the menu closes");
        let renaming = Renaming::Entry(id, key("stop-clips"));
        assert_eq!(window.app.device_chain.renaming, Some(renaming));
        // The old name is selected whole, so typing replaces it.
        window.type_text("Halt");
        window.key(Key::Named(Named::Enter));
        assert_eq!(window.app.device_chain.renaming, None);
        let name =
            |window: &Window| entry_name(&window.app, id, &key("stop-clips")).map(str::to_owned);
        assert_eq!(name(&window).as_deref(), Some("Halt"), "open {expanded}");
        window.undo();
        assert_eq!(name(&window).as_deref(), Some("Stop Clips"));
    }
}

/// The menu opens the name field on a closed face too, where no double click does. Return and a click
/// away keep the new name, Escape the old one, and a click in the field plays nothing under it.
#[test]
fn a_closed_faces_name_field_ends_by_return_escape_or_a_click_away() {
    for (entry, parameter, old) in [
        ("stop-clips", false, "Stop Clips"),
        ("mute", true, "Mute"),
        ("volume", true, "Volume"),
    ] {
        for ending in ["return", "escape", "away"] {
            let what = format!("{entry}, {ending}");
            let (mut window, id) = track(false);
            let at = if parameter {
                window.bounds(face(&window, id, true, entry, 1)).center()
            } else {
                pad(&window, id, entry)
            };
            window.click_with(at, mouse::Button::Right);
            window.reach_in_menu("Rename");
            window.key(Key::Named(Named::Enter));
            let renaming = Some(Renaming::Entry(id, key(entry)));
            assert_eq!(window.app.device_chain.renaming, renaming, "{what}");
            let lit = |window: &Window| {
                let track = window.app.project().device(id).unwrap().0.id;
                let event = EventRef {
                    device: id,
                    key: key(entry),
                };
                let now = std::time::Instant::now();
                window.app.event_feedback.lit(track, &event, now)
            };
            let held = |window: &Window| {
                let (_, found) = surface(&window.app, id).unwrap();
                let all = found.parameters().iter();
                all.map(|p| found.current_argument(&p.key, p.fields.last().unwrap()))
                    .collect::<Vec<_>>()
            };
            let before = held(&window);
            // The field stands where the name does.
            struct Field(iced::widget::Id, Option<iced::Rectangle>);
            impl iced::advanced::widget::Operation for Field {
                fn traverse(
                    &mut self,
                    children: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation),
                ) {
                    children(self);
                }
                fn text_input(
                    &mut self,
                    id: Option<&iced::widget::Id>,
                    bounds: iced::Rectangle,
                    _: &mut dyn iced::advanced::widget::operation::TextInput,
                ) {
                    if id == Some(&self.0) {
                        self.1 = Some(bounds);
                    }
                }
            }
            let wanted = crate::device_chain::rename_id(renaming.as_ref().unwrap());
            let mut field = Field(wanted, None);
            window.operate(&mut field);
            let field = field.1.expect("the field is shown");
            window.type_text("New");
            window.click(field.center());
            assert_eq!(window.app.device_chain.renaming, renaming, "{what}");
            assert!(!lit(&window), "{what}: the pad under the field stays quiet");
            assert_eq!(held(&window), before, "{what}: and so does a key");
            match ending {
                "return" => window.key(Key::Named(Named::Enter)),
                "escape" => window.key(Key::Named(Named::Escape)),
                _ => window.click(Point::new(700.0, 300.0)),
            }
            assert_eq!(window.app.device_chain.renaming, None, "{what}");
            let now = entry_name(&window.app, id, &key(entry));
            let kept = if ending == "escape" { old } else { "New" };
            assert_eq!(now, Some(kept), "{what}");
            assert_eq!(held(&window), before, "{what}");
        }
    }
}

/// What a wrong press would change: the Mute and Solo the set holds, and how many pads lit.
fn played(window: &Window, id: DeviceId) -> (Vec<OscArgument>, usize) {
    let (_, found) = surface(&window.app, id).unwrap();
    let keys = (found.parameters().iter()).filter(|p| ["mute", "solo"].contains(&&*p.key.0));
    let held = keys.map(|p| found.current_argument(&p.key, &p.fields[1]));
    let now = std::time::Instant::now();
    (
        held.collect(),
        window.app.event_feedback.fading(now).count(),
    )
}

/// The second press of a double click that closed a menu lands on what stood under the menu.
#[test]
fn a_press_just_after_one_closed_a_menu_plays_no_pad_or_key() {
    let (mut window, id) = track(false);
    let mute = window.bounds(face(&window, id, true, "mute", 1)).center();
    let stop = pad(&window, id, "stop-clips");
    let solo = window.bounds(face(&window, id, true, "solo", 1));
    let before = played(&window, id);
    for at in [mute, stop] {
        // Its menu opens to the right of both.
        let corner = Point::new(solo.x + solo.width - 4.0, solo.center_y());
        window.click_with(corner, mouse::Button::Right);
        assert!(window.app.overlay.is_some());
        window.click(at);
        assert!(window.app.overlay.is_none(), "the first press closes it");
        // As a hand has it, not on quite the same point.
        window.click(Point::new(at.x + 3.0, at.y - 3.0));
        assert_eq!(played(&window, id), before);
        if at == stop {
            window.key(Key::Named(Named::Enter));
            assert_eq!(played(&window, id).1, 1, "Return is no press");
            window.app.event_feedback = Default::default();
        }
        window.app.forget_closed_menu();
    }
    window.click(stop);
    assert_eq!(played(&window, id).1, 1, "the pad plays again");
    window.click(mute);
    assert_ne!(played(&window, id).0, before.0, "and the key");
}

/// A quick hit on another pad is no double click, however soon it comes.
#[test]
fn a_quick_press_elsewhere_after_one_closed_a_menu_or_a_list_plays() {
    let (mut window, id) = track(false);
    let stop = pad(&window, id, "stop-clips");
    let select = pad(&window, id, "select");
    window.click_with(stop, mouse::Button::Right);
    assert!(window.app.overlay.is_some());
    window.click(Point::new(stop.x - 60.0, stop.y));
    assert!(window.app.overlay.is_none());
    window.click(stop);
    assert_eq!(played(&window, id).1, 1, "beside a menu, then the pad");
    enum_over_solo(&mut window);
    let arm = window.bounds(face(&window, id, true, "arm", 1)).center();
    let solo = window.bounds(face(&window, id, true, "solo", 1)).center();
    window.click(arm);
    assert!(window.covered());
    window.click(solo);
    assert!(!window.covered(), "an option over Solo is chosen");
    window.app.event_feedback = Default::default();
    window.click(select);
    assert_eq!(played(&window, id).1, 1, "an option, then the pad");
}

/// A menu that a key closed, and a pane that is no menu, had no double click: the next press is meant, on the
/// same spot too.
#[test]
fn a_press_after_a_key_closed_a_menu_or_a_pane_closed_plays() {
    for way in ["Escape", "Return", "the Settings pane"] {
        let (mut window, id) = track(false);
        let stop = pad(&window, id, "stop-clips");
        if way == "the Settings pane" {
            let settings = crate::overlay::Overlay::Settings(crate::settings_pane::Tab::Midi);
            window.app.open_overlay(settings);
            window.click(stop);
        } else {
            window.click_with(stop, mouse::Button::Right);
            assert!(window.app.menu_target().is_some());
            // The last row but one, Rename.
            window.key(Key::Named(Named::ArrowUp));
            window.key(Key::Named(Named::ArrowUp));
            let last = if way == "Return" {
                Named::Enter
            } else {
                Named::Escape
            };
            window.key(Key::Named(last));
        }
        assert!(window.app.overlay.is_none(), "{way} closes it");
        let before = played(&window, id).1;
        window.click(stop);
        assert_eq!(played(&window, id).1, before + 1, "{way}");
    }
}

/// Makes the Track preset's Arm an Enum of eight, whose list opens upwards, over Solo.
fn enum_over_solo(window: &mut Window) {
    let mut project = window.app.project().clone();
    let (_, definition) = project.tracks[0]
        .first_surface_mut_or_insert(&mut project.definitions, || DeviceId(90))
        .into_split();
    let arm = definition.parameters.iter_mut().find(|p| p.key.0 == "arm");
    let field = arm.unwrap().fields.last_mut().unwrap();
    field.control = qtable_engine::model::Control::Enum;
    field.options = (0..8)
        .map(|n| EnumOption {
            value: OscArgument::Int(n),
            label: format!("Input {n}"),
        })
        .collect();
    window.app.engine = Engine::new(project).unwrap();
    window.app.snapshot = window.app.engine.snapshot();
}

/// An open dropdown's list lies over the window as a menu does: the press that leaves it only closes it,
/// and a double click on an option chooses it and plays nothing under the list.
#[test]
fn a_press_on_or_beside_an_open_list_plays_no_pad_or_key() {
    let (mut window, id) = track(false);
    enum_over_solo(&mut window);
    let list = window.bounds(face(&window, id, true, "arm", 1)).center();
    let solo = window.bounds(face(&window, id, true, "solo", 1)).center();
    let stop = pad(&window, id, "stop-clips");
    let armed = |window: &Window| {
        let (_, found) = surface(&window.app, id).unwrap();
        let mut all = found.parameters().iter();
        let arm = all.find(|p| p.key.0 == "arm").unwrap();
        found.current_argument(&arm.key, &arm.fields[1])
    };
    let before = (played(&window, id), armed(&window));
    window.click(list);
    assert!(window.covered());
    window.click(stop);
    assert!(!window.covered(), "a press beside the list closes it");
    assert_eq!((played(&window, id), armed(&window)), before);
    window.app.forget_closed_menu();
    // The list opens upwards here, over Solo.
    window.click(list);
    assert!(window.covered());
    window.click(solo);
    assert!(!window.covered());
    assert_ne!(armed(&window), before.1, "an option is chosen");
    window.click(solo);
    assert_eq!(played(&window, id), before.0, "a double click on it");
    window.app.forget_closed_menu();
    window.click(solo);
    assert_ne!(
        played(&window, id).0,
        before.0.0,
        "Solo takes a press again"
    );
}

/// A pad or key that was clicked takes Return again after it, until a menu or a name has the keyboard.
#[test]
fn return_in_a_menu_or_a_name_plays_no_control_clicked_before() {
    for (entry, parameter) in [("stop-clips", false), ("mute", true)] {
        for claimed in [false, true] {
            let what = format!("{entry}, claimed again {claimed}");
            let (mut window, id) = track(false);
            let (at, control) = if parameter {
                let control = face(&window, id, true, entry, 1);
                (window.bounds(control).center(), control)
            } else {
                let field = face(&window, id, false, entry, 0).field_key().unwrap();
                let control = ControlId::field_action(View::Track, field, "fire");
                (pad(&window, id, entry), control)
            };
            window.click(at);
            assert!(window.app.control_focus.has(control), "{what}");
            let state = |window: &Window| {
                let track = window.app.project().device(id).unwrap().0.id;
                let event = EventRef {
                    device: id,
                    key: key(entry),
                };
                let now = std::time::Instant::now();
                let lit = window.app.event_feedback.lit(track, &event, now);
                let (_, found) = surface(&window.app, id).unwrap();
                let mute = (found.parameters().iter())
                    .find(|p| p.key.0 == "mute")
                    .unwrap();
                (lit, found.current_argument(&mute.key, &mute.fields[1]))
            };
            window.app.event_feedback = Default::default();
            let before = state(&window);
            // A menu on another entry: its first row is Re-Enable Automation.
            let volume = window.bounds(face(&window, id, true, "volume", 1)).center();
            window.click_with(volume, mouse::Button::Right);
            assert_eq!(window.app.control_focus.current(), None, "{what}");
            if claimed {
                window.app.control_focus.claim(control);
            }
            window.reach_in_menu("Rename");
            window.key(Key::Named(Named::Enter));
            assert_eq!(state(&window), before, "{what}: the menu took Return");
            let renaming = Some(Renaming::Entry(id, key("volume")));
            assert_eq!(window.app.device_chain.renaming, renaming, "{what}");
            if claimed {
                window.app.control_focus.claim(control);
            }
            window.type_text("Level");
            window.key(Key::Named(Named::Enter));
            assert_eq!(state(&window), before, "{what}: the name took Return");
            assert_eq!(entry_name(&window.app, id, &key("volume")), Some("Level"));
            assert_eq!(window.app.device_chain.renaming, None, "{what}");
        }
    }
}

/// A pad or key that was clicked leaves Return to a field that has the keyboard, however it came by it:
/// here the Path of an open Surface to its right, which hears a key after it.
#[test]
fn return_in_a_field_plays_no_pad_or_key_clicked_before() {
    for (entry, parameter) in [("stop-clips", false), ("mute", true)] {
        let (mut app, id) = track_preset();
        let next = super::message_tests::second_track_preset(&mut app);
        crate::device_chain::press_fold(&mut app, next);
        let mut window = Window::new(app).sized(Size::new(2400.0, 900.0));
        let at = if parameter {
            window.bounds(face(&window, id, true, entry, 1)).center()
        } else {
            pad(&window, id, entry)
        };
        let held = |window: &Window| {
            let (_, found) = surface(&window.app, id).unwrap();
            let mut all = found.parameters().iter();
            let mute = all.find(|p| p.key.0 == "mute").unwrap();
            let mute = found.current_argument(&mute.key, &mute.fields[1]);
            let now = std::time::Instant::now();
            (mute, window.app.event_feedback.fading(now).count())
        };
        window.click(at);
        let control = window.app.control_focus.current();
        assert!(control.is_some(), "{entry}");
        window.app.event_feedback = Default::default();
        let before = held(&window);
        let path = DraftKey::Surface(next, SurfaceField::Path);
        let shown = window.bounds(ControlId::field(View::Track, path));
        assert!(at.x < shown.x, "{entry}");
        window.task(iced::widget::operation::focus(path.input_id()));
        assert_eq!(window.app.control_focus.current(), control, "{entry}");
        window.type_text("s");
        assert_eq!(window.app.pending_field, Some(path), "{entry}: typed in");
        window.key(Key::Named(Named::Enter));
        assert_eq!(held(&window), before, "{entry}");
        assert_eq!(window.app.pending_field, None, "{entry}: the field took it");
    }
}

/// An open list clicked before takes no arrow either, from a menu or from a name being typed.
#[test]
fn up_and_down_in_a_menu_or_a_name_change_no_list_clicked_before() {
    let (mut app, id) = track_preset();
    let (_, found) = surface(&app, id).unwrap();
    // The last of an odd number of variables stands on both rows, its names in a list.
    for n in found.variables().len()..3 {
        let add = SurfaceEdit::AddVariable {
            name: format!("mode{n}"),
            values: VariableValues::parse("a, b, c, d").unwrap(),
        };
        edit(&mut app, super::edit(id, add));
    }
    let mut window = Window::new(app).sized(Size::new(2400.0, 900.0));
    let list = ControlId::field(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Variable(2)),
    );
    let bounds = window.bounds(list);
    assert_eq!(bounds.height, 101.0);
    let value = |window: &Window| {
        let (_, found) = surface(&window.app, id).unwrap();
        found.variables()[2].current()
    };
    let second = Point::new(bounds.center_x(), bounds.y + 1.0 + 99.0 / 6.0 * 1.5);
    window.click(second);
    window.key(Key::Named(Named::ArrowDown));
    let before = value(&window);
    assert_eq!(before, PathValue::String("c".into()), "it had the arrows");
    let pad = pad(&window, id, "stop-clips");
    window.click_with(pad, mouse::Button::Right);
    window.key(Key::Named(Named::ArrowDown));
    window.key(Key::Named(Named::ArrowUp));
    window.key(Key::Named(Named::ArrowUp));
    assert_eq!(value(&window), before, "the menu took them");
    window.app.close_overlay();
    window.click(second);
    let before = value(&window);
    let _ = super::rename(&mut window.app, id, key("volume"));
    window.type_text("L");
    window.key(Key::Named(Named::ArrowDown));
    window.key(Key::Named(Named::ArrowUp));
    window.key(Key::Named(Named::ArrowUp));
    assert_eq!(value(&window), before, "the name took them");
}

/// Nor does a name typed on a track's header, whatever part of the window it is in.
#[test]
fn a_header_being_named_leaves_no_control_of_the_face_focused() {
    let (mut window, id) = track(false);
    let at = pad(&window, id, "stop-clips");
    window.click(at);
    assert!(window.app.control_focus.current().is_some());
    let _ = crate::header_actions::begin_rename_selected(&mut window.app);
    assert!(window.app.header_actions.renaming.is_some());
    assert_eq!(window.app.control_focus.current(), None);
}

#[test]
fn rename_on_another_entry_keeps_the_name_being_typed() {
    let (mut window, id) = track(true);
    act(&mut window.app, Action::Rename(id, key("volume")));
    let draft = crate::device_chain::Action::Draft("Level".into());
    let _ = crate::update::update(&mut window.app, Message::Device(draft));
    act(&mut window.app, Action::Rename(id, key("pan")));
    assert_eq!(entry_name(&window.app, id, &key("volume")), Some("Level"));
    let renaming = Renaming::Entry(id, key("pan"));
    assert_eq!(window.app.device_chain.renaming, Some(renaming));
    assert_eq!(window.app.device_chain.draft, "Pan");
}

/// A clip on slot `slot` with a hit of `stop-clips` and an envelope on Volume, both on Surface `id`.
fn clip(app: &mut App, track: TrackId, slot: usize, id: DeviceId) {
    let length = BeatTime(3840);
    edit(
        app,
        ProjectEdit::CreateClip {
            track,
            slot,
            length,
        },
    );
    let event = EventRef {
        device: id,
        key: key("stop-clips"),
    };
    let hit = qtable_engine::model::Event {
        position: BeatTime::ZERO,
        definition: event.into(),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    };
    let hit = ProjectEdit::AddEvent {
        track,
        slot,
        event: hit,
        carried: None,
    };
    edit(app, hit);
    let volume = ArgumentRef {
        device: DeviceRef::Chain(id),
        parameter: ParameterKey("volume".into()),
        field: FieldKey("volume".into()),
    };
    let points = vec![Breakpoint::new(BeatTime::ZERO, 0.5)];
    let envelope = LaneEdit::ReplaceRange {
        range: BeatTime::ZERO..length,
        lanes: vec![(LaneKey::Envelope(volume), LaneContent::Points(points))],
        point_policy: PointReplacement::Exact,
        carried: vec![],
    };
    let edit_lane = ProjectEdit::EditLane {
        track,
        slot,
        edit: envelope,
    };
    edit(app, edit_lane);
}

/// How many lanes and hits each clip has.
fn held(app: &App, track: TrackId) -> Vec<(usize, usize)> {
    let clips = (0..2).map(|slot| app.project().clip(track, slot).unwrap());
    clips.map(|c| (c.lanes.len(), c.events.len())).collect()
}

/// Delete from the menu does what the editor's Delete does: the entry goes from every Surface that
/// shares the definition, with its lanes in every clip, and one undo brings all of it back.
#[test]
fn delete_takes_the_entry_and_its_lanes_everywhere_in_one_step() {
    for expanded in [false, true] {
        let (mut window, id) = track(expanded);
        let app = &mut window.app;
        let twin = super::shared_tests::linked(app, id);
        let track = app.project().device(id).unwrap().0.id;
        clip(app, track, 0, id);
        clip(app, track, 1, twin);
        crate::gesture_steps::boundary(app);
        let before = held(&window.app, track);
        assert_eq!(before, [(2, 1), (2, 1)]);
        let at = pad(&window, id, "stop-clips");
        window.click_with(at, mouse::Button::Right);
        choose(&mut window, at, 1);
        assert!(window.app.overlay.is_none(), "the menu closes");
        for id in [id, twin] {
            assert!(!surface_keys(&window.app, id).contains(&key("stop-clips")));
        }
        assert_eq!(held(&window.app, track), [(1, 0), (1, 0)]);
        assert_eq!(
            window.app.status.message(),
            Some("Removed Stop Clips and 2 lanes in 2 clips")
        );
        // A parameter takes its envelopes.
        act(&mut window.app, Action::RemoveEntry(id, key("volume")));
        assert_eq!(held(&window.app, track), [(0, 0), (0, 0)]);
        window.undo();
        assert_eq!(held(&window.app, track), [(1, 0), (1, 0)]);
        window.undo();
        assert_eq!(held(&window.app, track), before);
        assert!(surface_keys(&window.app, twin).contains(&key("stop-clips")));
    }
}

#[test]
fn delete_from_the_menu_leaves_another_entrys_selection() {
    let (mut window, id) = track(true);
    act(&mut window.app, Action::Select(id, key("volume")));
    act(&mut window.app, Action::RemoveEntry(id, key("pan")));
    assert_eq!(selected(&window.app, id), Some(key("volume")));
    // The selected entry's own Delete leaves none selected, or a neighbour, never one that is gone.
    act(&mut window.app, Action::RemoveEntry(id, key("volume")));
    let left = surface_keys(&window.app, id);
    assert!(!left.contains(&key("volume")) && !left.contains(&key("pan")));
    assert!(selected(&window.app, id).is_none_or(|key| left.contains(&key)));
}

/// Pictures of the menus with no window: `QTABLE_FACE_PICTURES=<folder> cargo test -p qtable-gui
/// --features dev-hooks menu_pictures -- --ignored`.
#[test]
#[ignore = "writes pictures into QTABLE_FACE_PICTURES"]
fn menu_pictures() {
    let folder = std::env::var("QTABLE_FACE_PICTURES").expect("a folder");
    let (app, id) = track_preset();
    let mut window = Window::new(app);
    let well = |window: &Window, entry| window.bounds(face(window, id, true, entry, 1)).center();
    for (name, at) in [
        ("menu-pad", pad(&window, id, "stop-clips")),
        ("menu-key", well(&window, "mute")),
        ("menu-slider", well(&window, "volume")),
    ] {
        window.click_with(at, mouse::Button::Right);
        let pixels = window.picture(2.0);
        let (width, height) = (SIZE.width as usize * 2, SIZE.height as usize * 2);
        let mut ppm = format!("P6 {width} {height} 255\n").into_bytes();
        ppm.extend(pixels.chunks(4).flat_map(|p| [p[0], p[1], p[2]]));
        std::fs::write(format!("{folder}/{name}.ppm"), ppm).unwrap();
        window.app.close_overlay();
    }
}

/// The device's own menu, from its title bar, means the device, whatever is selected in it. The Delete key
/// takes what is selected.
#[test]
fn delete_in_the_devices_menu_removes_the_device_and_the_key_what_is_selected_in_it() {
    let select_entry: fn(&mut App, DeviceId) =
        |app, id| super::select_entry(app, id, key("volume"));
    let select_variable: fn(&mut App, DeviceId) = |app, id| {
        let variable = surface(app, id).unwrap().1.variables()[0].key.clone();
        act(app, Action::SelectVariable(id, variable));
    };
    for (what, select, says) in [
        ("an entry", select_entry, "Removed Volume"),
        ("a variable", select_variable, "track is used by"),
    ] {
        let (mut window, id) = track(true);
        let title = window.title(id);
        let before = window.app.project().clone();
        select(&mut window.app, id);
        window.choose_in_menu(title, "Delete");
        assert!(window.app.project().device(id).is_none(), "{what}");
        window.undo();
        assert!(*window.app.project() == before, "{what}: one step");
        select(&mut window.app, id);
        window.key(Key::Named(Named::Delete));
        assert!(window.app.project().device(id).is_some(), "{what}: the key");
        // The preset's variable is in use, so the set refuses to lose it, and names it.
        let said = window.app.status.message().unwrap_or_default().to_owned();
        assert!(said.contains(says), "{what}: {said}");
    }
}
