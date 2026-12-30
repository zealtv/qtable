//! The picker of a colour's lane: the app's own, set to the chosen point, or to the colour now where none
//! is. It stands beside the lane; where that is low its bar and chips do, and the bar opens it.
//!
//! A hand on it changes the chosen points' colours and never their times. The strip shows what it makes of
//! them until it lets go, and that is one edit.
use super::super::event_editor::{self, Action, ClipKey, PointTarget};
use crate::app::App;
use crate::control::colour::{
    Bar, CHIPS, Chipped, Chips, GAP, Part, Picked, Picker as Parted, STRIP,
};
use crate::control::colour_path::Course;
use crate::control::menu::{self, Anchor};
use crate::control::{ControlKind, Theme};
use crate::control_focus::{ControlFocus, ControlOwner, View};
use crate::drafts::{Control, ControlId, Controls};
use crate::info::Id;
use crate::inspector::Message;
use crate::overlay::Overlay;
use iced::widget::{Column, Space, column, container};
use iced::{Element, Rectangle, Size, Task};
use qtable_engine::model::{
    ArgumentRef, BeatTime, Breakpoint, JointControl, LaneNumbers, MAX_LANE_NUMBERS, PickedColour,
    Project, TrackId, colour_of, point_colour,
};
use std::ops::Range;
use std::rc::Rc;

/// The least height the picker stands in; under it its bar and chips do.
const LEAST: f32 = 100.0;
const BAR_GAP: f32 = 3.0;

/// The names of its parts, beside the lane and in the popup.
#[derive(Clone, Copy)]
struct Names {
    parts: [&'static str; 3],
    chips: &'static str,
    in_popup: bool,
}
const BESIDE: Names = Names {
    parts: ["lane-colour", "lane-brightness", "lane-alpha"],
    chips: "lane-chips",
    in_popup: false,
};
const IN_POPUP: Names = Names {
    parts: [
        "lane-popup-colour",
        "lane-popup-brightness",
        "lane-popup-alpha",
    ],
    chips: "lane-popup-chips",
    in_popup: true,
};
/// The name of the bar beside a low lane.
pub(crate) const BAR: &str = "lane-swatch";

/// What it was asked by a hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ask {
    Pick(Picked),
    Chip(Chipped),
}

/// What a hand on the picker makes of a lane's points, until it lets go.
#[derive(Clone, Debug)]
pub(crate) struct Picking {
    pub(crate) lane: PointTarget,
    pub(crate) points: Vec<Breakpoint>,
    /// How many places later the chosen ones stand in `points`.
    pub(crate) later: usize,
}

/// What the lane doesn't know that its picker needs.
#[derive(Clone, Debug, Default)]
pub(in crate::inspector) struct Desk {
    pub(in crate::inspector) palette: Vec<Option<PickedColour>>,
    /// The chip taken last, which the arrow keys go on from.
    pub(in crate::inspector) chip: usize,
    pub(in crate::inspector) focus: Option<ControlId>,
    pub(in crate::inspector) shift: bool,
}

/// The picker as it stands now.
#[derive(Clone)]
pub(super) struct Picker {
    pub(super) theme: Theme,
    pub(super) desk: Desk,
    pub(super) target: PointTarget,
    /// The chosen points, by their places in the lane; a hand has something to change while there are any.
    pub(super) chosen: Vec<usize>,
    pub(super) held: Vec<f64>,
    pub(super) course: Rc<Course>,
}

impl Picker {
    fn lane(&self) -> &LaneNumbers {
        &self.course.lane
    }

    fn colour(&self) -> PickedColour {
        let mut chosen = self.chosen.iter();
        let point = chosen.find_map(|index| self.course.points.get(*index));
        point.map_or_else(
            || {
                let number = |number| self.held.get(number).copied().unwrap_or_default();
                colour_of(std::array::from_fn::<_, MAX_LANE_NUMBERS, _>(number))
            },
            point_colour,
        )
    }

    fn control<K: ControlKind>(&self, name: &'static str, help: Id, kind: K) -> Control<K> {
        let owner = ControlOwner::ClipSlot(self.target.key.track, self.target.key.slot);
        Control::new(ControlId::action(View::Clip, name, owner), help, kind)
    }

