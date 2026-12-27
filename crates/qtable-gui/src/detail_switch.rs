//! The Detail View's two views, Clip View and Device View, and their switch: Live 12's triangle
//! toggles and selectors at the right of the status bar (manual 3.12; the accepted layout design
//! of 2026-12-16). Each toggle shows or hides its own view; with both on, Clip View sits above
//! Device View. A click on a selector shows that view alone, or, while both show, gives it the
//! keys. Neither ever changes the selection.
//!
//! The selection's side stays in `SelectionState::inspector_tab`, the field every selecting
//! action already sets, so with one view open a single click keeps choosing the side as it did:
//! the clip side (Clip, Scene) and the device side (Track, Output, Main). `chrome.both_views`
//! adds the other side; then a selection changes only what each view shows.
use std::rc::Rc;

use crate::control::pixels::{Canvas, Frame};
use iced::widget::canvas::{self, Geometry, Path, Program, Stroke};
use iced::widget::{container, text};
use iced::{Alignment, Color, Element, Length, Point, Rectangle, Renderer, Size, mouse};

use crate::app::App;
use crate::control::{Lit, Theme};
use crate::inspector_panel::Tab;
use crate::messages::Message;
use clip::ClipPicture;

/// Logical px, as the accepted design gives them.
pub(crate) const CLIP_SIZE: Size = Size::new(96.0, 18.0);
pub(crate) const DEVICE_SIZE: Size = Size::new(72.0, 18.0);
/// The track's name beside the thumbnails; longer names clip, and the tooltip gives them whole.
const NAME_WIDTH: f32 = 56.0;
const HATCH_PITCH: f32 = 4.0;
/// The clip's own colour along the top of its thumbnail.
const CLIP_EDGE: f32 = 2.0;

mod clip;
mod devices;
pub(crate) use clip::Memo;
pub(crate) use devices::Block;

/// The Detail View's two views.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Clip,
    Devices,
}

impl View {
    pub(crate) fn other(self) -> Self {
        match self {
            Self::Clip => Self::Devices,
            Self::Devices => Self::Clip,
        }
    }
}

/// Which side of the Detail View a tab belongs to.
pub(crate) fn view_of(tab: Tab) -> View {
    match tab {
        Tab::Clip | Tab::Scene => View::Clip,
        Tab::Track | Tab::Output | Tab::Main => View::Devices,
    }
}

/// Whether `view` is open: the Detail View is open, and the selection is on that side or both
/// views are on. A Device View that waits for room is still open (`shows` says what draws).
pub(crate) fn open(app: &App, view: View) -> bool {
    app.chrome.detail_open
        && (app.chrome.both_views || view_of(app.selection.inspector_tab) == view)
}

/// Both views are on, but the window can't hold both above the grid's minimum: Device View
/// waits, hidden whole, and comes back when there is room.
pub(crate) fn devices_wait(app: &App) -> bool {
    app.chrome.detail_open && app.chrome.both_views && app.dividers.devices_wait()
}

/// Whether `view` is on screen.
pub(crate) fn shows(app: &App, view: View) -> bool {
    open(app, view) && !(view == View::Devices && devices_wait(app))
}

/// The view the keys go to: the one showing, or while both show, the one last clicked or chosen.
pub(crate) fn focused(app: &App) -> View {
    match (shows(app, View::Clip), shows(app, View::Devices)) {
        (true, true) => app.chrome.focus_view,
        (true, false) => View::Clip,
        (false, true) => View::Devices,
        (false, false) => view_of(app.selection.inspector_tab),
    }
}

/// Whether `view` shows and takes the keys.
pub(crate) fn has_focus(app: &App, view: View) -> bool {
    shows(app, view) && focused(app) == view
}

/// A press inside `view`: the Detail View becomes the active region, with `view` taking the keys.
pub(crate) fn focus(app: &mut App, view: View) {
    app.focus = crate::focus::Focus::Detail;
    app.chrome.focus_view = view;
}

/// The clip Clip View shows: the selected clip, else, while no scene is selected, the last clip
/// selected if it is still where it was. A header click keeps it, as Live keeps its detail clip.
pub(crate) fn shown_clip(app: &App) -> Option<crate::grid::Selection> {
    let selection = &app.selection;
    selection.clip.or_else(|| {
        let (at, id) = selection
            .detail_clip
            .filter(|_| selection.scene.is_none())?;
        app.project()
            .clip(at.track, at.slot)
            .is_some_and(|clip| clip.id == id)
            .then_some(at)
    })
}

