//! Built-in devices with their presets, the scripts, the Receivers section, and one window-level drag from the
//! Browser to the grid or a device chain: a device kind adds that device, a preset loads a copy of its own,
//! a script goes in a clip or makes one, a receiver's node imports it as a Surface, and an app that only takes OSC gets an Output. What each place
//! means for each is `landing`'s to say.
use crate::control::device_layout::section_heading;
use crate::sidebar::{self, ColumnView};
use crate::style::detail;
use crate::{app::App, focus::Focus, inspector_panel::Tab, messages::Message};
use iced::widget::{Space, column, container, scrollable, stack, text};
use iced::{Element, Length, Padding, Point, Rectangle, Size};
use qtable_engine::edit::{NewTrackLoad, ProjectEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{DeviceId, DeviceKind, DeviceRole, NewDevice, Track, TrackId};
use qtable_engine::script::reference::Entry;
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

mod files;
pub(crate) mod landing;
pub(crate) mod presets;
pub(crate) mod receivers;
pub(crate) mod reference;
mod region;
pub(crate) mod scripts;
#[cfg(test)]
pub(crate) mod tests;
mod tree_row;

use landing::{Landing, Onto};

pub(crate) type Geometry = Rc<RefCell<DropZones>>;

/// Where a drag can land, by the region that drew it, as last drawn. The pointer moves, and the window is
/// built, more often than it is drawn, so a new view only marks the zones out of date: they hold until
/// the next draw replaces them all, and a region no longer shown goes then.
#[derive(Debug, Default)]
pub(crate) struct DropZones {
    zones: HashMap<&'static str, Vec<(Rectangle, DropTarget)>>,
    outdated: bool,
    /// How far the grid is scrolled, which turns what its regions draw into the window's coordinates.
    pub(crate) scrolls: GridScrolls,
}

/// The grid's actual scroll positions, kept by the wrappers round its scrollables.
#[derive(Debug, Default, Clone)]
pub(crate) struct GridScrolls {
    pub(crate) tracks: crate::control::drag_scroll::Offset,
    pub(crate) outputs: crate::control::drag_scroll::Offset,
    pub(crate) rows: crate::control::drag_scroll::Offset,
}

impl DropZones {
    /// The window has been built again: the next region drawn starts afresh.
    pub(crate) fn outdate(&mut self) {
        self.outdated = true;
    }

    fn drawn(&mut self, key: &'static str, zones: Vec<(Rectangle, DropTarget)>) {
        if std::mem::take(&mut self.outdated) {
            self.zones.clear();
        }
        self.zones.insert(key, zones);
    }
}

impl std::ops::Deref for DropZones {
    type Target = HashMap<&'static str, Vec<(Rectangle, DropTarget)>>;
    fn deref(&self) -> &Self::Target {
        &self.zones
    }
}

#[cfg(test)]
impl std::ops::DerefMut for DropZones {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.zones
    }
}

/// What a Browser row stands for: a built-in device kind, a folder or a preset under one, a folder or a
/// file of the scripts, a node of a receiver's namespace, or an app that takes OSC and serves none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Item {
    Device(NewDevice),
    Folder(presets::Place),
    Preset(presets::Place),
    ScriptFolder(scripts::Place),
    Script(scripts::Place),
    Node(receivers::NodeRef),
    App(receivers::apps::AppRef),
    Reference(reference::Row),
}

impl From<NewDevice> for Item {
    fn from(kind: NewDevice) -> Self {
        Item::Device(kind)
    }
}

impl Item {
    /// The kind of device it adds: a node imports as a Surface, and a script and an app add none.
    fn kind(&self) -> Option<DeviceKind> {
        Some(match self {
            Item::Device(kind) => kind.kind(),
            Item::Folder(place) | Item::Preset(place) => place.kind.kind(),
            Item::Node(_) => NewDevice::Surface.kind(),
            Item::ScriptFolder(_) | Item::Script(_) | Item::App(_) | Item::Reference(_) => {
                return None;
            }
        })
    }
}

