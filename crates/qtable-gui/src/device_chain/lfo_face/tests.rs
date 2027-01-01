//! The LFO's face, driven as a hand drives it: where everything stands, what each control does to the device,
//! and what the face reads out.
use super::readout::{foot, travel};
use super::*;
use crate::context_menu::current_entries;
use crate::control::moved::Travel;
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::typing_tests::{Window, device};
use crate::drafts::ControlId;
use crate::modulation_names::{control as named, stuck};
use iced::keyboard::{Key, key::Named};
use iced::{Point, Rectangle, Size, mouse};
use qtable_engine::edit::DefinitionEdit;
use qtable_engine::model::{EntryKey, FieldType, LfoRate, LfoWave, NewDevice, ParameterRef};
use qtable_engine::scheduler::{ModulatedValues, WavePlace};

/// An LFO behind a Surface, moving the first of its controls.
pub(crate) struct Moved {
    pub window: Window,
    pub track: TrackId,
    pub lfo: DeviceId,
    pub controls: Vec<FieldRef>,
}

/// A Surface of `count` parameters, a slider from 0 to 1 each.
pub(crate) fn surface_with(count: usize) -> (App, DeviceId, Vec<FieldRef>) {
    let (mut app, surface) = device(NewDevice::Surface);
    for _ in 0..count {
        let add = crate::device_chain::surface_face::Action::Add(surface, true);
        let add = Message::Device(crate::device_chain::Action::Surface(add));
        let _ = crate::update::update(&mut app, add);
    }
    let controls = controls(&app, surface);
    assert_eq!(controls.len(), count);
    (app, surface, controls)
}

/// Changes the Surface's definition, as its editor does.
pub(crate) fn define(app: &mut App, surface: DeviceId, edit: DefinitionEdit) {
    let change = crate::device_chain::surface_face::Action::Definition(surface, edit);
    let change = Message::Device(crate::device_chain::Action::Surface(change));
    let _ = crate::update::update(app, change);
}

/// A Surface of one parameter with `count` numbers.
pub(crate) fn surface_with_numbers(count: usize) -> (App, DeviceId, Vec<FieldRef>) {
    let (mut app, surface, held) = surface_with(1);
    for _ in 1..count {
        let add = DefinitionEdit::AddField {
            entry: EntryKey(held[0].parameter.key.0.clone()),
            value_type: FieldType::Float,
        };
        define(&mut app, surface, add);
    }
    let controls = controls(&app, surface);
    assert_eq!(controls.len(), count);
    (app, surface, controls)
}

/// The controls of the first Surface on the first track.
pub(crate) fn controls_of(app: &App) -> Vec<FieldRef> {
    controls(app, app.project().tracks[0].devices[0].id)
}

fn controls(app: &App, surface: DeviceId) -> Vec<FieldRef> {
    let (track, held) = app.project().device(surface).unwrap();
    let view = held.surface_view(&app.project().definitions).unwrap();
    let mut controls = Vec::new();
    for parameter in view.parameters() {
        for field in &parameter.fields {
            controls.push(FieldRef {
                parameter: ParameterRef {
                    track: track.id,
                    device: DeviceRef::Chain(surface),
                    key: ParameterKey(parameter.key.0.clone()),
                },
                field: field.key.clone(),
            });
        }
    }
    controls
}

/// `count` controls, the first `joined` of them moved by one LFO.
pub(crate) fn moved(count: usize, joined: usize) -> Moved {
    let (mut app, _, controls) = surface_with(count);
    let track = controls[0].parameter.track;
    let add = ProjectEdit::AddDevice {
        track,
        kind: NewDevice::Lfo,
        at: None,
    };
    app.engine.execute(Command::Edit(add)).unwrap();
    let lfo = app.project().track(track).unwrap().devices[1].id;
    for target in &controls[..joined] {
        let row = ModulationEdit::AddRow(target.clone());
        app.engine.execute(edit(lfo, row)).unwrap();
    }
    app.snapshot = app.engine.snapshot();
    choose(&mut app, lfo);
    Moved {
        window: Window::new(app).sized(Size::new(2400.0, 900.0)),
        track,
        lfo,
        controls,
    }
}