/// After every message: remember the selected clip for Clip View, and tell the dividers whether
/// Device View sits under Clip View.
pub(crate) fn reconcile(app: &mut App) {
    if let Some(at) = app.selection.clip
        && let Some(clip) = app.project().clip(at.track, at.slot)
    {
        app.selection.detail_clip = Some((at, clip.id));
    }
    let stacked = app.chrome.detail_open && app.chrome.both_views;
    app.dividers.stack(stacked);
}

/// Whether Clip View shows the clip editor: Clip View is on screen with a clip's tab.
pub(crate) fn clip_editor_shown(app: &App) -> bool {
    shows(app, View::Clip) && clip_tab(app) == Tab::Clip
}

/// The tab Clip View shows: the selection's while it is on the clip side, else the scene's
/// while a scene is selected, else the clip's (the last clip, or the empty state).
pub(crate) fn clip_tab(app: &App) -> Tab {
    let selection = &app.selection;
    match selection.inspector_tab {
        tab if view_of(tab) == View::Clip => tab,
        _ if selection.clip.is_none() && selection.scene.is_some() => Tab::Scene,
        _ => Tab::Clip,
    }
}

/// The tab Device View shows: the selection's while it is on the device side, else Main's for a
/// scene (it sits in Main's column), else the track of the clip, or of the selected header.
pub(crate) fn device_tab(app: &App) -> Tab {
    use qtable_engine::model::Region;
    let selection = &app.selection;
    match selection.inspector_tab {
        tab if view_of(tab) == View::Devices => tab,
        _ if selection.clip.is_some() => Tab::Track,
        _ if selection.scene.is_some() => Tab::Main,
        // Clip View opened by its toggle with a header selected: that header's own tab.
        _ => match selection.owner.and_then(|owner| {
            let (crate::selection::ColumnOwner::Track(id)
            | crate::selection::ColumnOwner::Group(id)) = owner;
            app.project().track_capabilities(id)
        }) {
            Some(caps) if caps.region == Region::Outputs => Tab::Output,
            Some(caps) if caps.region == Region::Main => Tab::Main,
            _ => Tab::Track,
        },
    }
}

/// The tab that shows `view` on its side.
fn side_tab(app: &App, view: View) -> Tab {
    match view {
        View::Clip => clip_tab(app),
        View::Devices => device_tab(app),
    }
}

/// An Output or Main holds no clips: with no clip or scene to show, the clip side has nothing
/// and its thumbnail stays inert.
fn clip_side_inert(app: &App) -> bool {
    let selection = &app.selection;
    shown_clip(app).is_none()
        && selection.scene.is_none()
        && matches!(selection.inspector_tab, Tab::Output | Tab::Main)
}

/// The tab that shows `view` for the current selection, or `None` when there is nothing to
/// switch to (the clip side of an Output or Main).
pub(crate) fn tab_for(app: &App, view: View) -> Option<Tab> {
    match view {
        View::Clip if clip_side_inert(app) => None,
        view => Some(side_tab(app, view)),
    }
}

/// Show `view` alone on `tab`.
fn show_alone(app: &mut App, view: View, tab: Tab) {
    app.selection.inspector_tab = tab;
    app.chrome.detail_open = true;
    app.chrome.both_views = false;
    app.chrome.focus_view = view;
}

/// A selector's click. On a view that doesn't show: show it alone, opening a closed Detail View.
/// On one that shows beside the other: give it the keys. The selection stays as it is.
pub(crate) fn show(app: &mut App, view: View) {
    if shows(app, view) && shows(app, view.other()) {
        focus(app, view);
    } else if let Some(tab) = tab_for(app, view) {
        show_alone(app, view, tab);
    }
}