pub(crate) struct State {
    pub selected: Option<Item>,
    last_press: Option<(Item, Point, Instant)>,
    reference: reference::State,
    pub geometry: Geometry,
    /// The device the Track tab scrolls to.
    reveal: Option<(DeviceId, Reveal)>,
    /// The column the grid scrolls to.
    reveal_column: Option<TrackId>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            selected: NewDevice::ALL.first().copied().map(Item::Device),
            last_press: None,
            reference: Default::default(),
            geometry: Default::default(),
            reveal: None,
            reveal_column: None,
        }
    }
}

pub(crate) struct Drag {
    pub item: Item,
    origin: Point,
    pub cursor: Point,
    pub moved: bool,
    /// What letting go here would do; None where nothing lands.
    landing: Option<Landing>,
    /// The place `landing` lights.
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

    fn new(item: Item, at: Point) -> Self {
        Drag {
            item,
            origin: at,
            cursor: at,
            moved: false,
            landing: None,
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
    /// A slot of a clip track, which only a script lands on.
    Slot {
        track: TrackId,
        slot: usize,
    },
    /// The empty space right of the last track.
    Empty,
    /// The Outputs' part of the grid, apart from the Outputs in it.
    Outputs,
}

impl DropTarget {
    /// The track a drop here lands on; None where there is none.
    pub(crate) fn track(self) -> Option<TrackId> {
        match self {
            DropTarget::Column(track)
            | DropTarget::Chain { track, .. }
            | DropTarget::Slot { track, .. } => Some(track),
            DropTarget::Empty | DropTarget::Outputs => None,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Action {
    Press(Item),
    /// A press on a folder's triangle, in the Reference.
    Toggle(Item),
    /// A right press on a row of the Reference.
    Menu(&'static Entry),
    /// Types it into the script that shows.
    Insert(&'static Entry),
    CopyExample(&'static Entry),
    Load,
    Release,
    Cancel,
}

fn name(item: NewDevice) -> &'static str {
    item.name()
}
fn role(item: NewDevice) -> DeviceRole {
    item.role()
}

/// What the Browser lists, top to bottom.
fn rows(app: &App) -> Vec<Item> {
    sections(app).into_iter().flatten().collect()
}

/// The rows of each section, as the list has them: the device kinds by role, each with what is open under it, then
/// the scripts, then the reference, then the receivers.
fn sections(app: &App) -> Vec<Vec<Item>> {
    let under = |kind| std::iter::once(Item::Device(kind)).chain(app.presets.rows(kind));
    let devices = groups(NewDevice::ALL.iter().map(|&item| (role(item), item)));
    let devices =
        (devices.into_iter()).map(|(_, kinds)| kinds.into_iter().flat_map(under).collect());
    let nodes = app.receivers.rows().into_iter().map(Item::Node);
    let apps = app.receivers.apps().map(|osc| Item::App(osc.id.clone()));
    devices
        .chain([
            scripts::rows(app),
            reference::rows(app),
            nodes.chain(apps).collect(),
        ])
        .collect()
}

/// The Browser's list: `kinds` grouped by role in the order `DeviceRole::ALL` lists the roles,
/// each group keeping the order its kinds came in. One group per role present, so a new kind in
/// `NewDevice::ALL` brings its role's divider with it.
fn groups(
    kinds: impl IntoIterator<Item = (DeviceRole, NewDevice)>,
) -> Vec<(DeviceRole, Vec<NewDevice>)> {
    let mut groups: Vec<(DeviceRole, Vec<NewDevice>)> = Vec::new();
    for (role, item) in kinds {
        match groups.iter_mut().find(|(known, _)| *known == role) {
            Some((_, items)) => items.push(item),
            None => groups.push((role, vec![item])),
        }
    }
    groups.sort_by_key(|(role, _)| DeviceRole::ALL.iter().position(|known| known == role));
    groups
}

/// The Browser's list, under the left column's header (`sidebar::view`).
pub(crate) fn content(app: &App) -> Element<'_, Message> {
    let theme = app.theme;
    let sections = groups(NewDevice::ALL.iter().map(|&item| (role(item), item)))
        .into_iter()
        .enumerate()
        .map(|(index, (role, items))| {
            let item_rows = items.into_iter().map(|item| presets::view(app, item));
            let section = section_heading(theme, role.name(), column(item_rows));
            if index == 0 {
                section
            } else {
                column![Space::new().height(detail::DEVICE_HEADING_ROW), section].into()
            }
        })
        .chain(
            [
                ("Scripts", scripts::view(app)),
                ("Reference", reference::view(app)),
                ("Receivers", receivers::view(app)),
            ]
            .map(|(name, rows)| {
                column![
                    Space::new().height(detail::DEVICE_HEADING_ROW),
                    section_heading(theme, name, rows)
                ]
                .into()
            }),
        );
    // The Receivers rows carry words at their right edge: the bar keeps its own gutter.
    crate::control::viewport::scrolled(
        theme.pixels,
        container(column(sections)).padding([0, 4]),
        |shown| {
            scrollable(shown)
                .id(list_id())
                .on_scroll(|viewport| {
                    Message::Sidebar(sidebar::Action::Scrolled(viewport.absolute_offset().y))
                })
                .direction(iced::widget::scrollable::Direction::Vertical(
                    detail::scrollbar(),
                ))
                .height(Length::Fill)
        },
    )
}

/// The scrolling list's id.
pub(crate) fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("browser-list")
}

/// Scroll the list just far enough to show `item`, a device's, a preset's or a script's row.
fn reveal_row(app: &App, item: &Item) -> iced::Task<Message> {
    let Some(top) = row_top(app, item) else {
        return iced::Task::none();
    };
    iced::advanced::widget::operate(crate::control::viewport::reveal_vertical(
        list_id(),
        top,
        tree_row::HEIGHT,
    ))
}

/// How far down the list the row of `item` starts.
fn row_top(app: &App, item: &Item) -> Option<f32> {
    let mut top = detail::DEVICE_HEADING;
    for rows in sections(app) {
        if let Some(index) = rows.iter().position(|row| row == item) {
            return Some(top + index as f32 * tree_row::HEIGHT);
        }
        let below = detail::DEVICE_HEADING_ROW + detail::DEVICE_HEADING;
        top += rows.len() as f32 * tree_row::HEIGHT + below;
    }
    None
}

/// Act on the Browser's pointer and keys. The task is a drop's: a preset's file to read, or an
/// import that asks the receiver again first (`receivers::FRESH`).
pub(crate) fn update(app: &mut App, action: Action) -> iced::Task<Message> {
    match action {
        Action::Press(item) => {
            let now = crate::gesture_clock::now();
            app.focus = Focus::Browser;
            app.control_focus.clear();
            app.close_overlay();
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
                // A folder, a receiver's row or a container opens or closes; anything else loads.
                if let Item::Node(node) = &item
                    && let Some(task) = receivers::double_click(app, node)
                {
                    return task;
                }
                return load_selected(app);
            }
            // A folder holds nothing to drop, and what can be typed is typed from the list.
            let stays = matches!(
                item,
                Item::Folder(_) | Item::ScriptFolder(_) | Item::Reference(_)
            );
            app.device_drag = (!stays).then(|| Drag::new(item, app.cursor));
        }
        Action::Toggle(item) => {
            app.focus = Focus::Browser;
            expand(app, &item, None);
        }
        Action::Menu(entry) => reference::menu(app, entry),
        Action::Insert(entry) => {
            app.close_overlay();
            return reference::insert(app, entry);
        }
        Action::CopyExample(entry) => {
            app.close_overlay();
            return reference::copy(app, entry);
        }
        Action::Load => {
            app.device_drag = None;
            app.browser.last_press = None;
            return load_selected(app);
        }
        Action::Release => {
            if let Some(drag) = app.device_drag.take()
                && drag.moved
            {
                app.browser.last_press = None;
                match hit(&app.browser.geometry, &drag.item, app.cursor) {
                    Some(target) => match landing::landing(app, &drag.item, target) {
                        Ok(landing) => return land(app, &drag.item, landing),
                        Err(refused) => app.status.show_error(refused),
                    },
                    None if !over_browser(app) => app.status.show_error(nowhere(&drag.item)),
                    None => {}
                }
            }
        }
        Action::Cancel => {
            app.info.update(crate::info::Hover::Clear);
            app.device_drag = None;
            app.browser.last_press = None;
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
    if let Item::Folder(_) | Item::ScriptFolder(_) = item {
        expand(app, &item, None);
        return iced::Task::none();
    }
    if let Item::Reference(row) = item {
        if let reference::Row::Entry(entry) = row {
            return reference::insert(app, entry);
        }
        expand(app, &item, None);
        return iced::Task::none();
    }
    // Return on a receiver's own row does what a double-click there does.
    if let Item::Node(node) = &item
        && receivers::is_server(app, &item)
        && let Some(task) = receivers::double_click(app, node)
    {
        return task;
    }
    load_chosen(app, &item)
}

/// Open or close the row of a device or a folder (`open` None: whichever it isn't).
fn expand(app: &mut App, item: &Item, open: Option<bool>) {
    match item {
        Item::ScriptFolder(place) => scripts::expand(app, place, open),
        Item::Reference(row) => reference::expand(app, *row, open),
        _ => presets::expand(app, item, open),
    }
}

/// Load `item` onto the selected track, or a script onto the selected slot; an app, which goes on no track, gets its
/// Output.
pub(crate) fn load_chosen(app: &mut App, item: &Item) -> iced::Task<Message> {
    if let Item::Script(_) = item {
        return match scripts::selected_slot(app) {
            Some(target) => load(app, item, target),
            None => iced::Task::none(),
        };
    }
    if let Item::App(id) = item {
        return receivers::apps::add_output(app, id);
    }
    match selected_track(app) {
        Some(track) => {
            let target = beside_selected(app, item, track).unwrap_or(DropTarget::Column(track));
            load(app, item, target)
        }
        None => iced::Task::none(),
    }
}

/// Where a modulator loaded onto `track` goes: straight after the device selected there, which it may be meant
/// for. None for any other item, and with no device selected.
fn beside_selected(app: &App, item: &Item, track: TrackId) -> Option<DropTarget> {
    let Item::Device(kind) = item else {
        return None;
    };
    let chain = &app.project().track(track)?.devices;
    let selected =
        |device: &qtable_engine::model::Device| app.selection.devices.contains(&device.id);
    let last = chain.iter().rposition(selected)?;
    let before = chain.get(last + 1).map(|device| device.id);
    (kind.role() == DeviceRole::Modulator).then_some(DropTarget::Chain { track, before })
}

/// Choose a receiver's row alone, as a click does.
pub(crate) fn choose(app: &mut App, item: Item) {
    app.browser.selected = Some(item);
    app.browser.last_press = None;
}

/// The track a load with no place of its own lands on: the selected one. With none, the status
/// bar asks for one.
fn selected_track(app: &mut App) -> Option<TrackId> {
    let track = app.selection.track().or(match app.selection.owner {
        Some(crate::selection::ColumnOwner::Track(id)) => Some(id),
        _ => None,
    });
    if track.is_none() {
        app.status.show(
            "Select a track to load a device",
            crate::status::Severity::Notice,
        );
    }
    track
}

/// Import a receiver's node as `kind` onto the selected track, where Return lands.
pub(crate) fn import_selected(
    app: &mut App,
    node: &receivers::NodeRef,
    kind: receivers::ImportKind,
) -> iced::Task<Message> {
    match selected_track(app) {
        Some(track) => import(app, node, DropTarget::Column(track), kind),
        None => iced::Task::none(),
    }
}

fn import(
    app: &mut App,
    node: &receivers::NodeRef,
    target: DropTarget,
    kind: receivers::ImportKind,
) -> iced::Task<Message> {
    match landing::landing(app, &Item::Node(node.clone()), target) {
        Ok(Landing::Load(onto)) => return receivers::import(app, node, onto, kind),
        Ok(_) => {}
        Err(refused) => app.status.show_error(refused),
    }
    iced::Task::none()
}

/// Load `item` at `target`, or say why it can't land there.
fn load(app: &mut App, item: &Item, target: DropTarget) -> iced::Task<Message> {
    let landing = match item {
        // Its file is read again, whatever was wrong with it the last time.
        Item::Preset(_) | Item::Script(_) => landing::table(app, item, target),
        _ => landing::landing(app, item, target),
    };
    match landing {
        Ok(landing) => land(app, item, landing),
        Err(refused) => {
            app.status.show_error(refused);
            iced::Task::none()
        }
    }
}

/// Do what `landing` says with `item`: a device goes in at once; a preset or a script once its file has been read,
/// which is its task; a receiver's node by `receivers::import`, whose task asks the receiver again when its
/// tree is old; an app's Output is routed to or gone to, and so is a receiver's, which is asked first
/// when it isn't fetched.
fn land(app: &mut App, item: &Item, landing: Landing) -> iced::Task<Message> {
    match (item, landing) {
        (Item::Device(kind), Landing::Load(onto)) => load_device(app, *kind, onto),
        (Item::Preset(place), Landing::Load(onto)) => return presets::load(app, place, onto),
        (Item::Script(place), Landing::Script { track, slot }) => {
            return scripts::load(app, place, track, slot);
        }
        (Item::Node(node), Landing::Load(onto)) => {
            return receivers::import(app, node, onto, receivers::ImportKind::Absolute);
        }
        (Item::App(id), Landing::Route(track) | Landing::Sends(track)) => {
            return receivers::apps::route(app, id, track);
        }
        (Item::App(id), Landing::Output(_)) => return receivers::apps::add_output(app, id),
        (Item::Node(node), Landing::Output(_) | Landing::AskOutput) => {
            return receivers::add_output(app, node.server);
        }
        // A folder holds nothing to drop, and no other item lands these ways.
        _ => {}
    }
    iced::Task::none()
}

fn load_device(app: &mut App, kind: NewDevice, onto: Onto) {
    let edit = match onto {
        Onto::Track { track, at } => ProjectEdit::AddDevice { track, kind, at },
        Onto::NewTrack => ProjectEdit::LoadOnNewTrack {
            name: landing::new_track_name(app, kind, kind.name()),
            load: NewTrackLoad::Device(kind),
        },
    };
    let before = landing::devices_on(app.project(), onto);
    if crate::edit_actions::run_edit(app, Command::Edit(edit))
        && let Some(placed) = landing::placed(app.project(), onto, &before)
    {
        landing::show(app, onto, placed);
    }
}

/// Show `device` on `track`: select its track, open the Detail View there and scroll the chain to
/// it. Loading a device does this, and so does an import that places Surfaces.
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
    repeat: bool,
    ignored: bool,
) -> Option<iced::Task<Message>> {
    use iced::keyboard::{Key, key::Named};
    // Behind another view, or the mapping list, a key would act on a list nobody sees.
    if !ignored || app.focus != Focus::Browser || !sidebar::shows(app, ColumnView::Browser) {
        return None;
    }
    match key {
        Key::Named(Named::ArrowUp | Named::ArrowDown) => {
            step(app, matches!(key, Key::Named(Named::ArrowDown)));
            Some(reference::follow(app))
        }
        // Held down on a receiver's row, it would open and close it, asking again each time.
        Key::Named(Named::Enter)
            if repeat
                && let Some(item) = &app.browser.selected
                && receivers::is_server(app, item) =>
        {
            Some(iced::Task::none())
        }
        Key::Named(Named::Enter) => Some(update(app, Action::Load)),
        // On a row with rows under it, Right opens it and Left closes it, as in Live's Browser.
        Key::Named(Named::ArrowRight | Named::ArrowLeft) => {
            let open = matches!(key, Key::Named(Named::ArrowRight));
            let node = match app.browser.selected.clone()? {
                Item::Node(node) => node,
                item => {
                    expand(app, &item, Some(open));
                    return Some(match item {
                        Item::Reference(_) => reference::follow(app),
                        _ => iced::Task::none(),
                    });
                }
            };
            match app.receivers.node(&node) {
                // A server's row shows or hides what it fetched; ▶ fetches it again.
                Some((_, namespace, found)) if found.address == namespace.root().address => {
                    app.receivers.show(node.server, open);
                }
                _ => app.receivers.expand(&node, Some(open)),
            }
            Some(iced::Task::none())
        }
        // From the Reference, back to the text it was asked from.
        Key::Named(Named::Escape)
            if !repeat && matches!(app.browser.selected, Some(Item::Reference(_))) =>
        {
            reference::leave(app)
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
}

/// What a drop outside every drop zone says (the Browser itself excepted: dropping back there
/// just lets go).
fn nowhere(item: &Item) -> &'static str {
    match item {
        Item::Script(_) => scripts::NOWHERE,
        _ => "Drop on a track or its device chain",
    }
}

/// Whether the pointer is over the Browser's panel, at the window's left, where letting go of a
/// drag just drops it.
fn over_browser(app: &App) -> bool {
    sidebar::open_on(app, ColumnView::Browser) && app.cursor.x < app.dividers.browser_width()
}

/// Look again at what a held drag is over: the columns scroll under a still pointer.
pub(crate) fn follow(app: &mut App) {
    if app.device_drag.as_ref().is_some_and(|drag| drag.moved) {
        cursor(app, app.cursor);
    }
}

pub(crate) fn cursor(app: &mut App, cursor: Point) {
    let Some(item) = app.device_drag.as_ref().map(|drag| &drag.item) else {
        return;
    };
    let target = hit(&app.browser.geometry, item, cursor);
    let outside = target.is_none() && !over_browser(app);
    let (landing, refused) = match target.map(|target| landing::landing(app, item, target)) {
        Some(Ok(landing)) => (Some(landing), None),
        Some(Err(refused)) => (None, Some(refused)),
        None => (None, outside.then(|| nowhere(item).to_owned())),
    };
    if let Some(drag) = &mut app.device_drag {
        drag.cursor = cursor;
        drag.moved |= cursor.distance(drag.origin) >= 4.0;
        drag.landing = landing;
        drag.over = landing.and_then(Landing::mark);
        // Nowhere to drop is said only once the pointer has really left the press.
        drag.refused = refused.filter(|_| drag.moved || target.is_some());
        drag.outside = target.is_none();
        if drag.moved {
            app.browser.last_press = None;
        }
    }
}

/// The place under the pointer that `item` can be told of. A slot stands over its track's column, and is there for a
/// script alone.
fn hit(geometry: &Geometry, item: &Item, cursor: Point) -> Option<DropTarget> {
    let geometry = geometry.borrow();
    let under = || {
        let zones = geometry.values().flatten();
        zones.filter(|(bounds, _)| bounds.contains(cursor))
    };
    let is_slot = |target: &DropTarget| matches!(target, DropTarget::Slot { .. });
    let slot = (under()).find(|(_, target)| is_slot(target) && matches!(item, Item::Script(_)));
    let found = slot.or_else(|| under().find(|(_, target)| !is_slot(target)))?;
    Some(found.1)
}

pub(crate) fn columns<'a, M: 'a>(
    content: Element<'a, M>,
    key: &'static str,
    geometry: Option<Geometry>,
    layout: &[crate::grid::layout::Column],
    xs: &[f32],
    drag: Option<&'a Drag>,
    theme: crate::control::Theme,
) -> Element<'a, M> {
    let scrolls = geometry.as_ref().map(|geometry| {
        let GridScrolls {
            tracks,
            outputs,
            rows,
        } = geometry.borrow().scrolls.clone();
        match key {
            "tracks" => vec![tracks, rows],
            "tracks-header" => vec![tracks],
            "outputs" => vec![outputs, rows],
            "outputs-header" => vec![outputs],
            "main" => vec![rows],
            _ => vec![],
        }
    });
    let Some(geometry) = geometry else {
        return content;
    };
    let columns: Vec<_> = layout
        .iter()
        .zip(xs)
        .map(|(col, x)| {
            let crate::grid::layout::ColumnKey::Track(track) = col.key;
            (*x, col.width, track, col.title(*x))
        })
        .collect();
    // While a script is held, each slot is a place of its own. A row past the last scene is none, which
    // `scripts::landing` says.
    let scripted = drag.is_some_and(|drag| matches!(drag.item, Item::Script(_)));
    let slotted: Vec<_> = (layout.iter().zip(xs))
        .filter(|(col, _)| scripted && col.caps.holds_clips)
        .map(|(col, x)| (col.clone(), *x))
        .collect();
    let outputs = matches!(key, "outputs" | "outputs-header");
    let tracks = matches!(key, "tracks" | "tracks-header");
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
            // Right of the last track a device gets a track of its own, and right of the last Output an app
            // gets one of those. A bar shows where, at the edge if the columns fill it.
            let end = columns.last().map_or(0.0, |&(x, width, ..)| x + width);
            let space = match (outputs, tracks) {
                (true, _) => DropTarget::Outputs,
                (_, true) => DropTarget::Empty,
                _ => return zones,
            };
            let half = crate::style::detail::INSERT_MARKER_HALF;
            let bar = end.min(size.width - 2.0 * half).max(0.0);
            for (column, x) in &slotted {
                let crate::grid::layout::ColumnKey::Track(track) = column.key;
                zones.extend(
                    (column.slots(*x, size.height).enumerate()).map(|(slot, (place, cell))| {
                        (place, DropTarget::Slot { track, slot }, cell)
                    }),
                );
            }
            zones.push((
                Rectangle::new(
                    Point::new(end, 0.0),
                    Size::new((size.width - end).max(0.0), size.height),
                ),
                space,
                Rectangle::new(Point::new(bar, 0.0), Size::new(2.0 * half, size.height)),
            ));
            zones
        },
        drag,
        scrolls.unwrap_or_default(),
        theme,
    )
}

/// The Outputs' foot, `content`: an app dropped there gets its Output too, as anywhere among them.
pub(crate) fn outputs_foot<'a, M: 'a>(
    content: Element<'a, M>,
    geometry: Option<Geometry>,
    drag: Option<&'a Drag>,
    theme: crate::control::Theme,
) -> Element<'a, M> {
    let Some(geometry) = geometry else {
        return content;
    };
    let scroll = geometry.borrow().scrolls.outputs.clone();
    region::region(
        content,
        "outputs-foot",
        geometry,
        |size| {
            let whole = Rectangle::with_size(size);
            // The columns above show where it goes.
            vec![(whole, DropTarget::Outputs, Rectangle::with_size(Size::ZERO))]
        },
        drag,
        vec![scroll],
        theme,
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
    let definitions = &app.project().definitions;
    region::region(
        content,
        "chain",
        app.browser.geometry.clone(),
        move |size| {
            // The end gap has no right edge of its own: the region clips it to the chain's
            // viewport, so it covers the whole empty area right of the last device, as in Live.
            crate::device_chain::gaps::spans(track, definitions, size.width.max(UNBOUNDED))
                .into_iter()
                .map(|(start, end, gap)| {
                    let bar = crate::device_chain::gaps::bar_x(track, definitions, gap, size.width);
                    (
                        Rectangle::new(Point::new(start, 0.0), Size::new(end - start, size.height)),
                        DropTarget::Chain {
                            track: track.id,
                            before: gap.device(),
                        },
                        Rectangle::new(Point::new(bar, 0.0), Size::new(2.0, size.height)),
                    )
                })
                .collect()
        },
        app.device_drag.as_ref(),
        (!track.devices.is_empty())
            .then(|| app.device_chain.scroll_offset.clone())
            .into_iter()
            .collect(),
        app.theme,
    )
}

/// The words beside the pointer while something is dragged from the Browser, over `content`. With nothing
/// dragged `content` stands in the same `stack!`: were it bare then, the window would lose its widgets'
/// state, every scroll position included, as a drag starts and ends.
pub(crate) fn ghost<'a>(app: &'a App, content: Element<'a, Message>) -> Element<'a, Message> {
    let Some(drag) = app.device_drag.as_ref().filter(|drag| drag.moved) else {
        return stack![content].into();
    };
    let theme = app.theme;
    let name = || match &drag.item {
        Item::Device(kind) => name(*kind).to_owned(),
        Item::Folder(place) | Item::Preset(place) => place.label(),
        Item::ScriptFolder(place) | Item::Script(place) => place.label(),
        Item::Node(node) => receivers::label(app, node),
        Item::App(id) => receivers::apps::label(app, id),
        Item::Reference(row) => row.title().to_owned(),
    };
    let (words, dim) = match (&drag.refused, drag.landing) {
        (Some(why), _) => (why.clone(), true),
        (None, Some(landing)) => (landing.words(app.project(), &name()), landing.is_idle()),
        (None, None) => (name(), false),
    };
    let left = ghost_left(&words, drag.cursor.x, app.dividers.window().width);
    let label = container(
        text(words)
            .size(detail::TEXT_SIZE)
            .wrapping(text::Wrapping::None)
            .color(if dim {
                app.theme.text_disabled
            } else {
                app.theme.control_foreground
            }),
    )
    .padding([2.0, GHOST_PADDING])
    .style(move |_| crate::style::tooltip(&theme));
    stack![
        content,
        container(label).padding(Padding {
            left,
            top: (drag.cursor.y + GHOST_GAP).max(0.0),
            ..Padding::ZERO
        })
    ]
    .into()
}

/// How far from the pointer a drag's words stand.
const GHOST_GAP: f32 = 12.0;
/// The room either side of them in their frame.
const GHOST_PADDING: f32 = 6.0;

/// Where a drag's words start: right of the pointer at `x`, or left of it where they would pass the
/// window's right edge.
fn ghost_left(words: &str, x: f32, window: f32) -> f32 {
    let face = crate::control::measure::Face::canvas(detail::TEXT_SIZE as f32);
    // Whole points, so that rounding never cuts the last letter.
    let width = crate::control::measure::width(words, face).ceil() + 2.0 * GHOST_PADDING;
    let right = x + GHOST_GAP;
    if right + width <= window {
        right.max(0.0)
    } else {
        (x - GHOST_GAP - width).max(0.0)
    }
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
    sidebar::show(app, ColumnView::Browser);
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
    let held = receivers::capture::held(app).or_else(|| presets::capture::held(app));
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
    // column), `last` (the last column), `title` (the last column's title, in the header), `blank` (the empty space right of the last track, in the grid)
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
    let mut drag = Drag::new(
        held.unwrap_or(Item::Device(NewDevice::Surface)),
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

/// How the chain scrolls to a device after the update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Reveal {
    /// Its left edge to the chain's.
    Align,
    /// No further than it takes to show it.
    LeastMovement,
    /// Its editor was opened or closed: its left edge to the chain's, unless it shows whole (opened) or
    /// at all (closed).
    Editor(crate::control::viewport::Unless),
    /// No further than it takes to show the last `f32` points of it.
    End(f32),
}

pub(crate) fn request_reveal(app: &mut App, device: DeviceId) {
    app.browser.reveal = Some((device, Reveal::Align));
}

pub(crate) fn request_reveal_if_hidden(app: &mut App, device: DeviceId) {
    app.browser.reveal = Some((device, Reveal::LeastMovement));
}

/// Bring the last `width` points of a device into view, where a face stands after its open editor. Only on the
/// chain in view, whose scrolling this is.
pub(crate) fn request_end_reveal(app: &mut App, device: DeviceId, width: f32) {
    let track = app.project().device(device).map(|(track, _)| track.id);
    if track.is_some() && track == crate::device_chain::chain_track(app) {
        app.browser.reveal = Some((device, Reveal::End(width)));
    }
}

/// After a Surface's editor opened or closed (decided 2026-12-23).
pub(crate) fn request_editor_reveal(app: &mut App, device: DeviceId, opened: bool) {
    use crate::control::viewport::Unless;
    let unless = if opened { Unless::Whole } else { Unless::Any };
    app.browser.reveal = Some((device, Reveal::Editor(unless)));
}

/// Bring `track`'s column into view with the next frame.
pub(crate) fn request_column(app: &mut App, track: TrackId) {
    app.browser.reveal_column = Some(track);
}

/// Scroll to what was asked for since the last message: a column, a device or both.
pub(crate) fn reveal(app: &mut App) -> iced::Task<Message> {
    let column = app.browser.reveal_column.take();
    let column = column.map(|track| crate::grid::reveal_column(app.project(), track));
    iced::Task::batch(column.into_iter().chain([reveal_device(app)]))
}

fn reveal_device(app: &mut App) -> iced::Task<Message> {
    let Some((reveal, how)) = app.browser.reveal.take() else {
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
    use crate::control::viewport;
    use iced::advanced::widget::operate;
    let width = crate::device_chain::width(device, definitions);
    match how {
        Reveal::Align => iced::widget::operation::scroll_to(
            id,
            iced::widget::scrollable::AbsoluteOffset {
                x: Some(x),
                y: None,
            },
        ),
        Reveal::LeastMovement => operate(viewport::reveal_horizontal(id, x, width)),
        Reveal::Editor(unless) => operate(viewport::align_horizontal(id, x, width, unless)),
        Reveal::End(end) => operate(viewport::reveal_end_horizontal(id, x + width - end, end)),
    }
}