/// One more track, with nothing on it.
pub(crate) fn another_track(app: &mut App) -> TrackId {
    let name = "Other".to_owned();
    let add = Command::Edit(ProjectEdit::AddTrack { name });
    app.engine.execute(add).unwrap();
    app.project().clip_tracks().last().unwrap().id
}

/// The Phase of an LFO, as the seam knows it.
pub(crate) fn phase(track: TrackId, lfo: DeviceId) -> FieldRef {
    own(track, lfo, ParameterKey(LfoParameter::Phase.key().into()))
}

impl Moved {
    fn lfo(&self) -> &LfoDevice {
        lfo_of(self.window.app.project(), self.lfo).unwrap().1
    }

    fn row(&self, place: usize) -> &ModulationRow {
        &self.lfo().rows[place]
    }

    fn act(&mut self, action: Action) {
        let _ = crate::update::update(&mut self.window.app, msg(action));
    }

    fn field(&self, field: LfoField) -> ControlId {
        ControlId::field(View::Track, DraftKey::Lfo(self.lfo, field))
    }

    fn click(&mut self, control: ControlId) {
        self.window.rest();
        let at = self.window.bounds(control).center();
        self.window.click(at);
    }

    /// Click into a number box, type and press Return.
    fn type_in(&mut self, field: LfoField, text: &str) {
        self.click(self.field(field));
        self.window.type_text(text);
        self.window.key(Key::Named(Named::Enter));
    }

    /// On the bar of the row at `place`.
    fn bar(&mut self, place: usize) -> Point {
        let depth = self.field(LfoField::Depth(self.row(place).id));
        let depth = self.window.bounds(depth);
        Point::new(depth.x - 30.0, depth.center_y())
    }

    fn foot(&self) -> String {
        let app = &self.window.app;
        let (_, device) = app.project().device(self.lfo).unwrap();
        let on = crate::device_chain::shown_on(app, device);
        foot(app, self.lfo, self.lfo(), on)
    }

    fn travel(&self, place: usize, now: Option<f64>) -> Option<Travel> {
        let app = &self.window.app;
        travel(
            app,
            (self.track, self.lfo),
            self.lfo(),
            self.row(place),
            now,
        )
    }
}

// ---- its places

fn apart(places: &[Rectangle]) {
    for (at, place) in places.iter().enumerate() {
        for other in &places[at + 1..] {
            assert!(
                place.intersection(other).is_none(),
                "{place:?} on {other:?}"
            );
        }
    }
}

fn inside(places: &[Rectangle], size: Size) {
    let room = Rectangle::with_size(size);
    for place in places {
        assert!(place.is_within(&room), "{place:?} in {size:?}");
    }
}

#[test]
fn the_faces_places_are_the_designs_and_nothing_overlaps() {
    use layout::*;
    let [sync, phase, rate] = [SYNC, PHASE, RATE];
    let face = [
        WAVE, CHOOSER, sync[0], sync[1], phase[0], phase[1], rate[0], rate[1], HEADING, ROWS, FOOT,
    ];
    apart(&face);
    inside(&face, Size::new(FACE, HEIGHT));
    assert_eq!((FACE, HEIGHT), (370.0, 169.0));
    let at = |x, y, width, height| Rectangle::new(Point::new(x, y), Size::new(width, height));
    assert_eq!(WAVE, at(4.0, 4.0, 118.0, 38.0));
    assert_eq!(CHOOSER, at(4.0, 46.0, 118.0, 20.0));
    assert_eq!(sync, [at(4.0, 69.0, 57.0, 14.0), at(4.0, 85.0, 57.0, 20.0)]);
    assert_eq!(
        phase,
        [at(65.0, 69.0, 53.0, 14.0), at(65.0, 85.0, 53.0, 20.0)]
    );
    assert_eq!(
        rate,
        [at(4.0, 108.0, 118.0, 14.0), at(4.0, 124.0, 118.0, 20.0)]
    );
    assert_eq!(ROWS, at(126.0, 19.0, 240.0, 126.0));
    assert_eq!(FOOT.y, 149.0);
    // Five rows fit whole.
    assert!(SHOWN as f32 * PITCH - 3.0 <= ROWS.height);
}

