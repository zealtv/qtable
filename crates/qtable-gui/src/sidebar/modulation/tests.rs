//! The Mod tab, driven as a hand drives it: what it lists for what is selected, what a row does, and where it all
//! stands.
use super::lines::{Line, PITCH};
use super::view::Columns;
use super::*;
use crate::control::map_layer::collect;
use crate::control_focus::View;
use crate::device_chain::lfo_face::tests::{another_track, define};
use crate::device_chain::typing_tests::Window;
use crate::drafts::{ControlId, DraftKey, LfoField};
use crate::info::Id;
use iced::advanced::widget::{Operation, operation};
use iced::keyboard::{Key as Pressed, key::Named};
use iced::{Point, Rectangle, Size, Vector};
use qtable_engine::edit::DefinitionEdit;
use qtable_engine::model::{
    EntryKey, FieldType, JointControl, JointKind, ModulationRow, NewDevice, OscAddress, Polarity,
};

/// A set as the design's mock has it: a Surface of a slider, another and a pad on the track Lights, a second
/// Surface after it, and eight lamps on a track of their own.
pub(crate) struct Rig {
    pub window: Window,
    pub lights: TrackId,
    pub lamps: TrackId,
    pub names: Vec<(String, FieldRef)>,
}

pub(crate) fn run(app: &mut App, edit: ProjectEdit) {
    app.engine.execute(Command::Edit(edit)).unwrap();
}

/// A Surface called `name` at the end of `track`, a slider for each of `controls`.
pub(crate) fn surface(app: &mut App, track: TrackId, name: &str, controls: &[&str]) -> DeviceId {
    let kind = NewDevice::Surface;
    let at = None;
    run(app, ProjectEdit::AddDevice { track, kind, at });
    let device = app.project().track(track).unwrap().devices.last();
    let device = device.unwrap().id;
    let renamed = name.to_owned();
    run(
        app,
        ProjectEdit::RenameDevice {
            device,
            name: renamed,
        },
    );
    let expanded = false;
    run(app, ProjectEdit::SetDeviceExpanded { device, expanded });
    for name in controls {
        let path = OscAddress::Relative(format!("/{}", name.to_lowercase().replace(' ', "_")));
        let name = (*name).to_owned();
        define(app, device, DefinitionEdit::AddParameter { path, name });
    }
    device
}

pub(crate) fn rig() -> Rig {
    let (mut app, first) =
        crate::device_chain::typing_tests::device(qtable_engine::model::NewDevice::Monitor);
    let lights = app.project().device(first).unwrap().0.id;
    let devices = vec![first];
    run(&mut app, ProjectEdit::RemoveDevices { devices });
    let lamps = another_track(&mut app);
    for (track, name) in [(lights, "Lights"), (lamps, "Lamps")] {
        let name = name.to_owned();
        run(&mut app, ProjectEdit::RenameTrack { track, name });
    }
    let main = surface(&mut app, lights, "Lights", &["Dimmer", "Haze", "Beam"]);
    let beam = {
        let (_, device) = app.project().device(main).unwrap();
        let view = device.surface_view(&app.project().definitions).unwrap();
        view.parameters()[2].clone()
    };
    let value_type = FieldType::Float;
    let entry = EntryKey(beam.key.0.clone());
    define(
        &mut app,
        main,
        DefinitionEdit::AddField { entry, value_type },
    );
    let fields = {
        let (_, device) = app.project().device(main).unwrap();
        let view = device.surface_view(&app.project().definitions).unwrap();
        let fields = view.parameters()[2].fields.iter();
        fields.map(|field| field.key.clone()).collect::<Vec<_>>()
    };
    for (field, name) in fields.iter().zip(["X", "Y"]) {
        let edit = DefinitionEdit::SetFieldName {
            entry: EntryKey(beam.key.0.clone()),
            field: field.clone(),
            name: name.into(),
        };
        define(&mut app, main, edit);
    }
    let joint = DefinitionEdit::SetFieldJoint {
        entry: EntryKey(beam.key.0.clone()),
        field: fields[0].clone(),
        joint: Some(JointControl::new(JointKind::Xy, 2)),
    };
    define(&mut app, main, joint);
    surface(&mut app, lights, "Fog", &["Density", "Fan"]);
    let eight: Vec<_> = (1..=8).map(|lamp| format!("Lamp {lamp}")).collect();
    let eight: Vec<_> = eight.iter().map(String::as_str).collect();
    surface(&mut app, lamps, "Lamps", &eight);
    let mut rig = Rig {
        window: Window::new(app).sized(Size::new(2000.0, 900.0)),
        lights,
        lamps,
        names: Vec::new(),
    };
    rig.name();
    rig.select_track(lights);
    rig.show();
    rig
}

impl Rig {
    pub(crate) fn app(&mut self) -> &mut App {
        &mut self.window.app
    }

    /// Every control that can be moved, by its own name.
    pub(super) fn name(&mut self) {
        let project = self.window.app.project();
        let devices = project.every_strip().flat_map(|track| {
            let devices = track.devices.iter();
            devices.map(move |device| (track, device))
        });
        let targets = devices.flat_map(|(track, device)| project.modulation_targets(track, device));
        self.names = targets.map(|(target, name)| (name, target)).collect();
    }

    pub(crate) fn edit(&mut self, edit: ProjectEdit) {
        run(self.app(), edit);
    }

    /// The name of a row on the LFO's face.
    pub(super) fn lfo_row(&mut self, lfo: DeviceId, row: u32) -> Point {
        let depth = DraftKey::Lfo(lfo, LfoField::Depth(row));
        let depth = self.window.bounds(ControlId::field(View::Track, depth));
        Point::new(depth.x - 160.0, depth.center_y())
    }

    pub(super) fn send(&mut self, message: Message) {
        let task = crate::update::update(&mut self.window.app, message);
        self.window.task(task);
    }

    pub(crate) fn select_track(&mut self, track: TrackId) {
        self.send(Message::Grid(crate::grid::Action::SelectTrack(
            track, false,
        )));
    }

    /// The tab, by its key in the header.
    pub(crate) fn show(&mut self) {
        self.tab(ColumnView::Modulation);
    }

    pub(crate) fn tab(&mut self, view: ColumnView) {
        self.send(Message::Sidebar(super::super::Action::Show(view)));
    }

    pub(crate) fn target(&self, name: &str) -> FieldRef {
        let mut names = self.names.iter();
        names.find(|(held, _)| held == name).unwrap().1.clone()
    }

    /// An LFO at the end of `track`, moving each control named.
    pub(crate) fn lfo(&mut self, track: TrackId, moves: &[&str]) -> DeviceId {
        let targets: Vec<_> = moves.iter().map(|name| self.target(name)).collect();
        let app = self.app();
        let kind = NewDevice::Lfo;
        let at = None;
        run(app, ProjectEdit::AddDevice { track, kind, at });
        let device = app.project().track(track).unwrap().devices.last();
        let device = device.unwrap().id;
        let edit = ModulationEdit::AddRows(targets);
        run(app, ProjectEdit::EditModulation { device, edit });
        device
    }

    /// A press on the device's title.
    pub(crate) fn select_device(&mut self, device: DeviceId) {
        let at = Point::ORIGIN;
        let begin = crate::device_chain::Action::Begin(device, at);
        self.send(Message::Device(begin));
        self.send(Message::SetFocus(Focus::Detail));
        self.send(Message::Browser(crate::browser::Action::Release));
    }

    /// How far the device chain is scrolled. The bounds a window gives are those of a chain not scrolled.
    pub(super) fn chain_offset(&mut self) -> Vector {
        let position = self.window.cursor;
        let moved = iced::mouse::Event::CursorMoved { position };
        self.window.event(iced::Event::Mouse(moved));
        self.window.app.device_chain.scroll_offset.get()
    }

    pub(super) fn drives(&mut self) -> Vec<(Rectangle, ControlRef)> {
        collect(|operation| self.window.operate(operation))
    }

    /// A click on the control in the device chain.
    /// Where the control shows.
    pub(crate) fn shown(&mut self, name: &str) -> Rectangle {
        let target = ControlRef::Argument(self.target(name));
        let mut regions = self.drives().into_iter();
        let found = regions.find(|(_, control)| *control == target);
        found.unwrap_or_else(|| panic!("{name} is out of sight")).0
    }

