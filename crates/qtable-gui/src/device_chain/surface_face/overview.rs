//! The messages of a Surface as sent now, one a line, in the open editor: every one while nothing is
//! selected, or those a selected variable fills (decided 2026-12-23). A click on a line selects its
//! entry.
//!
//! The list is one widget that knows its entries' keys and composes a message only when its line is
//! drawn, so a long Surface costs no more than the lines in view, and a line whose message hasn't
//! changed keeps its laid out text.
use super::{Action, Entry, entry, groups, surface, view::msg};
use crate::app::App;
use crate::control::measure::{self, Face, width_kept};
use crate::control::path_readout::SpanLine;
use crate::control::{Theme, pad};
use crate::info::{EntryRef, Id, Subject};
use crate::inspector::message_line::{self, Line};
use crate::messages::Message;
use crate::style::detail;
use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::text::Renderer as _;
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, layout, renderer};
use iced::widget::{container, row, scrollable, space, text};
use iced::{
    Element, Event, Length, Pixels, Point, Rectangle, Renderer, Size, Vector, alignment, mouse,
};
use qtable_engine::model::{DeviceId, EntryKey, PathVariable, SurfaceView, TrackId};
use std::cell::RefCell;
use std::rc::Rc;

/// The height of one line.
///
/// Eight lines, an AbletonOSC preset's worth, show without scrolling, and the boxes of two lines stand apart.
pub(super) const PITCH: f32 = 17.0;
/// Where the names start, after the burst that marks an event.
const NAME_LEFT: f32 = 20.0;
/// Where the messages start.
const MESSAGE_LEFT: f32 = 104.0;
const BURST: f32 = 9.0;
/// The most entries that are listed without headings.
const UNGROUPED: usize = 12;

/// One line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Row {
    Heading(String),
    Entry(EntryKey),
}

/// Whether `variable` fills a message sent to `path` with the arguments `fields`: in the Target Path
/// in front of it, or as an argument.
pub(super) fn filled(surface: SurfaceView<'_>, variable: &PathVariable, found: &Entry<'_>) -> bool {
    let path = super::entry_path(found);
    let fills = surface.entry_variables(path, super::entry_fields(found));
    fills.iter().any(|v| v.key == variable.key)
}

/// Every entry in the definition's order, events first.
pub(super) fn entries<'a>(surface: SurfaceView<'a>) -> impl Iterator<Item = Entry<'a>> {
    let events = surface.events().iter().map(Entry::Event);
    events.chain(surface.parameters().iter().map(Entry::Parameter))
}

fn key<'a>(found: &Entry<'a>) -> &'a EntryKey {
    match found {
        Entry::Event(e) => &e.key,
        Entry::Parameter(p) => &p.key,
    }
}

/// An entry's name as a list writes it: its path while it has none.
pub(super) fn name<'a>(found: &Entry<'a>) -> &'a str {
    match found {
        Entry::Event(e) => e.display_name(),
        Entry::Parameter(p) => p.display_name(),
    }
}

/// The lines for the entries `filler` fills, or for all of them. Over twelve take the face's headings.
pub(super) fn rows(surface: SurfaceView<'_>, filler: Option<&PathVariable>) -> Vec<Row> {
    let listed: Vec<(bool, EntryKey)> = entries(surface)
        .map(|found| {
            let wanted = filler.is_none_or(|variable| filled(surface, variable, &found));
            (wanted, key(&found).clone())
        })
        .collect();
    let row = |at: usize| listed[at].0.then(|| Row::Entry(listed[at].1.clone()));
    if listed.iter().filter(|(wanted, _)| *wanted).count() <= UNGROUPED {
        return (0..listed.len()).filter_map(row).collect();
    }
    let events = surface.events().len();
    let sections: Vec<(String, Vec<usize>)> = match groups::derive(surface) {
        Some(groups) => (groups.into_iter())
            .map(|group| {
                let parameters = group.parameters.into_iter().map(|at| events + at);
                (
                    group.heading,
                    group.events.into_iter().chain(parameters).collect(),
                )
            })
            .collect(),
        None => vec![
            ("EVENTS".into(), (0..events).collect()),
            ("PARAMETERS".into(), (events..listed.len()).collect()),
        ],
    };
    let mut rows = Vec::new();
    for (heading, entries) in sections {
        let mut entries = entries.into_iter().filter_map(row).peekable();
        if entries.peek().is_some() {
            rows.push(Row::Heading(heading));
            rows.extend(entries);
        }
    }
    rows
}

/// The message of `entry` as sent now, with a Target Path or a variable's name as they are being typed.
pub(super) fn line(
    app: &App,
    track: TrackId,
    surface: SurfaceView<'_>,
    entry: &EntryKey,
) -> Option<Line> {
    let mut line = super::message::of_entry(app, track, surface, entry)?;
    if let Some(typed) = super::display::typed_target(app, track, surface) {
        for destination in &mut line.destinations {
            if let Some(own) = destination.prefix.last_mut() {
                own.path.clone_from(&typed);
            }
        }
    }
    if let Some((old, typed)) = super::display::typed_variable(app, surface) {
        for argument in &mut line.arguments {
            if argument.variable.as_deref() == Some(old) {
                argument.variable = Some(typed.to_owned());
            }
        }
    }
    Some(line)
}