#[test]
fn a_rows_parts_stay_apart_and_clear_of_the_scroll_bar() {
    // With no scroll bar, the bar and the Depth stand where the design has them.
    let row = layout::row(1);
    assert_eq!((row.name.x, row.name.width), (4.0, 80.0));
    assert_eq!((row.bar.x, row.bar.width), (88.0, 95.0));
    assert_eq!((row.depth.x, row.depth.width), (187.0, 53.0));
    for rows in [1, layout::SHOWN, layout::SHOWN + 1] {
        let clear = if rows > layout::SHOWN {
            crate::style::detail::SCROLLBAR_GUTTER
        } else {
            0.0
        };
        let row = layout::row(rows);
        let parts = [row.name, row.bar, row.depth];
        apart(&parts);
        inside(&parts, row.size);
        assert_eq!(row.size.width, layout::ROWS.width - clear);
    }
}

/// A set may have been saved with an LFO open, when it had an open part. It is as wide, and its title has the key to
/// the Mod tab where another device has its triangle.
#[test]
fn one_that_was_saved_open_is_the_same() {
    let mut moved = moved(1, 1);
    let depth = moved.field(LfoField::Depth(moved.row(0).id));
    let mut shown = Vec::new();
    for expanded in [false, true] {
        let device = moved.lfo;
        let open = ProjectEdit::SetDeviceExpanded { device, expanded };
        let app = &mut moved.window.app;
        app.engine.execute(Command::Edit(open)).unwrap();
        let (_, device) = app.project().device(moved.lfo).unwrap();
        let wide = crate::device_chain::face::width(device, &app.project().definitions);
        assert_eq!(wide, 370.0);
        let key = ControlId::action(View::Track, "device-mod", ControlOwner::Device(moved.lfo));
        shown.push((moved.window.bounds(depth), moved.window.bounds(key)));
    }
    assert_eq!(shown[0], shown[1]);
    // Nothing else opens it either, nor leaves a step to undo.
    let before = moved.window.app.engine.project_revision();
    crate::device_chain::press_fold(&mut moved.window.app, moved.lfo);
    assert_eq!(moved.window.app.engine.project_revision(), before);
}

// ---- what a hand does

#[test]
fn a_typed_depth_and_phase_land_and_stop_at_their_ends() {
    let mut moved = moved(1, 1);
    let row = moved.row(0).id;
    moved.type_in(LfoField::Depth(row), "0.5");
    assert_eq!(moved.row(0).depth, 0.5);
    moved.type_in(LfoField::Depth(row), "7");
    assert_eq!(moved.row(0).depth, 1.0, "as far as the control goes");
    moved.type_in(LfoField::Parameter(LfoParameter::Phase), "90");
    assert_eq!(moved.lfo().phase, 90.0);
    moved.window.undo();
    assert_eq!(moved.lfo().phase, 0.0);
    assert_eq!(moved.row(0).depth, 1.0);
}

#[test]
fn the_wave_and_its_rate_are_chosen_by_name() {
    let mut moved = moved(1, 1);
    let saw = LfoWave::ALL.iter().position(|w| *w == LfoWave::SawUp);
    let wave = LfoField::Parameter(LfoParameter::Wave);
    moved.act(Action::Set(moved.lfo, wave, saw.unwrap() as f64));
    assert_eq!(moved.lfo().wave, LfoWave::SawUp);
    let rate = LfoField::Parameter(LfoParameter::Rate);
    moved.act(Action::Set(moved.lfo, rate, 0.0));
    assert_eq!(moved.lfo().rate, LfoRate::ALL[0]);
}

