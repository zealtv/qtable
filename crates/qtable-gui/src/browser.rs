//! Built-in devices, the Receivers section, and one window-level drag from the Browser to a
//! track: a device kind adds that device, a receiver's node imports it as a Target.
use crate::control::device_layout::section_heading;
use crate::style::detail;
use crate::{app::App, focus::Focus, inspector_panel::Tab, messages::Message};
use iced::widget::{Space, column, container, mouse_area, scrollable, stack, text};
use iced::{Element, Length, Padding, Point, Rectangle, Size};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{DeviceCategory, DeviceId, NewDevice, Track, TrackId};
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

pub(crate) mod receivers;
mod region;
#[cfg(test)]
mod tests;

pub(crate) type Geometry = Rc<RefCell<HashMap<&'static str, Vec<(Rectangle, DropTarget)>>>>;

/// What a Browser row stands for: a built-in device kind, or a node of a receiver's namespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Item {
    Device(NewDevice),
    Node(receivers::NodeRef),
}

impl From<NewDevice> for Item {
    fn from(kind: NewDevice) -> Self {
        Item::Device(kind)
    }
}

impl Item {
    /// The category of device it adds: a node imports as a Target.
    fn category(&self) -> DeviceCategory {
        match self {
            Item::Device(kind) => kind.category(),
            Item::Node(_) => DeviceCategory::Target,
        }
    }
}

pub(crate) struct State {
    pub selected: Option<Item>,
    /// Sibling Receivers nodes chosen together with shift- or cmd-click, in document order, when
    /// there are two or more (`selected` is one of them): a drop places one Target per node.
    /// Empty while one row is chosen.
    pub(crate) nodes: Vec<receivers::NodeRef>,
    /// Where a shift-click's range of nodes starts: the last node clicked without shift.
    pub(crate) anchor: Option<receivers::NodeRef>,
    /// A plain press on one of `nodes`: it chooses that node alone if it ends without a drag.
    narrow: Option<receivers::NodeRef>,
    last_press: Option<(Item, Point, Instant)>,
    pub geometry: Geometry,
    /// The device the Track tab scrolls to.
    reveal: Option<(DeviceId, bool)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            selected: NewDevice::ALL.first().copied().map(Item::Device),
            nodes: Vec::new(),
            anchor: None,
            narrow: None,
            last_press: None,
            geometry: Default::default(),
            reveal: None,
        }
    }
}

pub(crate) struct Drag {
    pub item: Item,
    /// The sibling nodes dragged together, when there are two or more; empty otherwise.
    pub nodes: Vec<receivers::NodeRef>,
    origin: Point,
    pub cursor: Point,
    pub moved: bool,
    pub over: Option<DropTarget>,
    /// Why the drop under the pointer would be refused, in the words the drag shows.
    pub refused: Option<String>,
    /// Whether the pointer is over no drop zone at all (the Browser's own panel apart).
    outside: bool,
}

impl Drag {
    /// Whether the chain's edge scroll follows this drag: while it is held and not refused by a
    /// zone it is over. A pointer past every zone (in the chain's inset, say) still scrolls, so
    /// the chain can be reached.
    pub(crate) fn scrolls(&self) -> bool {
        self.moved && (self.refused.is_none() || self.outside)
    }