    pub(crate) fn press(&mut self, name: &str) -> Rectangle {
        let place = self.shown(name);
        self.window.rest();
        self.window.click(place.center());
        place
    }

    pub(crate) fn switch_off(&mut self, device: DeviceId, row: u32) {
        let (_, held) = self.app().project().device(device).unwrap();
        let mut rows = held.kind.modulation().iter();
        let of = rows.find(|held| held.id == row).unwrap();
        let (polarity, curve) = (of.polarity, of.curve);
        let on = false;
        let edit = ModulationEdit::SetRow {
            row,
            polarity,
            curve,
            on,
        };
        run(self.app(), ProjectEdit::EditModulation { device, edit });
    }

    /// Chooses `label` from the control's menu.
    pub(crate) fn menu(&mut self, name: &str, label: &str) {
        let place = self.shown(name);
        self.window.rest();
        self.window.choose_in_menu(place.center(), label);
    }

    pub(crate) fn rows(&self) -> Vec<ModulationRow> {
        let modulators = self.window.app.project().modulators();
        let rows = modulators.flat_map(|(_, device)| device.kind.modulation().to_vec());
        rows.collect()
    }

    /// The controls moved, by name.
    pub(super) fn moved(&self) -> Vec<String> {
        let name = |row: &ModulationRow| {
            let mut names = self.names.iter();
            names.find(|held| held.1 == row.target).unwrap().0.clone()
        };
        self.rows().iter().map(name).collect()
    }

    /// The list as it reads: a heading, `- ` a smaller one, and a row's Source | Control.
    pub(super) fn list(&self) -> Vec<String> {
        let lines = self.window.app.sidebar.modulation.lines.all().iter();
        let read = |line: &Line| match line {
            Line::Heading(heading) => heading.to_uppercase(),
            Line::Under(under) => format!("- {under}"),
            Line::Note(note) => (*note).to_owned(),
            Line::Row(row) => {
                let add = match row.key {
                    Key::Join(..) => "",
                    _ => "+",
                };
                // Under a strip every row stands in: what is told apart is a control under its device's row.
                let indent = if row.indent > 1 { "  " } else { "" };
                format!("{add}{} | {indent}{}", row.source, row.control)
            }
        };
        lines.map(read).collect()
    }

    pub(super) fn title(&self) -> String {
        let app = &self.window.app;
        let subject = subject(app);
        let name = lines::called(app, &subject);
        match subject {
            Subject::Everything => "Every modulation".into(),
            Subject::Modulator(_) => format!("{} moves", name.unwrap()),
            Subject::Control(_) => format!("{} is moved by", name.unwrap()),
        }
    }

    /// Where the list's rows show, and how far they are scrolled.
    pub(super) fn viewport(&mut self) -> (Rectangle, f32) {
        let mut found = Rows::of(view::rows_id());
        self.window.operate(&mut found);
        found.found.expect("the list shows")
    }

    /// Where the row reading `line` stands.
    fn place(&mut self, line: &str) -> Rectangle {
        let place = self.unclipped(line);
        let (viewport, _) = self.viewport();
        assert!(place.is_within(&viewport), "{line} is out of sight");
        place
    }

    /// The same, wherever the list is scrolled.
    pub(super) fn unclipped(&mut self, line: &str) -> Rectangle {
        let list = self.list();
        let at = list.iter().position(|held| held == line);
        let at = at.unwrap_or_else(|| panic!("no {line} in {list:#?}"));
        let (viewport, offset) = self.viewport();
        let (top, height) = self.window.app.sidebar.modulation.lines.span(at);
        Rectangle {
            y: viewport.y + top - offset,
            height,
            ..viewport
        }
    }

    pub(crate) fn click(&mut self, line: &str) {
        let at = self.place(line).center();
        self.window.rest();
        self.window.click(at);
    }

    pub(crate) fn double_click(&mut self, line: &str) {
        let at = self.place(line).center();
        self.window.rest();
        self.window.click(at);
        self.window.click(at);
    }

    /// A click on the triangle of a device's row.
    pub(crate) fn open(&mut self, line: &str) {
        let place = self.place(line);
        self.window.rest();
        let x = place.x + place.width - 28.0;
        self.window.click(Point::new(x, place.center_y()));
    }

    pub(super) fn key(&mut self, key: Named) {
        self.window.key(Pressed::Named(key));
    }

    pub(super) fn selected(&self) -> Option<Key> {
        self.window.app.sidebar.modulation.row.clone()
    }

    fn setting(&self, device: DeviceId, field: LfoField) -> ControlId {
        ControlId::field(View::Modulation, DraftKey::Lfo(device, field))
    }

    pub(crate) fn click_in_tab(&mut self, name: &'static str) {
        self.click_on(view::id(name));
    }

    fn click_on(&mut self, control: ControlId) {
        self.window.rest();
        let at = self.window.bounds(control).center();
        self.window.click(at);
    }

    fn undo_steps(&mut self) -> usize {
        let mut steps = 0;
        while !self.rows().is_empty() {
            self.window.undo();
            steps += 1;
        }
        steps
    }
}

/// Where the list of this id shows, and how far it is scrolled.
struct Rows {
    id: iced::advanced::widget::Id,
    found: Option<(Rectangle, f32)>,
}
impl Rows {
    fn of(id: iced::advanced::widget::Id) -> Self {
        Self { id, found: None }
    }
}
impl Operation for Rows {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn scrollable(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn operation::Scrollable,
    ) {
        if id == Some(&self.id) {
            self.found = Some((bounds, translation.y));
        }
    }
}

/// An LFO that moves two controls whose names are too long for the column, the first of them selected; with the
/// names of the device and that control.
pub(crate) fn long() -> (Rig, &'static str, &'static str) {
    let mut rig = rig();
    let device = "Front of House Moving Heads";
    let control = "Shutter Strobe Frequency";
    let lights = rig.lights;
    let app = rig.app();
    surface(app, lights, device, &[control, "Shutter Strobe Duration"]);
    let track = app.project().track(lights).unwrap();
    let held = track.devices.last().unwrap();
    let targets = app.project().modulation_targets(track, held);
    let names = targets.into_iter().map(|(target, name)| (name, target));
    rig.names.extend(names);
    let lfo = rig.lfo(rig.lights, &[control, "Shutter Strobe Duration"]);
    rig.select_device(lfo);
    rig.click(&format!("LFO | {device} \u{b7} {control}"));
    (rig, device, control)
}

/// One way to do what a test tries in several.
type Act = fn(&mut Rig);

/// The words of the column, `width` wide.
fn texts(rig: &Rig, width: f32) -> Vec<String> {
    let column = super::super::view(&rig.window.app);
    crate::browser::tests::rendered_texts_at(column, Size::new(width, 800.0))
}

// ---- what it lists

#[test]
fn it_follows_the_selection() {
    let mut rig = rig();
    assert_eq!(rig.title(), "Every modulation");
    let empty = "No modulations. Select a control or an LFO to add one.";
    assert_eq!(rig.list(), [empty]);
    let lfo = rig.lfo(rig.lights, &["Dimmer", "Lamp 3"]);
    rig.select_device(lfo);
    assert_eq!(rig.title(), "LFO moves");
    rig.click_in_tab("let-go");
    rig.press("Haze");
    assert_eq!(rig.title(), "Haze is moved by");
    // Either half of a pad is the one control.
    rig.press("Beam Y");
    assert_eq!(rig.title(), "Beam is moved by");
    // A press in the tab itself, on its rows or its header, changes nothing.
    rig.click("+LFO | Beam X");
    rig.show();
    assert_eq!(rig.title(), "Beam is moved by");
    // The control's device by its title, and the track by its header, are no control.
    let device = rig.window.app.selection.devices[0];
    rig.select_device(device);
    assert_eq!(rig.title(), "Every modulation");
    rig.press("Dimmer");
    assert_eq!(rig.title(), "Dimmer is moved by");
    rig.select_track(rig.lights);
    rig.send(Message::SetFocus(Focus::Grid));
    assert_eq!(rig.title(), "Every modulation");
    assert_eq!(
        rig.list(),
        ["LFO | Lights \u{b7} Dimmer", "LFO | Lamps \u{b7} Lamp 3"]
    );
}