#[test]
fn free_shows_its_rate_as_a_number_and_the_others_as_a_length() {
    let mut moved = moved(1, 1);
    let shows = |moved: &Moved, parameter| {
        let id = moved.field(LfoField::Parameter(parameter));
        let mut widget = crate::view::view(&moved.window.app);
        let found =
            crate::control_focus::test_registry::rectangles_in(&mut widget, moved.window.size());
        found.iter().any(|(found, _)| *found == id)
    };
    for sync in LfoSync::ALL {
        moved.act(Action::Sync(moved.lfo, sync));
        assert_eq!(moved.lfo().sync, sync);
        let free = sync == LfoSync::Free;
        assert_eq!(shows(&moved, LfoParameter::FreeRate), free, "{sync:?}");
        assert_eq!(shows(&moved, LfoParameter::Rate), !free, "{sync:?}");
    }
}

#[test]
fn a_rows_polarity_and_on_change_alone() {
    let mut moved = moved(2, 2);
    let row = moved.row(1).id;
    moved.act(Action::Set(moved.lfo, LfoField::Curve(row), 0.25));
    moved.act(Action::Polarity(moved.lfo, row, Polarity::OneWay));
    moved.act(Action::On(moved.lfo, row, false));
    let held = moved.row(1);
    assert_eq!(
        (held.polarity, held.curve, held.on),
        (Polarity::OneWay, 0.25, false)
    );
    assert!(moved.row(0).on);
    assert_eq!(moved.row(0).polarity, Polarity::Around);
}

#[test]
fn a_right_click_on_a_row_switches_it_off_and_on_or_removes_it() {
    let mut moved = moved(2, 2);
    let (first, second) = (moved.row(0).id, moved.row(1).id);
    let bar = moved.bar(0);
    for (choice, on) in [("Off", false), ("On", true)] {
        moved.window.choose_in_menu(bar, choice);
        assert_eq!((moved.row(0).on, moved.row(1).on), (on, true));
        assert!(
            moved.window.app.menu_target().is_none(),
            "the menu has shut"
        );
    }
    moved.window.choose_in_menu(bar, "Remove");
    assert_eq!(
        moved.lfo().rows.iter().map(|r| r.id).collect::<Vec<_>>(),
        [second]
    );
    moved.window.undo();
    assert_eq!(moved.row(0).id, first);
}

/// The row's settings are in the Mod tab: a click on its bar opens that, shut or on another view, held or not.
#[test]
fn a_click_on_a_rows_bar_selects_it_in_the_mod_tab() {
    use crate::sidebar::{ColumnView, modulation as tab, shows};
    let mut moved = moved(2, 2);
    let view = ControlId::field(
        View::Modulation,
        DraftKey::Lfo(moved.lfo, LfoField::Curve(2)),
    );
    moved.window.app.chrome.browser_open = false;
    let bar = moved.bar(1);
    moved.window.click(bar);
    let app = &moved.window.app;
    assert!(shows(app, ColumnView::Modulation));
    assert_eq!(tab::shown_modulator(app), Some(moved.lfo));
    assert_eq!(moved.row(1).id, 2);
    moved.window.rest();
    let curve = moved.window.bounds(view);
    assert!(curve.width > 0.0, "the second row's Curve is at hand");
    assert_eq!(moved.window.app.selection.devices, [moved.lfo]);
}