    fn new(item: Item, nodes: Vec<receivers::NodeRef>, at: Point) -> Self {
        Drag {
            item,
            nodes,
            origin: at,
            cursor: at,
            moved: false,
            over: None,
            refused: None,
            outside: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DropTarget {
    Column(TrackId),
    Chain {
        track: TrackId,
        before: Option<DeviceId>,
    },
    /// The blank area right of a region's last track: a drop zone only so the drag can say why
    /// nothing lands there.
    Empty,
}

impl DropTarget {
    /// The track a drop here lands on; None where there is none.
    pub(crate) fn track(self) -> Option<TrackId> {
        match self {
            DropTarget::Column(track) | DropTarget::Chain { track, .. } => Some(track),
            DropTarget::Empty => None,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    Press(Item),
    Load,
    Release,
    Cancel,
}

fn name(item: NewDevice) -> &'static str {
    item.name()
}
fn category(item: NewDevice) -> DeviceCategory {
    item.category()
}

/// What the Browser lists, top to bottom: the device kinds, then the Receivers rows shown.
fn rows(app: &App) -> Vec<Item> {
    listed()
        .into_iter()
        .map(Item::Device)
        .chain(app.receivers.rows().into_iter().map(Item::Node))
        .collect()
}

/// The Browser's list: `kinds` grouped by category in chain order (the order `DeviceCategory`
/// sorts in), each group keeping the order its kinds came in. One group per category present,
/// so a new kind in `NewDevice::ALL` brings its category's divider with it.
fn groups(
    kinds: impl IntoIterator<Item = (DeviceCategory, NewDevice)>,
) -> Vec<(DeviceCategory, Vec<NewDevice>)> {
    let mut groups: Vec<(DeviceCategory, Vec<NewDevice>)> = Vec::new();
    for (category, item) in kinds {
        match groups.iter_mut().find(|(known, _)| *known == category) {
            Some((_, items)) => items.push(item),
            None => groups.push((category, vec![item])),
        }
    }
    groups.sort_by_key(|(category, _)| *category);
    groups
}

/// The kinds in the order the list shows them, top to bottom.
fn listed() -> Vec<NewDevice> {
    groups(NewDevice::ALL.iter().map(|&item| (category(item), item)))
        .into_iter()
        .flat_map(|(_, items)| items)
        .collect()
}

pub(crate) fn view(app: &App) -> Element<'_, Message> {
    let theme = app.theme;
    let selected = app.browser.selected.clone();
    let sections = groups(NewDevice::ALL.iter().map(|&item| (category(item), item)))
        .into_iter()
        .enumerate()
        .map(|(index, (category, items))| {
            let item_rows = items.into_iter().map(|item| {
                let chosen = selected == Some(Item::Device(item));
                mouse_area(
                    container(text(format!("▣ {}", name(item))).size(detail::TEXT_SIZE))
                        .padding([2, 4])
                        .width(Length::Fill)
                        .height(20)
                        .style(move |_| iced::widget::container::Style {
                            background: chosen.then_some(theme.selection_background.into()),
                            text_color: Some(if chosen {
                                theme.control_on_foreground
                            } else {
                                theme.control_foreground
                            }),
                            ..Default::default()
                        }),
                )
                .on_press(Message::Browser(Action::Press(Item::Device(item))))
                .interaction(iced::mouse::Interaction::Pointer)
                .into()
            });
            let section = section_heading(theme, category.name(), column(item_rows));
            if index == 0 {
                section
            } else {
                column![Space::new().height(detail::DEVICE_HEADING_ROW), section].into()
            }
        })
        .chain(std::iter::once(
            column![
                Space::new().height(detail::DEVICE_HEADING_ROW),
                section_heading(theme, "Receivers", receivers::view(app))
            ]
            .into(),
        ));
    container(column![
        container(text("Browser").size(detail::HEADER_SIZE))
            .padding([2, 4])
            .height(20),
        // The Receivers rows carry words at their right edge: the bar keeps its own gutter.
        scrollable(container(column(sections)).padding([0, 4]))
            .direction(iced::widget::scrollable::Direction::Vertical(
                detail::scrollbar()
            ))
            .height(Length::Fill)
    ])
    .width(app.dividers.browser_width())
    .height(Length::Fill)
    .style(move |_| iced::widget::container::Style {
        background: Some(theme.surface_background.into()),
        text_color: Some(theme.control_foreground),
        border: crate::focus::border(app.focus == Focus::Browser),
        ..Default::default()
    })
    .into()
}

/// Act on the Browser's pointer and keys. The task is a drop's: an import that asks the receiver
/// again first (`receivers::FRESH`).
pub(crate) fn update(app: &mut App, action: Action) -> iced::Task<Message> {
    match action {
        Action::Press(item) => {
            let now = crate::gesture_clock::now();
            app.focus = Focus::Browser;
            app.control_focus.clear();
            app.close_overlay();
            app.browser.narrow = None;
            // Shift or cmd on a receiver's node chooses its siblings with it, and drags them all.
            let (shift, command) = (app.selection.shift_down, app.selection.command_down);
            if let Item::Node(node) = &item
                && (shift || command)
                && receivers::fleet::click(app, node, shift)
            {
                app.browser.last_press = None;
                let chosen = app.browser.selected.as_ref() == Some(&item);
                let nodes = app.browser.nodes.clone();
                app.device_drag = chosen.then(|| Drag::new(item, nodes, app.cursor));
                return iced::Task::none();
            }
            // A plain press on one of several chosen nodes drags them all; without a drag, it
            // chooses that one alone.
            let nodes = match &item {
                Item::Node(node) if app.browser.nodes.contains(node) => {
                    app.browser.narrow = Some(node.clone());
                    app.browser.nodes.clone()
                }
                _ => {
                    app.browser.nodes.clear();
                    app.browser.anchor = match &item {
                        Item::Node(node) => Some(node.clone()),
                        Item::Device(_) => None,
                    };
                    Vec::new()
                }
            };
            app.browser.selected = Some(item.clone());
            let double = app
                .browser
                .last_press
                .as_ref()
                .is_some_and(|(last, position, time)| {
                    *last == item
                        && position.distance(app.cursor) < 6.0
                        && now.saturating_duration_since(*time).as_millis() <= 300
                });
            app.browser.last_press = (!double).then(|| (item.clone(), app.cursor, now));
            if double {
                app.device_drag = None;
                // A receiver's row or container opens or closes; anything else loads.
                if let Item::Node(node) = &item
                    && let Some(task) = receivers::double_click(app, node)
                {
                    return task;
                }
                return load_selected(app);
            }
            app.device_drag = Some(Drag::new(item, nodes, app.cursor));
        }
        Action::Load => {
            app.device_drag = None;
            app.browser.last_press = None;
            return load_selected(app);
        }
        Action::Release => {
            let narrow = app.browser.narrow.take();
            if let Some(drag) = app.device_drag.take() {
                if drag.moved {
                    app.browser.last_press = None;
                    match hit(&app.browser.geometry, app.cursor) {
                        Some(target) => match drag_refusal(app, &drag, target) {
                            None => {
                                return if drag.nodes.is_empty() {
                                    load(app, &drag.item, target)
                                } else {
                                    receivers::fleet::import(app, &drag.nodes, target)
                                };
                            }
                            Some(refused) => app.status.show_error(refused),
                        },
                        None if !over_browser(app) => app.status.show_error(NOWHERE),
                        None => {}
                    }
                } else if let Some(node) = narrow {
                    app.browser.nodes.clear();
                    app.browser.anchor = Some(node);
                }
            }
        }
        Action::Cancel => {
            app.info.update(crate::info::Hover::Clear);
            app.device_drag = None;
            app.browser.last_press = None;
            app.browser.narrow = None;
        }
    }
    iced::Task::none()
}

/// Let go of a drag without dropping it: Escape, a commit elsewhere, a lost window.
pub(crate) fn cancel(app: &mut App) {
    let _ = update(app, Action::Cancel);
}

fn load_selected(app: &mut App) -> iced::Task<Message> {
    let Some(item) = app.browser.selected.clone() else {
        return iced::Task::none();
    };
    let track = app.selection.track().or(match app.selection.owner {
        Some(crate::selection::ColumnOwner::Track(id)) => Some(id),
        _ => None,
    });
    if let Some(track) = track {
        let nodes = app.browser.nodes.clone();
        if nodes.is_empty() {
            return load(app, &item, DropTarget::Column(track));
        }
        let target = DropTarget::Column(track);
        let refused =
            refusal(app, &item, target).or_else(|| receivers::fleet::refusal(app, &nodes, track));
        match refused {
            Some(refused) => app.status.show_error(refused),
            None => return receivers::fleet::import(app, &nodes, target),
        }
    } else {
        app.status.show(
            "Select a track to load a device",
            crate::status::Severity::Notice,
        );
    }
    iced::Task::none()
}

/// Load `item` at `target`: a device at once; a receiver's node by `receivers::import`, whose
/// task asks the receiver again when its tree is old.
fn load(app: &mut App, item: &Item, target: DropTarget) -> iced::Task<Message> {
    let kind = match item {
        Item::Device(kind) => *kind,
        Item::Node(node) => {
            if let Some(refused) = refusal(app, item, target) {
                app.status.show_error(refused);
                return iced::Task::none();
            }
            return receivers::import(app, node, target);
        }
    };
    let (track, before) = match target {
        DropTarget::Column(track) => (track, None),
        DropTarget::Chain { track, before } => (track, before),
        DropTarget::Empty => return iced::Task::none(),
    };
    let Some(model) = app.project().track(track) else {
        return iced::Task::none();
    };
    if !model.capabilities().device_chain {
        return iced::Task::none();
    }
    let old: Vec<_> = model.devices.iter().map(|d| d.id).collect();
    if !crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind,
            before,
        }),
    ) {
        return iced::Task::none();
    }
    let model = app.project().track(track).unwrap();
    let device = model
        .devices
        .iter()
        .find(|d| !old.contains(&d.id))
        .unwrap()
        .id;
    select_device(app, track, device);
    iced::Task::none()
}