/// A triangle toggle (⌘⌥3, ⌘⌥4): show or hide `view` and never the other. Opening it beside
/// the other stacks them, Clip above Device; closing the last one closes the Detail View.
pub(crate) fn toggle(app: &mut App, view: View) {
    let other = view.other();
    match (open(app, view), open(app, other)) {
        (true, true) => {
            app.chrome.both_views = false;
            if view_of(app.selection.inspector_tab) == view {
                app.selection.inspector_tab = side_tab(app, other);
            }
            app.chrome.focus_view = other;
        }
        (true, false) => app.chrome.detail_open = false,
        (false, true) => {
            app.chrome.both_views = true;
            app.chrome.focus_view = view;
        }
        (false, false) => show_alone(app, view, side_tab(app, view)),
    }
}

/// Shift+Tab, Live's Toggle Clip/Device View: with one view showing, show the other alone; with
/// both, move the keys to the other; with none, show the selection's side.
pub(crate) fn switch(app: &mut App) {
    match (shows(app, View::Clip), shows(app, View::Devices)) {
        (true, true) => focus(app, focused(app).other()),
        (true, false) => show_alone(app, View::Devices, side_tab(app, View::Devices)),
        (false, true) => show_alone(app, View::Clip, side_tab(app, View::Clip)),
        (false, false) => {
            let view = view_of(app.selection.inspector_tab);
            show_alone(app, view, side_tab(app, view));
        }
    }
}

/// A drawing's data with the number of the build that made it. Two drawings are equal when
/// they are the same build, so comparing faces on every frame never walks the data.
#[derive(Debug)]
pub(crate) struct Drawing<T> {
    id: u64,
    pub data: T,
}

impl<T> Drawing<T> {
    fn new(id: u64, data: T) -> Self {
        Self { id, data }
    }
}

impl<T> PartialEq for Drawing<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// What the clip thumbnail draws.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ClipFace {
    /// No clip: a header was clicked, or the slot is empty. A bare well with bar lines.
    Well,
    /// A clip: its colour, its picture, and the playhead's place (0 to 1) while it plays.
    Clip {
        colour: Color,
        picture: Rc<Drawing<ClipPicture>>,
        playhead: Option<f32>,
    },
    /// A scene: its row of clips.
    Scene(Rc<Drawing<Vec<Option<Color>>>>),
    /// An Output or Main holds no clips: hatched and inert.
    Hatched,
}

/// What the device thumbnail draws.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DeviceFace {
    /// No chain, or a chain without devices: a dashed outline.
    Empty,
    /// A chain, one block per device.
    Chain(Vec<Block>),
}

/// Everything the status bar's switch shows, read from the app in one place.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Slots {
    pub clip: ClipFace,
    pub devices: DeviceFace,
    /// The name of the track whose chain the device thumbnail shows; empty with none.
    pub name: String,
    /// Each view's toggle: `On` while it shows (its selector outlined too), `Partial` while it
    /// waits for room, `Off` while closed.
    pub clip_toggle: Lit,
    pub devices_toggle: Lit,
    /// Whether the clip thumbnail answers a click.
    pub clip_active: bool,
}

pub(crate) fn slots(app: &App) -> Slots {
    let project = app.project();
    let selection = &app.selection;
    let inert = clip_side_inert(app);
    let stamp = (app.project_generation, app.project_revision());
    let clip = if let Some(chosen) = shown_clip(app) {
        project
            .clip(chosen.track, chosen.slot)
            .map_or(ClipFace::Well, |clip| {
                let picture =
                    app.detail_switch
                        .clip(stamp, project, chosen.track, chosen.slot, clip);
                // The scheduler publishes content positions only while the clip plays.
                let playhead = app
                    .snapshot
                    .clip_positions
                    .iter()
                    .find(|p| p.track == chosen.track && p.clip == clip.id)
                    .and_then(|p| picture.data.playhead(p.position));
                ClipFace::Clip {
                    colour: crate::outputs::to_colour(clip.colour),
                    picture,
                    playhead,
                }
            })
    } else if let Some(scene) = selection.scene {
        ClipFace::Scene(app.detail_switch.scene(stamp, project, scene))
    } else if inert {
        ClipFace::Hatched
    } else {
        ClipFace::Well
    };
    let track = crate::device_chain::chain_track(app).and_then(|id| project.track(id));
    let devices = match track {
        Some(track) if !track.devices.is_empty() => DeviceFace::Chain(devices::blocks(
            &track.devices,
            &project.definitions,
            &selection.devices,
            |device| crate::device_chain::shown_on(app, device),
        )),
        _ => DeviceFace::Empty,
    };
    Slots {
        clip,
        devices,
        // Main carries no name of its own; its column and title call it Main.
        name: track.map_or_else(String::new, |track| {
            if track.id == project.main.id {
                "Main".to_owned()
            } else {
                track.name.clone()
            }
        }),
        clip_toggle: toggle_light(app, View::Clip),
        devices_toggle: toggle_light(app, View::Devices),
        clip_active: !inert,
    }
}