/// Lit, it says that a Command-click adds to this one.
#[test]
fn the_key_on_the_title_opens_the_mod_tab_and_is_lit_while_that_is_about_it() {
    use crate::sidebar::{ColumnView, modulation as tab, shows};
    let mut moved = moved(1, 1);
    let key = ControlId::action(View::Track, "device-mod", ControlOwner::Device(moved.lfo));
    let lit = |moved: &mut Moved| {
        moved.window.rest();
        let at = moved.window.bounds(key);
        let wide = moved.window.size().width as usize;
        let pixels = moved.window.pixels();
        let corner = (at.y as usize + 3) * wide + at.x as usize + 3;
        let ink = moved.window.app.theme.modulation.into_rgba8();
        pixels[corner * 4..corner * 4 + 4] == ink
    };
    moved.window.app.chrome.browser_open = false;
    assert!(!lit(&mut moved));
    moved.click(key);
    assert!(shows(&moved.window.app, ColumnView::Modulation));
    assert_eq!(tab::shown_modulator(&moved.window.app), Some(moved.lfo));
    assert!(lit(&mut moved));
    // Selected or not.
    moved.window.app.selection.devices.clear();
    assert!(lit(&mut moved));
    moved.window.app.sidebar.view = ColumnView::Browser;
    assert!(!lit(&mut moved), "the tab is away");
}

#[test]
fn a_click_on_a_name_goes_to_its_control() {
    let mut moved = moved(2, 2);
    let depth = moved.field(LfoField::Depth(moved.row(1).id));
    let depth = moved.window.bounds(depth);
    let row = layout::row(2);
    let name = Point::new(
        depth.x - row.depth.x + row.name.center_x(),
        depth.center_y(),
    );
    moved.window.click(name);
    let target = &moved.controls[1];
    let DeviceRef::Chain(surface) = target.parameter.device;
    let app = &moved.window.app;
    assert_eq!(app.selection.devices, [surface]);
    let entry = app.device_chain.entry.get(&surface);
    assert_eq!(entry, Some(&EntryKey(target.parameter.key.0.clone())));
}

#[test]
fn a_click_on_a_name_goes_to_another_track_too() {
    let mut moved = moved(1, 1);
    let other = another_track(&mut moved.window.app);
    let add = ProjectEdit::AddDevice {
        track: other,
        kind: NewDevice::Lfo,
        at: None,
    };
    let app = &mut moved.window.app;
    app.engine.execute(Command::Edit(add)).unwrap();
    let lfo = app.project().track(other).unwrap().devices[0].id;
    let row = ModulationEdit::AddRow(moved.controls[0].clone());
    app.engine.execute(edit(lfo, row)).unwrap();
    crate::browser::select_device(app, other, lfo);
    let row = lfo_of(app.project(), lfo).unwrap().1.rows[0].id;
    let _ = crate::update::update(app, msg(Action::Go(lfo, row)));
    let DeviceRef::Chain(surface) = moved.controls[0].parameter.device;
    assert_eq!(crate::device_chain::shown_track(app), Some(moved.track));
    assert_eq!(app.selection.devices, [surface]);
}

#[test]
fn a_depth_has_the_menu_of_a_parameter() {
    let mut moved = moved(1, 1);
    let depth = moved.field(LfoField::Depth(moved.row(0).id));
    let at = moved.window.bounds(depth).center();
    moved.window.click_with(at, mouse::Button::Right);
    let menu = moved.window.app.menu_target().expect("a menu is open");
    let entries = current_entries(&moved.window.app, menu);
    assert!(entries.iter().any(|entry| matches!(
        entry,
        Entry::Command {
            label: "Re-Enable Automation",
            ..
        }
    )));
}

// ---- what it reads out

#[test]
fn the_foot_line_says_what_stands_still_and_why() {
    let mut none = moved(1, 0);
    assert_eq!(none.foot(), "Select it, then add controls in the Mod tab");
    none.window.app.snapshot.playing = true;
    assert_eq!(none.foot(), "Select it, then add controls in the Mod tab");
    let mut moved = moved(3, 3);
    moved.window.app.snapshot.playing = false;
    assert_eq!(moved.foot(), "Stopped: holding");
    moved.window.app.snapshot.playing = true;
    assert_eq!(moved.foot(), "3 controls");
    let off = ProjectEdit::SetDevicesActive {
        devices: vec![moved.lfo],
        active: false,
    };
    moved.window.app.engine.execute(Command::Edit(off)).unwrap();
    assert_eq!(
        moved.foot(),
        "Off: controls stand where your hand left them"
    );
}