/// Show `device` on `track`: select its track, open the Detail View there and scroll the chain to
/// it. Loading a device does this, and so does an import that places Targets.
pub(crate) fn select_device(app: &mut App, track: TrackId, device: DeviceId) {
    let Some(model) = app.project().track(track) else {
        return;
    };
    let owner = if model.capabilities().foldable {
        crate::selection::ColumnOwner::Group(track)
    } else {
        crate::selection::ColumnOwner::Track(track)
    };
    let tab = match model.capabilities().region {
        qtable_engine::model::Region::Tracks => Tab::Track,
        qtable_engine::model::Region::Outputs => Tab::Output,
        qtable_engine::model::Region::Main => Tab::Main,
    };
    app.selection.clip = None;
    app.selection.scene = None;
    app.selection.clear_cell();
    app.selection.owner = Some(owner);
    app.selection.anchor = Some(track);
    app.selection.tracks = vec![track];
    app.selection.inspector_tab = tab;
    app.chrome.detail_open = true;
    crate::device_chain::reconcile(app);
    app.selection.devices = vec![device];
    app.selection.device_anchor = Some(device);
    request_reveal(app, device);
    crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
    app.control_focus.clear();
}

/// A key the Browser takes: Some, with Return's task (an import that may ask the receiver
/// again), or None when the key is not the Browser's.
pub(crate) fn keyboard(
    app: &mut App,
    key: &iced::keyboard::Key,
    ignored: bool,
) -> Option<iced::Task<Message>> {
    use iced::keyboard::{Key, key::Named};
    if !ignored || app.focus != Focus::Browser || !app.chrome.browser_open {
        return None;
    }
    match key {
        Key::Named(Named::ArrowUp | Named::ArrowDown) => {
            step(app, matches!(key, Key::Named(Named::ArrowDown)));
            Some(iced::Task::none())
        }
        Key::Named(Named::Enter) => Some(update(app, Action::Load)),
        // On a receiver's container, Right opens it and Left closes it, as in Live's Browser.
        Key::Named(Named::ArrowRight | Named::ArrowLeft) => {
            let Some(Item::Node(node)) = app.browser.selected.clone() else {
                return None;
            };
            let open = matches!(key, Key::Named(Named::ArrowRight));
            match app.receivers.node(&node) {
                // A server's row shows or hides what it fetched; ▶ fetches it again.
                Some((_, namespace, found)) if found.address == namespace.root().address => {
                    app.receivers.show(node.server, open);
                }
                _ => app.receivers.expand(&node, Some(open)),
            }
            Some(iced::Task::none())
        }
        _ => None,
    }
}