    /// The controls, in this window's theme and with its focus.
    fn with<'a>(
        &self,
        build: impl FnOnce(&Controls<'_>) -> Element<'a, Message>,
    ) -> Element<'a, Message> {
        let mut focus = ControlFocus::default();
        if let Some(id) = self.desk.focus {
            focus.claim(id);
        }
        build(&Controls::new(self.theme, &focus).shift(self.desk.shift))
    }

    fn ask(&self) -> impl Fn(Ask) -> Message + 'static {
        let target = self.target.clone();
        move |ask| Message::Timeline(Action::Picker(target.clone(), ask))
    }

    fn part(&self, part: Part, names: Names, size: Size) -> Element<'static, Message> {
        let (at, help) = match part {
            Part::Field => (0, Id::LanePicker),
            Part::Brightness => (1, Id::SurfaceBrightness),
            Part::Alpha => (2, Id::SurfaceAlpha),
        };
        let kind = Parted {
            part,
            colour: self.colour(),
            clip: None,
            course: (part == Part::Field).then(|| self.course.clone()),
            in_popup: names.in_popup,
        };
        let (control, ask) = (self.control(names.parts[at], help, kind), self.ask());
        let live = !self.chosen.is_empty();
        let on_pick = move |picked| ask(Ask::Pick(picked));
        self.with(|controls| controls.colour_picker(control, size, live, Vec::new(), on_pick))
    }

    fn chips(&self, names: Names, size: Size) -> Element<'static, Message> {
        let lane = self.lane();
        // The chip that sends what the point does.
        let sends = |colour: PickedColour| lane.values_of(&colour.numbers());
        let now = sends(self.colour());
        let mut palette = self.desk.palette.iter();
        let kind = Chips {
            lit: palette.position(|chip| chip.is_some_and(|chip| sends(chip) == now)),
            palette: self.desk.palette.clone(),
            chosen: self.desk.chip,
            in_popup: names.in_popup,
        };
        let (control, ask) = (
            self.control(names.chips, Id::SurfaceChips, kind),
            self.ask(),
        );
        let live = !self.chosen.is_empty();
        let on_chip = move |chipped| ask(Ask::Chip(chipped));
        self.with(|controls| controls.colour_chips(control, size, live, Vec::new(), on_chip))
    }

    /// The field, and the strips under it with `gap` between; alpha's where it is sent.
    fn field(&self, names: Names, field: Size, strip: f32, gap: f32) -> Column<'static, Message> {
        let mut picker = column![self.part(Part::Field, names, field)].spacing(gap);
        for part in self.strips() {
            picker = picker.push(self.part(part, names, Size::new(field.width, strip)));
        }
        picker
    }

    fn strips(&self) -> impl Iterator<Item = Part> + use<> {
        let form = self.lane().colour.as_ref();
        let alpha = form.is_some_and(|form| form.sends_alpha());
        [Part::Brightness]
            .into_iter()
            .chain(alpha.then_some(Part::Alpha))
    }

    /// The picker as large as `size`, or its bar and chips where that is low.
    pub(super) fn view(&self, size: Size) -> Element<'static, Message> {
        let row = |height: f32| Size::new(size.width, height);
        if size.height < LEAST {
            let bar = self.bar(row(size.height - CHIPS - BAR_GAP));
            let chips = self.chips(BESIDE, row(CHIPS));
            return column![bar, chips].spacing(BAR_GAP).into();
        }
        let taken = self.strips().count() as f32 * (STRIP + GAP) + CHIPS + GAP;
        let field = self.field(BESIDE, row(size.height - taken), STRIP, GAP);
        field.push(self.chips(BESIDE, row(CHIPS))).into()
    }

    fn bar(&self, size: Size) -> Element<'static, Message> {
        let kind = Bar {
            colour: self.colour(),
            clip: None,
        };
        let bar = self.control(BAR, Id::LaneSwatch, kind);
        let open = Message::OpenLanePicker(self.target.clone(), bar.id);
        let open = (!self.chosen.is_empty()).then_some(open);
        self.with(|controls| controls.colour_bar(bar, size, Vec::new(), open))
    }
}

/// The chips of the colour on whose lane `target` is.
pub(in crate::inspector) fn palette(
    project: &Project,
    track: TrackId,
    target: &ArgumentRef,
) -> Vec<Option<PickedColour>> {
    let joint = project.track(track).and_then(|track| {
        let (_, parameter) = track.argument_parameter(&project.definitions, target)?;
        let fields = &parameter.fields;
        let position = fields.iter().position(|field| field.key == target.field)?;
        Some(JointControl::taking(fields, position)?.1.palette.clone())
    });
    joint.map_or_else(Vec::new, |palette| palette.to_vec())
}