#[test]
fn a_row_that_cant_move_its_control_says_why_under_the_pointer() {
    let mut moved = moved(1, 1);
    let target = &moved.controls[0];
    let DeviceRef::Chain(surface) = target.parameter.device;
    let toggle = DefinitionEdit::SetFieldType {
        entry: EntryKey(target.parameter.key.0.clone()),
        field: target.field.clone(),
        value_type: FieldType::Bool,
    };
    let app = &mut moved.window.app;
    define(app, surface, toggle);
    assert!(stuck(moved.window.app.project(), moved.row(0)).is_some());
    moved.window.app.snapshot.playing = true;
    assert_eq!(moved.foot(), "1 control");
    let row = moved.row(0).id;
    moved.act(Action::Point(moved.lfo, row, true));
    assert_eq!(moved.foot(), "Moves only a slider, a dial or a number box");
    moved.act(Action::Point(moved.lfo, row, false));
    assert_eq!(moved.foot(), "1 control");
}

#[test]
fn a_name_leads_with_its_track_only_from_another() {
    let mut moved = moved(1, 1);
    let elsewhere = another_track(&mut moved.window.app);
    let project = moved.window.app.project();
    let own = named(project, moved.track, &moved.controls[0]);
    let other = named(project, elsewhere, &moved.controls[0]);
    let track = &project.track(moved.track).unwrap().name;
    assert_eq!(own.full, format!("Control Surface \u{b7} {}", own.short));
    assert_eq!(other.full, format!("{track} \u{b7} {}", own.full));
}

#[test]
fn the_band_reaches_as_far_as_the_depth_and_stops_at_the_ends() {
    let mut moved = moved(1, 1);
    let row = moved.row(0).id;
    moved.act(Action::Set(moved.lfo, LfoField::Depth(row), 0.25));
    let target = moved.controls[0].clone();
    let hand = |moved: &mut Moved, value: f64| {
        let set = ProjectEdit::SetParameter {
            target: target.parameter.clone(),
            values: vec![(target.field.clone(), value)],
        };
        moved.window.app.engine.execute(Command::Edit(set)).unwrap();
    };
    hand(&mut moved, 0.5);
    let travel = moved.travel(0, Some(0.6)).unwrap();
    let close = |got: f64, wanted: f64| assert!((got - wanted).abs() < 1e-6, "{got} {wanted}");
    close(travel.hand, 0.5);
    close(travel.band[0], 0.25);
    close(travel.band[1], 0.75);
    close(travel.now.unwrap(), 0.6);
    hand(&mut moved, 0.9);
    let travel = moved.travel(0, None).unwrap();
    close(travel.band[0], 0.65);
    close(travel.band[1], 1.0);
    // One way, only upwards; and a Depth below 0 turns it round.
    hand(&mut moved, 0.5);
    moved.act(Action::Polarity(moved.lfo, row, Polarity::OneWay));
    let travel = moved.travel(0, None).unwrap();
    close(travel.band[0], 0.5);
    close(travel.band[1], 0.75);
    moved.act(Action::Set(moved.lfo, LfoField::Depth(row), -0.25));
    let travel = moved.travel(0, None).unwrap();
    close(travel.band[0], 0.25);
    close(travel.band[1], 0.5);
}