/// Move the selection one row down or up the list, stopping at its ends; with nothing
/// selected, a step lands on the first row.
fn step(app: &mut App, down: bool) {
    let list = rows(app);
    let at = app
        .browser
        .selected
        .as_ref()
        .and_then(|item| list.iter().position(|listed| listed == item));
    let to = match at {
        None => 0,
        Some(at) if down => (at + 1).min(list.len() - 1),
        Some(at) => at.saturating_sub(1),
    };
    app.browser.selected = list.get(to).cloned();
    app.browser.nodes.clear();
    app.browser.anchor = match &app.browser.selected {
        Some(Item::Node(node)) => Some(node.clone()),
        _ => None,
    };
}

/// What a drop on the blank area right of the last track says.
const NO_TRACK: &str = "No track here: drop on a track";
/// What a drop outside every drop zone says (the Browser itself excepted: dropping back there
/// just lets go).
const NOWHERE: &str = "Drop on a track or its device chain";

/// Whether the pointer is over the Browser's panel, at the window's left, where letting go of a
/// drag just drops it.
fn over_browser(app: &App) -> bool {
    app.chrome.browser_open && app.cursor.x < app.dividers.browser_width()
}

/// Why `item` can't land on `target`, in the words the drag shows; None when it can.
fn refusal(app: &App, item: &Item, target: DropTarget) -> Option<String> {
    let Some(track) = target.track() else {
        return Some(NO_TRACK.to_owned());
    };
    let accepted = app
        .project()
        .track(track)
        .is_some_and(|track| track.capabilities().accepts_device(item.category()));
    if !accepted {
        return Some("Targets require a Track with clips".to_owned());
    }
    match item {
        Item::Node(node) if !receivers::importable(app, node) => Some(format!(
            "Nothing to import at {}",
            receivers::label(app, node)
        )),
        _ => None,
    }
}