fn toggle_light(app: &App, view: View) -> Lit {
    if shows(app, view) {
        Lit::On
    } else if open(app, view) {
        Lit::Partial
    } else {
        Lit::Off
    }
}

/// A face the canvas can paint inside its well.
trait Paint {
    /// Everything that changes only when what the thumbnail shows changes. Cached.
    fn paint(&self, frame: &mut Frame, size: Size, theme: &Theme);

    /// The part that moves while the thumbnail's subject plays, drawn over the cached drawing
    /// afresh each time it redraws. Most faces have none.
    fn paint_live(&self, _: &mut Frame, _: Size, _: &Theme) {}

    /// Whether `paint_live` draws anything.
    fn has_live(&self) -> bool {
        false
    }

    /// The face without its live part: what the cached drawing was made from.
    fn stable(&self) -> Self;
}

impl Paint for ClipFace {
    fn stable(&self) -> Self {
        match self {
            Self::Clip {
                colour, picture, ..
            } => Self::Clip {
                colour: *colour,
                picture: picture.clone(),
                playhead: None,
            },
            other => other.clone(),
        }
    }

    fn has_live(&self) -> bool {
        matches!(
            self,
            Self::Clip {
                playhead: Some(_),
                ..
            }
        )
    }

    fn paint_live(&self, frame: &mut Frame, _: Size, theme: &Theme) {
        if let Self::Clip {
            playhead: Some(place),
            ..
        } = self
        {
            clip::paint_playhead(frame, *place, theme);
        }
    }

    fn paint(&self, frame: &mut Frame, size: Size, theme: &Theme) {
        match self {
            Self::Well => clip::paint_well(frame, theme),
            Self::Clip {
                colour, picture, ..
            } => picture.data.paint(frame, *colour, theme),
            Self::Scene(tiles) => clip::paint_scene(frame, &tiles.data, theme),
            Self::Hatched => {
                let stroke = Stroke::default()
                    .with_color(theme.surface_highlight)
                    .with_width(1.0);
                let mut x = -size.height;
                while x < size.width {
                    frame.stroke(
                        &Path::line(Point::new(x, size.height), Point::new(x + size.height, 0.0)),
                        stroke,
                    );
                    x += HATCH_PITCH;
                }
            }
        }
    }
}

impl Paint for DeviceFace {
    fn stable(&self) -> Self {
        self.clone()
    }

    fn paint(&self, frame: &mut Frame, _: Size, theme: &Theme) {
        match self {
            Self::Empty => devices::paint_empty(frame, theme),
            Self::Chain(blocks) => devices::paint_chain(frame, blocks, theme),
        }
    }
}

/// What a thumbnail's cached drawing was made from. The geometry is rebuilt only when this
/// changes, so an idle window repaints nothing here.
type Key<F> = (F, bool, Theme);

/// The cached drawing of one thumbnail and what it was made from.
type Cached<F> = crate::control::cached::Cached<Key<F>>;

/// One selector: a well, its face, and a 1 px light outline while its view shows.
struct Thumbnail<F> {
    face: F,
    lit: bool,
    theme: Theme,
    on_press: Option<Message>,
}