#[test]
fn a_modulator_lists_what_it_moves_then_what_it_could() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    for name in ["Fan", "Dimmer", "Haze", "Fan"] {
        rig.press(name);
    }
    rig.select_device(lfo);
    let mut list = vec![
        "LFO | Lights \u{b7} Dimmer",
        "ADD TO LFO",
        // The latest first, and Dimmer, which it moves already, isn't offered.
        "- Last touched",
        "+LFO | Fog \u{b7} Fan",
        "+LFO | Lights \u{b7} Haze",
        "- Lights",
        "+LFO | Haze",
        "+LFO | Beam X",
        "+LFO | Beam Y",
        "+LFO | Fog \u{b7} Density",
        "+LFO | Fog \u{b7} Fan",
        "- Lamps",
        "+LFO | All 8",
    ];
    assert_eq!(rig.list(), list);
    rig.open("+LFO | All 8");
    let lamps: Vec<_> = (1..=8)
        .map(|lamp| format!("+LFO |   Lamp {lamp}"))
        .collect();
    list.extend(lamps.iter().map(String::as_str));
    assert_eq!(rig.list(), list);
    // From an LFO on the other track, that track's controls lead.
    let other = rig.lfo(rig.lamps, &["Lamp 2"]);
    rig.select_track(rig.lamps);
    rig.select_device(other);
    let list = rig.list();
    assert_eq!(list[0], "LFO | Lamps \u{b7} Lamp 2");
    assert!(list.contains(&"+LFO | Other 7".to_owned()));
    let under = list.iter().filter(|line| line.starts_with("- "));
    assert_eq!(
        under.collect::<Vec<_>>(),
        ["- Last touched", "- Lamps", "- Lights"]
    );
}

#[test]
fn a_control_lists_what_moves_it_then_every_modulator_and_a_new_one() {
    let mut rig = rig();
    rig.lfo(rig.lights, &["Dimmer"]);
    rig.lfo(rig.lights, &["Beam X"]);
    rig.lfo(rig.lamps, &[]);
    rig.press("Dimmer");
    assert_eq!(
        rig.list(),
        [
            "LFO | Dimmer",
            "ADD TO DIMMER",
            "+LFO 2 | Dimmer",
            "+Lamps \u{b7} LFO | Dimmer",
            "+New LFO | Dimmer",
        ]
    );
    // A pad has its numbers apart.
    rig.press("Beam X");
    assert_eq!(
        rig.list(),
        [
            "LFO 2 | Beam X",
            "ADD TO BEAM",
            "+LFO | Beam X",
            "+Lamps \u{b7} LFO | Beam X",
            "+New LFO | Beam X",
            "+LFO | Beam Y",
            "+LFO 2 | Beam Y",
            "+Lamps \u{b7} LFO | Beam Y",
            "+New LFO | Beam Y",
        ]
    );
}

/// Two LFOs of one name on Dimmer, as in an older set, read alike in no list, nor where one of them is spoken of.
#[test]
fn twins_are_told_apart_in_every_list_the_title_and_the_inspector() {
    let mut rig = rig();
    let first = rig.lfo(rig.lights, &["Dimmer"]);
    let second = rig.lfo(rig.lights, &["Dimmer", "Haze"]);
    let (device, name) = (second, "LFO".to_owned());
    rig.edit(ProjectEdit::RenameDevice { device, name });
    let every = [
        "LFO (Dimmer) | Lights \u{b7} Dimmer",
        "LFO 2 (Dimmer) | Lights \u{b7} Dimmer",
        "LFO 2 (Dimmer) | Lights \u{b7} Haze",
    ];
    rig.send(Message::Tick);
    assert_eq!(rig.list(), every);
    rig.press("Dimmer");
    let moving = ["LFO (Dimmer) | Dimmer", "LFO 2 (Dimmer) | Dimmer"];
    assert_eq!(rig.list()[..2], moving);
    // One moves Haze already and one could: they are named together.
    rig.press("Haze");
    let haze = [
        "LFO 2 (Dimmer) | Haze",
        "ADD TO HAZE",
        "+LFO (Dimmer) | Haze",
    ];
    assert_eq!(rig.list()[..3], haze);
    for (lfo, name) in [(first, "LFO (Dimmer)"), (second, "LFO 2 (Dimmer)")] {
        rig.select_device(lfo);
        assert_eq!(rig.title(), format!("{name} moves"));
        rig.click("LFO | Lights \u{b7} Dimmer");
        let texts = texts(&rig, 220.0);
        let of = format!("{name} on Lights");
        assert!(texts.iter().any(|text| text.starts_with(&of)), "{texts:?}");
        let device = rig.window.app.project().device(lfo).unwrap().1;
        assert_eq!(device.name, "LFO");
    }
}

/// A control's only modulation has its settings open at once; of several, none is picked.
#[test]
fn the_only_modulation_of_a_control_is_selected() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer", "Haze"]);
    let other = rig.lfo(rig.lamps, &["Haze"]);
    rig.press("Dimmer");
    let (devices, focus) = (rig.app().selection.devices.clone(), rig.app().focus);
    let control = rig.app().control_focus.current();
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 1)));
    let depth = rig.setting(lfo, LfoField::Depth(1));
    assert!(rig.window.bounds(depth).height > 0.0, "its Depth shows");
    // The keys and the selection are where the press left them.
    rig.send(Message::Tick);
    assert_eq!(rig.app().selection.devices, devices);
    assert!(!devices.contains(&lfo));
    assert_eq!(rig.app().focus, focus);
    assert_ne!(focus, Focus::Browser);
    assert_eq!(rig.app().control_focus.current(), control);
    // Two move this one, though the filter leaves one of them.
    rig.press("Haze");
    assert_eq!(rig.selected(), None);
    rig.send(msg(Action::Filter("Lamps".into())));
    assert_eq!(rig.selected(), None);
    rig.send(msg(Action::Filter(String::new())));
    // None moves this one.
    rig.press("Density");
    assert_eq!(rig.selected(), None);
    // A modulator's own list picks nothing, with one row either.
    rig.select_device(other);
    assert_eq!(rig.selected(), None);
}

/// What an LFO elsewhere moved says so when it goes, by itself, with its device or with its track; and one undo
/// brings both back.
#[test]
fn a_deletion_says_what_an_lfo_elsewhere_lost() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lamps, &["Dimmer", "Haze", "Density"]);
    let before = rig.rows();
    let fan = rig.target("Fan").parameter;
    let DeviceRef::Chain(fog) = fan.device;
    let DeviceRef::Chain(lights) = rig.target("Dimmer").parameter.device;
    let (_, held) = rig.app().project().device(lights).unwrap();
    let definition = held.definition_id().unwrap();
    let (track, lamps) = (rig.lights, rig.lamps);
    let said = |rig: &mut Rig| rig.app().status.message().map(str::to_owned);

    // The slider by itself, as Delete on its entry takes it.
    let keys = vec![EntryKey(rig.target("Dimmer").parameter.key.0)];
    let edit = DefinitionEdit::RemoveEntries { keys };
    let edit = Command::Edit(ProjectEdit::EditDefinition { definition, edit });
    let report = crate::edit_actions::run_edit_report(rig.app(), edit, None).unwrap();
    assert_eq!(said(&mut rig).as_deref(), Some("Removed 1 modulation"));
    crate::edit_actions::notify_removal(rig.app(), &report, "Dimmer");
    let dimmer = "Removed Dimmer and 1 modulation";
    assert_eq!(said(&mut rig).as_deref(), Some(dimmer));
    rig.window.undo();
    assert_eq!(rig.rows(), before);

    // A device, by the Delete key.
    rig.select_device(lights);
    rig.key(Named::Delete);
    assert!(rig.app().project().device(lights).is_none());
    let device = "Removed Lights and 2 modulations";
    assert_eq!(said(&mut rig).as_deref(), Some(device));
    rig.window.undo();
    assert_eq!(rig.rows(), before);
    // One that no LFO moves says no more than it did.
    let fan_only = ProjectEdit::EditModulation {
        device: lfo,
        edit: ModulationEdit::RemoveRow(3),
    };
    rig.edit(fan_only);
    rig.select_device(fog);
    rig.key(Named::Delete);
    assert_eq!(said(&mut rig).as_deref(), Some("Removed Fog"));
    rig.window.undo();
    rig.window.undo();
    assert_eq!(rig.rows(), before);

    // The track; the LFO's own track goes without a word.
    crate::header_actions::delete_track(rig.app(), track);
    assert!(rig.app().project().track(track).is_none());
    let whole = "Removed Lights and 3 modulations";
    assert_eq!(said(&mut rig).as_deref(), Some(whole));
    rig.window.undo();
    assert_eq!(rig.rows(), before);
    crate::header_actions::delete_track(rig.app(), lamps);
    assert_eq!(said(&mut rig), None);
}