/// `rows` in a list that fills the room it has and scrolls up and down.
pub(super) fn view<'a>(app: &'a App, id: DeviceId, rows: Vec<Row>) -> Element<'a, Message> {
    let Some((track, _)) = surface(app, id) else {
        return iced::widget::Space::new().into();
    };
    let track = track.id;
    let rows: Rc<[Row]> = rows.into();
    let list = List {
        app,
        id,
        rows: rows.clone(),
    };
    let list = crate::info::region_about(
        Element::new(list),
        move |at, _| match rows.get(row_at(at.y)?)? {
            Row::Heading(_) => None,
            Row::Entry(key) => {
                let surface = surface(app, id)?.1;
                let parameter = surface.event(key).is_none();
                let entry = EntryRef::surface(parameter, track, id, key);
                Some((Id::SurfaceMessageRow, Some(Subject::SurfaceEntry(entry))))
            }
        },
        Message::Info,
    );
    let inset = f32::from(detail::PANEL_INSET);
    let padding = iced::Padding::ZERO.right(inset);
    crate::control::reach::right(
        crate::control::viewport::scrolled(
            app.theme.pixels,
            container(list).padding(padding),
            |shown| {
                scrollable(shown)
                    .direction(scrollable::Direction::Vertical(detail::column_scrollbar()))
                    .width(Length::Fill)
                    .height(Length::Fill)
            },
        ),
        inset,
    )
}

/// What a click on a listed message does, at the right of the list's heading.
pub(super) const HINT: &str = "Click one to edit it";

/// Whether the hint has room beside the rest of a heading `width` wide.
pub(super) fn hint_fits(width: f32) -> bool {
    let face = Face::canvas(detail::HEADING_TEXT_SIZE as f32);
    let taken = MESSAGE_LEFT + width_kept(SENT_NOW, face) + 2.0 * detail::DEVICE_CELL_PADDING;
    taken + width_kept(HINT, face) <= width
}

pub(super) const SENT_NOW: &str = "AS SENT NOW";

/// The heading over the list of every message, `width` wide.
pub(super) fn heading<'a>(theme: Theme, messages: usize, width: f32) -> Element<'a, Message> {
    let noun = if messages == 1 { "MESSAGE" } else { "MESSAGES" };
    let words = |words: String| {
        text(words)
            .size(detail::HEADING_TEXT_SIZE)
            .color(theme.label_ink)
            .wrapping(text::Wrapping::None)
    };
    let names = container(words(format!("{messages} {noun}"))).width(MESSAGE_LEFT - NAME_LEFT);
    let hint = hint_fits(width).then(|| words(HINT.into()));
    let line = row![names, words(SENT_NOW.into()), space::horizontal()].push(hint);
    let line = container(line)
        .height(detail::DEVICE_HEADING_ROW)
        .padding(iced::Padding::ZERO.left(NAME_LEFT));
    iced::widget::column![
        line,
        crate::control::rule::rule_sized(
            &theme,
            crate::control::rule::Axis::Horizontal,
            crate::control::rule::Level::Group,
            detail::DEVICE_CELL_EDGE
        ),
    ]
    .into()
}

fn row_at(y: f32) -> Option<usize> {
    (y >= 0.0).then_some((y / PITCH) as usize)
}

struct List<'a> {
    app: &'a App,
    id: DeviceId,
    rows: Rc<[Row]>,
}

/// A line laid out, kept while its message stays the same: the renderer draws a paragraph after `draw`
/// has returned, so something must hold it.
struct Kept {
    entry: EntryKey,
    line: Line,
    theme: Theme,
    width: f32,
    drawn: SpanLine,
    node: layout::Node,
}

#[derive(Default)]
struct Cache {
    kept: RefCell<Vec<Kept>>,
    burst: crate::control::pixels::Cache,
    ink: std::cell::Cell<Option<iced::Color>>,
    /// How many lines the last `draw` composed.
    #[cfg(test)]
    composed: std::cell::Cell<usize>,
}

impl List<'_> {
    fn keep(&self, entry: &EntryKey, line: Line, width: f32, renderer: &Renderer) -> Kept {
        let theme = self.app.theme;
        let mut drawn = message_line::boxed_line(theme, &line);
        let limits = layout::Limits::new(Size::ZERO, Size::new(width, PITCH));
        let node = <SpanLine as Widget<Message, iced::Theme, Renderer>>::layout(
            &mut drawn,
            &mut Tree::empty(),
            renderer,
            &limits,
        );
        Kept {
            entry: entry.clone(),
            line,
            theme,
            width,
            drawn,
            node,
        }
    }

    /// The burst that marks an event, in the 9 px square at `at`.
    fn burst(&self, cache: &Cache, renderer: &mut Renderer, at: Point) {
        let ink = self.app.theme.text_disabled;
        if cache.ink.replace(Some(ink)) != Some(ink) {
            cache.burst.clear();
        }
        let square = Rectangle::with_size(Size::new(BURST, BURST));
        // Nothing in it is straight, and this widget places it itself.
        let unfitted = crate::control::pixels::Pixels::UNFITTED;
        let burst = (cache.burst).draw(renderer, unfitted, square.size(), |frame| {
            pad::burst(frame, square, ink);
        });
        renderer.with_translation(at - Point::ORIGIN, |renderer| renderer.draw_geometry(burst));
    }
}