impl<F: Paint + Clone + PartialEq + 'static> Program<Message> for Thumbnail<F> {
    type State = Cached<F>;

    fn update(
        &self,
        _: &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let on_press = self.on_press.clone()?;
        match event {
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(bounds) =>
            {
                Some(canvas::Action::publish(on_press).and_capture())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        state.refresh(&(self.face.stable(), self.lit, self.theme));
        let still = state
            .cache
            .draw(renderer, self.theme.pixels, bounds.size(), |frame| {
                let size = frame.size();
                // The selector's right end is the pair's outer end, rounded as Live's (measured
                // 2026-12-16); its left edge joins the toggle square.
                let corner = crate::style::detail::CORNER_DEVICE;
                let whole = Rectangle::with_size(size);
                let well = iced::border::Radius::default()
                    .top_right(corner)
                    .bottom_right(corner);
                frame.fill_rounded(whole, well, self.theme.display_background);
                self.face.paint(frame, size, &self.theme);
                // A light outline marks the view showing, as in Live; the orange is the toggle's.
                let edge = (self.lit).then_some(self.theme.control_selection_frame);
                if let Some(edge) = edge.or(self.theme.mark()) {
                    let round = iced::border::Radius::default()
                        .top_right(corner - 0.5)
                        .bottom_right(corner - 0.5);
                    frame.outline_rounded(whole.shrink(0.5), round, edge, 1.0);
                }
            });
        if !self.face.has_live() {
            return vec![still];
        }
        let mut live = Frame::new(renderer, self.theme.pixels, bounds.size());
        self.face.paint_live(&mut live, bounds.size(), &self.theme);
        vec![still, live.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if self.on_press.is_some() && cursor.is_over(bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

fn thumbnail<'a, F: Paint + Clone + PartialEq + 'static>(
    face: F,
    size: Size,
    lit: bool,
    theme: Theme,
    on_press: Option<Message>,
    help: crate::info::Id,
) -> Element<'a, Message> {
    crate::info::help(
        Canvas::new(
            theme.pixels,
            Thumbnail {
                face,
                lit,
                theme,
                on_press,
            },
        )
        .width(Length::Fixed(size.width))
        .height(Length::Fixed(size.height)),
        help,
    )
}

/// One view's triangle toggle, from the control layer.
fn view_toggle<'a>(
    controls: crate::drafts::Controls<'a>,
    view: View,
    light: Lit,
) -> Element<'a, Message> {
    use crate::control_focus::{ControlOwner, View as Surface};
    use crate::drafts::{Control, ControlId};
    let (name, help) = match view {
        View::Clip => ("clip-view-toggle", crate::info::Id::ClipViewToggle),
        View::Devices => ("device-view-toggle", crate::info::Id::DeviceViewToggle),
    };
    let toggle = controls.canvas(
        Control::new(
            ControlId::action(Surface::StatusBar, name, ControlOwner::Song),
            help,
            crate::control::ViewToggle {
                open: light != Lit::Off,
            },
        )
        .lit_as(light),
        Some(Message::ToggleRegion(crate::chrome::Region::View(view))),
    );
    let hint = match view {
        View::Clip => "Clip View (⌘⌥3)",
        View::Devices => "Device View (⌘⌥4)",
    };
    crate::control::tooltip(
        &controls.theme(),
        toggle,
        hint,
        iced::widget::tooltip::Position::Top,
    )
}

/// The switch's parts, in the status bar's order (`status::view` places them).
pub(crate) struct Parts<'a> {
    pub clip_toggle: Element<'a, Message>,
    pub clip: Element<'a, Message>,
    pub devices_toggle: Element<'a, Message>,
    /// The track's name: the one part that leaves a narrow status bar.
    pub name: Element<'a, Message>,
    pub devices: Element<'a, Message>,
}

/// The switch for the status bar, as Live lays it out: the Clip View toggle and selector, a small
/// gap (`VIEW_PAIR_GAP`), then the Device View toggle, the track's name and the device selector.
pub(crate) fn parts<'a>(
    slots: &Slots,
    theme: Theme,
    controls: crate::drafts::Controls<'a>,
) -> Parts<'a> {
    let clip = thumbnail(
        slots.clip.clone(),
        CLIP_SIZE,
        slots.clip_toggle == Lit::On,
        theme,
        slots
            .clip_active
            .then_some(Message::ShowDetailView(View::Clip)),
        crate::info::Id::ClipThumbnail,
    );
    let devices = thumbnail(
        slots.devices.clone(),
        DEVICE_SIZE,
        slots.devices_toggle == Lit::On,
        theme,
        Some(Message::ShowDetailView(View::Devices)),
        crate::info::Id::DeviceThumbnail,
    );
    let well = move |_: &iced::Theme| container::Style {
        background: Some(theme.field_background.into()),
        ..Default::default()
    };
    let name = container(
        text(slots.name.clone())
            .size(crate::style::detail::TEXT_SIZE)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .width(Length::Fixed(NAME_WIDTH))
    .height(Length::Fixed(CLIP_SIZE.height))
    .padding([0, 4])
    .align_y(Alignment::Center)
    .style(well)
    .clip(true);
    let name = crate::control::tooltip(
        &theme,
        name,
        slots.name.clone(),
        iced::widget::tooltip::Position::Top,
    );
    Parts {
        clip_toggle: view_toggle(controls, View::Clip, slots.clip_toggle),
        clip,
        devices_toggle: view_toggle(controls, View::Devices, slots.devices_toggle),
        name,
        devices,
    }
}