// ---- what a row does

#[test]
fn a_double_click_joins_and_the_new_row_is_selected() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    rig.select_device(lfo);
    let below = "+LFO | Fog \u{b7} Fan";
    let before = rig.place(below);
    rig.double_click("+LFO | Fog \u{b7} Density");
    assert_eq!(rig.moved(), ["Dimmer", "Density"]);
    assert_eq!(rig.rows()[1].depth, 0.25);
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 2)));
    // The rows still to add keep their places, so several are joined without looking for the next.
    assert_eq!(rig.place(below), before);
    assert_eq!(rig.title(), "LFO moves", "the list stays on its subject");
    rig.window.undo();
    assert_eq!(rig.moved(), ["Dimmer"]);
    // One click only selects.
    rig.click(below);
    assert_eq!(rig.moved(), ["Dimmer"]);
}

#[test]
fn a_whole_device_joins_as_one_step() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Lamp 3"]);
    rig.select_device(lfo);
    rig.double_click("+LFO | Other 7");
    let lamps = [3, 1, 2, 4, 5, 6, 7, 8].map(|lamp| format!("Lamp {lamp}"));
    assert_eq!(rig.moved(), lamps);
    assert_eq!(rig.selected(), None);
    rig.window.undo();
    assert_eq!(rig.moved(), ["Lamp 3"]);
}

/// The triangle takes its own clicks: two fast ones are open and shut.
#[test]
fn the_triangle_never_joins() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &[]);
    rig.select_device(lfo);
    let row = "+LFO | All 8";
    let shut = rig.list().len();
    let place = rig.place(row);
    rig.window.rest();
    let at = Point::new(place.x + place.width - 28.0, place.center_y());
    rig.window.click(at);
    assert_eq!(rig.list().len(), shut + 8);
    rig.window.click(at);
    assert_eq!(rig.list().len(), shut);
    assert!(rig.moved().is_empty());
}

#[test]
fn new_lfo_makes_one_after_the_controls_device_in_one_step() {
    let mut rig = rig();
    rig.press("Dimmer");
    rig.double_click("+New LFO | Dimmer");
    let chain = &rig.window.app.project().track(rig.lights).unwrap().devices;
    let names: Vec<_> = chain.iter().map(|device| device.name.as_str()).collect();
    assert_eq!(names, ["Lights", "LFO", "Fog"]);
    let lfo = chain[1].id;
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 1)));
    assert_eq!(rig.title(), "Dimmer is moved by");
    rig.double_click("+New LFO | Dimmer");
    assert_eq!(rig.moved(), ["Dimmer", "Dimmer"]);
    assert_eq!(rig.undo_steps(), 2);
}

#[test]
fn the_keys_walk_the_rows_join_and_remove() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    rig.select_device(lfo);
    rig.click("LFO | Lights \u{b7} Dimmer");
    // Over the two headings to the first row to add.
    rig.key(Named::ArrowDown);
    rig.key(Named::Enter);
    assert_eq!(rig.moved(), ["Dimmer", "Haze"]);
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 2)));
    rig.key(Named::ArrowUp);
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 1)));
    rig.key(Named::ArrowUp);
    assert_eq!(
        rig.selected(),
        Some(Key::Join(lfo, 1)),
        "it stays at the end"
    );
    rig.key(Named::Delete);
    assert_eq!(rig.moved(), ["Haze"]);
    assert_eq!(rig.selected(), None);
    // With nothing selected it deletes nothing: not the device, not the track.
    let revision = rig.window.app.project_revision();
    rig.key(Named::Delete);
    assert_eq!(rig.window.app.project_revision(), revision);
    // On a device's row Right opens and Left shuts.
    rig.click("+LFO | All 8");
    let shut = rig.list().len();
    rig.key(Named::ArrowRight);
    assert_eq!(rig.list().len(), shut + 8);
    rig.key(Named::ArrowLeft);
    assert_eq!(rig.list().len(), shut);
}

#[test]
fn the_same_control_under_last_touched_is_a_row_of_its_own() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    rig.press("Haze");
    rig.select_device(lfo);
    rig.click("LFO | Lights \u{b7} Dimmer");
    let mut met = Vec::new();
    for _ in 0..4 {
        rig.key(Named::ArrowDown);
        met.push(rig.selected());
    }
    let haze = |touched| {
        let target = rig.target("Haze");
        let device = lfo;
        Some(Key::Add {
            device,
            target,
            touched,
        })
    };
    assert_eq!(met[..2], [haze(true), haze(false)]);
    assert_ne!(met[2], met[1]);
    assert_ne!(met[3], met[1]);
}

/// The set is played on beside it: a slider takes its press, and playing changes nothing it shows.
#[test]
fn it_catches_no_click() {
    let mut rig = rig();
    let dimmer = rig.target("Dimmer");
    let before = rig.window.app.project().field(&dimmer).unwrap().value;
    let at = rig.press("Dimmer").center();
    rig.window.rest();
    let position = at + Vector::new(20.0, -20.0);
    use iced::mouse::{Button, Event::*};
    for event in [ButtonPressed(Button::Left), CursorMoved { position }] {
        if matches!(event, CursorMoved { .. }) {
            rig.window.cursor = position;
        }
        rig.window.event(iced::Event::Mouse(event));
    }
    rig.window
        .event(iced::Event::Mouse(ButtonReleased(Button::Left)));
    let after = rig.window.app.project().field(&dimmer).unwrap().value;
    assert_ne!(before, after);
    assert!(!rig.window.app.map_mode.on);
}

// ---- the inspector

#[test]
fn the_inspector_changes_the_row_and_the_list_stays_where_it_was() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    rig.press("Dimmer");
    rig.click("LFO | Dimmer");
    let devices = rig.window.app.selection.devices.clone();
    rig.click_on(rig.setting(lfo, LfoField::Depth(1)));
    rig.window.type_text("0.15");
    rig.key(Named::Enter);
    rig.click_on(rig.setting(lfo, LfoField::Curve(1)));
    rig.window.type_text("0.5");
    rig.key(Named::Enter);
    let key = |part| {
        let field = DraftKey::Lfo(lfo, LfoField::Curve(1));
        ControlId::field_action(View::Modulation, field, part)
    };
    rig.click_on(key("on"));
    let row = rig.rows()[0].clone();
    assert_eq!((row.depth, row.curve, row.on), (0.15, 0.5, false));
    let switch = rig.window.bounds(key("polarity"));
    rig.window.rest();
    let one_way = Point::new(switch.x + switch.width * 0.75, switch.center_y());
    rig.window.click(one_way);
    assert_eq!(rig.rows()[0].polarity, Polarity::OneWay);
    assert_eq!(rig.title(), "Dimmer is moved by");
    assert_eq!(rig.window.app.selection.devices, devices);
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 1)));
    let remove = ControlId::action(
        View::Modulation,
        "remove",
        crate::control_focus::ControlOwner::Song,
    );
    rig.click_on(remove);
    assert!(rig.moved().is_empty());
    assert_eq!(rig.title(), "Dimmer is moved by");
}

/// A click on a row to add only selects it, and the inspector says what adds it.
#[test]
fn with_a_row_to_add_selected_the_inspector_says_how_to_add_it() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    let says = |rig: &Rig| {
        let texts = texts(rig, 220.0);
        let has = |says: &str| texts.iter().any(|text| text == says);
        let adds = has("Double-click or Return adds it.");
        (adds, has("Select a modulation to edit it."))
    };
    rig.select_device(lfo);
    assert_eq!(says(&rig), (false, true));
    for line in ["+LFO | Haze", "+LFO | All 8"] {
        rig.click(line);
        assert_eq!(says(&rig), (true, false), "{line}");
    }
    rig.click("LFO | Lights \u{b7} Dimmer");
    assert_eq!(says(&rig), (false, false));
    rig.click_in_tab("let-go");
    rig.press("Haze");
    rig.click("+New LFO | Haze");
    assert_eq!(says(&rig), (true, false));
}