/// Why what `drag` holds can't land on `target`: one item, or several nodes on as many tracks.
fn drag_refusal(app: &App, drag: &Drag, target: DropTarget) -> Option<String> {
    let Some(track) = target.track() else {
        return Some(match drag.nodes.len() {
            0 | 1 => NO_TRACK.to_owned(),
            n => format!("{n} nodes need {n} tracks: there is no track here"),
        });
    };
    refusal(app, &drag.item, target).or_else(|| {
        (!drag.nodes.is_empty())
            .then(|| receivers::fleet::refusal(app, &drag.nodes, track))
            .flatten()
    })
}

pub(crate) fn cursor(app: &mut App, cursor: Point) {
    let target = hit(&app.browser.geometry, cursor);
    let outside = target.is_none() && !over_browser(app);
    let refused = match target {
        Some(target) => app
            .device_drag
            .as_ref()
            .and_then(|drag| drag_refusal(app, drag, target)),
        None => outside.then(|| NOWHERE.to_owned()),
    };
    if let Some(drag) = &mut app.device_drag {
        drag.cursor = cursor;
        drag.moved |= cursor.distance(drag.origin) >= 4.0;
        drag.over = target.filter(|_| refused.is_none());
        // Nowhere to drop is said only once the pointer has really left the press.
        drag.refused = refused.filter(|_| drag.moved || target.is_some());
        drag.outside = target.is_none();
        if drag.moved {
            app.browser.last_press = None;
        }
    }
}
fn hit(geometry: &Geometry, cursor: Point) -> Option<DropTarget> {
    geometry
        .borrow()
        .values()
        .flatten()
        .find(|(bounds, _)| bounds.contains(cursor))
        .map(|(_, target)| *target)
}

pub(crate) fn columns<'a, M: 'a>(
    content: Element<'a, M>,
    key: &'static str,
    geometry: Option<Geometry>,
    columns: &[crate::grid::layout::Column],
    xs: &[f32],
    drag: Option<&'a Drag>,
) -> Element<'a, M> {
    let Some(geometry) = geometry else {
        return content;
    };
    let columns: Vec<_> = columns
        .iter()
        .zip(xs)
        .map(|(col, x)| {
            let crate::grid::layout::ColumnKey::Track(track) = col.key;
            (*x, col.width, track, col.title(*x))
        })
        .collect();
    region::region(
        content,
        key,
        geometry,
        move |size| {
            let mut zones: Vec<_> = columns
                .iter()
                .map(|&(x, width, track, title)| {
                    (
                        Rectangle::new(Point::new(x, 0.0), Size::new(width, size.height)),
                        DropTarget::Column(track),
                        title,
                    )
                })
                .collect();
            // Right of the last track: no drop lands, but the drag says why.
            let end = columns.last().map_or(0.0, |&(x, width, ..)| x + width);
            if end < size.width {
                zones.push((
                    Rectangle::new(
                        Point::new(end, 0.0),
                        Size::new(size.width - end, size.height),
                    ),
                    DropTarget::Empty,
                    Rectangle::new(Point::new(end, 0.0), Size::ZERO),
                ));
            }
            zones
        },
        drag,
        None,
    )
}

/// The right edge of a chain's last drop zone, in px: far past any chain, so only the region's
/// clipping to the viewport bounds it.
const UNBOUNDED: f32 = 1.0e6;