#[cfg(any(test, feature = "dev-hooks"))]
fn toggle_message(view: View) -> Message {
    Message::ToggleRegion(crate::chrome::Region::View(view))
}

/// Capture-only (`QTABLE_CAPTURE_DETAIL_VIEW`, run after the other selection hooks): set up the
/// status bar's switch for a screenshot through the ordinary messages.
///   devices | clip: click that thumbnail; closed: close the Detail View;
///   both: switch on whichever toggle is off, so Clip View sits above Device View;
///   both-header: both, then select the first clip track's header (Clip View keeps the clip);
///   clip-only | devices-only: that view's toggle on, the other's off;
///   empty-slot: select the first empty slot of the first track with a clip;
///   blank-header: select that track's header, then click the clip thumbnail;
///   no-devices: add a track without devices and select its header;
///   device-selected: select the first device of the chain shown;
///   device-off: switch the last device of the chain shown off.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn capture(app: &mut App, scenario: &str) {
    use crate::{grid, update::update};
    let first = app
        .project()
        .tracks
        .iter()
        .find(|track| track.slots.iter().any(|slot| slot.clip.is_some()))
        .map(|track| {
            let empty = track.slots.iter().position(|slot| slot.clip.is_none());
            (track.id, empty.unwrap_or(0))
        });
    let send = |app: &mut App, message: Message| {
        let _ = update(app, message);
    };
    match (scenario, first) {
        ("devices", _) => send(app, Message::ShowDetailView(View::Devices)),
        ("clip", _) => send(app, Message::ShowDetailView(View::Clip)),
        ("closed", _) => app.chrome.detail_open = false,
        // Through the toggles, as a click on each would.
        ("both" | "both-header", _) => {
            for view in [View::Clip, View::Devices] {
                if !open(app, view) {
                    send(app, toggle_message(view));
                }
            }
            if scenario == "both-header"
                && let Some((track, _)) = first
            {
                send(app, Message::Grid(grid::Action::SelectTrack(track, false)));
            }
        }
        ("clip-only" | "devices-only", _) => {
            let keep = if scenario == "clip-only" {
                View::Clip
            } else {
                View::Devices
            };
            if !open(app, keep) {
                send(app, toggle_message(keep));
            }
            if open(app, keep.other()) {
                send(app, toggle_message(keep.other()));
            }
        }
        ("empty-slot", Some((track, empty))) => {
            send(app, Message::Grid(grid::Action::Select(track, empty)))
        }
        ("blank-header", Some((track, _))) => {
            send(app, Message::Grid(grid::Action::SelectTrack(track, false)));
            send(app, Message::ShowDetailView(View::Clip));
        }
        ("device-selected" | "device-off", _) => {
            let devices = crate::device_chain::chain_track(app)
                .and_then(|id| app.project().track(id))
                .map(|track| track.devices.iter().map(|d| d.id).collect::<Vec<_>>())
                .unwrap_or_default();
            let action = if scenario == "device-selected" {
                devices
                    .first()
                    .map(|d| crate::device_chain::Action::Select(*d))
            } else {
                devices
                    .last()
                    .map(|d| crate::device_chain::Action::Toggle(*d))
            };
            if let Some(action) = action {
                send(app, Message::Device(action));
            }
        }
        ("no-devices", _) => {
            let edit = qtable_engine::edit::ProjectEdit::AddTrack {
                name: "Spare".into(),
            };
            crate::edit_actions::run_edit(app, qtable_engine::engine::Command::Edit(edit));
            if let Some(track) = app.project().tracks.last().map(|track| track.id) {
                send(app, Message::Grid(grid::Action::SelectTrack(track, false)));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod stack_tests;
#[cfg(test)]
mod tests;