/// A long name keeps clear of Hold, and in the narrowest column no name is a mark alone.
#[test]
fn a_name_is_never_a_mark_alone_and_the_title_keeps_clear_of_hold() {
    use crate::control::measure::{Face, width_kept};
    let (mut rig, _, control) = long();
    let lfo = rig.window.app.project().modulators().next().unwrap().1.id;
    let face = Face {
        font: crate::style::detail::HEADING_FONT,
        ..Face::canvas(crate::style::detail::TEXT_SIZE as f32)
    };
    for width in [120.0, 150.0, 180.0, 220.0, 300.0] {
        let widths = [width; ColumnView::COUNT];
        rig.app().dividers.set_column_widths(widths);
        for subject in [
            Subject::Everything,
            Subject::Modulator(lfo),
            Subject::Control(rig.target(control)),
        ] {
            let about = format!("{subject:?} at {width}");
            rig.app().sidebar.modulation.held = Some(subject);
            rig.send(Message::Tick);
            let texts = texts(&rig, width);
            // The tabs, the title, and then Hold.
            let hold = texts.iter().position(|text| text == "Hold").unwrap();
            let title = &texts[hold - 1];
            // It starts an inset in, and ends as far from Hold.
            let hold = rig.window.bounds(view::id("hold"));
            let room = hold.x - 2.0 * view::INSET;
            assert!(width_kept(title, face) <= room, "{title} for {about}");
            let marks = |text: &&String| text.starts_with('\u{2026}');
            assert_eq!(texts.iter().find(marks), None, "{about}: {texts:?}");
        }
    }
}

// ---- its place

/// However a join is made, its row is scrolled to.
#[test]
fn a_join_scrolls_the_list_to_its_new_row() {
    // Down by the keys to a control far below the one row joined so far.
    let far = |rig: &mut Rig| {
        let target = rig.target("Par 2.12");
        let on =
            |rig: &Rig| matches!(rig.selected(), Some(Key::Add { target: at, .. }) if at == target);
        for _ in 0..60 {
            if !on(rig) {
                rig.key(Named::ArrowDown);
            }
        }
        assert!(on(rig), "{:#?}", rig.list());
        let (_, offset) = rig.viewport();
        assert!(
            offset > 2.0 * PITCH,
            "the new row starts out of sight: {offset}"
        );
    };
    let ways: [(&str, Act); 4] = [
        ("Return", |rig| rig.key(Named::Enter)),
        ("a double click", |rig| {
            let list = rig.list();
            let line = list.iter().find(|line| line.ends_with("Par 2.12"));
            rig.double_click(line.unwrap());
        }),
        ("a Command-click", |rig| {
            let shown = rig.drives();
            let shows = |target: &FieldRef| {
                let target = ControlRef::Argument(target.clone());
                shown.iter().any(|(_, control)| *control == target)
            };
            let mut names = rig.names.iter();
            let (name, _) = names
                .find(|(name, target)| name != "Par 1.1" && shows(target))
                .unwrap();
            let name = name.clone();
            command(rig, true);
            rig.press(&name);
        }),
        ("the control's menu", |rig| {
            let target = rig.target("Par 2.12");
            let lfo = rig.window.app.project().modulators().next().unwrap().1.id;
            let join = crate::device_chain::modulate::Action::Join(lfo, target);
            rig.send(Message::Device(crate::device_chain::Action::Modulate(join)));
        }),
    ];
    for (way, join) in ways {
        let (mut rig, _) = many();
        rig.window.resize(Size::new(1900.0, 560.0));
        rig.send(Message::Tick);
        if !rig.list().iter().any(|line| line.ends_with("Par 2.12")) {
            rig.open("+LFO | Bank 2 \u{b7} all 16");
        }
        far(&mut rig);
        join(&mut rig);
        assert_eq!(rig.rows().len(), 2, "{way}");
        let list = rig.list();
        let made = list
            .iter()
            .rposition(|line| line.starts_with("LFO | "))
            .unwrap();
        let place = rig.unclipped(&list[made]);
        let (viewport, _) = rig.viewport();
        assert!(
            place.is_within(&viewport),
            "{way}: {place:?} in {viewport:?}"
        );
    }
}

/// A new LFO comes with its editor open. In a window with no room for that and the face, the face is what shows.
#[test]
fn a_new_lfo_shows_the_end_of_its_face() {
    let first = crate::dividers::DEFAULT_WINDOW;
    let ways: [(&str, Act); 2] = [
        ("the menu", |rig| rig.menu("Dimmer", "New LFO")),
        ("the tab", |rig| {
            rig.press("Dimmer");
            rig.double_click("+New LFO | Dimmer");
        }),
    ];
    let least = Size::new(crate::dividers::MIN_WINDOW_WIDTH, first.height);
    for size in [first, least] {
        for (way, make) in ways {
            let mut rig = rig();
            rig.show();
            rig.window.resize(size);
            make(&mut rig);
            let lfo = rig.window.app.project().modulators().next().unwrap().1.id;
            let depth = DraftKey::Lfo(lfo, LfoField::Depth(1));
            let depth = ControlId::field(View::Track, depth);
            let scrolled = rig.chain_offset();
            let depth = rig.window.bounds(depth) - scrolled;
            let window = Rectangle::with_size(size);
            assert!(depth.is_within(&window), "{way} at {size:?}: {depth:?}");
        }
    }
    // With room for all of it nothing moves.
    let mut rig = rig();
    rig.window.resize(Size::new(1900.0, first.height));
    rig.menu("Dimmer", "New LFO");
    assert_eq!(rig.chain_offset(), Vector::ZERO);
}

#[test]
fn another_tab_and_back_leaves_it_as_it_was() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    rig.window.resize(Size::new(1400.0, 600.0));
    rig.select_device(lfo);
    rig.open("+LFO | All 8");
    let row = "+LFO |   Lamp 6";
    for _ in 0..13 {
        rig.key(Named::ArrowDown);
    }
    let (_, offset) = rig.viewport();
    assert!(offset > 0.0, "the keys scrolled it");
    let (selected, list) = (rig.selected(), rig.list());
    assert!(selected.is_some());
    for other in [ColumnView::Browser, ColumnView::Monitor] {
        rig.tab(other);
        rig.window.operate(&mut Rows::of(view::rows_id()));
        rig.show();
        assert_eq!(rig.viewport().1, offset);
        assert_eq!(
            (rig.selected(), rig.list()),
            (selected.clone(), list.clone())
        );
    }
    // The row of a control that is played comes into sight.
    rig.place(row);
    rig.press("Dimmer");
    let only = Some(Key::Join(lfo, 1));
    assert_eq!((rig.viewport().1, rig.selected()), (0.0, only));
}

/// The window forgets a list it no longer draws, so each view's is scrolled back as it returns.
#[test]
fn the_browser_and_the_monitor_come_back_where_they_were_too() {
    let mut rig = rig();
    rig.window.resize(Size::new(1400.0, 260.0));
    for (view, id) in [
        (ColumnView::Browser, crate::browser::list_id()),
        (ColumnView::Monitor, super::super::monitor::rows_id()),
    ] {
        rig.tab(view);
        if view == ColumnView::Monitor {
            let pause = super::super::monitor::Action::Pause;
            let _ = super::super::monitor::update(rig.app(), pause);
            super::super::monitor::tests::fill(rig.app(), 100);
        }
        let mut found = Rows::of(id);
        rig.window.operate(&mut found);
        let list = found.found.unwrap().0;
        let position = list.center();
        rig.window.cursor = position;
        let moved = iced::mouse::Event::CursorMoved { position };
        rig.window.event(iced::Event::Mouse(moved));
        let delta = iced::mouse::ScrollDelta::Pixels { x: 0.0, y: -90.0 };
        let wheel = iced::mouse::Event::WheelScrolled { delta };
        rig.window.event(iced::Event::Mouse(wheel));
        let offset = |rig: &mut Rig, id: &iced::advanced::widget::Id| {
            let mut found = Rows::of(id.clone());
            rig.window.operate(&mut found);
            found.found.unwrap().1
        };
        let id = found.id;
        assert_eq!(offset(&mut rig, &id), 90.0, "{view:?} scrolls");
        rig.show();
        // Drawn on the other view, the window has forgotten this one's list.
        rig.viewport();
        rig.tab(view);
        assert_eq!(offset(&mut rig, &id), 90.0, "{view:?} comes back there");
    }
}