pub(crate) fn chain<'a>(
    app: &'a App,
    track: &'a Track,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    let item = app
        .device_drag
        .as_ref()
        .map_or(DeviceCategory::Target, |drag| drag.item.category());
    let definitions = &app.project().definitions;
    region::region(
        content,
        "chain",
        app.browser.geometry.clone(),
        move |size| {
            let mut boundaries = vec![0.0];
            let mut offset = 0.0;
            for device in &track.devices {
                let width = crate::device_chain::width(device, definitions);
                boundaries.push(offset + width / 2.0);
                offset += width + crate::style::detail::CHAIN_GAP;
            }
            // The last zone has no right edge of its own: the region clips it to the chain's
            // viewport, so it covers the whole empty area right of the last device, as in Live.
            boundaries.push(size.width.max(UNBOUNDED));
            (0..=track.devices.len())
                .filter_map(|index| {
                    let start = boundaries[index];
                    let end = boundaries[index + 1];
                    if end <= start {
                        return None;
                    }
                    let before = track.devices.get(index).map(|d| d.id);
                    let clamped = track.insert_index(item, before);
                    let before = track.devices.get(clamped).map(|d| d.id);
                    let x: f32 = track.devices[..clamped]
                        .iter()
                        .map(|d| {
                            crate::device_chain::width(d, definitions)
                                + crate::style::detail::CHAIN_GAP
                        })
                        .sum();
                    Some((
                        Rectangle::new(Point::new(start, 0.0), Size::new(end - start, size.height)),
                        DropTarget::Chain {
                            track: track.id,
                            before,
                        },
                        Rectangle::new(
                            Point::new((x - 2.0).clamp(0.0, (size.width - 2.0).max(0.0)), 0.0),
                            Size::new(2.0, size.height),
                        ),
                    ))
                })
                .collect()
        },
        app.device_drag.as_ref(),
        (!track.devices.is_empty()).then(|| app.device_chain.scroll_offset.clone()),
    )
}

pub(crate) fn ghost<'a>(app: &'a App, content: Element<'a, Message>) -> Element<'a, Message> {
    let Some(drag) = &app.device_drag else {
        return content;
    };
    if !drag.moved {
        return content;
    }
    let refused = drag.refused.is_some();
    let words = match (&drag.refused, &drag.item) {
        (Some(why), _) => why.clone(),
        (None, _) if !drag.nodes.is_empty() => receivers::fleet::label(app, &drag.nodes),
        (None, Item::Device(kind)) => name(*kind).to_owned(),
        (None, Item::Node(node)) => receivers::label(app, node),
    };
    let label = container(text(words).size(detail::TEXT_SIZE).color(if refused {
        app.theme.text_disabled
    } else {
        app.theme.control_foreground
    }))
    .padding([2, 6])
    .style(crate::style::tooltip);
    stack![
        content,
        container(label).padding(Padding {
            left: (drag.cursor.x + 12.0).max(0.0),
            top: (drag.cursor.y + 12.0).max(0.0),
            ..Padding::ZERO
        })
    ]
    .into()
}

/// Start a capture's ordinary press again after native activation has cancelled its drag;
/// this is a new gesture, so it must not be counted as the second half of a double click.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn capture_press(app: &mut App, item: NewDevice) {
    app.browser.last_press = None;
    // A device's press starts a drag and asks nothing of a receiver: no task.
    let _ = update(app, Action::Press(Item::Device(item)));
}

/// Unattended Browser capture; loading uses the same action as Return.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn capture(app: &mut App) {
    let Ok(mode) = std::env::var("QTABLE_CAPTURE_BROWSER") else {
        return;
    };
    app.chrome.browser_open = true;
    app.focus = Focus::Browser;
    if mode == "loaded" {
        // The capture loads a device: no task.
        let _ = update(app, Action::Load);
    }
}