/// The lane's points with what a hand asks done to the `chosen` ones: each number it changed of the first
/// of them is every one's.
fn changed(points: &[Breakpoint], chosen: &[usize], to: PickedColour) -> Option<Vec<Breakpoint>> {
    /// Under this a number came back from the picker as it went in.
    const SAME: f64 = 1e-9;
    let first = chosen.iter().find_map(|index| points.get(*index))?;
    let from = point_colour(first).numbers();
    let mut points = points.to_vec();
    for (number, (from, to)) in from.into_iter().zip(to.numbers()).enumerate() {
        if (from - to).abs() > SAME {
            for index in chosen {
                if let Some(point) = points.get_mut(*index) {
                    *point.number_mut(number) = to;
                }
            }
        }
    }
    Some(points)
}

/// `changed`, with a point that stands alone on an end of the time selection `range` split in two, as a drag
/// splits it: what is outside fades from and to the colour there was. Beside them, how many places later
/// the chosen ones stand.
fn split(
    old: &[Breakpoint],
    mut changed: Vec<Breakpoint>,
    chosen: &[usize],
    range: &Range<BeatTime>,
) -> (Vec<Breakpoint>, usize) {
    let alone = |time| {
        let at = chosen.iter().copied().find(|&i| old[i].time == time)?;
        let there = old.iter().filter(|point| point.time == time).count();
        (there == 1 && !old[at].numbers().eq(changed[at].numbers())).then_some(at)
    };
    // Nothing fades to the start of a clip.
    let start = alone(range.start).filter(|_| range.start > BeatTime(0));
    if let Some(end) = alone(range.end) {
        changed.insert(end + 1, old[end].clone());
    }
    if let Some(start) = start {
        changed.insert(start, old[start].clone().curved(0.0));
    }
    (changed, usize::from(start.is_some()))
}

/// What a hand asks of the picker on the lane `target`.
pub(in crate::inspector) fn ask(app: &mut App, target: PointTarget, ask: Ask) {
    let points = event_editor::points_of(app, target.key, &target.target);
    let Some(points) = points.map(<[Breakpoint]>::to_vec) else {
        return;
    };
    let chosen = event_editor::chosen_points(app, &target);
    let (colour, release) = match ask {
        Ask::Pick(Picked::Change(colour)) => (colour, false),
        Ask::Pick(Picked::Release(colour)) => (colour, true),
        Ask::Chip(Chipped::Take(place, release)) => {
            let palette = palette(app.project(), target.key.track, &target.target);
            let Some(mut colour) = palette.get(place).copied().flatten() else {
                return;
            };
            let project = app.project();
            let lane = project.track(target.key.track);
            let lane = lane.and_then(|t| t.lane_numbers(&project.definitions, &target.target).ok());
            let form = lane.and_then(|lane| lane.colour);
            if !form.is_some_and(|form| form.sends_alpha()) {
                colour.alpha = 1.0;
            }
            app.clip_view.editor.chip = place;
            (colour, release)
        }
        // A point has no default. The palette is the control's, and is kept there.
        Ask::Pick(Picked::Home) | Ask::Chip(Chipped::Fill(_) | Chipped::Menu(_)) => return,
    };
    let Some(changed) = changed(&points, &chosen, colour) else {
        return;
    };
    let lane = event_editor::lanes::Identity::Envelope(target.target.clone());
    let content = app.clip_view.editor.content.as_ref();
    let (points, later) = match content.filter(|s| s.key == target.key && s.whole_ends(&lane)) {
        Some(selection) => split(&points, changed, &chosen, &selection.range),
        None => (changed, 0),
    };
    if release {
        app.clip_view.editor.picking = None;
        event_editor::reshape(app, target, points);
    } else {
        app.clip_view.editor.picking = Some(Picking {
            lane: target,
            points,
            later,
        });
    }
}

/// The picker over a low lane's bar, with its place once that is known.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Open {
    key: ClipKey,
    target: ArgumentRef,
    bar: ControlId,
    under: Option<Rectangle>,
}

impl Open {
    /// The lane as it stands now: an edit from the popup makes it a new revision.
    fn lane(&self, app: &App) -> PointTarget {
        PointTarget {
            key: self.key,
            revision: app.project_revision(),
            target: self.target.clone(),
        }
    }
}