#[test]
fn the_rows_and_the_columns_stand_where_the_design_has_them() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer", "Haze"]);
    rig.select_device(lfo);
    let first = rig.place("LFO | Lights \u{b7} Dimmer");
    let second = rig.place("LFO | Lights \u{b7} Haze");
    assert_eq!((first.height, second.y - first.y), (22.0, 23.0));
    let (viewport, _) = rig.viewport();
    assert_eq!(first.y, viewport.y);
    let bottom = viewport.y + viewport.height;
    let depth = |rig: &mut Rig| {
        rig.click("LFO | Lights \u{b7} Dimmer");
        rig.window.bounds(rig.setting(lfo, LfoField::Depth(1)))
    };
    // The inspector is under the list, and selecting a row moves nothing.
    let depth = depth(&mut rig);
    assert!(depth.y > bottom);
    assert_eq!(rig.viewport().0, viewport);
    for width in [120.0, 218.0, 420.0] {
        for subject in [
            Subject::Everything,
            Subject::Modulator(lfo),
            Subject::Control(rig.target("Dimmer")),
        ] {
            let columns = Columns::within(width, &subject);
            let whole = columns.source + columns.control + columns.depth + 12.0;
            assert!((whole - width).abs() < 0.01, "{columns:?} in {width}");
        }
    }
    let columns = |subject| Columns::within(218.0, &subject);
    let moves = columns(Subject::Modulator(lfo));
    assert_eq!(
        (moves.source, moves.control, moves.depth),
        (0.0, 162.0, 44.0)
    );
    // Where two LFOs show together, what tells them apart is read whole.
    let every = columns(Subject::Everything);
    let face = crate::control::measure::Face::canvas(crate::style::detail::TEXT_SIZE as f32);
    let name = crate::control::measure::width_kept("LFO (Dimmer)", face);
    assert!(name <= every.source - crate::style::detail::CONTROL_GAP);
}

/// Under one LFO no row says LFO again, and a track's name is a strip with its rows stood in under it. A name that
/// its neighbour in the path has said is not said again.
#[test]
fn under_an_lfo_the_rows_name_controls_alone_under_their_tracks_strip() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer", "Lamp 3"]);
    let said = |rig: &Rig, word: &str| texts(rig, 220.0).iter().any(|text| text == word);
    assert!(said(&rig, "Source"), "every modulation");
    rig.select_device(lfo);
    let now = texts(&rig, 220.0);
    assert!(
        !now.iter().any(|text| text == "Source" || text == "LFO"),
        "{now:?}"
    );
    let list = rig.list();
    // Lamps is a device on a track of its name.
    assert_eq!(list[1], "LFO | Lamps \u{b7} Lamp 3");
    let at = |line: &str| list.iter().position(|held| held == line).unwrap();
    assert_eq!(at("+LFO | Other 7"), at("- Lamps") + 1);
    assert_eq!(at("+LFO | Haze"), at("- Lights") + 1);
    let lines = &rig.window.app.sidebar.modulation.lines;
    let (strip, row) = (lines.top(at("- Lights")), lines.top(at("+LFO | Haze")));
    assert_eq!(row - strip, 21.0);
    let Line::Row(haze) = &lines.all()[at("+LFO | Haze")] else {
        panic!("a row")
    };
    assert_eq!(
        (haze.indent, haze.whole.as_str()),
        (1, "Lights \u{b7} Haze")
    );
    // The path in the inspector says it once too.
    rig.click("LFO | Lamps \u{b7} Lamp 3");
    let now = texts(&rig, 220.0);
    assert!(
        now.iter().any(|text| text == "Lamps \u{b7} Lamp 3"),
        "{now:?}"
    );
    assert!(
        !now.iter().any(|text| text.contains("Lamps \u{b7} Lamps")),
        "{now:?}"
    );
    // A control lists its sources, and the column stays.
    rig.click("LFO | Lights \u{b7} Dimmer");
    rig.click_in_tab("let-go");
    rig.press("Dimmer");
    assert!(said(&rig, "Source"));
}

/// The + of a device's row stands level with the + of the row under it, a row's height further down.
#[test]
fn every_plus_stands_at_the_same_height_in_its_row() {
    #[derive(Default)]
    struct Pluses(Vec<Rectangle>);
    impl Operation for Pluses {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn text(&mut self, _: Option<&iced::advanced::widget::Id>, at: Rectangle, text: &str) {
            if text == "+" && at.x < 230.0 {
                self.0.push(at);
            }
        }
    }
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    rig.select_device(lfo);
    rig.open("+LFO | All 8");
    let mut found = Pluses::default();
    rig.window.operate(&mut found);
    let device = rig.place("+LFO | All 8").y;
    let lamp = rig.place("+LFO |   Lamp 1").y;
    let within = |top: f32| {
        let mut found = found.0.iter();
        let plus = found.find(|at| at.y >= top && at.y < top + PITCH);
        plus.expect("a + in the row").center_y() - top
    };
    assert_eq!(within(device), within(lamp));
}

/// A window with no room for both keeps rows in sight, and the inspector scrolls.
#[test]
fn a_short_column_keeps_three_rows() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer", "Haze"]);
    rig.select_device(lfo);
    for height in [280.0, 340.0, 560.0, 900.0] {
        rig.window.resize(Size::new(1400.0, height));
        let (viewport, _) = rig.viewport();
        let rows = viewport.height / PITCH;
        assert!(rows >= 3.0, "{rows} rows at {height}");
    }
}

/// What is cut at the column's first width is the middle, so a name's end, which tells it from its neighbours,
/// is always read; the inspector and the Info View say it whole.
#[test]
fn long_names_keep_both_ends_and_are_whole_below() {
    let (mut rig, device, control) = long();
    let texts = texts(&rig, 220.0);
    let cut: Vec<_> = (texts.iter().filter(|text| text.contains('\u{2026}'))).collect();
    assert!(
        cut.iter().any(|text| text.ends_with("Frequency")),
        "{cut:?}"
    );
    assert!(cut.iter().any(|text| text.ends_with("Duration")), "{cut:?}");
    let path = format!("Lights \u{b7} {device} \u{b7} {control}");
    assert!(texts.contains(&path), "{texts:?}");
    let place = rig.place(&format!("LFO | {device} \u{b7} {control}"));
    rig.window.cursor = place.center();
    let position = place.center();
    let moved = iced::mouse::Event::CursorMoved { position };
    rig.window.event(iced::Event::Mouse(moved));
    let told = rig.window.app.info.subject().cloned();
    let Some(crate::info::Subject::Sent(told)) = told else {
        panic!("{told:?}")
    };
    assert_eq!(told[0], format!("{device} \u{b7} {control}"));
}

// ---- the selection held, and the list filtered

#[test]
fn hold_keeps_the_subject_until_it_is_let_go_or_gone() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    rig.select_device(lfo);
    rig.click_in_tab("hold");
    for name in ["Haze", "Beam X"] {
        rig.press(name);
        assert_eq!(rig.title(), "LFO moves");
    }
    let other = rig.lfo(rig.lamps, &[]);
    rig.select_track(rig.lamps);
    rig.select_device(other);
    assert_eq!(shown_modulator(rig.app()), Some(lfo), "not the other");
    // What is touched meanwhile is offered first.
    assert!(rig.list().contains(&"- Last touched".to_owned()));
    rig.click_in_tab("hold");
    assert_eq!(shown_modulator(rig.app()), Some(other));
    rig.click_in_tab("let-go");
    rig.press("Lamp 1");
    rig.click_in_tab("hold");
    rig.select_track(rig.lights);
    assert_eq!(rig.title(), "Lamp 1 is moved by");
    let devices = rig.window.app.project().track(rig.lamps).unwrap().devices[..]
        .iter()
        .map(|device| device.id)
        .collect();
    rig.send(Message::Tick);
    run(rig.app(), ProjectEdit::RemoveDevices { devices });
    rig.send(Message::Tick);
    assert!(rig.window.app.sidebar.modulation.held.is_none());
}

