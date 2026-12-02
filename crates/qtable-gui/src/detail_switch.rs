//! The Detail View's view switch: two thumbnails at the right of the status bar, Live's
//! placement, then the name of the track whose devices show. A click shows that view and
//! opens a closed Detail View; it never changes the selection.
//!
//! The view itself stays in `SelectionState::inspector_tab`, the field every selecting action
//! already sets, so those actions keep choosing the view as they did. The switch only moves
//! the tab between the two sides of the Detail View: the clip side (Clip, Scene) and the
//! device side (Track, Output, Main).
use std::cell::RefCell;
use std::rc::Rc;

use iced::widget::canvas::{self, Cache, Canvas, Frame, Geometry, Path, Program, Stroke};
use iced::widget::{container, row, text};
use iced::{Alignment, Color, Element, Length, Point, Rectangle, Renderer, Size, mouse};

use crate::app::App;
use crate::control::Theme;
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

/// The two sides of the Detail View the switch chooses between.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Clip,
    Devices,
}

/// Which side of the Detail View a tab belongs to.
pub(crate) fn view_of(tab: Tab) -> View {
    match tab {
        Tab::Clip | Tab::Scene => View::Clip,
        Tab::Track | Tab::Output | Tab::Main => View::Devices,
    }
}

/// An Output or Main holds no clips: with nothing else selected, the clip side has nothing to
/// show and its thumbnail stays inert.
fn clip_side_inert(app: &App) -> bool {
    let selection = &app.selection;
    selection.clip.is_none()
        && selection.scene.is_none()
        && matches!(selection.inspector_tab, Tab::Output | Tab::Main)
}

/// The tab that shows `view` for the current selection, or `None` when there is nothing to
/// switch to (the clip side of an Output or Main).
pub(crate) fn tab_for(app: &App, view: View) -> Option<Tab> {
    let selection = &app.selection;
    let tab = selection.inspector_tab;
    match view {
        View::Clip if clip_side_inert(app) => None,
        View::Clip => Some(if selection.scene.is_some() && selection.clip.is_none() {
            Tab::Scene
        } else {
            Tab::Clip
        }),
        // Already on the device side: keep that tab (an Output's, or Main's).
        View::Devices if view_of(tab) == View::Devices => Some(tab),
        // A scene sits in Main's column, so its chain is Main's, as the chain state falls back.
        View::Devices if selection.clip.is_none() && selection.scene.is_some() => Some(Tab::Main),
        // A clip's track, or the selected header's track.
        View::Devices => Some(Tab::Track),
    }
}

/// Show `view` and open the Detail View if it was closed. The selection stays as it is.
pub(crate) fn show(app: &mut App, view: View) {
    if let Some(tab) = tab_for(app, view) {
        app.selection.inspector_tab = tab;
        app.chrome.detail_open = true;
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
    /// The view showing now; `None` while the Detail View is closed, when neither is lit.
    pub lit: Option<View>,
    /// Whether the clip thumbnail answers a click.
    pub clip_active: bool,
}

pub(crate) fn slots(app: &App) -> Slots {
    let project = app.project();
    let selection = &app.selection;
    let inert = clip_side_inert(app);
    let stamp = (app.project_generation, app.project_revision());
    let clip = if let Some(chosen) = selection.clip {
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
        Some(track) if !track.devices.is_empty() => {
            DeviceFace::Chain(devices::blocks(&track.devices, &selection.devices))
        }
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
        lit: app
            .chrome
            .detail_open
            .then(|| view_of(selection.inspector_tab)),
        clip_active: !inert,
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

struct Cached<F> {
    cache: Cache,
    key: RefCell<Option<Key<F>>>,
}

impl<F> Default for Cached<F> {
    fn default() -> Self {
        Self {
            cache: Cache::new(),
            key: RefCell::new(None),
        }
    }
}

impl<F: Clone + PartialEq> Cached<F> {
    /// Drops the geometry when `key` differs from the one it was drawn for.
    /// Answers whether it did.
    fn refresh(&self, key: &Key<F>) -> bool {
        let mut held = self.key.borrow_mut();
        if held.as_ref() == Some(key) {
            return false;
        }
        *held = Some(key.clone());
        self.cache.clear();
        true
    }
}

/// One thumbnail: a well, its face, and a 1 px frame, orange while its view shows.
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
        let still = state.cache.draw(renderer, bounds.size(), |frame| {
            let size = frame.size();
            frame.fill_rectangle(Point::ORIGIN, size, self.theme.display_background);
            self.face.paint(frame, size, &self.theme);
            let edge = if self.lit {
                self.theme.chosen_default
            } else {
                self.theme.control_contrast_frame
            };
            frame.stroke(
                &Path::rectangle(
                    Point::new(0.5, 0.5),
                    Size::new(size.width - 1.0, size.height - 1.0),
                ),
                Stroke::default().with_color(edge).with_width(1.0),
            );
        });
        if !self.face.has_live() {
            return vec![still];
        }
        let mut live = Frame::new(renderer, bounds.size());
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
        Canvas::new(Thumbnail {
            face,
            lit,
            theme,
            on_press,
        })
        .width(Length::Fixed(size.width))
        .height(Length::Fixed(size.height)),
        help,
    )
}

/// The switch for the status bar: clip thumbnail, device thumbnail, then the track's name.
pub(crate) fn view<'a>(slots: &Slots, theme: Theme) -> Element<'a, Message> {
    let clip = thumbnail(
        slots.clip.clone(),
        CLIP_SIZE,
        slots.lit == Some(View::Clip),
        theme,
        slots
            .clip_active
            .then_some(Message::ShowDetailView(View::Clip)),
        crate::info::Id::ClipThumbnail,
    );
    let devices = thumbnail(
        slots.devices.clone(),
        DEVICE_SIZE,
        slots.lit == Some(View::Devices),
        theme,
        Some(Message::ShowDetailView(View::Devices)),
        crate::info::Id::DeviceThumbnail,
    );
    let name = container(
        text(slots.name.clone())
            .size(crate::style::detail::TEXT_SIZE)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .width(Length::Fixed(NAME_WIDTH))
    .height(Length::Fixed(20.0))
    .align_y(Alignment::Center)
    .clip(true);
    let name = crate::control::tooltip(
        name,
        slots.name.clone(),
        iced::widget::tooltip::Position::Top,
    );
    row![clip, devices, name]
        .spacing(4)
        .align_y(Alignment::Center)
        .into()
}

/// Capture-only (`QTABLE_CAPTURE_DETAIL_VIEW`, run after the other selection hooks): set up the
/// status bar's switch for a screenshot through the ordinary messages.
///   devices | clip: click that thumbnail; closed: close the Detail View;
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
mod tests;