pub(crate) fn open(
    app: &mut App,
    target: PointTarget,
    bar: ControlId,
) -> Task<crate::messages::Message> {
    app.open_overlay(Overlay::LanePicker(Open {
        key: target.key,
        target: target.target,
        bar,
        under: None,
    }));
    crate::control_focus::bounds(bar)
        .map(|bounds| crate::messages::Message::Inspector(Message::LanePickerAt(bounds)))
}

/// Places the popup at its bar. One that is not on screen closes it.
pub(crate) fn anchor(app: &mut App, bounds: Option<Rectangle>) {
    let Some(Overlay::LanePicker(open)) = &mut app.overlay else {
        return;
    };
    if open.under.is_none() {
        open.under = bounds;
        if bounds.is_none() {
            app.close_overlay();
        }
    }
}

/// Whether the popup's lane is still shown, with a point chosen.
pub(crate) fn still_valid(app: &App, open: &Open) -> bool {
    let target = open.lane(app);
    !app.map_mode.on
        && event_editor::valid_point_target(app, &target)
        && !event_editor::chosen_points(app, &target).is_empty()
}

/// The popup has closed: its bar is the selected control again.
pub(crate) fn closed(app: &mut App, open: &Open) {
    app.control_focus.claim(open.bar);
}

/// The popup's measures, from its edge in.
pub(in crate::inspector) const WIDTH: f32 = 232.0;
pub(in crate::inspector) const INSET: f32 = 8.0;
pub(in crate::inspector) const FIELD: f32 = 108.0;
pub(in crate::inspector) const POPUP_STRIP: f32 = 12.0;
const POPUP_CHIPS: f32 = 18.0;
pub(in crate::inspector) const POPUP_GAP: f32 = 7.0;
/// Under its bar.
pub(in crate::inspector) const CLEAR: f32 = 4.0;

/// The popup: the picker larger. The point's figures are its fields, under the lane.
pub(crate) fn popup<'a>(
    app: &'a App,
    open: &Open,
) -> Option<Element<'a, crate::messages::Message>> {
    let under = open.under?;
    let open = open.clone();
    let anchor = Anchor::below(under, CLEAR);
    let close = crate::messages::Message::CloseOverlay;
    Some(menu::layer(anchor, close, move || {
        let Some(picker) = of(app, &open.lane(app)) else {
            return (Space::new().into(), Size::ZERO);
        };
        let frame = menu::panel_height(app.theme.pixels, 0.0);
        let across = WIDTH - frame - 2.0 * INSET;
        let strips = picker.strips().count() as f32 * (POPUP_GAP + POPUP_STRIP);
        let height = INSET + FIELD + strips + POPUP_GAP + POPUP_CHIPS + INSET;
        let field = Size::new(across, FIELD);
        let parts = (picker.field(IN_POPUP, field, POPUP_STRIP, POPUP_GAP))
            .push(picker.chips(IN_POPUP, Size::new(across, POPUP_CHIPS)));
        let parts = Element::from(parts).map(crate::messages::Message::Inspector);
        let content = container(parts).padding(INSET).height(height);
        let size = Size::new(WIDTH, height + frame);
        (menu::panel(content, WIDTH, &app.theme).into(), size)
    }))
}

/// The picker of the lane `target`, as the hand on it leaves its points.
fn of(app: &App, target: &PointTarget) -> Option<Picker> {
    let (project, editor) = (app.project(), &app.clip_view.editor);
    let ClipKey { track, slot, .. } = target.key;
    let picked = editor.picked(target);
    let later = editor.picking.as_ref().filter(|_| picked.is_some());
    let later = later.map_or(0, |picking| picking.later);
    let chosen = event_editor::chosen_points(app, target).into_iter();
    let points = picked.or_else(|| event_editor::points_of(app, target.key, &target.target))?;
    let owner = project.track(track)?;
    let clip = owner.slots.get(slot)?.clip.as_ref()?;
    let lane = owner
        .lane_numbers(&project.definitions, &target.target)
        .ok()?;
    let extent = crate::inspector::clip_markers::extent(clip, project.time_signature);
    Some(Picker {
        theme: app.theme,
        desk: Desk {
            palette: palette(project, track, &target.target),
            chip: editor.chip,
            focus: app.control_focus.current(),
            shift: app.selection.shift_down,
        },
        target: target.clone(),
        chosen: chosen.map(|index| index + later).collect(),
        held: Vec::new(),
        course: Rc::new(Course {
            lane,
            points: points.to_vec(),
            over: BeatTime(0)..extent,
        }),
    })
}

#[cfg(test)]
mod tests;