#[test]
fn the_filter_finds_a_control_as_it_is_typed_inside_a_folded_device_too() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer", "Lamp 3"]);
    rig.press("Haze");
    rig.select_device(lfo);
    let whole = rig.list();
    rig.click_in_tab("filter");
    let mut found = Vec::new();
    for letter in ["l", "amp", " ", "3"] {
        rig.window.type_text(letter);
        found.push(rig.list().len());
    }
    // The controls alone, each said in full, whatever stood over it.
    assert_eq!(rig.list(), ["LFO | Lamps \u{b7} Lamp 3"]);
    assert_eq!(found, [12, 8, 8, 1], "each letter narrows it at once");
    rig.send(msg(Action::Filter("HAZE".into())));
    // Once: not under Last touched as well.
    assert_eq!(rig.list(), ["+LFO | Lights \u{b7} Haze"]);
    rig.double_click("+LFO | Lights \u{b7} Haze");
    assert_eq!(rig.list(), ["LFO | Lights \u{b7} Haze"]);
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 3)));
    rig.send(msg(Action::Filter("no such".into())));
    assert_eq!(rig.list(), ["Nothing here matches the filter."]);
    rig.send(msg(Action::Filter("  ".into())));
    assert_eq!(rig.list().len(), whole.len() - 2, "spaces are no filter");
    rig.send(msg(Action::Filter(String::new())));
    assert_eq!(rig.list().len(), whole.len() - 2, "Haze moved up");
    // By the source too.
    rig.send(msg(Action::Filter("new lfo".into())));
    rig.click_in_tab("let-go");
    rig.press("Dimmer");
    assert_eq!(rig.list(), ["+New LFO | Dimmer"]);
}

/// Sixteen devices of sixteen controls on one track, each device a folded row.
fn many() -> (Rig, DeviceId) {
    let mut rig = rig();
    let lights = rig.lights;
    let devices = vec![rig.window.app.project().track(lights).unwrap().devices[0].id];
    run(rig.app(), ProjectEdit::RemoveDevices { devices });
    for device in 1..=16 {
        let names: Vec<_> = (1..=16)
            .map(|control| format!("Par {device}.{control}"))
            .collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        surface(rig.app(), lights, &format!("Bank {device}"), &names);
    }
    rig.name();
    let lfo = rig.lfo(lights, &["Par 1.1"]);
    rig.select_device(lfo);
    (rig, lfo)
}

/// The filter reads every control of a large set at each letter. It prints what a letter took, as built for tests,
/// from the key to the next view laid out; no bound is set on it here, since that would hang on the machine.
#[test]
fn a_set_of_256_controls_filters_at_every_letter() {
    let (mut rig, _) = many();
    let project = rig.window.app.project();
    let controls: usize = (project.every_strip())
        .flat_map(|track| track.devices.iter().map(move |device| (track, device)))
        .map(|(track, device)| project.modulation_targets(track, device).len())
        .sum();
    assert!(controls >= 256, "{controls}");
    rig.click_in_tab("filter");
    let mut found = Vec::new();
    for letter in ["P", "a", "r", " ", "1", "6", ".", "7"] {
        let began = std::time::Instant::now();
        rig.window.type_text(letter);
        let (_, _) = rig.viewport();
        let took = began.elapsed();
        found.push(rig.list().len());
        let asked = rig.window.app.sidebar.modulation.asked.as_ref().unwrap();
        let began = std::time::Instant::now();
        let listed = lines::of(&rig.window.app, asked);
        let listing = began.elapsed();
        drop(listed);
        let rows = found.last().unwrap();
        println!("{letter:?} left {rows:3} rows in {took:?}, the list {listing:?} of it");
    }
    assert_eq!(found[2..], [256, 256, 128, 16, 16, 1]);
    assert_eq!(rig.list(), ["+LFO | Bank 16 \u{b7} Par 16.7"]);
}

// ---- out of the tab and back

/// One click on a modulation, or an arrow key, and its control shows in Device View with the frame round it. The list
/// stays on what it was about, with the keys.
#[test]
fn a_click_on_a_modulation_goes_to_its_control_and_the_list_stays() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer", "Lamp 3", "Density"]);
    rig.select_device(lfo);
    let list = rig.list();
    let (first, second) = ("LFO | Lights \u{b7} Dimmer", "LFO | Lamps \u{b7} Lamp 3");
    let moved = ["Dimmer", "Lamp 3", "Density"];
    let revision = rig.window.app.project_revision();
    let stands = |rig: &mut Rig, name: &str, by: &str| {
        let target = rig.target(name);
        let DeviceRef::Chain(device) = target.parameter.device;
        let app = &rig.window.app;
        assert_eq!(app.selection.devices, [device], "{name} {by}");
        assert_eq!(
            app.selection.tracks,
            [target.parameter.track],
            "{name} {by}"
        );
        assert_eq!(app.focus, Focus::Browser, "{name} {by}");
        assert_eq!(framed(app), [ControlRef::Argument(target)], "{name} {by}");
        let place = rig.shown(name);
        let window = Rectangle::with_size(rig.window.size());
        assert!(place.is_within(&window), "{name} {by}: {place:?}");
        assert_eq!(rig.title(), "LFO moves", "{name} {by}");
        assert_eq!(rig.list()[..3], list[..3], "{name} {by}");
        let row = moved.iter().position(|held| *held == name).unwrap() as u32 + 1;
        assert_eq!(rig.selected(), Some(Key::Join(lfo, row)), "{name} {by}");
    };
    rig.click(second);
    stands(&mut rig, "Lamp 3", "by a click");
    rig.click(first);
    stands(&mut rig, "Dimmer", "by a click");
    for name in ["Lamp 3", "Density"] {
        rig.key(Named::ArrowDown);
        stands(&mut rig, name, "by Down");
    }
    // Past the last of them the rows are to add: Device View stays where it was.
    rig.key(Named::ArrowDown);
    let DeviceRef::Chain(fog) = rig.target("Density").parameter.device;
    assert_eq!(rig.window.app.selection.devices, [fog]);
    for name in ["Density", "Lamp 3", "Dimmer"] {
        rig.key(Named::ArrowUp);
        stands(&mut rig, name, "by Up");
    }
    // Gone elsewhere since, Return goes back.
    rig.select_track(rig.lamps);
    rig.window.app.focus = Focus::Browser;
    rig.key(Named::Enter);
    stands(&mut rig, "Dimmer", "by Return");
    // It changes nothing in the set.
    assert_eq!(rig.window.app.project_revision(), revision);
    assert_eq!(rig.moved(), moved);
}

/// A walk down the list leaves each Surface's editor as it was, open or shut.
#[test]
fn a_click_on_a_modulation_leaves_a_surfaces_editor_as_it_was() {
    for open in [false, true] {
        let mut rig = rig();
        let lfo = rig.lfo(rig.lights, &["Dimmer", "Density"]);
        let DeviceRef::Chain(fog) = rig.target("Density").parameter.device;
        let (device, expanded) = (fog, open);
        rig.edit(ProjectEdit::SetDeviceExpanded { device, expanded });
        rig.select_device(lfo);
        rig.click("LFO | Fog \u{b7} Density");
        let app = rig.app();
        assert_eq!(app.project().device(fog).unwrap().1.expanded, open);
        assert_eq!(app.selection.devices, [fog]);
        let place = rig.shown("Density");
        let window = Rectangle::with_size(rig.window.size());
        assert!(place.is_within(&window), "{open}: {place:?}");
    }
}

pub(crate) fn command(rig: &mut Rig, down: bool) {
    use iced::keyboard::Modifiers;
    let held = if down {
        Modifiers::COMMAND
    } else {
        Modifiers::NONE
    };
    let changed = iced::keyboard::Event::ModifiersChanged(held);
    rig.window.event(iced::Event::Keyboard(changed));
}