/// Whether a capture's held drag has been let go: it holds nothing after.
#[cfg(any(test, feature = "dev-hooks"))]
static RELEASED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Hold illustrative cross-region feedback through native window activation for captures.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn hold_capture(app: &mut App) {
    let held = receivers::capture::held(app);
    let Some(mode) = std::env::var("QTABLE_CAPTURE_BROWSER")
        .ok()
        .or_else(|| held.is_some().then(|| "grid-drag".to_owned()))
    else {
        return;
    };
    let over = std::env::var("QTABLE_CAPTURE_DROP_OVER").unwrap_or_default();
    let key = match (mode.as_str(), over.as_str()) {
        ("grid-drag", "title") => "tracks-header",
        ("grid-drag", _) => "tracks",
        ("chain-drag", _) => "chain",
        _ => return,
    };
    // QTABLE_CAPTURE_DROP_OVER names where the drag is held: `second` (the default: the second
    // column), `last` (the last column), `title` (the last column's title, in the header), `blank` (the blank area right of the last track, in the grid)
    // or `<x>,<y>` (a point in window coordinates, over the transport bar, say, where nothing takes a drop). QTABLE_CAPTURE_DROP_RELEASE=1 lets go
    // there once (a few ticks in, at 250 ms each when idle, so the status line is up for the 8 s it
    // lives when the capture is taken), so the status bar shows what the drop said.
    let zones: Vec<(Rectangle, DropTarget)> = app
        .browser
        .geometry
        .borrow()
        .get(key)
        .cloned()
        .unwrap_or_default();
    let columns = zones
        .iter()
        .filter(|(_, target)| *target != DropTarget::Empty);
    let centre = |bounds: Rectangle| {
        Point::new(
            bounds.x + bounds.width / 2.0,
            bounds.y + 30.0_f32.min(bounds.height / 2.0),
        )
    };
    let at = match over.as_str() {
        "blank" => zones
            .iter()
            .find(|(_, target)| *target == DropTarget::Empty)
            .map(|(bounds, _)| centre(*bounds)),
        "last" | "title" => columns
            .clone()
            .next_back()
            .map(|(bounds, _)| centre(*bounds)),
        // A point in window coordinates, `x,y`: the transport bar, say, where nothing takes a drop.
        point if point.contains(',') => {
            let mut parts = point
                .split(',')
                .filter_map(|n| n.trim().parse::<f32>().ok());
            parts
                .next()
                .zip(parts.next())
                .map(|(x, y)| Point::new(x, y))
        }
        _ if mode == "grid-drag" => columns
            .clone()
            .nth(1)
            .or_else(|| columns.clone().next())
            .map(|(bounds, _)| centre(*bounds)),
        _ => zones.first().map(|(bounds, _)| centre(*bounds)),
    };
    let Some(at) = at else {
        return;
    };
    if RELEASED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    // A held node carries the nodes chosen with it, as a drag of identical siblings does.
    let nodes = if held.is_some() {
        app.browser.nodes.clone()
    } else {
        Vec::new()
    };
    let mut drag = Drag::new(
        held.unwrap_or(Item::Device(NewDevice::Target)),
        nodes,
        Point::ORIGIN,
    );
    drag.moved = true;
    app.device_drag = Some(drag);
    app.cursor = at;
    // The ordinary pointer move says where the drag is over and why it is refused.
    cursor(app, at);
    if std::env::var("QTABLE_CAPTURE_DROP_RELEASE").is_ok() && app.tick_count >= 3 {
        RELEASED.store(true, std::sync::atomic::Ordering::Relaxed);
        // The capture releases a refused drop (or a device): no task.
        let _ = update(app, Action::Release);
    }
}

pub(crate) fn request_reveal(app: &mut App, device: DeviceId) {
    app.browser.reveal = Some((device, false));
}

pub(crate) fn request_reveal_if_hidden(app: &mut App, device: DeviceId) {
    app.browser.reveal = Some((device, true));
}

pub(crate) fn reveal(app: &mut App) -> iced::Task<Message> {
    let Some((reveal, only_if_hidden)) = app.browser.reveal.take() else {
        return iced::Task::none();
    };
    let Some((track, device)) = app.project().device(reveal) else {
        return iced::Task::none();
    };
    let definitions = &app.project().definitions;
    let x = track
        .devices
        .iter()
        .take_while(|d| d.id != reveal)
        .map(|d| crate::device_chain::width(d, definitions) + crate::style::detail::CHAIN_GAP)
        .sum();
    let id = iced::widget::Id::new(crate::device_chain::SCROLL);
    if only_if_hidden {
        return iced::advanced::widget::operate(crate::control::viewport::reveal_horizontal(
            id,
            x,
            crate::device_chain::width(device, definitions),
        ));
    }
    iced::widget::operation::scroll_to(
        id,
        iced::widget::scrollable::AbsoluteOffset {
            x: Some(x),
            y: None,
        },
    )
}