impl Widget<Message, iced::Theme, Renderer> for List<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Cache>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Cache::default())
    }

    fn size(&self) -> Size<Length> {
        let height = self.rows.len() as f32 * PITCH;
        Size::new(Length::Fill, Length::Fixed(height))
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let height = self.rows.len() as f32 * PITCH;
        layout::atomic(limits, Length::Fill, height)
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && let Some(at) = cursor.position_in(layout.bounds())
            && let Some(Row::Entry(key)) = row_at(at.y).and_then(|at| self.rows.get(at))
        {
            shell.publish(msg(Action::Select(self.id, key.clone())));
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        let at = cursor.position_in(layout.bounds());
        match at.and_then(|at| self.rows.get(row_at(at.y)?)) {
            Some(Row::Entry(_)) => mouse::Interaction::Pointer,
            _ => mouse::Interaction::default(),
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        iced: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let cache = tree.state.downcast_ref::<Cache>();
        let Some((track, surface)) = surface(self.app, self.id) else {
            return;
        };
        let Some(seen) = bounds.intersection(viewport) else {
            return;
        };
        let first = ((seen.y - bounds.y) / PITCH) as usize;
        let last = ((seen.y + seen.height - bounds.y) / PITCH).ceil() as usize;
        let last = last.min(self.rows.len());
        let theme = self.app.theme;
        let words = |renderer: &mut Renderer, words: String, size: u32, ink, at: Point| {
            let text = iced::advanced::text::Text {
                content: words,
                bounds: Size::new(f32::INFINITY, PITCH),
                size: Pixels(size as f32),
                line_height: Default::default(),
                font: renderer.default_font(),
                align_x: Default::default(),
                align_y: alignment::Vertical::Center,
                shaping: Default::default(),
                wrapping: text::Wrapping::None,
            };
            renderer.fill_text(text, at, ink, *viewport);
        };
        let mut kept = cache.kept.borrow_mut();
        let mut old = std::mem::take(&mut *kept);
        let width = bounds.width - MESSAGE_LEFT;
        #[cfg(test)]
        cache.composed.set(0);
        for (at, row) in self.rows.iter().enumerate().take(last).skip(first) {
            let top = bounds.y + at as f32 * PITCH;
            let left = Point::new(bounds.x + NAME_LEFT, top + PITCH / 2.0 - 0.5);
            let key = match row {
                Row::Heading(heading) => {
                    let ink = theme.label_ink;
                    words(
                        renderer,
                        heading.clone(),
                        detail::HEADING_TEXT_SIZE,
                        ink,
                        left,
                    );
                    continue;
                }
                Row::Entry(key) => key,
            };
            let Some((found, line)) =
                entry(surface, key).zip(line(self.app, track.id, surface, key))
            else {
                continue;
            };
            #[cfg(test)]
            cache.composed.set(cache.composed.get() + 1);
            if matches!(found, Entry::Event(_)) {
                let inset = (PITCH - BURST) / 2.0;
                self.burst(cache, renderer, Point::new(bounds.x + 4.0, top + inset));
            }
            let face = Face::canvas(detail::TEXT_SIZE as f32);
            let room = MESSAGE_LEFT - NAME_LEFT - detail::CONTROL_GAP;
            let mut shown = name(&found).to_owned();
            if measure::width_kept(&shown, face) > room {
                shown = measure::fit_ellipsis(&shown, room, face);
            }
            let ink = theme.control_foreground;
            words(renderer, shown, detail::TEXT_SIZE, ink, left);
            let same = |k: &Kept| {
                k.entry == *key && k.width == width && k.line == line && k.theme == theme
            };
            let line = match old.iter().position(same) {
                Some(at) => old.swap_remove(at),
                None => self.keep(key, line, width, renderer),
            };
            let place = Vector::new(bounds.x + MESSAGE_LEFT, top + 1.0);
            <SpanLine as Widget<Message, iced::Theme, Renderer>>::draw(
                &line.drawn,
                &Tree::empty(),
                renderer,
                iced,
                style,
                Layout::with_offset(place, &line.node),
                cursor,
                viewport,
            );
            kept.push(line);
        }
    }
}

/// How many lines the list in `tree` composed when it was last drawn.
#[cfg(test)]
pub(super) fn composed(tree: &Tree) -> Option<usize> {
    if tree.tag == tree::Tag::of::<Cache>() {
        return Some(tree.state.downcast_ref::<Cache>().composed.get());
    }
    tree.children.iter().find_map(composed)
}