/// The key and the press in one frame, which the app hears of only after the press has landed.
#[test]
fn a_command_click_never_plays_a_control() {
    use iced::keyboard::{Event::ModifiersChanged, Modifiers};
    use iced::mouse::{Button::Left, Event::*};
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    let click = |rig: &mut Rig, name: &str| {
        // On the slider's far end, which a plain press would set it to.
        let place = rig.shown(name);
        let position = Point::new(place.x + place.width - 4.0, place.center_y());
        rig.window.rest();
        rig.window.cursor = position;
        rig.window.events(vec![
            iced::Event::Mouse(CursorMoved { position }),
            iced::Event::Keyboard(ModifiersChanged(Modifiers::COMMAND)),
            iced::Event::Mouse(ButtonPressed(Left)),
            iced::Event::Mouse(ButtonReleased(Left)),
            iced::Event::Keyboard(ModifiersChanged(Modifiers::NONE)),
        ]);
    };
    let value = |rig: &Rig| {
        let field = rig.window.app.project().field(&rig.target("Haze"));
        field.unwrap().value
    };
    let before = value(&rig);
    // About no modulator, it adds nothing and leaves the list as it was.
    click(&mut rig, "Haze");
    assert_eq!(
        (rig.title(), value(&rig)),
        ("Every modulation".into(), before)
    );
    let select = "Select an LFO, then \u{2318}-click a control to add it.";
    assert_eq!(rig.window.app.status.message(), Some(select));
    rig.press("Dimmer");
    click(&mut rig, "Haze");
    assert_eq!(
        (rig.title(), value(&rig)),
        ("Dimmer is moved by".into(), before)
    );
    assert_eq!(rig.moved(), ["Dimmer"]);
    rig.select_device(lfo);
    click(&mut rig, "Haze");
    assert_eq!(
        (rig.moved(), value(&rig)),
        (vec!["Dimmer".into(), "Haze".into()], before)
    );
}

/// The sine on a track's header is about the LFO the list is about, and only while it is.
#[test]
fn the_tracks_the_shown_modulator_reaches_carry_a_sine() {
    use crate::control::corner::Sine;
    let mut rig = rig();
    let (lights, lamps) = (rig.lights, rig.lamps);
    let lfo = rig.lfo(lights, &["Dimmer", "Haze", "Lamp 1"]);
    let still = rig.lfo(lamps, &[]);
    let sines = |rig: &Rig| crate::modulation_marks::tracks(&rig.window.app).to_vec();
    assert_eq!(sines(&rig), [], "about every modulation");
    rig.select_device(lfo);
    assert_eq!(sines(&rig), [(lights, Sine::Moving), (lamps, Sine::Moving)]);
    // One join off: the other keeps its track's sine moving, and a track with none on has the plain one.
    for row in [1, 3] {
        let action = crate::device_chain::lfo_face::Action::On(lfo, row, false);
        crate::device_chain::lfo_face::perform(rig.app(), action);
    }
    assert_eq!(sines(&rig), [(lights, Sine::Moving), (lamps, Sine::Off)]);
    rig.send(show(&rig.target("Dimmer")));
    assert_eq!(sines(&rig), [], "about a control");
    rig.select_track(lamps);
    rig.select_device(still);
    assert_eq!(sines(&rig), [], "it moves nothing");
    rig.select_track(lights);
    rig.select_device(lfo);
    rig.tab(ColumnView::Browser);
    assert_eq!(sines(&rig), [], "the tab is away");
}

/// The window's layer has a press before the sine does: a Command-click there is one on the control, and in Map Mode
/// the click picks the control to map.
#[test]
fn the_layer_over_the_window_takes_a_press_on_a_sine_first() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    rig.select_device(lfo);
    let at = crate::control::corner::Place::default();
    let at = at.hit(rig.shown("Dimmer")).center();
    command(&mut rig, true);
    rig.window.rest();
    rig.window.click(at);
    assert_eq!(rig.title(), "LFO moves");
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 1)));
    command(&mut rig, false);
    // Without the key it is the sine's.
    rig.window.rest();
    rig.window.click(at);
    assert_eq!(rig.title(), "Dimmer is moved by");
    rig.select_device(lfo);
    rig.app().map_mode.on = true;
    rig.window.rest();
    rig.window.click(at);
    rig.app().map_mode.on = false;
    assert_eq!(rig.title(), "LFO moves", "it was Map Mode's");
}

#[test]
fn a_command_click_joins_a_control_in_view_and_plays_nothing() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    rig.select_device(lfo);
    let values = |rig: &Rig| {
        let value = |(_, target): &(String, FieldRef)| {
            let field = rig.window.app.project().field(target);
            field.unwrap().value
        };
        rig.names.iter().map(value).collect::<Vec<_>>()
    };
    let before = values(&rig);
    command(&mut rig, true);
    rig.press("Haze");
    assert_eq!(rig.moved(), ["Dimmer", "Haze"]);
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 2)));
    rig.press("Density");
    assert_eq!(rig.moved(), ["Dimmer", "Haze", "Density"]);
    // One it moves already is selected, not moved twice.
    rig.press("Dimmer");
    assert_eq!(rig.moved().len(), 3);
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 1)));
    assert_eq!(values(&rig), before, "no control was played");
    assert_eq!(rig.title(), "LFO moves");
    // Let go of the key, or with the tab away, a click is a click.
    command(&mut rig, false);
    rig.press("Haze");
    assert_eq!(rig.moved().len(), 3);
    command(&mut rig, true);
    rig.tab(ColumnView::Monitor);
    rig.press("Haze");
    assert_eq!(rig.moved().len(), 3);
}

#[test]
fn show_in_mod_opens_the_tab_on_the_control() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Haze"]);
    rig.select_device(lfo);
    rig.click_in_tab("hold");
    rig.send(Message::ToggleRegion(crate::chrome::Region::Browser));
    rig.window.app.sidebar.view = ColumnView::Browser;
    rig.menu("Beam Y", "Show in Mod");
    assert!(super::super::shows(&rig.window.app, ColumnView::Modulation));
    assert_eq!(rig.title(), "Beam is moved by");
    assert!(rig.window.app.sidebar.modulation.held.is_none());
    rig.window.rest();
    rig.send(Message::Tick);
    assert_eq!(rig.title(), "Beam is moved by", "until the next selection");
}

#[test]
fn the_selected_rows_control_has_a_frame_while_the_tab_shows() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer", "Beam X"]);
    rig.select_device(lfo);
    let framed = |rig: &Rig| framed(&rig.window.app);
    assert!(framed(&rig).is_empty());
    let argument = |rig: &Rig, name| ControlRef::Argument(rig.target(name));
    rig.click("LFO | Lights \u{b7} Beam X");
    let pad = [argument(&rig, "Beam X"), argument(&rig, "Beam Y")];
    assert_eq!(framed(&rig), pad, "the whole pad");
    let row = "+LFO | Haze";
    let unframed = rig.window.picture(1.0);
    rig.click(row);
    assert_eq!(framed(&rig), [argument(&rig, "Haze")]);
    assert_ne!(rig.window.picture(1.0), unframed);
    rig.click("+LFO | All 8");
    assert!(framed(&rig).is_empty(), "eight have none");
    rig.click(row);
    rig.tab(ColumnView::Browser);
    assert!(framed(&rig).is_empty());
}

#[test]
fn a_click_on_the_plus_selects_and_its_help_says_how_to_join() {
    let mut rig = rig();
    let lfo = rig.lfo(rig.lights, &["Dimmer"]);
    rig.select_device(lfo);
    let place = rig.place("+LFO | Haze");
    let plus = Point::new(place.x + place.width - 10.0, place.center_y());
    rig.window.rest();
    rig.window.click(plus);
    let haze = Key::add(lfo, rig.target("Haze"));
    assert_eq!(rig.selected(), Some(haze));
    assert_eq!(rig.moved(), ["Dimmer"]);
    for id in [Id::ModulationAdd, Id::ModulationAddAll] {
        let says = id.entry().text;
        assert!(says.contains("Double-click") && says.contains("Return"));
    }
}

/// While a number is being typed the key is the text's. With nothing typed at, it is the list's.
#[test]
fn delete_in_a_number_box_edits_the_text_and_removes_nothing() {
    for key in [Named::Delete, Named::Backspace] {
        let mut rig = rig();
        let lfo = rig.lfo(rig.lights, &["Dimmer"]);
        rig.select_device(lfo);
        rig.click("LFO | Lights \u{b7} Dimmer");
        rig.click_on(rig.setting(lfo, LfoField::Depth(1)));
        rig.window.type_text("0.12");
        if key == Named::Delete {
            rig.key(Named::ArrowLeft);
        }
        rig.key(key);
        let typed = DraftKey::Lfo(lfo, LfoField::Depth(1));
        let text = rig.window.app.drafts.values.get(&typed);
        assert_eq!(text.map(String::as_str), Some("0.1"), "{key:?}");
        assert_eq!(rig.moved(), ["Dimmer"], "{key:?}");
        rig.key(Named::Enter);
        assert_eq!(rig.rows()[0].depth, 0.1);
        rig.click("LFO | Lights \u{b7} Dimmer");
        rig.key(key);
        assert!(rig.moved().is_empty(), "{key:?} on the row");
    }
}