/// The drawing of a wave is the wave the engine plays.
#[test]
fn the_drawn_wave_is_the_one_that_plays() {
    for wave in LfoWave::ALL {
        let line = display::outline(wave);
        assert_eq!((line[0].0, line[line.len() - 1].0), (0.0, 1.0), "{wave:?}");
        for turns in (0..100).map(|at| (f64::from(at) + 0.5) / 100.0) {
            let after = line.iter().position(|point| point.0 > turns).unwrap();
            let ([from, to], played) = ([line[after - 1], line[after]], wave.way(turns));
            let drawn = from.1 + (to.1 - from.1) * (turns - from.0) / (to.0 - from.0);
            assert!(
                (drawn - played).abs() < 0.01,
                "{wave:?} at {turns}: {drawn} {played}"
            );
        }
    }
}

/// The dot is drawn where the engine says the wave stands, and not at all where it says nothing.
#[test]
fn the_dot_follows_the_engines_place() {
    let mut moved = moved(1, 1);
    let depth = moved.field(LfoField::Depth(moved.row(0).id));
    let first = layout::row(1);
    let drawn = |moved: &mut Moved, place: Option<f64>| {
        moved.window.app.snapshot.waves = place
            .map(|place| WavePlace {
                device: moved.lfo,
                place,
            })
            .into_iter()
            .collect();
        moved.window.pixels()
    };
    let bounds = moved.window.bounds(depth);
    let face = Point::new(
        bounds.x - layout::ROWS.x - first.depth.x,
        bounds.y - layout::ROWS.y,
    );
    let none = drawn(&mut moved, None);
    let quarter = drawn(&mut moved, Some(0.25));
    let wide = moved.window.size().width as usize;
    let changed: Vec<Point> = (none.chunks(4).zip(quarter.chunks(4)).enumerate())
        .filter(|(_, (a, b))| a != b)
        .map(|(at, _)| Point::new((at % wide) as f32, (at / wide) as f32))
        .collect();
    assert!(!changed.is_empty());
    let way = moved.lfo().wave.way(0.25);
    let at = display::on_well(layout::WAVE.size(), (0.25, way));
    let at = Point::new(
        face.x + layout::WAVE.x + at.x,
        face.y + layout::WAVE.y + at.y,
    );
    for point in changed {
        assert!(point.distance(at) < 8.0, "{point:?} is not by {at:?}");
    }
}

#[test]
fn clip_is_offered_only_where_clips_are() {
    // A click on the third row of the list chooses on a track; Clip stays shut on Main.
    let (mut app, _) = device(NewDevice::Lfo);
    let main = app.project().main.id;
    let add = ProjectEdit::AddDevice {
        track: main,
        kind: NewDevice::Lfo,
        at: None,
    };
    app.engine.execute(Command::Edit(add)).unwrap();
    let lfo = app.project().main.devices[0].id;
    let holds = |app: &App, device| {
        let (track, _) = app.project().device(device).unwrap();
        track.capabilities().holds_clips
    };
    assert!(!holds(&app, lfo));
    crate::browser::select_device(&mut app, main, lfo);
    let before = lfo_of(app.project(), lfo).unwrap().1.sync;
    let mut window = Window::new(app).sized(Size::new(2400.0, 900.0));
    let id = ControlId::action(View::Main, "lfo-sync", ControlOwner::Device(lfo));
    let at = window.bounds(id).center();
    window.click(at);
    // The keyboard passes the shut row by.
    for _ in LfoSync::ALL {
        window.key(Key::Named(Named::ArrowUp));
    }
    window.key(Key::Named(Named::Enter));
    let after = lfo_of(window.app.project(), lfo).unwrap().1.sync;
    assert_ne!(after, LfoSync::Clip, "from {before:?}");
}

#[test]
fn what_the_line_shows_is_the_engines_own_value() {
    let mut moved = moved(1, 1);
    let place = |value: f64| ModulatedValues {
        fields: vec![moved.controls[0].clone()].into(),
        values: vec![value],
    };
    let [low, high] = [place(0.1), place(0.9)];
    moved.window.app.snapshot.modulated = low;
    let low = moved.window.pixels();
    moved.window.app.snapshot.modulated = high;
    assert_ne!(moved.window.pixels(), low);
}
